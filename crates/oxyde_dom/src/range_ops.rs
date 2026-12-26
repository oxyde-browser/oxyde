//! Algorithmes de `Range` (DOM Standard §5.5) : déplacement des frontières,
//! comparaison de points, extraction, copie, suppression, insertion.
//!
//! Les frontières vivent dans le document (voir [`crate::LiveRange`]), qui
//! les ajuste à chaque mutation ; une plage est désignée par l'identifiant
//! que rend [`Document::add_range`]. Les refus sont des [`DomError`] : une
//! liaison n'a qu'à convertir ses arguments et traduire le résultat.

use std::cmp::Ordering;

use crate::{Boundary, Document, DomError, DomErrorKind, LiveRange, NodeData, NodeId};

/// Profondeur maximale des extractions imbriquées.
const MAX_DEPTH: usize = 2_000;

/// Extrémité d'une plage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryEdge {
    /// Le début de la plage.
    Start,
    /// La fin de la plage.
    End,
}

fn invalid_node_type(message: &'static str) -> DomError {
    DomError::new(DomErrorKind::InvalidNodeType, message)
}

fn index_size() -> DomError {
    DomError::new(
        DomErrorKind::IndexSize,
        "la position dépasse la longueur du nœud",
    )
}

fn unknown_range() -> DomError {
    DomError::new(DomErrorKind::InvalidState, "plage inconnue")
}

// ---- Géométrie de l'arbre --------------------------------------------------------------

impl Document {
    fn tree_root(&self, node: NodeId) -> NodeId {
        self.ancestors(node).last().unwrap_or(node)
    }

    fn has_data(&self, node: NodeId) -> bool {
        self.character_data(node).is_some()
    }

    fn document_of(&self, node: NodeId) -> NodeId {
        if self.is_document(node) {
            node
        } else {
            self.owner(node)
        }
    }

    fn live_range(&self, id: usize) -> Result<LiveRange, DomError> {
        self.range(id).ok_or_else(unknown_range)
    }

    /// Vrai si `a` précède `b` dans l'ordre de l'arbre (un ancêtre précède
    /// ses descendants). Faux si les deux nœuds n'ont pas la même racine.
    fn precedes(&self, a: NodeId, b: NodeId) -> bool {
        if a == b {
            return false;
        }
        let path = |n: NodeId| {
            let mut path: Vec<NodeId> = self.ancestors(n).collect();
            path.reverse();
            path.push(n);
            path
        };
        let (path_a, path_b) = (path(a), path(b));
        if path_a.first() != path_b.first() {
            return false;
        }
        for (x, y) in path_a.iter().zip(&path_b) {
            if x != y {
                return self.index_of(*x) < self.index_of(*y);
            }
        }
        path_a.len() < path_b.len()
    }

    /// Position du point `a` par rapport au point `b` (même racine).
    #[must_use]
    pub fn boundary_position(&self, a: Boundary, b: Boundary) -> Ordering {
        if a.0 == b.0 {
            return a.1.cmp(&b.1);
        }
        if self.precedes(b.0, a.0) {
            return self.boundary_position(b, a).reverse();
        }
        if self.contains(a.0, b.0) {
            let mut child = b.0;
            while let Some(parent) = self.node(child).parent {
                if parent == a.0 {
                    break;
                }
                child = parent;
            }
            if self.index_of(child) < a.1 {
                return Ordering::Greater;
            }
        }
        Ordering::Less
    }

    /// Vrai si `node` est contenu dans la plage `start`–`end`.
    fn contained(&self, start: Boundary, end: Boundary, node: NodeId) -> bool {
        self.tree_root(node) == self.tree_root(start.0)
            && self.boundary_position((node, 0), start) == Ordering::Greater
            && self.boundary_position((node, self.node_length(node)), end) == Ordering::Less
    }

    /// Vrai si `node` est partiellement contenu : ancêtre (au sens large)
    /// d'une seule des deux extrémités.
    fn partially_contained(&self, start: Boundary, end: Boundary, node: NodeId) -> bool {
        self.contains(node, start.0) != self.contains(node, end.0)
    }
}

// ---- Frontières ------------------------------------------------------------------------

