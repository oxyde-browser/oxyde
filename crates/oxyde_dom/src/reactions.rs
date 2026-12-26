//! Réactions des éléments personnalisés (HTML Standard, « custom element
//! reactions ») : le core sait quels éléments sont personnalisés et met en
//! file, à chaque mutation, les réactions qu'elle entraîne — quel que soit
//! l'appelant (script, extension, analyseur, éditeur).
//!
//! Le core n'appelle jamais de code utilisateur (voir
//! `docs/architecture/dom-reentrance.md`) : une réaction est une donnée.
//! Une liaison entoure chaque opération `[CEReactions]` d'un
//! [`Document::push_reaction_queue`] et d'un
//! [`Document::pop_reaction_queue`], puis exécute ce que la file contient.
//! Sans file ouverte, les réactions vont dans la file de secours, relevée
//! au point de contrôle des micro-tâches.
//!
//! Tant qu'aucune définition n'est enregistrée, rien n'est mis en file et
//! les mutations ne coûtent rien de plus.

use std::collections::HashMap;

use crate::{Document, Namespace, NodeId};

/// Nombre maximal de réactions en attente : au-delà, les nouvelles sont
/// perdues plutôt que de laisser une page remplir la mémoire.
const MAX_PENDING: usize = 100_000;

/// Identifiant d'une définition d'élément personnalisé, rendu par
/// [`Document::define_custom_element`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CustomDefinition(u32);

impl CustomDefinition {
    /// Rang de la définition, dans l'ordre des enregistrements.
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Réaction en attente pour un élément.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reaction {
    /// L'élément, relié à un document, porte le nom d'une définition et
    /// n'est pas encore personnalisé : il est à promouvoir.
    Upgrade(CustomDefinition),
    /// `connectedCallback` : l'élément vient d'être relié à un document.
    Connected,
    /// `disconnectedCallback` : l'élément vient d'en être détaché.
    Disconnected,
    /// `connectedMoveCallback` : l'élément a été déplacé par `moveBefore`
    /// sans quitter son document.
    Moved,
    /// `adoptedCallback` : l'élément a changé de document.
    Adopted {
        /// Document quitté.
        old: NodeId,
        /// Document rejoint.
        new: NodeId,
    },
    /// `attributeChangedCallback` : un attribut observé a changé.
    AttributeChanged {
        /// Nom local de l'attribut.
        local: String,
        /// Valeur précédente, `None` si l'attribut n'existait pas.
        old: Option<String>,
        /// Nouvelle valeur, `None` si l'attribut a été retiré.
        new: Option<String>,
        /// Espace de noms de l'attribut.
        ns: Namespace,
    },
}

#[derive(Clone, Debug)]
struct Definition {
    /// Document dont le registre porte la définition.
    document: NodeId,
    name: String,
    observed: Vec<String>,
}

/// État des éléments personnalisés d'un document.
#[derive(Clone, Debug, Default)]
pub(crate) struct CustomElements {
    definitions: Vec<Definition>,
    /// Éléments personnalisés et leur définition.
    elements: HashMap<NodeId, CustomDefinition>,
    /// Pile des files ouvertes par les opérations en cours.
    stack: Vec<Vec<(NodeId, Reaction)>>,
    /// File de secours : réactions nées hors de toute opération.
    backup: Vec<(NodeId, Reaction)>,
    /// Vrai pendant un déplacement (`moveBefore`) : ni `Connected` ni
    /// `Disconnected` ne sont mis en file.
    moving: bool,
}

impl Document {
    // ---- Définitions et état des éléments ----------------------------------------------

    /// Enregistre, dans le registre du document `document` (un registre par
    /// fenêtre), la définition de l'élément personnalisé de nom local
    /// `name`, qui observe les attributs `observed`. Les éléments de ce nom
    /// déjà reliés au document ne sont pas mis en file : c'est
    /// `customElements.define` qui les promeut, dans l'ordre de l'arbre.
    pub fn define_custom_element(
        &mut self,
        document: NodeId,
        name: &str,
        observed: &[&str],
    ) -> CustomDefinition {
        let id = CustomDefinition(u32::try_from(self.custom.definitions.len()).unwrap_or(u32::MAX));
        self.custom.definitions.push(Definition {
            document,
            name: name.to_owned(),
            observed: observed.iter().map(|s| (*s).to_owned()).collect(),
        });
        id
    }

    /// Vrai si au moins une définition est enregistrée : sinon aucune
    /// mutation ne met de réaction en file.
    #[must_use]
    pub fn has_custom_definitions(&self) -> bool {
        !self.custom.definitions.is_empty()
    }

