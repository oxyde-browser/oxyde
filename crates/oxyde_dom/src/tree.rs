//! Algorithmes de mutation de l'arbre (DOM Standard §4.2.3) : validité avant
//! insertion, « pre-insert », « replace », « replace all », « pre-remove » et
//! « move ».
//!
//! C'est le seul chemin par lequel un appelant extérieur au document — le
//! moteur de script, une extension, l'éditeur — modifie l'arbre : les
//! contrôles du standard se font ici, pas dans les liaisons, et un refus est
//! une [`DomError`] que chaque liaison traduit à sa façon (`DOMException` en
//! JavaScript). Les changements d'une même opération forment un seul
//! enregistrement de mutation, comme le veut le standard.
//!
//! Les primitives sans contrôle ([`Document::insert_before`],
//! [`Document::detach`]…) restent pour l'analyseur HTML, dont l'algorithme
//! de construction d'arbre garantit lui-même la forme du résultat.

use std::fmt;

use crate::{Document, NodeData, NodeId};

/// Nature d'un refus du DOM : les noms de `DOMException` du standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DomErrorKind {
    /// L'opération donnerait un arbre que le standard interdit.
    HierarchyRequest,
    /// Le nœud désigné n'est pas là où l'opération l'attend.
    NotFound,
    /// Ce type de nœud ne convient pas à l'opération.
    InvalidNodeType,
    /// Une position dépasse la longueur du nœud.
    IndexSize,
    /// Les nœuds en jeu ne sont pas dans le même arbre.
    WrongDocument,
    /// L'objet n'est pas dans un état qui permet l'opération.
    InvalidState,
    /// L'opération demandée n'existe pas.
    NotSupported,
    /// Un nom ou un jeton contient un caractère interdit.
    InvalidCharacter,
    /// Un préfixe ne s'accorde pas avec son espace de noms.
    Namespace,
    /// Le nœud d'attribut est déjà porté par un autre élément.
    InUseAttribute,
    /// Une chaîne n'a pas la forme attendue.
    Syntax,
}

impl DomErrorKind {
    /// Nom de la `DOMException` correspondante (`HierarchyRequestError`…).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::HierarchyRequest => "HierarchyRequestError",
            Self::NotFound => "NotFoundError",
            Self::InvalidNodeType => "InvalidNodeTypeError",
            Self::IndexSize => "IndexSizeError",
            Self::WrongDocument => "WrongDocumentError",
            Self::InvalidState => "InvalidStateError",
            Self::NotSupported => "NotSupportedError",
            Self::InvalidCharacter => "InvalidCharacterError",
            Self::Namespace => "NamespaceError",
            Self::InUseAttribute => "InUseAttributeError",
            Self::Syntax => "SyntaxError",
        }
    }
}

/// Refus d'une opération du DOM. L'arbre n'a pas été modifié.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomError {
    /// Nature du refus.
    pub kind: DomErrorKind,
    /// Explication, pour la personne qui lit l'erreur.
    pub message: &'static str,
}

impl DomError {
    pub(crate) fn new(kind: DomErrorKind, message: &'static str) -> Self {
        Self { kind, message }
    }

    pub(crate) fn hierarchy(message: &'static str) -> Self {
        Self {
            kind: DomErrorKind::HierarchyRequest,
            message,
        }
    }

    fn not_found(message: &'static str) -> Self {
        Self {
            kind: DomErrorKind::NotFound,
            message,
        }
    }
}

impl fmt::Display for DomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} : {}", self.kind.name(), self.message)
    }
}

impl std::error::Error for DomError {}

const NOT_A_CHILD: &str = "le nœud de référence n'est pas un enfant de ce parent";

impl Document {
    fn is_element_node(&self, node: NodeId) -> bool {
        matches!(self.node(node).data, NodeData::Element(_))
    }

    pub(crate) fn is_doctype_node(&self, node: NodeId) -> bool {
        matches!(self.node(node).data, NodeData::Doctype { .. })
    }

    pub(crate) fn is_text_node(&self, node: NodeId) -> bool {
        matches!(self.node(node).data, NodeData::Text(_) | NodeData::CData(_))
    }

    fn is_fragment_node(&self, node: NodeId) -> bool {
        matches!(self.node(node).data, NodeData::Fragment)
    }

    fn can_have_children(&self, node: NodeId) -> bool {
        matches!(
            self.node(node).data,
            NodeData::Document | NodeData::Fragment | NodeData::Element(_)
        )
    }