impl Document {
    /// `commonAncestorContainer` de la plage `id`.
    #[must_use]
    pub fn range_common_ancestor(&self, id: usize) -> Option<NodeId> {
        let range = self.range(id)?;
        let mut container = range.start.0;
        while !self.contains(container, range.end.0) {
            match self.node(container).parent {
                Some(parent) => container = parent,
                None => break,
            }
        }
        Some(container)
    }

    /// « Set the start or end » : place l'extrémité `edge` de la plage `id`
    /// au point (`node`, `offset`).
    ///
    /// # Errors
    ///
    /// `InvalidNodeType` pour un DOCTYPE, `IndexSize` si `offset` dépasse la
    /// longueur de `node`.
    pub fn range_set_boundary(
        &mut self,
        id: usize,
        node: NodeId,
        offset: u32,
        edge: BoundaryEdge,
    ) -> Result<(), DomError> {
        if self.is_doctype_node(node) {
            return Err(invalid_node_type("un DOCTYPE ne borne pas une plage"));
        }
        if offset > self.node_length(node) {
            return Err(index_size());
        }
        let Some(mut range) = self.range(id) else {
            return Ok(());
        };
        let point = (node, offset);
        let other_root = self.tree_root(range.start.0) != self.tree_root(node);
        match edge {
            BoundaryEdge::Start => {
                if other_root || self.boundary_position(point, range.end) == Ordering::Greater {
                    range.end = point;
                }
                range.start = point;
            }
            BoundaryEdge::End => {
                if other_root || self.boundary_position(point, range.start) == Ordering::Less {
                    range.start = point;
                }
                range.end = point;
            }
        }
        self.set_range(id, range);
        Ok(())
    }

    /// `setStartBefore`, `setStartAfter`, `setEndBefore`, `setEndAfter` :
    /// place l'extrémité `edge` juste avant `node`, ou juste après.
    ///
    /// # Errors
    ///
    /// `InvalidNodeType` si `node` n'a pas de parent.
    pub fn range_set_beside(
        &mut self,
        id: usize,
        node: NodeId,
        edge: BoundaryEdge,
        after: bool,
    ) -> Result<(), DomError> {
        let Some(parent) = self.node(node).parent else {
            return Err(invalid_node_type("le nœud n'a pas de parent"));
        };
        let index = self.index_of(node) + u32::from(after);
        self.range_set_boundary(id, parent, index, edge)
    }

    /// `collapse` : la plage `id` se réduit à son début (`to_start`) ou à sa
    /// fin.
    pub fn range_collapse(&mut self, id: usize, to_start: bool) {
        if let Some(mut range) = self.range(id) {
            if to_start {
                range.end = range.start;
            } else {
                range.start = range.end;
            }
            self.set_range(id, range);
        }
    }

    /// « Select » : la plage `id` entoure exactement `node`.
    ///
    /// # Errors
    ///
    /// `InvalidNodeType` si `node` n'a pas de parent.
    pub fn range_select_node(&mut self, id: usize, node: NodeId) -> Result<(), DomError> {
        let Some(parent) = self.node(node).parent else {
            return Err(invalid_node_type("le nœud n'a pas de parent"));
        };
        let index = self.index_of(node);
        self.set_range(
            id,
            LiveRange {
                start: (parent, index),
                end: (parent, index + 1),
            },
        );
        Ok(())
    }

    /// `selectNodeContents` : la plage `id` couvre tout le contenu de `node`.
    ///
    /// # Errors
    ///
    /// `InvalidNodeType` pour un DOCTYPE.
    pub fn range_select_node_contents(&mut self, id: usize, node: NodeId) -> Result<(), DomError> {
        if self.is_doctype_node(node) {
            return Err(invalid_node_type("un DOCTYPE n'a pas de contenu"));
        }
        let length = self.node_length(node);
        self.set_range(
            id,
            LiveRange {
                start: (node, 0),
                end: (node, length),
            },
        );
        Ok(())
    }
}

// ---- Comparaisons ----------------------------------------------------------------------

