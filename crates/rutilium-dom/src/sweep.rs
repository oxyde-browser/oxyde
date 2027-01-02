//! Libération des nœuds détachés que plus rien ne désigne.
//!
//! L'arène ne rend jamais un index : un nœud retiré de l'arbre y restait
//! pour toujours, avec ses attributs et son texte. [`Document::free_detached`]
//! vide ceux que plus personne ne peut atteindre.
//!
//! Un nœud est gardé s'il fait partie d'un arbre gardé. Les arbres sont
//! pris avec ce qui leur est lié : l'arbre fantôme avec son hôte, le nœud
//! d'attribut avec son élément. Un groupe est gardé si sa racine est un
//! document, ou si l'un de ses nœuds est retenu : par l'appelant (enveloppe
//! JavaScript vivante, table de l'hôte), par [`Document::hold_nodes`], ou
//! par une table du document (plage, itérateur, journal de mutations,
//! réactions en attente, focus).
//!
//! LIMITES CONNUES :
//! - L'emplacement du nœud dans l'arène n'est pas rendu : il garde une
//!   coquille vide (136 octets), pour qu'un identifiant périmé ne désigne
//!   jamais un autre nœud. Rendre l'emplacement demanderait des
//!   identifiants à génération.
//! - Un document supplémentaire (`createHTMLDocument`, `DOMParser`) n'est
//!   jamais libéré, ni son arbre.
//! - Les plages et les itérateurs ne sont jamais retirés du document : les
//!   nœuds qu'ils désignent restent gardés.

use std::collections::{HashMap, HashSet};

use crate::{Document, Mutation, Node, NodeData, NodeId};

impl Document {
    /// Retient les nœuds `nodes` au nom de `holder` (une extension, par
    /// exemple) : ils ne seront pas libérés, ni leur arbre. Chaque appel
    /// remplace la liste précédente du même `holder` ; une liste vide la
    /// retire.
    pub fn hold_nodes(&mut self, holder: u64, nodes: Vec<NodeId>) {
        if nodes.is_empty() {
            self.holds.remove(&holder);
        } else {
            self.holds.insert(holder, nodes);
        }
    }

    /// Vrai si `id` désigne un nœud libéré par [`Document::free_detached`].
    #[must_use]
    pub fn is_freed(&self, id: NodeId) -> bool {
        self.freed.contains(&id)
    }

    /// Nombre de nœuds libérés depuis la création du document.
    #[must_use]
    pub fn freed_count(&self) -> usize {
        self.freed.len()
    }

    /// Racine du groupe de `node` : on remonte par le parent, de la racine
    /// fantôme à son hôte, du nœud d'attribut à son élément.
    fn group_root(&self, node: NodeId) -> NodeId {
        let mut current = node;
        // Borne : un lien corrompu ne doit pas faire tourner sans fin.
        for _ in 0..=self.nodes.len() {
            let data = self.node(current);
            let next = match &data.data {
                NodeData::Attr(attr) if attr.element.is_some() => attr.element,
                _ => data
                    .parent
                    .or_else(|| self.shadow_hosts.get(&current).map(|(host, _)| *host)),
            };
            match next {
                Some(next) => current = next,
                None => break,
            }
        }
        current
    }

    /// Nœuds que les tables du document désignent encore.
    fn held_by_tables(&self) -> Vec<NodeId> {
        let mut held: Vec<NodeId> = Vec::new();
        held.extend(self.holds.values().flatten().copied());
        held.extend(self.focus);
        for range in &self.ranges {
            held.push(range.start.0);
            held.push(range.end.0);
        }
        for iterator in &self.iterators {
            held.push(iterator.root);
            held.push(iterator.reference);
        }
        for (mutation, ancestors) in self.mutations.iter().flatten() {
            held.extend(ancestors.iter().copied());
            match mutation {
                Mutation::Attribute { target, .. } | Mutation::Text { target, .. } => {
                    held.push(*target);
                }
                Mutation::Children {
                    parent,
                    added,
                    removed,
                    previous,
                    next,
                } => {
                    held.push(*parent);
                    held.extend(added.iter().copied());
                    held.extend(removed.iter().copied());
                    held.extend(*previous);
                    held.extend(*next);
                }
            }
        }
        held.extend(self.waiting_reactions());
        held
    }

