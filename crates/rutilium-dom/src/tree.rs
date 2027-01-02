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
    /// L'objet ne peut pas être modifié ainsi.
    NoModificationAllowed,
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
            Self::NoModificationAllowed => "NoModificationAllowedError",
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

const NOT_A_CHILD: &str = "the reference node is not a child of this parent";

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
            return Err(DomError::hierarchy("this node cannot have children"));
        }
        if self.contains_across_hosts(node, parent) {
            return Err(DomError::hierarchy(
                "a node cannot be inserted into its own subtree",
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
                return Err(DomError::hierarchy(
                    "this node cannot be inserted into a tree",
                ));
            }
            NodeData::Text(_) | NodeData::CData(_) if to_document => {
                return Err(DomError::hierarchy(
                    "a document cannot have a text node as a child",
                ));
            }
            NodeData::Doctype { .. } if !to_document => {
                return Err(DomError::hierarchy(
                    "a DOCTYPE can only be the child of a document",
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
            "a document has only one DOCTYPE, followed by a single element",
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

    /// « Remove » : retire `node` de son parent (`ChildNode.remove()`). Sans
    /// effet sur un nœud détaché.
    pub fn remove(&mut self, node: NodeId) {
        self.detach(node);
    }

    /// « Convert nodes into a node » : `nodes` lui-même s'il n'y en a
    /// qu'un, sinon un fragment du document `document` qui les contient
    /// dans l'ordre.
    pub fn nodes_into_node(&mut self, document: NodeId, nodes: &[NodeId]) -> NodeId {
        if let [single] = nodes {
            return *single;
        }
        let fragment = self.create_fragment();
        self.set_owner(fragment, document);
        for node in nodes {
            self.append_child(fragment, *node);
        }
        fragment
    }

    /// `textContent` en écriture : remplace les données d'un nœud textuel,
    /// ou tout le contenu d'un élément ou d'un fragment par un nœud texte
    /// (aucun si `text` est vide). Sans effet sur les autres nœuds.
    pub fn set_text_content(&mut self, node: NodeId, text: &str) {
        match &self.node(node).data {
            NodeData::Text(_)
            | NodeData::Comment(_)
            | NodeData::CData(_)
            | NodeData::ProcessingInstruction { .. } => {
                self.replace_data(node, 0, u32::MAX, text);
            }
            NodeData::Element(_) | NodeData::Fragment => {
                let owner = self.owner(node);
                let content = (!text.is_empty()).then(|| {
                    let created = self.create_text(text);
                    self.set_owner(created, owner);
                    created
                });
                self.replace_all(content, node);
            }
            _ => {}
        }
    }

    /// `nodeValue` et `data` en écriture : remplace les données du nœud.
    /// Sans effet sur un nœud qui n'en porte pas.
    pub fn set_node_value(&mut self, node: NodeId, text: &str) {
        self.replace_data(node, 0, u32::MAX, text);
    }

    /// `innerHTML` en écriture, une fois le balisage analysé : les enfants
    /// de `from`, dans le document `source`, sont copiés à la place de ceux
    /// de `node`. Un seul enregistrement de mutation.
    pub fn replace_children_with_copies(&mut self, node: NodeId, source: &Document, from: NodeId) {
        let opened = self.begin_group();
        self.remove_children(node);
        let children: Vec<NodeId> = source.children(from).collect();
        for child in children {
            let copy = self.import(source, child);
            self.append_child(node, copy);
        }
        if opened {
            self.end_group();
        }
    }

    /// Parent dans lequel `outerHTML` en écriture remplacera `node` ; `None`
    /// si `node` n'a pas de parent (l'écriture est alors sans effet).
    ///
    /// # Errors
    ///
    /// `NoModificationAllowedError` si le parent est un document.
    pub fn outer_replacement_parent(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        match self.node(node).parent {
            Some(parent) if self.is_document(parent) => Err(DomError::new(
                DomErrorKind::NoModificationAllowed,
                "the root element of a document cannot be replaced this way",
            )),
            parent => Ok(parent),
        }
    }

    /// `outerHTML` en écriture, une fois le balisage analysé : les enfants
    /// de `from`, dans le document `source`, sont copiés à la place de
    /// `node`. Un seul enregistrement de mutation. Sans effet si `node` n'a
    /// pas de parent.
    ///
    /// # Errors
    ///
    /// Celle de [`Document::outer_replacement_parent`].
    pub fn replace_with_copies(
        &mut self,
        node: NodeId,
        source: &Document,
        from: NodeId,
    ) -> Result<(), DomError> {
        let Some(parent) = self.outer_replacement_parent(node)? else {
            return Ok(());
        };
        let opened = self.begin_group();
        let children: Vec<NodeId> = source.children(from).collect();
        for child in children {
            let copy = self.import(source, child);
            self.insert_before(parent, copy, Some(node));
        }
        self.detach(node);
        if opened {
            self.end_group();
        }
        Ok(())
    }

    /// « Pre-remove » : retire `child` de `parent`.
    ///
    /// # Errors
    ///
    /// `NotFound` si `child` n'est pas un enfant de `parent`.
    pub fn pre_remove(&mut self, child: NodeId, parent: NodeId) -> Result<(), DomError> {
        if self.node(child).parent != Some(parent) {
            return Err(DomError::not_found(
                "the node is not a child of this parent",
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
            || self.contains_across_hosts(node, parent)
        {
            return Err(DomError::hierarchy("this node cannot be moved here"));
        }
        if let Some(c) = child
            && self.node(c).parent != Some(parent)
        {
            return Err(DomError::not_found(NOT_A_CHILD));
        }
        let movable = self.is_element_node(node) || self.character_data(node).is_some();
        if !movable || (self.is_text_node(node) && self.is_document(parent)) {
            return Err(DomError::hierarchy(
                "only an element or a text node can be moved",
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
        self.while_moving(|doc| doc.insert_before(parent, node, reference));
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
    fn text_content_replaces_everything_with_one_text() {
        let mut doc = Document::new();
        let p = doc.create_element("p", crate::Namespace::Html, Vec::new());
        let b = doc.create_element("b", crate::Namespace::Html, Vec::new());
        doc.append_child(p, b);
        doc.set_text_content(p, "salut");
        let children: Vec<NodeId> = doc.children(p).collect();
        assert_eq!(children.len(), 1);
        assert_eq!(doc.text(children[0]), Some("salut"));
        doc.set_text_content(children[0], "x");
        assert_eq!(doc.text(children[0]), Some("x"));
        doc.set_text_content(p, "");
        assert_eq!(doc.children(p).count(), 0);
    }

    #[test]
    fn copies_replace_children_or_the_node_itself() {
        let mut source = Document::new();
        let from = source.create_fragment();
        let (i, t) = (
            source.create_element("i", crate::Namespace::Html, Vec::new()),
            source.create_text("t"),
        );
        source.append_child(from, i);
        source.append_child(from, t);

        let mut doc = Document::new();
        let root = doc.root();
        let html = doc.create_element("html", crate::Namespace::Html, Vec::new());
        let p = doc.create_element("p", crate::Namespace::Html, Vec::new());
        let old = doc.create_text("vieux");
        doc.append_child(root, html);
        doc.append_child(html, p);
        doc.append_child(p, old);
        doc.replace_children_with_copies(p, &source, from);
        assert_eq!(doc.children(p).count(), 2);
        assert_eq!(doc.node(old).parent, None);

        assert_eq!(
            doc.replace_with_copies(html, &source, from)
                .map_err(|e| e.kind),
            Err(DomErrorKind::NoModificationAllowed)
        );
        assert_eq!(doc.replace_with_copies(p, &source, from), Ok(()));
        assert_eq!(doc.node(p).parent, None);
        assert_eq!(doc.children(html).count(), 2);
        // Détaché : sans effet.
        assert_eq!(doc.replace_with_copies(p, &source, from), Ok(()));
    }

    #[test]
    fn several_nodes_become_a_fragment() {
        let mut doc = Document::new();
        let root = doc.root();
        let (a, b) = (doc.create_text("a"), doc.create_text("b"));
        assert_eq!(doc.nodes_into_node(root, &[a]), a);
        let fragment = doc.nodes_into_node(root, &[a, b]);
        assert_eq!(doc.children(fragment).collect::<Vec<_>>(), vec![a, b]);
        doc.remove(a);
        assert_eq!(doc.children(fragment).collect::<Vec<_>>(), vec![b]);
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
