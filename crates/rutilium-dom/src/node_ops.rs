//! Opérations de `Node`, `CharacterData`, `Text`, `Element` et `Document`
//! qui ne relèvent ni des mutations de l'arbre ([`crate::tree`]) ni des
//! attributs : comparaison de nœuds, position relative, `insertAdjacent…`,
//! données textuelles, adoption, et les contrôles à la création des nœuds
//! (DOM Standard §4.4, §4.5, §4.9 à §4.12).
//!
//! Comme ailleurs dans le core, un refus est une [`DomError`] et ne modifie
//! rien.

use crate::{Document, DomError, DomErrorKind, NodeData, NodeId};

/// Profondeur maximale explorée par les comparaisons d'arbres.
const MAX_DEPTH: usize = 2_000;

/// `compareDocumentPosition` : les nœuds ne sont pas dans le même arbre.
pub const POSITION_DISCONNECTED: u16 = 1;
/// `compareDocumentPosition` : l'autre nœud précède celui-ci.
pub const POSITION_PRECEDING: u16 = 2;
/// `compareDocumentPosition` : l'autre nœud suit celui-ci.
pub const POSITION_FOLLOWING: u16 = 4;
/// `compareDocumentPosition` : l'autre nœud contient celui-ci.
pub const POSITION_CONTAINS: u16 = 8;
/// `compareDocumentPosition` : l'autre nœud est contenu dans celui-ci.
pub const POSITION_CONTAINED_BY: u16 = 16;
/// `compareDocumentPosition` : l'ordre rendu est propre à l'implémentation.
pub const POSITION_IMPLEMENTATION_SPECIFIC: u16 = 32;

/// Étape du chemin de propagation d'un événement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventPathStep {
    /// Nœud dont les écouteurs sont appelés à cette étape.
    pub node: NodeId,
    /// Cible que ces écouteurs voient (`event.target`), après reciblage.
    pub target: NodeId,
}

fn index_size(message: &'static str) -> DomError {
    DomError::new(DomErrorKind::IndexSize, message)
}

const PAST_THE_DATA: &str = "la position dépasse la longueur des données";

