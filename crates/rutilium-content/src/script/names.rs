//! Names that the elements of a document have had.

use std::collections::HashSet;

use rutilium_dom::{Change, Document, NodeId};

/// Every `id` and `name` that an element of a document has had. Pages ask the
/// window and the document for names that no element ever had (a variable
/// not defined yet, a property of another browser), often between two
/// changes: this answers without a walk through the document.
#[derive(Default)]
pub(super) struct SeenNames {
    /// Document, and version up to which its changes are known.
    at: Option<(u64, u64)>,
    names: HashSet<String>,
}

impl SeenNames {
    /// Names kept at most: beyond, those that are gone are forgotten.
    const MAX: usize = 1 << 16;

    /// False if no element of `doc` has the `id` or the `name` `name`.
    pub(super) fn may_have(&mut self, doc: &Document, name: &str) -> bool {
        let now = (doc.identity(), doc.version());
        if self.at != Some(now) {
            let changes = match self.at {
                Some((identity, version)) if identity == now.0 && self.names.len() < Self::MAX => {
                    doc.changes_since(version)
                }
                _ => None,
            };
            match changes {
                Some(changes) => {
                    for change in changes {
                        match change {
                            Change::Attribute { node, name, .. }
                                if name == "id" || name == "name" =>
                            {
                                note_names(&mut self.names, doc, *node);
                            }
                            Change::Children { added, .. } => {
                                for root in added {
                                    note_names(&mut self.names, doc, *root);
                                    for node in doc.descendants(*root) {
                                        note_names(&mut self.names, doc, node);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                None => {
                    self.names.clear();
                    for node in (0..doc.len()).filter_map(|index| doc.id_from_index(index)) {
                        note_names(&mut self.names, doc, node);
                    }
                }
            }
            self.at = Some(now);
        }
        self.names.contains(name)
    }
}

/// Adds the `id` and the `name` of `node` to `names`.
fn note_names(names: &mut HashSet<String>, doc: &Document, node: NodeId) {
    let Some(element) = doc.element(node) else {
        return;
    };
    for name in [element.id(), element.attr("name")].into_iter().flatten() {
        if !names.contains(name) {
            names.insert(name.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutilium_dom::{Attribute, Namespace};

    #[test]
    fn no_name_of_the_document_is_denied() {
        let mut state = 7u32;
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % below
        };
        let mut doc = Document::new();
        let root = doc.root();
        let mut seen = SeenNames::default();
        let mut nodes = vec![root];
        for step in 0..3000 {
            let name = format!("n{step}");
            let attribute = ["id", "name", "class"][random(3)];
            let node = nodes[random(nodes.len())];
            match random(5) {
                0 | 1 => {
                    let attributes = vec![Attribute::new(attribute, &name)];
                    let new = doc.create_element("p", Namespace::Html, attributes);
                    // Some are put in a tree that is not in the document yet.
                    if random(4) > 0 {
                        doc.append_child(node, new);
                    }
                    nodes.push(new);
                }
                2 if node != root => doc.set_attr(node, attribute, &name),
                3 if node != root => doc.detach(node),
                _ => {
                    let attached = doc.ancestors(node).any(|above| above == root);
                    if node != root && !attached {
                        doc.append_child(root, node);
                    }
                }
            }
            if random(3) > 0 {
                continue;
            }
            assert!(!seen.may_have(&doc, "never"));
            for element in doc.descendants(root).filter_map(|node| doc.element(node)) {
                for name in [element.id(), element.attr("name")].into_iter().flatten() {
                    assert!(seen.may_have(&doc, name), "{name} at step {step}");
                }
            }
        }
    }
}