    /// « Ensure pre-insertion validity » de `node` dans `parent` avant
    /// `child`. Avec `replacing`, `child` est le nœud que `node` remplace
    /// (algorithme « replace », dont les règles pour un document diffèrent
    /// un peu).
    ///
    /// # Errors
    ///
    /// Le refus que le standard prescrit, si l'insertion n'est pas permise.
    pub fn ensure_pre_insertion_validity(
        &self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
        replacing: bool,
    ) -> Result<(), DomError> {
        if !self.can_have_children(parent) {
            return Err(DomError::hierarchy("ce nœud ne peut pas avoir d'enfants"));
        }
        if self.contains(node, parent) {
            return Err(DomError::hierarchy(
                "un nœud ne s'insère pas dans son propre sous-arbre",
            ));
        }
        if let Some(c) = child
            && self.node(c).parent != Some(parent)
        {
            return Err(DomError::not_found(NOT_A_CHILD));
        }
        let to_document = self.is_document(parent);
        match &self.node(node).data {
            NodeData::Document | NodeData::Attr(_) => {
                return Err(DomError::hierarchy("ce nœud ne s'insère pas dans un arbre"));
            }
            NodeData::Text(_) | NodeData::CData(_) if to_document => {
                return Err(DomError::hierarchy(
                    "un document n'a pas de texte pour enfant",
                ));
            }
            NodeData::Doctype { .. } if !to_document => {
                return Err(DomError::hierarchy(
                    "un DOCTYPE n'est l'enfant que d'un document",
                ));
            }
            _ => {}
        }
        if !to_document {
            return Ok(());
        }
        // Enfants du document, hors celui qu'on remplace.
        let others = || {
            self.children(parent)
                .filter(move |c| !(replacing && Some(*c) == child))
        };
        let element_exists = others().any(|c| self.is_element_node(c));
        let doctype_exists = others().any(|c| self.is_doctype_node(c));
        let doctype_follows = child.is_some_and(|c| {
            std::iter::successors(self.node(c).next_sibling, |n| self.node(*n).next_sibling)
                .any(|n| self.is_doctype_node(n))
        });
        let element_precedes = child.is_some_and(|c| {
            std::iter::successors(self.node(c).prev_sibling, |n| self.node(*n).prev_sibling)
                .any(|n| self.is_element_node(n))
        });
        let before_doctype = !replacing && child.is_some_and(|c| self.is_doctype_node(c));
        let refused = Err(DomError::hierarchy(
            "un document n'a qu'un DOCTYPE, suivi d'un seul élément",
        ));
        match &self.node(node).data {
            NodeData::Fragment => {
                let elements = self
                    .children(node)
                    .filter(|c| self.is_element_node(*c))
                    .count();
                if elements > 1
                    || self.children(node).any(|c| self.is_text_node(c))
                    || (elements == 1 && (element_exists || before_doctype || doctype_follows))
                {
                    refused
                } else {
                    Ok(())
                }
            }
            NodeData::Element(_) if element_exists || before_doctype || doctype_follows => refused,
            NodeData::Doctype { .. }
                if doctype_exists
                    || element_precedes
                    || (!replacing && child.is_none() && element_exists) =>
            {
                refused
            }
            _ => Ok(()),
        }
    }

    /// « Insert » : met `node` dans `parent` avant `reference`, sans
    /// contrôle de validité (l'appelant l'a fait). Les enfants d'un fragment
    /// arrivent ensemble : un seul enregistrement de mutation.
    pub fn insert(&mut self, node: NodeId, parent: NodeId, reference: Option<NodeId>) {
        if self.is_fragment_node(node) {
            let opened = self.begin_group();
            self.insert_before(parent, node, reference);
            if opened {
                self.end_group();
            }
        } else {
            self.insert_before(parent, node, reference);
        }
    }

    /// « Pre-insert » : insère `node` dans `parent` avant `child` (à la fin
    /// si `None`) après contrôle de validité.
    ///
    /// # Errors
    ///
    /// Le refus de [`Document::ensure_pre_insertion_validity`].
    pub fn pre_insert(
        &mut self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
    ) -> Result<(), DomError> {
        self.ensure_pre_insertion_validity(node, parent, child, false)?;
        let reference = if child == Some(node) {
            self.node(node).next_sibling
        } else {
            child
        };
        self.insert(node, parent, reference);
        Ok(())
    }

    /// « Replace » : met `node` à la place de `child` dans `parent`.
    ///
    /// # Errors
    ///
    /// Le refus de [`Document::ensure_pre_insertion_validity`].
    pub fn replace(&mut self, child: NodeId, node: NodeId, parent: NodeId) -> Result<(), DomError> {
        self.ensure_pre_insertion_validity(node, parent, Some(child), true)?;
        let mut reference = self.node(child).next_sibling;
        if reference == Some(node) {
            reference = self.node(node).next_sibling;
        }
        // Le retrait de `node` de son ancien parent a son propre enregistrement.
        if !self.is_fragment_node(node) {
            self.detach(node);
        }
        let opened = self.begin_group();
        if child != node {
            self.detach(child);
        }
        self.insert_before(parent, node, reference);
        if opened {
            self.end_group();
        }
        Ok(())
    }