impl Document {
    /// `compareBoundaryPoints(how, source)` : compare une extrémité de la
    /// plage `id` à une extrémité de la plage `source`. `how` vaut
    /// `START_TO_START` (0), `START_TO_END` (1), `END_TO_END` (2) ou
    /// `END_TO_START` (3).
    ///
    /// # Errors
    ///
    /// `NotSupported` pour une autre valeur de `how`, `WrongDocument` si les
    /// deux plages ne sont pas dans le même arbre.
    pub fn range_compare_boundary_points(
        &self,
        id: usize,
        how: u32,
        source: usize,
    ) -> Result<Ordering, DomError> {
        if how > 3 {
            return Err(DomError::new(
                DomErrorKind::NotSupported,
                "comparaison inconnue : attendu une valeur de 0 à 3",
            ));
        }
        let (range, source) = (self.live_range(id)?, self.live_range(source)?);
        if self.tree_root(range.start.0) != self.tree_root(source.start.0) {
            return Err(DomError::new(
                DomErrorKind::WrongDocument,
                "les deux plages ne sont pas dans le même arbre",
            ));
        }
        let (ours, theirs) = match how {
            0 => (range.start, source.start),
            1 => (range.end, source.start),
            2 => (range.end, source.end),
            _ => (range.start, source.end),
        };
        Ok(self.boundary_position(ours, theirs))
    }

    /// Contrôle d'un point passé à `isPointInRange` ou `comparePoint`.
    fn check_point(&self, node: NodeId, offset: u32) -> Result<(), DomError> {
        if self.is_doctype_node(node) {
            return Err(invalid_node_type("un DOCTYPE n'est pas un point"));
        }
        if offset > self.node_length(node) {
            return Err(index_size());
        }
        Ok(())
    }

    /// `isPointInRange` : vrai si le point (`node`, `offset`) est dans la
    /// plage `id`, extrémités comprises.
    ///
    /// # Errors
    ///
    /// `InvalidNodeType` pour un DOCTYPE, `IndexSize` si `offset` dépasse la
    /// longueur de `node`.
    pub fn range_is_point_in(
        &self,
        id: usize,
        node: NodeId,
        offset: u32,
    ) -> Result<bool, DomError> {
        let range = self.live_range(id)?;
        if self.tree_root(node) != self.tree_root(range.start.0) {
            return Ok(false);
        }
        self.check_point(node, offset)?;
        let point = (node, offset);
        Ok(self.boundary_position(point, range.start) != Ordering::Less
            && self.boundary_position(point, range.end) != Ordering::Greater)
    }

    /// `comparePoint` : le point (`node`, `offset`) est avant la plage `id`,
    /// dedans ou après.
    ///
    /// # Errors
    ///
    /// `WrongDocument` si le point n'est pas dans l'arbre de la plage,
    /// `InvalidNodeType` pour un DOCTYPE, `IndexSize` si `offset` dépasse la
    /// longueur de `node`.
    pub fn range_compare_point(
        &self,
        id: usize,
        node: NodeId,
        offset: u32,
    ) -> Result<Ordering, DomError> {
        let range = self.live_range(id)?;
        if self.tree_root(node) != self.tree_root(range.start.0) {
            return Err(DomError::new(
                DomErrorKind::WrongDocument,
                "le point n'est pas dans l'arbre de la plage",
            ));
        }
        self.check_point(node, offset)?;
        let point = (node, offset);
        Ok(
            if self.boundary_position(point, range.start) == Ordering::Less {
                Ordering::Less
            } else if self.boundary_position(point, range.end) == Ordering::Greater {
                Ordering::Greater
            } else {
                Ordering::Equal
            },
        )
    }

    /// `intersectsNode` : vrai si la plage `id` touche `node`.
    #[must_use]
    pub fn range_intersects_node(&self, id: usize, node: NodeId) -> bool {
        let Some(range) = self.range(id) else {
            return false;
        };
        if self.tree_root(node) != self.tree_root(range.start.0) {
            return false;
        }
        let Some(parent) = self.node(node).parent else {
            return true;
        };
        let index = self.index_of(node);
        self.boundary_position((parent, index), range.end) == Ordering::Less
            && self.boundary_position((parent, index + 1), range.start) == Ordering::Greater
    }
}