    /// Définition enregistrée sous le nom local `name` dans le registre du
    /// document `document`.
    #[must_use]
    pub fn custom_definition_named(
        &self,
        document: NodeId,
        name: &str,
    ) -> Option<CustomDefinition> {
        let index = self
            .custom
            .definitions
            .iter()
            .position(|d| d.document == document && d.name == name)?;
        Some(CustomDefinition(u32::try_from(index).ok()?))
    }

    /// Document dont le registre porte `definition` : c'est dans sa
    /// fenêtre que les réactions de ses éléments s'exécutent.
    #[must_use]
    pub fn custom_definition_document(&self, definition: CustomDefinition) -> Option<NodeId> {
        self.custom
            .definitions
            .get(definition.index())
            .map(|d| d.document)
    }

    /// Nom local sous lequel `definition` est enregistrée.
    #[must_use]
    pub fn custom_definition_name(&self, definition: CustomDefinition) -> Option<&str> {
        self.custom
            .definitions
            .get(definition.index())
            .map(|d| d.name.as_str())
    }

    /// Note que `element` est personnalisé, de définition `definition` : à
    /// appeler quand son constructeur a réussi. Ses mutations mettent dès
    /// lors des réactions en file.
    pub fn set_custom_element(&mut self, element: NodeId, definition: CustomDefinition) {
        if self.element(element).is_some() {
            self.custom.elements.insert(element, definition);
        }
    }

    /// Définition de `element`, s'il est personnalisé.
    #[must_use]
    pub fn custom_definition_of(&self, element: NodeId) -> Option<CustomDefinition> {
        self.custom.elements.get(&element).copied()
    }

    /// Définition que le nom de `element` désigne, s'il n'est pas encore
    /// personnalisé : un élément HTML dont le nom local est enregistré dans
    /// le registre de son document.
    #[must_use]
    pub fn custom_definition_for(&self, element: NodeId) -> Option<CustomDefinition> {
        if self.custom.definitions.is_empty() || self.custom.elements.contains_key(&element) {
            return None;
        }
        let data = self.element(element)?;
        if data.ns != Namespace::Html {
            return None;
        }
        self.custom_definition_named(self.owner(element), &data.name)
    }

    /// Vrai si `element` descend d'un `<template>` HTML. Le contenu d'un
    /// gabarit reste sous son élément tant qu'un script n'a pas lu
    /// `content` : il n'est pas mis à niveau, comme le veut le standard pour
    /// un contenu qui appartient à un document sans fenêtre.
    pub fn inside_template(&self, element: NodeId) -> bool {
        let mut current = self.node(element).parent;
        while let Some(node) = current {
            if self
                .element(node)
                .is_some_and(|data| data.ns == Namespace::Html && &*data.name == "template")
            {
                return true;
            }
            current = self.node(node).parent;
        }
        false
    }

    // ---- Files ---------------------------------------------------------------------------

    /// Ouvre une file de réactions pour l'opération qui commence.
    pub fn push_reaction_queue(&mut self) {
        self.custom.stack.push(Vec::new());
    }

    /// Ferme la file de l'opération qui s'achève et rend ses réactions,
    /// dans l'ordre où elles ont été mises en file. L'appelant les exécute.
    pub fn pop_reaction_queue(&mut self) -> Vec<(NodeId, Reaction)> {
        self.custom.stack.pop().unwrap_or_default()
    }

    /// Vrai si la file de secours attend d'être relevée.
    #[must_use]
    pub fn has_backup_reactions(&self) -> bool {
        !self.custom.backup.is_empty()
    }

    /// Relève la file de secours (point de contrôle des micro-tâches).
    pub fn take_backup_reactions(&mut self) -> Vec<(NodeId, Reaction)> {
        std::mem::take(&mut self.custom.backup)
    }

    fn enqueue_reaction(&mut self, element: NodeId, reaction: Reaction) {
        let queue = match self.custom.stack.last_mut() {
            Some(queue) => queue,
            None => &mut self.custom.backup,
        };
        if queue.len() < MAX_PENDING {
            queue.push((element, reaction));
        }
    }

    // ---- Ce que les mutations du core signalent --------------------------------------------

    fn is_connected_node(&self, node: NodeId) -> bool {
        self.is_document(self.composed_root(node))
    }

    /// Éléments de `node` et de son sous-arbre, arbres fantômes compris,
    /// dans l'ordre de l'arbre (un hôte avant son arbre fantôme).
    fn shadow_including_elements(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut pending = vec![node];
        while let Some(root) = pending.pop() {
            let mut shadows = Vec::new();
            for n in std::iter::once(root).chain(self.descendants(root)) {
                if self.element(n).is_some() {
                    out.push(n);
                    if let Some(shadow) = self.shadow_root(n) {
                        shadows.push(shadow);
                    }
                }
            }
            shadows.reverse();
            pending.extend(shadows);
        }
        out
    }

