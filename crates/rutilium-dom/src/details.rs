//! `<details>` and its `<summary>` (HTML Standard §4.11.1 and §4.11.2).

use crate::{Attribute, Document, Namespace, NodeData, NodeId};

/// A `<details>` that opened or closed, for its `toggle` event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toggled {
    /// The element.
    pub node: NodeId,
    /// Whether it is open from then on.
    pub open: bool,
}

/// Openings kept at most for a page that no script reads.
const MAX_TOGGLED: usize = 10_000;

fn open_in(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|attr| attr.name == "open" && attr.ns == Namespace::None)
}

impl Document {
    fn is_details(&self, node: NodeId) -> bool {
        self.element(node).is_some_and(|e| e.is_html("details"))
    }

    /// The summary of the `<details>` element `node`: its first child
    /// `<summary>`. `None` for any other element.
    #[must_use]
    pub fn summary_of(&self, node: NodeId) -> Option<NodeId> {
        self.is_details(node).then_some(())?;
        self.children(node)
            .find(|child| self.element(*child).is_some_and(|e| e.is_html("summary")))
    }

    /// Whether `node` is the summary of its parent, a `<details>` element: a
    /// click on it opens and closes that one.
    #[must_use]
    pub fn is_summary(&self, node: NodeId) -> bool {
        self.element(node).is_some_and(|e| e.is_html("summary"))
            && self
                .node(node)
                .parent
                .is_some_and(|parent| self.summary_of(parent) == Some(node))
    }

    /// The children of `node` that have a box, as [`Document::flat_children`]
    /// gives them: a `<details>` element shows its summary first, and the rest
    /// only when it is open. LIMIT: one without a summary shows everything,
    /// without the word « Details » that stands for it in other browsers.
    #[must_use]
    pub fn shown_children(&self, node: NodeId) -> Vec<NodeId> {
        let mut children = self.flat_children(node);
        if self.shadow_root(node).is_none()
            && let Some(summary) = self.summary_of(node)
        {
            if !self.element(node).is_some_and(|e| e.has_attr("open")) {
                return vec![summary];
            }
            children.retain(|child| *child != summary);
            children.insert(0, summary);
        }
        children
    }

    /// Whether `node` is in the closed part of a `<details>` element.
    #[must_use]
    pub fn in_closed_details(&self, node: NodeId) -> bool {
        let mut child = node;
        while let Some(parent) = self.flat_parent(child) {
            if self.element(parent).is_some_and(|e| !e.has_attr("open"))
                && self
                    .summary_of(parent)
                    .is_some_and(|summary| summary != child)
            {
                return true;
            }
            child = parent;
        }
        false
    }

    /// The `<details>` elements that opened or closed since the last call, in
    /// order.
    pub fn take_toggled(&mut self) -> Vec<Toggled> {
        std::mem::take(&mut self.toggled)
    }

    /// Whether [`Document::take_toggled`] has something to give.
    #[must_use]
    pub fn has_toggled(&self) -> bool {
        !self.toggled.is_empty()
    }

    fn note_toggled(&mut self, node: NodeId, open: bool) {
        if self.toggled.len() < MAX_TOGGLED {
            self.toggled.push(Toggled { node, open });
        }
    }

    /// `node` has just been made from `data`: a `<details>` that is open from
    /// the start opens too.
    pub(crate) fn details_after_creation(&mut self, node: NodeId) {
        if let NodeData::Element(element) = &self.node(node).data
            && element.is_html("details")
            && open_in(&element.attrs)
        {
            self.note_toggled(node, true);
        }
    }

    /// The attribute `local` of `node` changed: an opened `<details>` closes
    /// the others of its name.
    pub(crate) fn details_after_attribute(
        &mut self,
        node: NodeId,
        local: &str,
        ns: Namespace,
        (had, has): (bool, bool),
    ) {
        if ns != Namespace::None || !matches!(local, "open" | "name") || !self.is_details(node) {
            return;
        }
        if local == "open" && had != has {
            self.note_toggled(node, has);
            if has {
                for other in self.same_details(node) {
                    self.remove_attr(other, "open");
                }
            }
        } else if local == "name" {
            self.close_second_details(node);
        }
    }

    /// Closes `node`, a `<details>` element, if another of its name is open.
    pub fn close_second_details(&mut self, node: NodeId) {
        if self.element(node).is_some_and(|e| e.has_attr("open"))
            && !self.same_details(node).is_empty()
        {
            self.remove_attr(node, "open");
        }
    }

    /// The other open `<details>` elements with the name of `node`, in its
    /// tree.
    fn same_details(&self, node: NodeId) -> Vec<NodeId> {
        let Some(name) = self
            .element(node)
            .and_then(|e| e.attr("name"))
            .filter(|name| !name.is_empty())
        else {
            return Vec::new();
        };
        let root = self.ancestors(node).last().unwrap_or(node);
        self.descendants(root)
            .filter(|other| *other != node)
            .filter(|other| {
                self.element(*other).is_some_and(|e| {
                    e.is_html("details") && e.has_attr("open") && e.attr("name") == Some(name)
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(doc: &mut Document, parent: NodeId, name: &str) -> NodeId {
        let attrs = vec![Attribute::new("name", name)];
        let node = doc.create_element("details", Namespace::Html, attrs);
        doc.append_child(parent, node);
        node
    }

    #[test]
    fn the_summary_comes_first_and_alone_when_closed() {
        let mut doc = Document::new();
        let root = doc.root();
        let node = details(&mut doc, root, "");
        let text = doc.create_text("text");
        doc.append_child(node, text);
        assert_eq!(doc.shown_children(node), [text], "no summary");
        let [first, second] = [(); 2].map(|()| {
            let summary = doc.create_element("summary", Namespace::Html, Vec::new());
            doc.append_child(node, summary);
            summary
        });
        assert_eq!(doc.shown_children(node), [first]);
        assert!(doc.is_summary(first) && !doc.is_summary(second));
        assert!(doc.in_closed_details(text) && !doc.in_closed_details(first));
        doc.set_attr(node, "open", "");
        assert_eq!(doc.shown_children(node), [first, text, second]);
        assert!(!doc.in_closed_details(text));
    }

    #[test]
    fn one_of_a_name_is_open_at_a_time() {
        let mut doc = Document::new();
        let root = doc.root();
        let [a, b, other] = ["g", "g", "h"].map(|name| details(&mut doc, root, name));
        doc.set_attr(other, "open", "");
        doc.set_attr(a, "open", "");
        doc.set_attr(a, "open", "again");
        doc.set_attr(b, "open", "");
        let seen: Vec<_> = doc
            .take_toggled()
            .iter()
            .map(|t| (t.node, t.open))
            .collect();
        assert_eq!(seen, [(other, true), (a, true), (b, true), (a, false)]);
        doc.set_attr(other, "name", "g");
        let seen: Vec<_> = doc
            .take_toggled()
            .iter()
            .map(|t| (t.node, t.open))
            .collect();
        assert_eq!(seen, [(other, false)]);
        assert!(!doc.has_toggled());
    }
}