// ---- Contenu ---------------------------------------------------------------------------

impl Document {
    /// Point où la plage se referme après une extraction ou une suppression.
    fn collapse_point(&self, start: Boundary, end: Boundary) -> Boundary {
        if self.contains(start.0, end.0) {
            return start;
        }
        let mut reference = start.0;
        while let Some(parent) = self.node(reference).parent {
            if self.contains(parent, end.0) {
                break;
            }
            reference = parent;
        }
        match self.node(reference).parent {
            Some(parent) => (parent, self.index_of(reference) + 1),
            None => start,
        }
    }

    /// Copie sans enfants de `node` dont les données sont `text`.
    fn data_copy(&mut self, node: NodeId, owner: NodeId, text: &str) -> NodeId {
        let copy = self.clone_subtree(node, false, owner);
        self.replace_data(copy, 0, u32::MAX, text);
        copy
    }

    /// « Extract » (ou « clone the contents » si `clone`) : le contenu de la
    /// plage `start`–`end` dans un fragment neuf. Avec `clone`, l'arbre n'est
    /// pas modifié.
    fn range_contents(
        &mut self,
        start: Boundary,
        end: Boundary,
        clone: bool,
        depth: usize,
    ) -> Result<NodeId, DomError> {
        let owner = self.document_of(start.0);
        let fragment = self.create_fragment();
        self.set_owner(fragment, owner);
        if start == end {
            return Ok(fragment);
        }
        if depth > MAX_DEPTH {
            return Err(DomError::hierarchy(
                "arbre trop profond pour cette opération",
            ));
        }
        let ((first_node, first_offset), (last_node, last_offset)) = (start, end);
        if first_node == last_node && self.has_data(first_node) {
            let count = last_offset.saturating_sub(first_offset);
            let text = self
                .substring_data(first_node, first_offset, count)
                .unwrap_or_default();
            let copy = self.data_copy(first_node, owner, &text);
            self.append_child(fragment, copy);
            if !clone {
                self.replace_data(first_node, first_offset, count, "");
            }
            return Ok(fragment);
        }
        let mut common = first_node;
        while !self.contains(common, last_node) {
            match self.node(common).parent {
                Some(parent) => common = parent,
                None => return Ok(fragment),
            }
        }
        let first_partial = if self.contains(first_node, last_node) {
            None
        } else {
            self.children(common)
                .find(|c| self.partially_contained(start, end, *c))
        };
        let last_partial = if self.contains(last_node, first_node) {
            None
        } else {
            self.children(common)
                .filter(|c| self.partially_contained(start, end, *c))
                .last()
        };
        let inner: Vec<NodeId> = self
            .children(common)
            .filter(|c| self.contained(start, end, *c))
            .collect();
        if inner.iter().any(|c| self.is_doctype_node(*c)) {
            return Err(DomError::hierarchy(
                "un DOCTYPE ne s'extrait pas d'un document",
            ));
        }
        match first_partial {
            Some(first) if self.has_data(first) => {
                let count = self.data_len(first_node).saturating_sub(first_offset);
                let text = self
                    .substring_data(first_node, first_offset, count)
                    .unwrap_or_default();
                let copy = self.data_copy(first_node, owner, &text);
                self.append_child(fragment, copy);
                if !clone {
                    self.replace_data(first_node, first_offset, count, "");
                }
            }
            Some(first) => {
                let copy = self.clone_subtree(first, false, owner);
                self.append_child(fragment, copy);
                let inner_end = (first, self.node_length(first));
                let sub = self.range_contents(start, inner_end, clone, depth + 1)?;
                self.append_child(copy, sub);
            }
            None => {}
        }
        for child in inner {
            let moved = if clone {
                self.clone_subtree(child, true, owner)
            } else {
                child
            };
            self.append_child(fragment, moved);
        }
        match last_partial {
            Some(last) if self.has_data(last) => {
                let text = self
                    .substring_data(last_node, 0, last_offset)
                    .unwrap_or_default();
                let copy = self.data_copy(last_node, owner, &text);
                self.append_child(fragment, copy);
                if !clone {
                    self.replace_data(last_node, 0, last_offset, "");
                }
            }
            Some(last) => {
                let copy = self.clone_subtree(last, false, owner);
                self.append_child(fragment, copy);
                let sub = self.range_contents((last, 0), end, clone, depth + 1)?;
                self.append_child(copy, sub);
            }
            None => {}
        }
        Ok(fragment)
    }