    /// `node` vient d'être inséré : ses éléments personnalisés reliés à un
    /// document reçoivent `Connected`, ceux qui sont à promouvoir `Upgrade`.
    pub(crate) fn reactions_after_insertion(&mut self, node: NodeId) {
        if self.custom.definitions.is_empty() || !self.is_connected_node(node) {
            return;
        }
        let moving = self.custom.moving;
        for element in self.shadow_including_elements(node) {
            if self.custom.elements.contains_key(&element) {
                let reaction = if moving {
                    Reaction::Moved
                } else {
                    Reaction::Connected
                };
                self.enqueue_reaction(element, reaction);
            } else if let Some(definition) = self.custom_definition_for(element)
                && !self.inside_template(element)
            {
                self.enqueue_reaction(element, Reaction::Upgrade(definition));
            }
        }
    }

    /// `node` va être détaché : ses éléments personnalisés reliés à un
    /// document recevront `Disconnected`.
    pub(crate) fn reactions_before_removal(&mut self, node: NodeId) {
        if self.custom.elements.is_empty() || self.custom.moving || !self.is_connected_node(node) {
            return;
        }
        for element in self.shadow_including_elements(node) {
            if self.custom.elements.contains_key(&element) {
                self.enqueue_reaction(element, Reaction::Disconnected);
            }
        }
    }

    /// Les nœuds `moved` passent du document `old` au document `new`.
    pub(crate) fn reactions_after_adoption(&mut self, moved: &[NodeId], old: NodeId, new: NodeId) {
        if self.custom.elements.is_empty() {
            return;
        }
        for node in moved {
            if self.custom.elements.contains_key(node) {
                self.enqueue_reaction(*node, Reaction::Adopted { old, new });
            }
        }
    }

    /// L'attribut (`ns`, `local`) de `element` est passé de `old` à `new`.
    pub(crate) fn reactions_after_attribute(
        &mut self,
        element: NodeId,
        local: &str,
        ns: Namespace,
        old: Option<&str>,
        new: Option<&str>,
    ) {
        let Some(definition) = self.custom.elements.get(&element) else {
            return;
        };
        let observed = self
            .custom
            .definitions
            .get(definition.index())
            .is_some_and(|d| d.observed.iter().any(|name| name == local));
        if observed {
            self.enqueue_reaction(
                element,
                Reaction::AttributeChanged {
                    local: local.to_owned(),
                    old: old.map(str::to_owned),
                    new: new.map(str::to_owned),
                    ns,
                },
            );
        }
    }

    /// Exécute `operation` comme un déplacement : les éléments
    /// personnalisés qu'elle déplace reçoivent `Moved`, pas `Disconnected`
    /// puis `Connected`.
    pub(crate) fn while_moving<T>(&mut self, operation: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.custom.moving, true);
        let result = operation(self);
        self.custom.moving = before;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(doc: &mut Document, name: &str) -> NodeId {
        doc.create_element(name, Namespace::Html, Vec::new())
    }

    /// Document avec `<x-a>` défini (attribut observé : `titre`) et un
    /// élément `<x-a>` personnalisé, détaché.
    fn setup() -> (Document, CustomDefinition, NodeId) {
        let mut doc = Document::new();
        let root = doc.root();
        let definition = doc.define_custom_element(root, "x-a", &["titre"]);
        let custom = element(&mut doc, "x-a");
        doc.set_custom_element(custom, definition);
        (doc, definition, custom)
    }

    #[test]
    fn nothing_is_queued_without_a_definition() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = element(&mut doc, "x-a");
        doc.append_child(root, p);
        doc.set_attr(p, "titre", "a");
        doc.detach(p);
        assert!(!doc.has_backup_reactions());
    }

