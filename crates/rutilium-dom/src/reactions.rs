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

use std::collections::{HashMap, VecDeque};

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
    callbacks: LifecycleCallbacks,
}

/// Rappels de cycle de vie qu'une définition possède, relevés à
/// l'enregistrement. Une réaction dont le rappel manque n'est pas mise en
/// file, et son élément n'entre pas dans la file de l'opération (HTML
/// Standard, « enqueue a custom element callback reaction »).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifecycleCallbacks {
    /// `connectedCallback`.
    pub connected: bool,
    /// `disconnectedCallback`.
    pub disconnected: bool,
    /// `connectedMoveCallback` ; à défaut, un déplacement vaut une sortie
    /// suivie d'une entrée.
    pub connected_move: bool,
    /// `adoptedCallback`.
    pub adopted: bool,
    /// `attributeChangedCallback`.
    pub attribute_changed: bool,
}

impl LifecycleCallbacks {
    /// Tous les rappels.
    pub const ALL: Self = Self {
        connected: true,
        disconnected: true,
        connected_move: true,
        adopted: true,
        attribute_changed: true,
    };
}

/// État des éléments personnalisés d'un document.
#[derive(Clone, Debug, Default)]
pub(crate) struct CustomElements {
    definitions: Vec<Definition>,
    /// Éléments personnalisés et leur définition.
    elements: crate::table::NodeTable<CustomDefinition>,
    /// File de réactions de chaque élément qui en attend.
    pending: HashMap<NodeId, VecDeque<Reaction>>,
    /// Pile des files d'éléments ouvertes par les opérations en cours.
    stack: Vec<Vec<NodeId>>,
    /// File de secours : éléments dont les réactions sont nées hors de
    /// toute opération.
    backup: Vec<NodeId>,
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
        callbacks: LifecycleCallbacks,
    ) -> CustomDefinition {
        let id = CustomDefinition(u32::try_from(self.custom.definitions.len()).unwrap_or(u32::MAX));
        self.custom.definitions.push(Definition {
            document,
            name: name.to_owned(),
            observed: observed.iter().map(|s| (*s).to_owned()).collect(),
            callbacks,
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

    /// Oublie les éléments libérés `freed` (voir `Document::free_detached`).
    pub(crate) fn forget_custom(&mut self, freed: &[NodeId]) {
        for id in freed {
            self.custom.elements.remove(id);
        }
    }

    /// Éléments dont des réactions attendent encore, dans une file ou une
    /// autre.
    pub(crate) fn waiting_reactions(&self) -> Vec<NodeId> {
        let custom = &self.custom;
        custom
            .pending
            .keys()
            .chain(custom.stack.iter().flatten())
            .chain(custom.backup.iter())
            .copied()
            .collect()
    }

    /// Ouvre une file d'éléments pour l'opération qui commence.
    pub fn push_reaction_queue(&mut self) {
        self.custom.stack.push(Vec::new());
    }

    /// Ferme la file de l'opération qui s'achève et rend ses éléments, dans
    /// l'ordre où ils y sont entrés. L'appelant vide la file de réactions
    /// de chacun, en entier, avant de passer au suivant
    /// ([`Document::next_reaction`]).
    pub fn pop_reaction_queue(&mut self) -> Vec<NodeId> {
        self.custom.stack.pop().unwrap_or_default()
    }

    /// Vrai si la file de secours attend d'être relevée.
    #[must_use]
    pub fn has_backup_reactions(&self) -> bool {
        !self.custom.backup.is_empty()
    }

    /// Relève la file de secours (point de contrôle des micro-tâches) :
    /// ses éléments, à traiter comme ceux de
    /// [`Document::pop_reaction_queue`].
    pub fn take_backup_reactions(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.custom.backup)
    }

    /// Retire et rend la plus ancienne réaction en attente de `element`
    /// (HTML Standard, « invoke custom element reactions »). Une réaction
    /// qu'un rappel ajoute à cet élément est rendue à l'appel suivant.
    pub fn next_reaction(&mut self, element: NodeId) -> Option<Reaction> {
        let queue = self.custom.pending.get_mut(&element)?;
        let reaction = queue.pop_front();
        if queue.is_empty() {
            self.custom.pending.remove(&element);
        }
        reaction
    }

    /// Ajoute `reaction` à la file de `element`, et l'élément à la file de
    /// l'opération en cours, ou à la file de secours (HTML Standard,
    /// « enqueue an element on the appropriate element queue »).
    fn enqueue_reaction(&mut self, element: NodeId, reaction: Reaction) {
        if !matches!(reaction, Reaction::Upgrade(_)) {
            let callbacks = self
                .custom_definition_of(element)
                .and_then(|definition| self.custom.definitions.get(definition.0 as usize))
                .map(|definition| definition.callbacks)
                .unwrap_or_default();
            let wanted = match reaction {
                Reaction::Upgrade(_) => true,
                Reaction::Connected => callbacks.connected,
                Reaction::Disconnected => callbacks.disconnected,
                Reaction::Moved if callbacks.connected_move => true,
                Reaction::Moved => {
                    self.enqueue_reaction(element, Reaction::Disconnected);
                    self.enqueue_reaction(element, Reaction::Connected);
                    false
                }
                Reaction::Adopted { .. } => callbacks.adopted,
                Reaction::AttributeChanged { .. } => callbacks.attribute_changed,
            };
            if !wanted {
                return;
            }
        }
        let pending = self.custom.pending.entry(element).or_default();
        if pending.len() >= MAX_PENDING {
            return;
        }
        pending.push_back(reaction);
        let queue = match self.custom.stack.last_mut() {
            Some(queue) => queue,
            None => &mut self.custom.backup,
        };
        // Un élément déjà dernier de la file y est déjà à son rang.
        if queue.last() != Some(&element) && queue.len() < MAX_PENDING {
            queue.push(element);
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

    /// `root` is a fresh copy (`cloneNode`, `importNode`): the elements whose
    /// document defines them are upgraded, even though the copy is detached
    /// (DOM Standard, "clone a single node", which creates each element).
    pub(crate) fn reactions_after_copy(&mut self, root: NodeId) {
        if self.custom.definitions.is_empty() {
            return;
        }
        let copies: Vec<NodeId> = std::iter::once(root)
            .chain(self.descendants(root))
            .collect();
        for element in copies {
            if let Some(definition) = self.custom_definition_for(element)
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
        self.sheets_after_attribute(element, local);
        self.details_after_attribute(element, local, ns, (old.is_some(), new.is_some()));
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

    /// Réactions des éléments `elements`, dans l'ordre d'exécution.
    fn drained(doc: &mut Document, elements: Vec<NodeId>) -> Vec<(NodeId, Reaction)> {
        let mut all = Vec::new();
        for element in elements {
            while let Some(reaction) = doc.next_reaction(element) {
                all.push((element, reaction));
            }
        }
        all
    }

    fn popped(doc: &mut Document) -> Vec<(NodeId, Reaction)> {
        let elements = doc.pop_reaction_queue();
        drained(doc, elements)
    }

    fn backup(doc: &mut Document) -> Vec<(NodeId, Reaction)> {
        let elements = doc.take_backup_reactions();
        drained(doc, elements)
    }

    /// Document avec `<x-a>` défini (attribut observé : `titre`) et un
    /// élément `<x-a>` personnalisé, détaché.
    fn setup() -> (Document, CustomDefinition, NodeId) {
        let mut doc = Document::new();
        let root = doc.root();
        let definition =
            doc.define_custom_element(root, "x-a", &["titre"], LifecycleCallbacks::ALL);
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
    fn an_element_runs_all_its_reactions_before_the_next_one() {
        let (mut doc, definition, a) = setup();
        let root = doc.root();
        let b = element(&mut doc, "x-a");
        doc.set_custom_element(b, definition);
        doc.push_reaction_queue();
        doc.append_child(root, a);
        doc.append_child(root, b);
        doc.set_attr(a, "titre", "un");
        let elements = doc.pop_reaction_queue();
        assert_eq!(elements, [a, b, a]);
        // Les réactions de `a` passent toutes avant celles de `b`.
        let order: Vec<NodeId> = drained(&mut doc, elements)
            .into_iter()
            .map(|(element, _)| element)
            .collect();
        assert_eq!(order, [a, a, b]);
        // Une réaction née pendant le traitement de `a` passe à son tour.
        doc.push_reaction_queue();
        doc.set_attr(a, "titre", "deux");
        let elements = doc.pop_reaction_queue();
        assert!(doc.next_reaction(a).is_some());
        doc.set_attr(a, "titre", "trois");
        assert!(doc.next_reaction(a).is_some());
        assert!(doc.next_reaction(a).is_none());
        assert_eq!(elements, [a]);
        // La dernière mise en file a aussi inscrit `a` en file de secours.
        assert_eq!(doc.take_backup_reactions(), [a]);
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
            popped(&mut doc),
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
            popped(&mut doc),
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
        assert_eq!(backup(&mut doc), vec![(custom, Reaction::Connected)]);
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
        // L'opération intérieure vide toute la file de l'élément : la
        // réaction en attente de l'opération extérieure passe d'abord.
        assert_eq!(
            popped(&mut doc),
            vec![
                (custom, Reaction::Connected),
                (
                    custom,
                    Reaction::AttributeChanged {
                        local: "titre".to_owned(),
                        old: None,
                        new: Some("a".to_owned()),
                        ns: Namespace::None,
                    }
                )
            ]
        );
        assert_eq!(popped(&mut doc), vec![]);
    }

    #[test]
    fn a_missing_callback_queues_nothing() {
        let mut doc = Document::new();
        let root = doc.root();
        let callbacks = LifecycleCallbacks {
            connected: true,
            ..LifecycleCallbacks::default()
        };
        let definition = doc.define_custom_element(root, "x-b", &["titre"], callbacks);
        let custom = element(&mut doc, "x-b");
        doc.set_custom_element(custom, definition);
        doc.push_reaction_queue();
        doc.append_child(root, custom);
        // Ni rappel d'attribut ni rappel de sortie : l'élément n'entre pas
        // dans la file de l'opération intérieure.
        doc.push_reaction_queue();
        doc.set_attr(custom, "titre", "a");
        doc.detach(custom);
        assert!(doc.pop_reaction_queue().is_empty());
        // Sans `connectedMoveCallback`, un déplacement vaut sortie puis
        // entrée ; seule l'entrée a un rappel ici.
        doc.append_child(root, custom);
        let other = element(&mut doc, "div");
        doc.append_child(root, other);
        assert_eq!(doc.move_before(custom, other, None), Ok(()));
        assert_eq!(
            popped(&mut doc),
            vec![
                (custom, Reaction::Connected),
                (custom, Reaction::Connected),
                (custom, Reaction::Connected)
            ]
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
            popped(&mut doc),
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
            popped(&mut doc),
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
        assert_eq!(popped(&mut doc), vec![(custom, Reaction::Connected)]);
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
        backup(&mut doc);
        doc.push_reaction_queue();
        assert_eq!(doc.move_before(custom, a, Some(b)), Ok(()));
        assert_eq!(popped(&mut doc), vec![(custom, Reaction::Moved)]);
    }

    #[test]
    fn adoption_names_both_documents() {
        let (mut doc, _, custom) = setup();
        let root = doc.root();
        let other = doc.create_document();
        doc.push_reaction_queue();
        assert_eq!(doc.adopt_node(other, custom), Ok(()));
        assert_eq!(
            popped(&mut doc),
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
