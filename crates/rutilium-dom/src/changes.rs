//! What changed in a document since an earlier version, for whoever keeps
//! results computed from it (computed styles, for instance) and wants to
//! redo only what a change can affect.
//!
//! Unlike the mutation log of the observers, this one is always kept, and
//! reading it does not empty it. It is bounded: past [`MAX_CHANGES`]
//! entries or [`MAX_BYTES`] of old values it drops the older half, and a reader
//! that lags behind is told that the changes it asks for are not known.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::{Document, Mutation, Namespace, NodeId};

/// Most changes kept at a time.
const MAX_CHANGES: usize = 16_384;
/// Most bytes of old attribute values kept at a time.
const MAX_BYTES: usize = 1 << 20;
/// Longest old value kept (a longer one is reported as not known).
const MAX_VALUE: usize = 4096;

/// Value of an attribute before a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OldValue {
    /// The element did not carry the attribute.
    Absent,
    /// The attribute had this value.
    Known(String),
    /// The value was not kept.
    Unknown,
}

/// A change of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// An attribute of `node` was set or removed.
    Attribute {
        /// The element.
        node: NodeId,
        /// Local name of the attribute.
        name: String,
        /// Its namespace.
        ns: Namespace,
        /// Its value before the change.
        old: OldValue,
    },
    /// The text of `0` (a text node, a comment…) was replaced.
    Text(NodeId),
    /// Children of `parent` were inserted or removed.
    Children {
        /// The parent.
        parent: NodeId,
        /// The nodes inserted.
        added: Vec<NodeId>,
        /// The nodes removed.
        removed: Vec<NodeId>,
        /// The child that followed them, at the time.
        next: Option<NodeId>,
    },
    /// The element `0` received or lost the focus, or its selection or its
    /// state ([`crate::STATE_MODAL`]…) changed.
    State(NodeId),
    /// The element `0` received or lost the state `1`, one of
    /// [`crate::STYLE_STATES`].
    StyleState(NodeId, u8),
    /// A shadow tree was attached to the element `0`.
    Shadow(NodeId),
}

impl Change {
    /// Bytes of the old value it holds.
    fn size(&self) -> usize {
        match self {
            Self::Attribute {
                old: OldValue::Known(value),
                ..
            } => value.len(),
            _ => 0,
        }
    }
}

/// The changes of a document, oldest first.
#[derive(Debug)]
pub(crate) struct ChangeLog {
    /// Identity of the document, never shared: a copy gets its own, so
    /// that versions of two documents are not taken for one another.
    identity: u64,
    /// Version each change gave the document, and the change.
    entries: Vec<(u64, Change)>,
    /// Bytes of old values in `entries`.
    bytes: usize,
    /// Version from which every later change is in `entries`.
    floor: u64,
    /// The log overflowed and nobody has read it since: changes are not
    /// recorded until someone does, so that a script that builds a large
    /// document does not pay for a log that no one reads.
    asleep: AtomicBool,
    /// Someone has read the log since it was last full.
    read: AtomicBool,
}

fn fresh_identity() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Default for ChangeLog {
    fn default() -> Self {
        Self {
            identity: fresh_identity(),
            entries: Vec::new(),
            bytes: 0,
            floor: 0,
            asleep: AtomicBool::new(false),
            read: AtomicBool::new(false),
        }
    }
}

impl Clone for ChangeLog {
    /// The log of a copy of the document: the copy is a document of its
    /// own, about which nobody has computed anything yet.
    fn clone(&self) -> Self {
        Self {
            identity: fresh_identity(),
            entries: Vec::new(),
            bytes: 0,
            floor: self.entries.last().map_or(self.floor, |(at, _)| *at),
            asleep: AtomicBool::new(false),
            read: AtomicBool::new(false),
        }
    }
}

impl ChangeLog {
    /// True if a change that gives the document `version` is to be
    /// recorded; otherwise it is only counted as forgotten.
    pub(crate) fn wants(&mut self, version: u64) -> bool {
        if *self.asleep.get_mut() {
            self.floor = version;
            return false;
        }
        true
    }

    /// Records `change`, which gave the document `version`.
    pub(crate) fn push(&mut self, version: u64, change: Change) {
        let size = change.size();
        let full = self.entries.len() >= MAX_CHANGES || self.bytes + size > MAX_BYTES;
        if full && std::mem::take(self.read.get_mut()) {
            // Who reads it is most often up to date: the older half goes.
            let mut left = self.bytes;
            let older = self
                .entries
                .iter()
                .enumerate()
                .take_while(|(index, (_, change))| {
                    let more = self.entries.len() - index > MAX_CHANGES / 2 || left > MAX_BYTES / 2;
                    left -= change.size();
                    more
                })
                .count();
            for (at, change) in self.entries.drain(..older) {
                self.bytes -= change.size();
                self.floor = at;
            }
        }
        if self.entries.len() >= MAX_CHANGES || self.bytes + size > MAX_BYTES {
            self.entries.clear();
            self.bytes = 0;
            // This very change is forgotten along with the others.
            self.floor = version;
            *self.asleep.get_mut() = true;
            return;
        }
        self.bytes += size;
        self.entries.push((version, change));
    }

    /// Records the mutation `mutation`.
    pub(crate) fn push_mutation(&mut self, version: u64, mutation: Mutation) {
        let change = match mutation {
            Mutation::Attribute {
                target,
                name,
                ns,
                old,
            } => Change::Attribute {
                node: target,
                name,
                ns,
                old: match old {
                    None => OldValue::Absent,
                    Some(value) if value.len() <= MAX_VALUE => OldValue::Known(value),
                    Some(_) => OldValue::Unknown,
                },
            },
            Mutation::Text { target, .. } => Change::Text(target),
            Mutation::Children {
                parent,
                added,
                removed,
                next,
                ..
            } => Change::Children {
                parent,
                added,
                removed,
                next,
            },
        };
        self.push(version, change);
    }
}