    #[test]
    fn contents_waiting_under_a_template_are_not_upgraded() {
        let (mut doc, definition, _) = setup();
        let root = doc.root();
        let template = element(&mut doc, "template");
        let inside = element(&mut doc, "x-a");
        let outside = element(&mut doc, "x-a");
        doc.append_child(template, inside);
        doc.push_reaction_queue();
        doc.append_child(root, template);
        doc.append_child(root, outside);
        assert!(doc.inside_template(inside));
        assert!(!doc.inside_template(outside));
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![(outside, Reaction::Upgrade(definition))]
        );
    }

    #[test]
    fn connection_and_removal_reach_the_open_queue() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        let wrapper = element(&mut doc, "div");
        doc.append_child(wrapper, custom);
        // Hors d'un document : rien.
        assert!(!doc.has_backup_reactions());
        doc.push_reaction_queue();
        doc.append_child(root, wrapper);
        doc.detach(wrapper);
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![
                (custom, Reaction::Connected),
                (custom, Reaction::Disconnected)
            ]
        );
        assert!(!doc.has_backup_reactions());
    }

    #[test]
    fn without_an_open_queue_reactions_go_to_the_backup_queue() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        doc.append_child(root, custom);
        assert_eq!(
            doc.take_backup_reactions(),
            vec![(custom, Reaction::Connected)]
        );
        assert!(!doc.has_backup_reactions());
    }

    #[test]
    fn nested_operations_have_their_own_queue() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        doc.push_reaction_queue();
        doc.append_child(root, custom);
        doc.push_reaction_queue();
        doc.set_attr(custom, "titre", "a");
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![(
                custom,
                Reaction::AttributeChanged {
                    local: "titre".to_owned(),
                    old: None,
                    new: Some("a".to_owned()),
                    ns: Namespace::None,
                }
            )]
        );
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![(custom, Reaction::Connected)]
        );
    }

    #[test]
    fn only_observed_attributes_react_with_frozen_values() {
        let (mut doc, _, custom) = setup();
        doc.push_reaction_queue();
        doc.set_attr(custom, "autre", "x");
        assert_eq!(doc.set_attribute(custom, "titre", "a"), Ok(()));
        assert_eq!(doc.set_attribute(custom, "titre", "b"), Ok(()));
        assert!(doc.remove_attribute(custom, "titre"));
        let changed = |old: Option<&str>, new: Option<&str>| {
            (
                custom,
                Reaction::AttributeChanged {
                    local: "titre".to_owned(),
                    old: old.map(str::to_owned),
                    new: new.map(str::to_owned),
                    ns: Namespace::None,
                },
            )
        };
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![
                changed(None, Some("a")),
                changed(Some("a"), Some("b")),
                changed(Some("b"), None)
            ]
        );
    }

    #[test]
    fn undefined_elements_are_queued_for_upgrade_in_tree_order() {
        let (mut doc, definition, _) = setup();
        let root = doc.root();
        let outer = element(&mut doc, "x-a");
        let inner = element(&mut doc, "x-a");
        let plain = element(&mut doc, "p");
        doc.append_child(outer, plain);
        doc.append_child(plain, inner);
        doc.push_reaction_queue();
        doc.append_child(root, outer);
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![
                (outer, Reaction::Upgrade(definition)),
                (inner, Reaction::Upgrade(definition))
            ]
        );
        assert_eq!(doc.custom_definition_for(outer), Some(definition));
        doc.set_custom_element(outer, definition);
        assert_eq!(doc.custom_definition_for(outer), None);
        assert_eq!(doc.custom_definition_of(outer), Some(definition));
    }

    #[test]
    fn shadow_trees_follow_their_host() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        let host = element(&mut doc, "div");
        let Some(shadow) = doc.attach_shadow(host, true) else {
            panic!("racine fantôme refusée");
        };
        doc.append_child(shadow, custom);
        doc.push_reaction_queue();
        doc.append_child(root, host);
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![(custom, Reaction::Connected)]
        );
    }

    #[test]
    fn a_registry_only_names_elements_of_its_document() {
        let (mut doc, definition, _) = setup();
        let root = doc.root();
        let other = doc.create_document();
        let here = element(&mut doc, "x-a");
        let there = element(&mut doc, "x-a");
        doc.set_owner(there, other);
        assert_eq!(doc.custom_definition_for(here), Some(definition));
        assert_eq!(doc.custom_definition_for(there), None);
        assert_eq!(doc.custom_definition_document(definition), Some(root));
        assert_eq!(doc.custom_definition_named(other, "x-a"), None);
    }

    #[test]
    fn move_before_reports_a_move() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        let (a, b) = (element(&mut doc, "div"), element(&mut doc, "div"));
        doc.append_child(root, a);
        doc.append_child(a, b);
        doc.append_child(a, custom);
        doc.take_backup_reactions();
        doc.push_reaction_queue();
        assert_eq!(doc.move_before(custom, a, Some(b)), Ok(()));
        assert_eq!(doc.pop_reaction_queue(), vec![(custom, Reaction::Moved)]);
    }

    #[test]
    fn adoption_names_both_documents() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        let other = doc.create_document();
        doc.push_reaction_queue();
        assert_eq!(doc.adopt_node(other, custom), Ok(()));
        assert_eq!(
            doc.pop_reaction_queue(),
            vec![(
                custom,
                Reaction::Adopted {
                    old: root,
                    new: other
                }
            )]
        );
    }
}