    /// `extractContents` : sort le contenu de la plage `id` de l'arbre, dans
    /// un fragment neuf, et referme la plage.
    ///
    /// # Errors
    ///
    /// `HierarchyRequest` si la plage contient un DOCTYPE.
    pub fn range_extract_contents(&mut self, id: usize) -> Result<NodeId, DomError> {
        let Some(range) = self.range(id) else {
            return Err(DomError::hierarchy("plage inconnue"));
        };
        let same_data = range.start.0 == range.end.0 && self.has_data(range.start.0);
        let point = self.collapse_point(range.start, range.end);
        let fragment = self.range_contents(range.start, range.end, false, 0)?;
        if range.start != range.end && !same_data {
            self.set_range(
                id,
                LiveRange {
                    start: point,
                    end: point,
                },
            );
        }
        Ok(fragment)
    }

    /// `cloneContents` : copie du contenu de la plage `id` dans un fragment
    /// neuf. L'arbre n'est pas modifié.
    ///
    /// # Errors
    ///
    /// `HierarchyRequest` si la plage contient un DOCTYPE.
    pub fn range_clone_contents(&mut self, id: usize) -> Result<NodeId, DomError> {
        let range = self.live_range(id)?;
        self.range_contents(range.start, range.end, true, 0)
    }

    /// Nœuds contenus dans la plage dont le parent ne l'est pas, dans l'ordre.
    fn outermost_contained(&self, start: Boundary, end: Boundary, node: NodeId) -> Vec<NodeId> {
        // Parcours itératif : seuls les ancêtres d'une extrémité sont explorés.
        let mut out = Vec::new();
        let mut pending = vec![node];
        while let Some(current) = pending.pop() {
            let children: Vec<NodeId> = self.children(current).collect();
            for child in children.into_iter().rev() {
                if self.contained(start, end, child) {
                    out.push(child);
                } else if self.contains(child, start.0) || self.contains(child, end.0) {
                    pending.push(child);
                }
            }
        }
        out
    }

    /// `deleteContents` : retire de l'arbre le contenu de la plage `id` et
    /// referme la plage.
    pub fn range_delete_contents(&mut self, id: usize) {
        let Some(range) = self.range(id) else { return };
        if range.start == range.end {
            return;
        }
        let ((first_node, first_offset), (last_node, last_offset)) = (range.start, range.end);
        if first_node == last_node && self.has_data(first_node) {
            let count = last_offset.saturating_sub(first_offset);
            self.replace_data(first_node, first_offset, count, "");
            return;
        }
        let mut common = first_node;
        while !self.contains(common, last_node) {
            match self.node(common).parent {
                Some(parent) => common = parent,
                None => return,
            }
        }
        let doomed = self.outermost_contained(range.start, range.end, common);
        let point = self.collapse_point(range.start, range.end);
        if self.has_data(first_node) {
            let count = self.data_len(first_node).saturating_sub(first_offset);
            self.replace_data(first_node, first_offset, count, "");
        }
        for node in doomed {
            self.detach(node);
        }
        if self.has_data(last_node) {
            self.replace_data(last_node, 0, last_offset, "");
        }
        self.set_range(
            id,
            LiveRange {
                start: point,
                end: point,
            },
        );
    }