    /// « Replace all » : `node` (s'il y en a un) devient le seul contenu de
    /// `parent`. Aucun contrôle de validité : l'appelant l'a fait.
    pub fn replace_all(&mut self, node: Option<NodeId>, parent: NodeId) {
        if let Some(node) = node
            && !self.is_fragment_node(node)
            && self.node(node).parent != Some(parent)
        {
            self.detach(node);
        }
        let opened = self.begin_group();
        self.remove_children(parent);
        if let Some(node) = node {
            self.insert_before(parent, node, None);
        }
        if opened {
            self.end_group();
        }
    }

    /// « Pre-remove » : retire `child` de `parent`.
    ///
    /// # Errors
    ///
    /// `NotFound` si `child` n'est pas un enfant de `parent`.
    pub fn pre_remove(&mut self, child: NodeId, parent: NodeId) -> Result<(), DomError> {
        if self.node(child).parent != Some(parent) {
            return Err(DomError::not_found(
                "le nœud n'est pas un enfant de ce parent",
            ));
        }
        self.detach(child);
        Ok(())
    }

    /// « Ensure pre-move validity » de `node` dans `parent` avant `child`.
    ///
    /// # Errors
    ///
    /// Le refus que le standard prescrit, si le déplacement n'est pas permis.
    pub fn ensure_pre_move_validity(
        &self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
    ) -> Result<(), DomError> {
        // Racines à travers les arbres fantômes : un déplacement peut
        // franchir la frontière d'un arbre fantôme du même document.
        if !self.can_have_children(parent)
            || self.composed_root(parent) != self.composed_root(node)
            || self.contains(node, parent)
        {
            return Err(DomError::hierarchy("ce nœud ne peut pas être déplacé ici"));
        }
        if let Some(c) = child
            && self.node(c).parent != Some(parent)
        {
            return Err(DomError::not_found(NOT_A_CHILD));
        }
        let movable = self.is_element_node(node) || self.character_data(node).is_some();
        if !movable || (self.is_text_node(node) && self.is_document(parent)) {
            return Err(DomError::hierarchy(
                "seuls un élément ou un texte se déplacent",
            ));
        }
        if self.is_document(parent)
            && self.node(node).parent != Some(parent)
            && self.is_element_node(node)
        {
            return self.ensure_pre_insertion_validity(node, parent, child, false);
        }
        Ok(())
    }

    /// « Move » (`moveBefore`) : déplace `node` dans `parent` avant `child`
    /// (à la fin si `None`) sans le faire quitter le document.
    ///
    /// # Errors
    ///
    /// Le refus de [`Document::ensure_pre_move_validity`].
    pub fn move_before(
        &mut self,
        node: NodeId,
        parent: NodeId,
        child: Option<NodeId>,
    ) -> Result<(), DomError> {
        self.ensure_pre_move_validity(node, parent, child)?;
        let reference = if child == Some(node) {
            self.node(node).next_sibling
        } else {
            child
        };
        self.insert_before(parent, node, reference);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mutation, Namespace};

    fn el(doc: &mut Document, name: &str) -> NodeId {
        doc.create_element(name, Namespace::Html, Vec::new())
    }

    fn kind(result: Result<(), DomError>) -> Option<DomErrorKind> {
        result.err().map(|e| e.kind)
    }