    /// Libère les nœuds détachés que rien ne retient : ni `held` (les nœuds
    /// que l'appelant sait encore désignés), ni une table du document. Le
    /// contenu d'un nœud libéré est rendu à la mémoire ; son identifiant
    /// désigne désormais une coquille vide, que [`Document::id_from_index`]
    /// ne rend plus. Renvoie les nœuds libérés.
    ///
    /// À n'appeler qu'entre deux tâches : un nœud tout juste créé, que
    /// l'appelant tient dans une variable sans l'avoir attaché, serait
    /// libéré.
    pub fn free_detached(&mut self, held: &HashSet<NodeId>) -> Vec<NodeId> {
        let count = self.nodes.len();
        // Racine du groupe de chaque nœud, calculée une fois par arbre : les
        // descendants d'une racine d'arbre partagent la sienne.
        let mut roots: HashMap<NodeId, NodeId> = HashMap::new();
        let mut kept: HashSet<NodeId> = HashSet::new();
        let live = |doc: &Self, id: NodeId| id.index() < count && !doc.freed.contains(&id);
        for id in held.iter().copied().chain(self.held_by_tables()) {
            if live(self, id) {
                kept.insert(self.group_root(id));
            }
        }
        let mut doomed: Vec<NodeId> = Vec::new();
        for index in 0..count {
            let Some(id) = u32::try_from(index).ok().map(NodeId) else {
                break;
            };
            if self.freed.contains(&id) {
                continue;
            }
            let node = self.node(id);
            // Seules les têtes d'arbre sont examinées ; leurs descendants suivent.
            let attached_attr =
                matches!(&node.data, NodeData::Attr(attr) if attr.element.is_some());
            if node.parent.is_some() || attached_attr {
                continue;
            }
            let root = *roots.entry(id).or_insert_with(|| self.group_root(id));
            if matches!(self.node(root).data, NodeData::Document) || kept.contains(&root) {
                continue;
            }
            doomed.push(id);
        }
        if doomed.is_empty() {
            return Vec::new();
        }
        // Tout l'arbre de chaque tête, puis les nœuds d'attribut des
        // éléments libérés.
        let mut freed: Vec<NodeId> = Vec::new();
        for head in doomed {
            freed.push(head);
            freed.extend(self.descendants(head));
        }
        let gone: HashSet<NodeId> = freed.iter().copied().collect();
        for index in 0..count {
            let Some(id) = u32::try_from(index).ok().map(NodeId) else {
                break;
            };
            if let NodeData::Attr(attr) = &self.node(id).data
                && attr.element.is_some_and(|element| gone.contains(&element))
                && !gone.contains(&id)
            {
                freed.push(id);
            }
        }
        let root = self.root();
        for id in &freed {
            *self.node_mut(*id) = Node {
                parent: None,
                first_child: None,
                last_child: None,
                prev_sibling: None,
                next_sibling: None,
                owner: root,
                data: NodeData::Fragment,
            };
            self.freed.insert(*id);
            self.template_hosts.remove(id);
            if let Some(shadow) = self.shadow_roots.remove(id) {
                self.shadow_hosts.remove(&shadow);
            }
            if let Some((host, _)) = self.shadow_hosts.remove(id) {
                self.shadow_roots.remove(&host);
            }
            self.states.remove(id);
            self.sheet_texts.remove(id);
            self.sheet_numbers.remove(id);
        }
        self.forget_custom(&freed);
        freed
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::{Attribute, Document, Namespace, NodeId};

    fn element(doc: &mut Document, name: &str) -> NodeId {
        doc.create_element(name, Namespace::Html, Vec::<Attribute>::new())
    }

    fn none() -> HashSet<NodeId> {
        HashSet::new()
    }

    #[test]
    fn a_detached_tree_nothing_holds_is_freed() {
        let mut doc = Document::new();
        let body = element(&mut doc, "body");
        doc.append_child(doc.root(), body);
        let lost = element(&mut doc, "div");
        let child = doc.create_text("au revoir");
        doc.append_child(lost, child);
        let attached = element(&mut doc, "p");
        doc.append_child(body, attached);

        let freed = doc.free_detached(&none());

        assert_eq!(freed, vec![lost, child]);
        assert!(doc.is_freed(lost) && doc.is_freed(child));
        assert_eq!(doc.id_from_index(lost.index()), None);
        assert_eq!(doc.text(child), None);
        assert!(!doc.is_freed(attached) && !doc.is_freed(body));
        // Un second passage n'a plus rien à faire.
        assert!(doc.free_detached(&none()).is_empty());
        assert_eq!(doc.freed_count(), 2);
    }

    #[test]
    fn a_held_node_keeps_its_whole_tree() {
        let mut doc = Document::new();
        let top = element(&mut doc, "div");
        let middle = element(&mut doc, "span");
        let leaf = doc.create_text("gardé");
        doc.append_child(top, middle);
        doc.append_child(middle, leaf);
        let other = element(&mut doc, "div");

        let held: HashSet<NodeId> = [leaf].into_iter().collect();
        assert_eq!(doc.free_detached(&held), vec![other]);
        assert_eq!(doc.text(leaf), Some("gardé"));
        assert_eq!(doc.node(middle).parent, Some(top));

        assert_eq!(doc.free_detached(&none()), vec![top, middle, leaf]);
    }

    #[test]
    fn document_tables_hold_their_nodes() {
        let mut doc = Document::new();
        let held_by_holder = element(&mut doc, "a");
        let focused = element(&mut doc, "input");
        doc.hold_nodes(7, vec![held_by_holder]);
        doc.set_focus(Some(focused), 0);
        let range_node = doc.create_text("plage");
        doc.add_range((range_node, 0), (range_node, 2));

        assert!(doc.free_detached(&none()).is_empty());

        doc.hold_nodes(7, Vec::new());
        assert_eq!(doc.free_detached(&none()), vec![held_by_holder]);
    }

    #[test]
    fn a_shadow_tree_lives_and_dies_with_its_host() {
        let mut doc = Document::new();
        let host = element(&mut doc, "div");
        let shadow = doc.attach_shadow(host, true).expect("racine fantôme");
        let inside = element(&mut doc, "slot");
        doc.append_child(shadow, inside);

        let held: HashSet<NodeId> = [inside].into_iter().collect();
        assert!(doc.free_detached(&held).is_empty());

        let freed = doc.free_detached(&none());
        assert_eq!(freed.len(), 3);
        assert_eq!(doc.shadow_root(host), None);
    }

    #[test]
    fn another_document_is_never_freed() {
        let mut doc = Document::new();
        let other = doc.create_document();
        let child = element(&mut doc, "p");
        doc.append_child(other, child);
        assert!(doc.free_detached(&none()).is_empty());
    }
}