    /// `insertNode` : place `node` au début de la plage `id`, en coupant le
    /// texte s'il le faut.
    ///
    /// # Errors
    ///
    /// `HierarchyRequest` si rien ne s'insère à cet endroit, ou le refus de
    /// [`Document::ensure_pre_insertion_validity`].
    pub fn range_insert_node(&mut self, id: usize, node: NodeId) -> Result<(), DomError> {
        let Some(range) = self.range(id) else {
            return Ok(());
        };
        let (start_node, start_offset) = range.start;
        let text_start = self.is_text_node(start_node);
        let refused = matches!(
            self.node(start_node).data,
            NodeData::ProcessingInstruction { .. } | NodeData::Comment(_)
        ) || (text_start && self.node(start_node).parent.is_none())
            || start_node == node;
        if refused {
            return Err(DomError::hierarchy(
                "rien ne s'insère à cet endroit de la plage",
            ));
        }
        let mut reference = if text_start {
            Some(start_node)
        } else {
            self.child_at(start_node, start_offset)
        };
        let parent = match reference {
            Some(reference) => self.node(reference).parent.unwrap_or(start_node),
            None => start_node,
        };
        self.ensure_pre_insertion_validity(node, parent, reference, false)?;
        if text_start {
            reference = self.split_text(start_node, start_offset);
        }
        if reference == Some(node) {
            reference = self.node(node).next_sibling;
        }
        self.detach(node);
        let mut new_offset = match reference {
            Some(reference) => self.index_of(reference),
            None => self.node_length(parent),
        };
        new_offset += if matches!(self.node(node).data, NodeData::Fragment) {
            self.node_length(node)
        } else {
            1
        };
        self.insert(node, parent, reference);
        if let Some(mut now) = self.range(id)
            && now.start == now.end
        {
            now.end = (parent, new_offset);
            self.set_range(id, now);
        }
        Ok(())
    }

    /// `surroundContents` : le contenu de la plage `id` passe dans
    /// `new_parent`, qui prend sa place dans l'arbre.
    ///
    /// # Errors
    ///
    /// `InvalidState` si la plage coupe un nœud qui n'est pas un texte,
    /// `InvalidNodeType` si `new_parent` ne peut pas entourer un contenu, ou
    /// le refus de l'extraction ou de l'insertion.
    pub fn range_surround_contents(
        &mut self,
        id: usize,
        new_parent: NodeId,
    ) -> Result<(), DomError> {
        let range = self.live_range(id)?;
        // Un nœud partiellement contenu qui n'est pas un texte interdit l'opération.
        let (start, end) = (range.start.0, range.end.0);
        let lopsided = |from: NodeId, other: NodeId| {
            std::iter::once(from)
                .chain(self.ancestors(from))
                .any(|n| !self.contains(n, other) && !self.is_text_node(n))
        };
        if lopsided(start, end) || lopsided(end, start) {
            return Err(DomError::new(
                DomErrorKind::InvalidState,
                "la plage coupe un nœud qui n'est pas un texte",
            ));
        }
        if matches!(
            self.node(new_parent).data,
            NodeData::Document | NodeData::Doctype { .. } | NodeData::Fragment
        ) {
            return Err(invalid_node_type("ce nœud ne peut pas entourer un contenu"));
        }
        let fragment = self.range_extract_contents(id)?;
        if self.node(new_parent).first_child.is_some() {
            self.replace_all(None, new_parent);
        }
        self.range_insert_node(id, new_parent)?;
        self.ensure_pre_insertion_validity(fragment, new_parent, None, false)?;
        self.insert(fragment, new_parent, None);
        self.range_select_node(id, new_parent)
    }