/// Vrai si `name` suit la production `Name` de XML.
#[must_use]
pub fn is_xml_name(name: &str) -> bool {
    let start = |c: char| {
        c == ':'
            || c == '_'
            || c.is_ascii_alphabetic()
            || matches!(c,
                '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
                | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
                | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
                | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
    };
    let rest = |c: char| {
        start(c)
            || c == '-'
            || c == '.'
            || c.is_ascii_digit()
            || matches!(c, '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
    };
    let mut chars = name.chars();
    chars.next().is_some_and(start) && chars.all(rest)
}

impl Document {
    // ---- Comparaisons ------------------------------------------------------------------

    /// `isEqualNode` : égalité structurelle de deux nœuds (« equals »).
    #[must_use]
    pub fn is_equal_node(&self, a: NodeId, b: NodeId) -> bool {
        self.nodes_equal(a, b, 0)
    }

    fn nodes_equal(&self, a: NodeId, b: NodeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let same = match (&self.node(a).data, &self.node(b).data) {
            (NodeData::Document, NodeData::Document) | (NodeData::Fragment, NodeData::Fragment) => {
                true
            }
            (
                NodeData::Doctype {
                    name: n1,
                    public_id: p1,
                    system_id: s1,
                },
                NodeData::Doctype {
                    name: n2,
                    public_id: p2,
                    system_id: s2,
                },
            ) => n1 == n2 && p1 == p2 && s1 == s2,
            (NodeData::Text(x), NodeData::Text(y))
            | (NodeData::Comment(x), NodeData::Comment(y)) => x == y,
            (
                NodeData::ProcessingInstruction {
                    target: t1,
                    data: d1,
                },
                NodeData::ProcessingInstruction {
                    target: t2,
                    data: d2,
                },
            ) => t1 == t2 && d1 == d2,
            (NodeData::Element(x), NodeData::Element(y)) => {
                x.ns == y.ns
                    && x.prefix == y.prefix
                    && x.name == y.name
                    && x.attrs.len() == y.attrs.len()
                    && x.attrs.iter().all(|attr| {
                        y.attrs.iter().any(|other| {
                            other.ns == attr.ns
                                && other.value == attr.value
                                && other.local() == attr.local()
                        })
                    })
            }
            _ => false,
        };
        if !same {
            return false;
        }
        let (left, right): (Vec<NodeId>, Vec<NodeId>) =
            (self.children(a).collect(), self.children(b).collect());
        left.len() == right.len()
            && left
                .iter()
                .zip(&right)
                .all(|(x, y)| self.nodes_equal(*x, *y, depth + 1))
    }

    /// `node.compareDocumentPosition(other)` : les drapeaux `POSITION_…`
    /// qui situent `other` par rapport à `node`.
    #[must_use]
    pub fn compare_document_position(&self, node: NodeId, other: NodeId) -> u16 {
        if node == other {
            return 0;
        }
        let root = self.tree_root(node);
        if root != self.tree_root(other) {
            // Arbres distincts : l'ordre est arbitraire mais constant.
            let order = if other.index() < node.index() {
                POSITION_PRECEDING
            } else {
                POSITION_FOLLOWING
            };
            return POSITION_DISCONNECTED | POSITION_IMPLEMENTATION_SPECIFIC | order;
        }
        if self.ancestors(node).any(|a| a == other) {
            return POSITION_CONTAINS | POSITION_PRECEDING;
        }
        if self.ancestors(other).any(|a| a == node) {
            return POSITION_CONTAINED_BY | POSITION_FOLLOWING;
        }
        // Ordre du document : le premier des deux rencontré dans l'arbre.
        let first = self.descendants(root).find(|n| *n == node || *n == other);
        if first == Some(other) {
            POSITION_PRECEDING
        } else {
            POSITION_FOLLOWING
        }
    }

    // ---- Événements ---------------------------------------------------------------------

    /// Chemin de propagation d'un événement distribué sur `target` (DOM
    /// Standard §2.9, « get the parent » et reciblage) : `target`, puis
    /// chaque étape vers la racine. Une étape est l'emplacement d'un nœud
    /// distribué, sinon le parent ; au-dessus d'une racine fantôme, son
    /// hôte, que seul un événement `composed` atteint.
    ///
    /// Chaque étape porte la cible qu'elle voit : hors d'un arbre fantôme,
    /// c'est l'hôte de cet arbre. La liaison ajoute ce qui n'est pas un
    /// nœud (la fenêtre) et appelle les écouteurs.
    #[must_use]
    pub fn event_path(&self, target: NodeId, composed: bool) -> Vec<EventPathStep> {
        let mut path = vec![EventPathStep {
            node: target,
            target,
        }];
        let mut seen = target;
        let mut current = target;
        // Borne : un arbre mal formé ne fait pas tourner sans fin.
        for _ in 0..=self.len() {
            let next = if let Some(slot) = self.assigned_slot(current) {
                Some(slot)
            } else if let Some(parent) = self.node(current).parent {
                Some(parent)
            } else {
                self.shadow_host(current)
                    .filter(|_| composed)
                    .inspect(|host| {
                        // Vue du dehors, la cible née dans cet arbre est l'hôte.
                        if self.tree_root(seen) == current {
                            seen = *host;
                        }
                    })
            };
            let Some(next) = next else {
                break;
            };
            path.push(EventPathStep {
                node: next,
                target: seen,
            });
            current = next;
        }
        path
    }

    // ---- insertAdjacent… ---------------------------------------------------------------

    /// Point d'insertion que désigne `position` (`beforebegin`,
    /// `afterbegin`, `beforeend`, `afterend`, sans égard à la casse) autour
    /// de `element` : le parent et le nœud devant lequel insérer. `None` si
    /// la position demande un parent que l'élément n'a pas.
    ///
    /// # Errors
    ///
    /// `SyntaxError` si `position` n'est aucune des quatre.
    pub fn adjacent_insertion_point(
        &self,
        element: NodeId,
        position: &str,
    ) -> Result<Option<(NodeId, Option<NodeId>)>, DomError> {
        let links = self.node(element);
        Ok(match position.to_ascii_lowercase().as_str() {
            "beforebegin" => links.parent.map(|parent| (parent, Some(element))),
            "afterbegin" => Some((element, links.first_child)),
            "beforeend" => Some((element, None)),
            "afterend" => links.parent.map(|parent| (parent, links.next_sibling)),
            _ => {
                return Err(DomError::new(
                    DomErrorKind::Syntax,
                    "position attendue : beforebegin, afterbegin, beforeend ou afterend",
                ));
            }
        })
    }

    // ---- CharacterData et Text ---------------------------------------------------------

    /// `substringData(offset, count)`, en unités UTF-16.
    ///
    /// # Errors
    ///
    /// `IndexSizeError` si `offset` dépasse la longueur des données.
    pub fn substring_character_data(
        &self,
        node: NodeId,
        offset: u32,
        count: u32,
    ) -> Result<String, DomError> {
        // Un nœud sans données vaut un texte vide.
        if self.character_data(node).is_none() {
            return if offset == 0 {
                Ok(String::new())
            } else {
                Err(index_size(PAST_THE_DATA))
            };
        }
        self.substring_data(node, offset, count)
            .ok_or_else(|| index_size(PAST_THE_DATA))
    }

    /// `replaceData(offset, count, data)` : la base de toutes les
    /// modifications de `CharacterData`.
    ///
    /// # Errors
    ///
    /// `IndexSizeError` si `offset` dépasse la longueur des données.
    pub fn replace_character_data(
        &mut self,
        node: NodeId,
        offset: u32,
        count: u32,
        data: &str,
    ) -> Result<(), DomError> {
        if self.replace_data(node, offset, count, data) {
            Ok(())
        } else {
            Err(index_size(PAST_THE_DATA))
        }
    }

    /// `appendData(data)`.
    ///
    /// # Errors
    ///
    /// `IndexSizeError` si `node` ne porte pas de données.
    pub fn append_character_data(&mut self, node: NodeId, data: &str) -> Result<(), DomError> {
        let length = self.data_len(node);
        self.replace_character_data(node, length, 0, data)
    }

    /// `splitText(offset)` : rend le nouveau nœud texte, qui porte la fin.
    ///
    /// # Errors
    ///
    /// `IndexSizeError` si `offset` dépasse la longueur du texte.
    pub fn split_text_at(&mut self, node: NodeId, offset: u32) -> Result<NodeId, DomError> {
        self.split_text(node, offset)
            .ok_or_else(|| index_size("la position dépasse la longueur du texte"))
    }

    /// `wholeText` : le texte de ce nœud et de ses voisins texte contigus.
    #[must_use]
    pub fn whole_text(&self, node: NodeId) -> String {
        let is_text = |n: NodeId| matches!(self.node(n).data, NodeData::Text(_));
        let mut first = node;
        while let Some(previous) = self.node(first).prev_sibling.filter(|p| is_text(*p)) {
            first = previous;
        }
        let mut out = String::new();
        let mut current = Some(first);
        while let Some(n) = current.filter(|n| is_text(*n)) {
            out.push_str(self.text(n).unwrap_or(""));
            current = self.node(n).next_sibling;
        }
        out
    }

    // ---- Document ----------------------------------------------------------------------

    /// `document.adoptNode(node)` : détache `node` et le rattache à
    /// `document`.
    ///
    /// # Errors
    ///
    /// `NotSupportedError` si `node` est un document.
    pub fn adopt_node(&mut self, document: NodeId, node: NodeId) -> Result<(), DomError> {
        if self.is_document(node) {
            return Err(DomError::new(
                DomErrorKind::NotSupported,
                "un document ne peut pas être adopté",
            ));
        }
        self.detach(node);
        self.set_owner(node, document);
        Ok(())
    }

    /// `document.importNode(node, deep)` : une copie de `node`, détachée,
    /// qui appartient à `document`.
    ///
    /// # Errors
    ///
    /// `NotSupportedError` si `node` est un document.
    pub fn import_node(
        &mut self,
        document: NodeId,
        node: NodeId,
        deep: bool,
    ) -> Result<NodeId, DomError> {
        if self.is_document(node) {
            return Err(DomError::new(
                DomErrorKind::NotSupported,
                "un document ne s'importe pas",
            ));
        }
        Ok(self.clone_subtree(node, deep, document))
    }

    /// `document.createCDATASection(text)`.
    ///
    /// # Errors
    ///
    /// `NotSupportedError` dans un document HTML, `InvalidCharacterError`
    /// si `text` contient « ]]> ».
    pub fn create_cdata_section(
        &mut self,
        document: NodeId,
        text: &str,
    ) -> Result<NodeId, DomError> {
        if self.is_html_document(document) {
            return Err(DomError::new(
                DomErrorKind::NotSupported,
                "un document HTML n'a pas de section CDATA",
            ));
        }
        if text.contains("]]>") {
            return Err(DomError::new(
                DomErrorKind::InvalidCharacter,
                "une section CDATA ne contient pas « ]]> »",
            ));
        }
        Ok(self.create_cdata(text))
    }

    /// `document.createProcessingInstruction(target, data)`.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `target` n'est pas un nom XML ou si
    /// `data` contient « ?> ».
    pub fn create_checked_processing_instruction(
        &mut self,
        target: &str,
        data: &str,
    ) -> Result<NodeId, DomError> {
        if !is_xml_name(target) || data.contains("?>") {
            return Err(DomError::new(
                DomErrorKind::InvalidCharacter,
                "cible ou contenu invalide pour une instruction de traitement",
            ));
        }
        Ok(self.create_processing_instruction(target, data))
    }

    /// `implementation.createDocumentType(name, publicId, systemId)` : un
    /// type de document qui appartient à `document`.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `name` contient un blanc, « > » ou un
    /// caractère nul.
    pub fn create_document_type(
        &mut self,
        document: NodeId,
        name: &str,
        public_id: &str,
        system_id: &str,
    ) -> Result<NodeId, DomError> {
        // Le standard n'exige plus qu'un nom sans espace, « > » ni caractère nul.
        if name
            .chars()
            .any(|c| c.is_ascii_whitespace() || c == '>' || c == '\0')
        {
            return Err(DomError::new(
                DomErrorKind::InvalidCharacter,
                "nom de type de document invalide",
            ));
        }
        let node = self.create_doctype(name, public_id, system_id);
        self.set_owner(node, document);
        Ok(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Namespace;

    fn element(doc: &mut Document, name: &str) -> NodeId {
        doc.create_element(name, Namespace::Html, Vec::new())
    }

    #[test]
    fn equal_nodes_ignore_attribute_order() {
        let mut doc = Document::new();
        let (a, b) = (element(&mut doc, "p"), element(&mut doc, "p"));
        doc.set_attr(a, "x", "1");
        doc.set_attr(a, "y", "2");
        doc.set_attr(b, "y", "2");
        doc.set_attr(b, "x", "1");
        let (ta, tb) = (doc.create_text("t"), doc.create_text("t"));
        doc.append_child(a, ta);
        doc.append_child(b, tb);
        assert!(doc.is_equal_node(a, b));
        doc.set_attr(b, "x", "3");
        assert!(!doc.is_equal_node(a, b));
    }

    #[test]
    fn positions_follow_tree_order() {
        let mut doc = Document::new();
        let root = doc.root();
        let (a, b, c) = (
            element(&mut doc, "a"),
            element(&mut doc, "b"),
            element(&mut doc, "c"),
        );
        doc.append_child(root, a);
        doc.append_child(a, b);
        doc.append_child(a, c);
        let lost = element(&mut doc, "d");
        assert_eq!(doc.compare_document_position(a, a), 0);
        assert_eq!(
            doc.compare_document_position(b, a),
            POSITION_CONTAINS | POSITION_PRECEDING
        );
        assert_eq!(
            doc.compare_document_position(a, b),
            POSITION_CONTAINED_BY | POSITION_FOLLOWING
        );
        assert_eq!(doc.compare_document_position(b, c), POSITION_FOLLOWING);
        assert_eq!(doc.compare_document_position(c, b), POSITION_PRECEDING);
        assert_eq!(
            doc.compare_document_position(a, lost),
            POSITION_DISCONNECTED | POSITION_IMPLEMENTATION_SPECIFIC | POSITION_FOLLOWING
        );
    }

    #[test]
    fn event_paths_stop_at_shadow_roots_unless_composed() {
        let mut doc = Document::new();
        let root = doc.root();
        let host = element(&mut doc, "div");
        doc.append_child(root, host);
        let Some(shadow) = doc.attach_shadow(host, true) else {
            panic!("racine fantôme refusée");
        };
        let inner = element(&mut doc, "b");
        doc.append_child(shadow, inner);
        let step = |node, target| EventPathStep { node, target };

        assert_eq!(
            doc.event_path(inner, false),
            vec![step(inner, inner), step(shadow, inner)]
        );
        assert_eq!(
            doc.event_path(inner, true),
            vec![
                step(inner, inner),
                step(shadow, inner),
                step(host, host),
                step(root, host)
            ]
        );
        assert_eq!(
            doc.event_path(host, false),
            vec![step(host, host), step(root, host)]
        );
    }

    #[test]
    fn adjacent_points_need_a_parent_outside_the_element() {
        let mut doc = Document::new();
        let (parent, child, inner) = (
            element(&mut doc, "div"),
            element(&mut doc, "p"),
            element(&mut doc, "b"),
        );
        doc.append_child(child, inner);
        assert_eq!(doc.adjacent_insertion_point(child, "beforeBegin"), Ok(None));
        assert_eq!(
            doc.adjacent_insertion_point(child, "afterbegin"),
            Ok(Some((child, Some(inner))))
        );
        doc.append_child(parent, child);
        assert_eq!(
            doc.adjacent_insertion_point(child, "BEFOREBEGIN"),
            Ok(Some((parent, Some(child))))
        );
        assert_eq!(
            doc.adjacent_insertion_point(child, "afterend"),
            Ok(Some((parent, None)))
        );
        assert_eq!(
            doc.adjacent_insertion_point(child, "inside")
                .map_err(|e| e.kind),
            Err(DomErrorKind::Syntax)
        );
    }

    #[test]
    fn ascii_and_other_texts_answer_alike() {
        // Les deux chemins (ASCII, transcodage) rendent les mêmes réponses.
        for (text, tail) in [("abcdef", "ef"), ("abcdéf", "éf")] {
            let mut doc = Document::new();
            let node = doc.create_text(text);
            assert_eq!(
                doc.substring_character_data(node, 1, 2).as_deref(),
                Ok("bc")
            );
            assert_eq!(
                doc.substring_character_data(node, 4, 99).as_deref(),
                Ok(tail)
            );
            assert_eq!(doc.substring_character_data(node, 6, 1).as_deref(), Ok(""));
            assert!(doc.substring_character_data(node, 7, 1).is_err());
            assert_eq!(doc.replace_character_data(node, 1, 2, "é"), Ok(()));
            assert_eq!(
                doc.substring_character_data(node, 0, 3).as_deref(),
                Ok("aéd")
            );
            assert_eq!(doc.data_len(node), 5);
            assert!(doc.replace_character_data(node, 6, 0, "x").is_err());
        }
    }

    #[test]
    fn character_data_counts_utf16_units() {
        let mut doc = Document::new();
        let text = doc.create_text("a😀b");
        assert_eq!(
            doc.substring_character_data(text, 3, 10),
            Ok("b".to_owned())
        );
        assert_eq!(
            doc.substring_character_data(text, 5, 1).map_err(|e| e.kind),
            Err(DomErrorKind::IndexSize)
        );
        assert_eq!(doc.replace_character_data(text, 3, 1, "c"), Ok(()));
        assert_eq!(doc.append_character_data(text, "d"), Ok(()));
        assert_eq!(doc.text(text), Some("a😀cd"));
        assert_eq!(
            doc.replace_character_data(text, 9, 0, "x")
                .map_err(|e| e.kind),
            Err(DomErrorKind::IndexSize)
        );
        assert_eq!(
            doc.split_text_at(text, 9).map_err(|e| e.kind),
            Err(DomErrorKind::IndexSize)
        );
    }

    #[test]
    fn whole_text_joins_neighbours() {
        let mut doc = Document::new();
        let p = element(&mut doc, "p");
        let (a, b) = (doc.create_text("a"), doc.create_text("b"));
        doc.append_child(p, a);
        doc.append_child(p, b);
        assert_eq!(doc.whole_text(b), "ab");
    }

    #[test]
    fn documents_are_neither_adopted_nor_imported() {
        let mut doc = Document::new();
        let root = doc.root();
        let other = doc.create_document();
        assert_eq!(
            doc.adopt_node(root, other).map_err(|e| e.kind),
            Err(DomErrorKind::NotSupported)
        );
        assert_eq!(
            doc.import_node(root, other, true).map_err(|e| e.kind),
            Err(DomErrorKind::NotSupported)
        );
        let p = element(&mut doc, "p");
        doc.append_child(root, p);
        assert_eq!(doc.adopt_node(other, p), Ok(()));
        assert_eq!(doc.owner(p), other);
        assert_eq!(doc.node(p).parent, None);
        let copy = doc.import_node(root, p, false);
        assert_eq!(copy.map(|c| doc.owner(c)), Ok(root));
    }

    #[test]
    fn created_nodes_are_checked() {
        let mut doc = Document::new();
        let root = doc.root();
        let xml = doc.create_document();
        doc.set_html_document(xml, false);
        let kind = |r: Result<NodeId, DomError>| r.map(|_| ()).map_err(|e| e.kind);
        assert_eq!(
            kind(doc.create_cdata_section(root, "x")),
            Err(DomErrorKind::NotSupported)
        );
        assert_eq!(
            kind(doc.create_cdata_section(xml, "a]]>b")),
            Err(DomErrorKind::InvalidCharacter)
        );
        assert_eq!(kind(doc.create_cdata_section(xml, "x")), Ok(()));
        assert_eq!(
            kind(doc.create_checked_processing_instruction("1x", "")),
            Err(DomErrorKind::InvalidCharacter)
        );
        assert_eq!(
            kind(doc.create_checked_processing_instruction("x", "a?>")),
            Err(DomErrorKind::InvalidCharacter)
        );
        assert_eq!(
            kind(doc.create_document_type(root, "a b", "", "")),
            Err(DomErrorKind::InvalidCharacter)
        );
        assert_eq!(kind(doc.create_document_type(xml, "html", "", "")), Ok(()));
    }
}