impl Document {
    /// A number of this document's own, which no other document of the
    /// process has, not even a copy of it.
    #[must_use]
    pub fn identity(&self) -> u64 {
        self.changes.identity
    }

    /// The changes made after the document was at `version`, oldest first;
    /// `None` if they are not all known any more.
    pub fn changes_since(&self, version: u64) -> Option<impl Iterator<Item = &Change>> {
        self.changes.asleep.store(false, Ordering::Relaxed);
        self.changes.read.store(true, Ordering::Relaxed);
        (version >= self.changes.floor).then(|| {
            let start = self
                .changes
                .entries
                .partition_point(|(at, _)| *at <= version);
            self.changes.entries[start..]
                .iter()
                .map(|(_, change)| change)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_listed_since_a_version() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = doc.create_element("p", Namespace::Html, Vec::new());
        doc.append_child(root, a);
        let start = doc.version();
        doc.set_attr(a, "class", "x");
        doc.set_attr(a, "class", "y");
        let since: Vec<Change> = doc
            .changes_since(start)
            .expect("still in the log")
            .cloned()
            .collect();
        let attribute = |old| Change::Attribute {
            node: a,
            name: "class".to_owned(),
            ns: Namespace::None,
            old,
        };
        assert_eq!(
            since,
            [
                attribute(OldValue::Absent),
                attribute(OldValue::Known("x".to_owned()))
            ]
        );
        assert_eq!(
            doc.changes_since(doc.version())
                .expect("still in the log")
                .count(),
            0
        );
        doc.detach(a);
        doc.append_child(root, a);
        let moves: Vec<(usize, usize)> = doc
            .changes_since(start)
            .expect("still in the log")
            .filter_map(|c| match c {
                Change::Children { added, removed, .. } => Some((added.len(), removed.len())),
                _ => None,
            })
            .collect();
        assert_eq!(moves, [(0, 1), (1, 0)]);
    }

    #[test]
    fn a_reader_that_lags_behind_is_told_so() {
        let mut doc = Document::new();
        let a = doc.create_element("p", Namespace::Html, Vec::new());
        let start = doc.version();
        for i in 0..=MAX_CHANGES {
            doc.set_attr(a, "id", if i % 2 == 0 { "x" } else { "y" });
        }
        assert!(doc.changes_since(start).is_none());
        let recent = doc.version();
        doc.set_attr(a, "id", "z");
        assert_eq!(
            doc.changes_since(recent).expect("still in the log").count(),
            1
        );
        // Large values do not pile up either.
        let long = "v".repeat(MAX_VALUE);
        for _ in 0..=MAX_BYTES / MAX_VALUE {
            doc.set_attr(a, "title", &long);
        }
        assert!(doc.changes_since(recent).is_none());
    }

    #[test]
    fn a_log_that_nobody_reads_goes_to_sleep() {
        let mut doc = Document::new();
        let a = doc.create_element("p", Namespace::Html, Vec::new());
        let start = doc.version();
        for i in 0..3 * MAX_CHANGES {
            doc.set_attr(a, "id", if i % 2 == 0 { "x" } else { "y" });
        }
        assert!(doc.changes.entries.is_empty());
        // What it slept through is not known; what follows a reading is.
        let end = doc.version();
        assert!(doc.changes_since(start).is_none());
        assert!(doc.changes_since(end - 1).is_none());
        doc.set_attr(a, "id", "z");
        doc.set_focus(Some(a), 0);
        assert_eq!(doc.changes_since(end).expect("in the log").count(), 2);
        // Asleep again: a version it slept through never passes for one
        // after which nothing happened.
        for _ in 0..2 * MAX_CHANGES {
            doc.set_attr(a, "id", "w");
        }
        let asleep = doc.version();
        doc.set_attr(a, "id", "v");
        assert!(doc.changes_since(asleep).is_none());
    }

    /// A reader that keeps up never loses the log, however long the page
    /// lives.
    #[test]
    fn a_full_log_forgets_the_oldest_changes_only() {
        let mut doc = Document::new();
        let a = doc.create_element("p", Namespace::Html, Vec::new());
        let start = doc.version();
        let mut last = start;
        for i in 0..5 * MAX_CHANGES {
            doc.set_attr(a, "id", if i % 2 == 0 { "x" } else { "y" });
            if i % 1000 == 999 {
                let since = doc.changes_since(last).expect("still in the log");
                assert_eq!(since.count(), 1000);
                last = doc.version();
            }
        }
        assert!(doc.changes_since(start).is_none());
        // By the size of the values too, which is counted again as they go.
        let long = "v".repeat(MAX_VALUE);
        for _ in 0..5 * MAX_BYTES / MAX_VALUE {
            let last = doc.version();
            doc.set_attr(a, "title", &long);
            doc.set_attr(a, "title", "");
            assert_eq!(doc.changes_since(last).expect("in the log").count(), 2);
        }
        let held: usize = doc.changes.entries.iter().map(|(_, c)| c.size()).sum();
        assert_eq!(held, doc.changes.bytes);
    }

    #[test]
    fn a_copy_is_another_document() {
        let mut doc = Document::new();
        let a = doc.create_element("p", Namespace::Html, Vec::new());
        doc.set_attr(a, "id", "x");
        let copy = doc.clone();
        assert_ne!(copy.identity(), doc.identity());
        assert_eq!(
            copy.changes_since(copy.version())
                .expect("still in the log")
                .count(),
            0
        );
        assert!(copy.changes_since(copy.version() - 1).is_none());
    }
}