    /// Texte de la plage `id` (`Range.toString()`) : les données des nœuds
    /// de texte qu'elle contient, coupées aux extrémités.
    #[must_use]
    pub fn range_text(&self, id: usize) -> String {
        let Some(range) = self.range(id) else {
            return String::new();
        };
        let ((first_node, first_offset), (last_node, last_offset)) = (range.start, range.end);
        if first_node == last_node && self.is_text_node(first_node) {
            let count = last_offset.saturating_sub(first_offset);
            return self
                .substring_data(first_node, first_offset, count)
                .unwrap_or_default();
        }
        let mut out = String::new();
        if self.is_text_node(first_node) {
            out.push_str(
                &self
                    .substring_data(first_node, first_offset, u32::MAX)
                    .unwrap_or_default(),
            );
        }
        let top = self.tree_root(first_node);
        for node in self.descendants(top) {
            if self.is_text_node(node)
                && self.contained(range.start, range.end, node)
                && let Some(text) = self.character_data(node)
            {
                out.push_str(text);
            }
        }
        if self.is_text_node(last_node) {
            out.push_str(
                &self
                    .substring_data(last_node, 0, last_offset)
                    .unwrap_or_default(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Namespace;

    /// `<p>abc<b>def</b>ghi</p>` sous la racine : (document, p, abc, b, def, ghi).
    fn sample() -> (Document, NodeId, NodeId, NodeId, NodeId, NodeId) {
        let mut doc = Document::new();
        let root = doc.root();
        let p = doc.create_element("p", Namespace::Html, Vec::new());
        let b = doc.create_element("b", Namespace::Html, Vec::new());
        let abc = doc.create_text("abc");
        let def = doc.create_text("def");
        let ghi = doc.create_text("ghi");
        doc.append_child(root, p);
        doc.append_child(p, abc);
        doc.append_child(p, b);
        doc.append_child(b, def);
        doc.append_child(p, ghi);
        (doc, p, abc, b, def, ghi)
    }

    fn range(doc: &mut Document, start: Boundary, end: Boundary) -> usize {
        doc.add_range(start, end).expect("plage créée")
    }

    fn kind<T>(result: Result<T, DomError>) -> Option<DomErrorKind> {
        result.err().map(|e| e.kind)
    }

    #[test]
    fn boundaries_stay_ordered() {
        let (mut doc, p, abc, _, def, ghi) = sample();
        let id = range(&mut doc, (abc, 1), (def, 2));
        assert_eq!(doc.range_common_ancestor(id), Some(p));
        // Un début placé après la fin emporte la fin.
        assert_eq!(
            doc.range_set_boundary(id, ghi, 1, BoundaryEdge::Start),
            Ok(())
        );
        assert_eq!(
            doc.range(id),
            Some(LiveRange {
                start: (ghi, 1),
                end: (ghi, 1)
            })
        );
        assert_eq!(
            kind(doc.range_set_boundary(id, ghi, 4, BoundaryEdge::End)),
            Some(DomErrorKind::IndexSize)
        );
        let doctype = doc.create_doctype("html", "", "");
        assert_eq!(
            kind(doc.range_set_boundary(id, doctype, 0, BoundaryEdge::End)),
            Some(DomErrorKind::InvalidNodeType)
        );
        // Un nœud sans parent n'a pas d'« avant ».
        let stray = doc.create_text("x");
        assert_eq!(
            kind(doc.range_set_beside(id, stray, BoundaryEdge::Start, false)),
            Some(DomErrorKind::InvalidNodeType)
        );
    }

    #[test]
    fn points_compare_in_tree_order() {
        let (mut doc, p, abc, b, def, ghi) = sample();
        let id = range(&mut doc, (abc, 1), (def, 2));
        assert_eq!(doc.range_compare_point(id, abc, 0), Ok(Ordering::Less));
        assert_eq!(doc.range_compare_point(id, p, 1), Ok(Ordering::Equal));
        assert_eq!(doc.range_compare_point(id, ghi, 0), Ok(Ordering::Greater));
        assert_eq!(doc.range_is_point_in(id, def, 2), Ok(true));
        assert_eq!(doc.range_is_point_in(id, def, 3), Ok(false));
        assert!(doc.range_intersects_node(id, b));
        assert!(!doc.range_intersects_node(id, ghi));
        // Hors de l'arbre de la plage.
        let stray = doc.create_text("x");
        assert_eq!(doc.range_is_point_in(id, stray, 0), Ok(false));
        assert_eq!(
            kind(doc.range_compare_point(id, stray, 0)),
            Some(DomErrorKind::WrongDocument)
        );
        let other = range(&mut doc, (p, 0), (p, 3));
        assert_eq!(
            doc.range_compare_boundary_points(id, 0, other),
            Ok(Ordering::Greater)
        );
        assert_eq!(
            doc.range_compare_boundary_points(id, 2, other),
            Ok(Ordering::Less)
        );
        assert_eq!(
            kind(doc.range_compare_boundary_points(id, 4, other)),
            Some(DomErrorKind::NotSupported)
        );
    }

    #[test]
    fn text_clone_and_extract_across_nodes() {
        let (mut doc, p, abc, b, def, ghi) = sample();
        let id = range(&mut doc, (abc, 1), (ghi, 1));
        assert_eq!(doc.range_text(id), "bcdefg");
        // La copie ne touche pas l'arbre.
        let copy = doc.range_clone_contents(id).expect("copie");
        assert_eq!(doc.text_content(copy), "bcdefg");
        assert_eq!(doc.text_content(p), "abcdefghi");
        // L'extraction emporte `<b>` entier et coupe les deux textes.
        let fragment = doc.range_extract_contents(id).expect("extraction");
        assert_eq!(doc.text_content(fragment), "bcdefg");
        assert_eq!(doc.node(b).parent, Some(fragment));
        assert_eq!(doc.children(p).collect::<Vec<_>>(), vec![abc, ghi]);
        assert_eq!(doc.text_content(p), "ahi");
        assert_eq!(
            doc.range(id),
            Some(LiveRange {
                start: (p, 1),
                end: (p, 1)
            })
        );
        let _ = def;
    }

    #[test]
    fn delete_collapses_the_range() {
        let (mut doc, p, abc, _, _, ghi) = sample();
        let id = range(&mut doc, (abc, 2), (ghi, 2));
        doc.range_delete_contents(id);
        assert_eq!(doc.text_content(p), "abi");
        assert_eq!(doc.children(p).collect::<Vec<_>>(), vec![abc, ghi]);
        let now = doc.range(id).expect("plage");
        assert_eq!(now.start, now.end);
    }

    #[test]
    fn insert_splits_text() {
        let (mut doc, p, abc, b, _, ghi) = sample();
        let id = range(&mut doc, (abc, 1), (abc, 1));
        let i = doc.create_element("i", Namespace::Html, Vec::new());
        assert_eq!(doc.range_insert_node(id, i), Ok(()));
        let children: Vec<NodeId> = doc.children(p).collect();
        assert_eq!(children.len(), 5);
        assert_eq!(children[0], abc);
        assert_eq!(children[1], i);
        assert_eq!(&children[3..], &[b, ghi]);
        assert_eq!(doc.character_data(abc), Some("a"));
        assert_eq!(doc.character_data(children[2]), Some("bc"));
        // La plage, vide avant, entoure maintenant le nœud inséré.
        assert_eq!(
            doc.range(id),
            Some(LiveRange {
                start: (abc, 1),
                end: (p, 2)
            })
        );
        // Dans un commentaire, rien ne s'insère.
        let comment = doc.create_comment("c");
        doc.append_child(p, comment);
        let inside = range(&mut doc, (comment, 0), (comment, 0));
        let u = doc.create_element("u", Namespace::Html, Vec::new());
        assert_eq!(
            kind(doc.range_insert_node(inside, u)),
            Some(DomErrorKind::HierarchyRequest)
        );
    }

    #[test]
    fn surround_wraps_or_refuses() {
        let (mut doc, p, abc, b, def, _) = sample();
        // La plage coupe `<b>` : refus, arbre intact.
        let cut = range(&mut doc, (abc, 1), (def, 1));
        let span = doc.create_element("span", Namespace::Html, Vec::new());
        assert_eq!(
            kind(doc.range_surround_contents(cut, span)),
            Some(DomErrorKind::InvalidState)
        );
        assert_eq!(doc.text_content(p), "abcdefghi");
        // Une plage qui entoure `<b>` entier : `<b>` passe dans `<span>`.
        let whole = range(&mut doc, (p, 1), (p, 2));
        assert_eq!(doc.range_surround_contents(whole, span), Ok(()));
        assert_eq!(doc.node(b).parent, Some(span));
        assert_eq!(doc.node(span).parent, Some(p));
        assert_eq!(doc.text_content(p), "abcdefghi");
        assert_eq!(
            doc.range(whole),
            Some(LiveRange {
                start: (p, 1),
                end: (p, 2)
            })
        );
        // Un document n'entoure rien.
        let root = doc.root();
        assert_eq!(
            kind(doc.range_surround_contents(whole, root)),
            Some(DomErrorKind::InvalidNodeType)
        );
    }
}