    #[test]
    fn refuses_cycles_and_childless_parents() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        let text = doc.create_text("t");
        assert_eq!(doc.pre_insert(a, root, None), Ok(()));
        assert_eq!(doc.pre_insert(b, a, None), Ok(()));
        // Un nœud dans son propre sous-arbre, ou dans lui-même.
        assert_eq!(
            kind(doc.pre_insert(a, b, None)),
            Some(DomErrorKind::HierarchyRequest)
        );
        assert_eq!(
            kind(doc.pre_insert(a, a, None)),
            Some(DomErrorKind::HierarchyRequest)
        );
        // Un texte n'a pas d'enfants.
        assert_eq!(doc.pre_insert(text, b, None), Ok(()));
        let c = el(&mut doc, "c");
        assert_eq!(
            kind(doc.pre_insert(c, text, None)),
            Some(DomErrorKind::HierarchyRequest)
        );
        // Rien n'a bougé.
        assert_eq!(doc.children(root).collect::<Vec<_>>(), vec![a]);
        assert_eq!(doc.children(a).collect::<Vec<_>>(), vec![b]);
        assert_eq!(doc.node(c).parent, None);
    }

    #[test]
    fn reference_must_be_a_child() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        let stray = el(&mut doc, "stray");
        doc.append_child(root, a);
        assert_eq!(
            kind(doc.pre_insert(b, a, Some(stray))),
            Some(DomErrorKind::NotFound)
        );
        assert_eq!(kind(doc.pre_remove(stray, a)), Some(DomErrorKind::NotFound));
        assert_eq!(kind(doc.replace(stray, b, a)), Some(DomErrorKind::NotFound));
    }

    #[test]
    fn document_keeps_one_doctype_then_one_element() {
        let mut doc = Document::new();
        let root = doc.root();
        let html = el(&mut doc, "html");
        let other = el(&mut doc, "other");
        let doctype = doc.create_doctype("html", "", "");
        let text = doc.create_text("t");
        assert_eq!(doc.pre_insert(html, root, None), Ok(()));
        // Un second élément, un texte, un DOCTYPE après l'élément.
        for node in [other, text, doctype] {
            assert_eq!(
                kind(doc.pre_insert(node, root, None)),
                Some(DomErrorKind::HierarchyRequest)
            );
        }
        // Le DOCTYPE passe devant l'élément ; un second est refusé.
        assert_eq!(doc.pre_insert(doctype, root, Some(html)), Ok(()));
        let second = doc.create_doctype("html", "", "");
        assert_eq!(
            kind(doc.pre_insert(second, root, Some(doctype))),
            Some(DomErrorKind::HierarchyRequest)
        );
        // Un DOCTYPE ne va que dans un document.
        assert_eq!(
            kind(doc.pre_insert(second, html, None)),
            Some(DomErrorKind::HierarchyRequest)
        );
        // Remplacer l'élément du document par un autre est permis.
        assert_eq!(doc.replace(html, other, root), Ok(()));
        assert_eq!(doc.children(root).collect::<Vec<_>>(), vec![doctype, other]);
    }

    #[test]
    fn pre_insert_before_itself_keeps_position() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = el(&mut doc, "p");
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        doc.append_child(root, parent);
        doc.append_child(parent, a);
        doc.append_child(parent, b);
        assert_eq!(doc.pre_insert(a, parent, Some(a)), Ok(()));
        assert_eq!(doc.children(parent).collect::<Vec<_>>(), vec![a, b]);
    }

    #[test]
    fn fragment_insertion_is_one_record() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = el(&mut doc, "p");
        doc.append_child(root, parent);
        let fragment = doc.create_fragment();
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        doc.append_child(fragment, a);
        doc.append_child(fragment, b);
        doc.record_mutations(true);
        assert_eq!(doc.pre_insert(fragment, parent, None), Ok(()));
        assert_eq!(doc.children(parent).collect::<Vec<_>>(), vec![a, b]);
        // Un enregistrement pour le fragment qui se vide, un pour le parent.
        let added: Vec<Vec<NodeId>> = doc
            .take_mutations()
            .into_iter()
            .filter_map(|(mutation, _)| match mutation {
                Mutation::Children {
                    parent: p, added, ..
                } if p == parent => Some(added),
                _ => None,
            })
            .collect();
        assert_eq!(added, vec![vec![a, b]]);
    }

    #[test]
    fn replace_is_one_record_on_the_parent() {
        let mut doc = Document::new();
        let root = doc.root();
        let parent = el(&mut doc, "p");
        let old = el(&mut doc, "old");
        let new = el(&mut doc, "new");
        doc.append_child(root, parent);
        doc.append_child(parent, old);
        doc.record_mutations(true);
        assert_eq!(doc.replace(old, new, parent), Ok(()));
        let records: Vec<(Vec<NodeId>, Vec<NodeId>)> = doc
            .take_mutations()
            .into_iter()
            .filter_map(|(mutation, _)| match mutation {
                Mutation::Children {
                    parent: p,
                    added,
                    removed,
                    ..
                } if p == parent => Some((added, removed)),
                _ => None,
            })
            .collect();
        assert_eq!(records, vec![(vec![new], vec![old])]);
    }

    #[test]
    fn move_stays_within_one_tree() {
        let mut doc = Document::new();
        let root = doc.root();
        let html = el(&mut doc, "html");
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        let detached = el(&mut doc, "detached");
        doc.append_child(root, html);
        doc.append_child(html, a);
        doc.append_child(html, b);
        assert_eq!(doc.move_before(b, html, Some(a)), Ok(()));
        assert_eq!(doc.children(html).collect::<Vec<_>>(), vec![b, a]);
        // Un nœud hors de l'arbre ne se « déplace » pas dedans.
        assert_eq!(
            kind(doc.move_before(detached, html, None)),
            Some(DomErrorKind::HierarchyRequest)
        );
    }
}
