//! Mise en page des tableaux (CSS 2 §17, CSS Tables 3 en version simplifiée).
//!
//! Le tableau est d'abord *planifié* — structure, grille des cellules,
//! largeur des colonnes — au moment où sa boîte calcule sa largeur, puis mis
//! en page : cellules, hauteur des rangées, alignement vertical.
//!
//! LIMITES CONNUES : la légende est placée dans la boîte du tableau et non
//! dans une boîte englobante ; de `<col>` et `<colgroup>` seules la largeur et
//! l'étendue (`span`) comptent, pas le fond, les bordures ni `visibility` ; les
//! bordures fusionnées (`border-collapse: collapse`) sont approchées en
//! retirant la bordure en double de chaque arête, sans arbitrage de style ni
//! de largeur ; seul `vertical-align: baseline` aligne sur la ligne de base de
//! la rangée (`sub`, `super` et les longueurs valent un alignement en haut) ;
//! un pourcentage porté par une cellule fusionnée est ignoré ; une boîte hors
//! flux placée entre deux cellules a pour position statique le début de la
//! rangée.

use std::ops::Range;
use std::sync::Arc;

use brookite::{BorderStyle, ComputedStyle, Display, Edges, Float, Size, VerticalAlign};
use rutilium_dom::NodeId;

use crate::{
    BoxFragment, Engine, Fragment, OutOfFlow, Rect, Space, Width, edges_px, fitting, px,
    relative_offset,
};

/// Nombre maximal de colonnes d'un tableau.
const MAX_COLUMNS: usize = 1000;

/// Rangée telle qu'elle apparaît dans le document.
#[derive(Default)]
pub(crate) struct RowSource {
    /// Élément de la rangée ; `None` pour une rangée anonyme.
    pub(crate) node: Option<NodeId>,
    /// Ses cellules, dans l'ordre du document.
    pub(crate) cells: Vec<CellSource>,
    /// Boxes out of flow between the cells, which take no column.
    pub(crate) out_of_flow: Vec<NodeId>,
}

/// What a cell holds.
#[derive(Clone)]
pub(crate) enum CellSource {
    /// The content of a cell of the document.
    Cell(NodeId),
    /// Neighbours that are not cells, in an anonymous one (CSS 2 §17.2.1).
    Loose(Vec<NodeId>),
}

impl CellSource {
    /// First node of the cell, which names it.
    fn key(&self) -> Option<NodeId> {
        match self {
            Self::Cell(node) => Some(*node),
            Self::Loose(nodes) => nodes.first().copied(),
        }
    }
}

/// Groupe de rangées tel qu'il apparaît dans le document.
pub(crate) struct GroupSource {
    /// Élément du groupe ; `None` pour un groupe anonyme.
    pub(crate) node: Option<NodeId>,
    /// Ses rangées.
    pub(crate) rows: Vec<RowSource>,
}

/// Contenu d'un tableau : légendes et groupes de rangées, en-tête en premier
/// et pied en dernier.
pub(crate) struct TableSource {
    /// Légendes, dans l'ordre du document.
    pub(crate) captions: Vec<NodeId>,
    /// Groupes de rangées, dans l'ordre d'affichage.
    pub(crate) groups: Vec<GroupSource>,
}

struct Cell {
    source: CellSource,
    style: Arc<ComputedStyle>,
    row: usize,
    col: usize,
    row_span: usize,
    col_span: usize,
}

struct Row {
    node: Option<NodeId>,
    out_of_flow: Vec<NodeId>,
    style: Option<Arc<ComputedStyle>>,
}

struct Group {
    node: Option<NodeId>,
    style: Option<Arc<ComputedStyle>>,
    rows: Range<usize>,
}

/// Tableau planifié : sa grille et la largeur de ses colonnes.
pub(crate) struct TablePlan {
    captions: Vec<NodeId>,
    groups: Vec<Group>,
    rows: Vec<Row>,
    cells: Vec<Cell>,
    columns: Vec<f32>,
    /// Espacement horizontal et vertical entre cellules.
    spacing: (f32, f32),
    collapse: bool,
}

/// Largeurs de contenu des colonnes d'un tableau en disposition automatique.
struct ColumnSizes {
    min: Vec<f32>,
    max: Vec<f32>,
    /// Pourcentage demandé ; 0 : aucun.
    percent: Vec<f32>,
    /// Vrai si une cellule de la colonne impose une largeur en pixels.
    fixed: Vec<bool>,
}

impl ColumnSizes {
    /// Width of a table that has all the room that it wants, with `gaps`
    /// between its columns: a column in percentage widens the table until its
    /// content holds in the share that it asks for.
    fn natural_width(&self, gaps: f32) -> f32 {
        let mut natural = self.max.iter().sum::<f32>() + gaps;
        let mut percent_sum = 0.0_f32;
        let mut rest = 0.0_f32;
        for (max, percent) in self.max.iter().zip(&self.percent) {
            if *percent > 0.0 {
                percent_sum += percent;
                natural = natural.max(max * 100.0 / percent + gaps);
            } else {
                rest += max;
            }
        }
        if percent_sum > 0.0 && rest > 0.0 {
            natural = natural.max(if percent_sum < 100.0 {
                rest * 100.0 / (100.0 - percent_sum) + gaps
            } else {
                f32::INFINITY
            });
        }
        natural
    }
}

/// Ordonnée de la ligne de base de la première ligne de texte de `fragments`.
fn first_baseline(fragments: &[Fragment]) -> Option<f32> {
    fragments.iter().find_map(|fragment| match fragment {
        Fragment::Text(t) if t.hint => None,
        Fragment::Text(t) => t
            .layout
            .lines()
            .next()
            .map(|line| t.y + line.metrics().baseline),
        Fragment::Box(b) => first_baseline(&b.children),
    })
}

/// Répartit `extra` sur `values`, au prorata de `weights` (à parts égales si
/// tous les poids sont nuls).
fn spread(values: &mut [f32], extra: f32, weights: &[f32]) {
    let total: f32 = weights.iter().sum();
    #[expect(
        clippy::cast_precision_loss,
        reason = "nombre de colonnes borné par MAX_COLUMNS"
    )]
    let count = values.len().max(1) as f32;
    for (value, weight) in values.iter_mut().zip(weights) {
        *value += if total > 0.0 {
            extra * weight / total
        } else {
            extra / count
        };
    }
}

/// Nombre converti en flottant ; les grandeurs en jeu (colonnes, rangées)
/// restent très en deçà de 2^24.
#[expect(
    clippy::cast_precision_loss,
    reason = "nombre de colonnes ou de rangées petit devant 2^24"
)]
fn float(count: usize) -> f32 {
    count as f32
}

/// Largeur de boîte de bordure d'une largeur spécifiée `value`.
fn outer_width(style: &ComputedStyle, value: f32, extras: f32) -> f32 {
    if style.border_box {
        value.max(extras)
    } else {
        value + extras
    }
}

/// Marges intérieures et bordures horizontales d'une cellule ; un
/// pourcentage de marge intérieure compte pour zéro tant que la colonne
/// n'est pas dimensionnée.
fn horizontal_extras(style: &ComputedStyle) -> f32 {
    let pad = edges_px(style.padding, 0.0);
    let bw = style.border_widths();
    pad.left + pad.right + bw.left + bw.right
}

/// Copie de `style` sans les bordures des côtés marqués dans `drop`
/// (haut, droite, bas, gauche) ; le style d'origine s'il n'y a rien à ôter.
fn without_borders(style: &Arc<ComputedStyle>, drop: [bool; 4]) -> Arc<ComputedStyle> {
    let bw = style.border_widths();
    let present = [bw.top, bw.right, bw.bottom, bw.left];
    if !drop.iter().zip(present).any(|(d, w)| *d && w > 0.0) {
        return Arc::clone(style);
    }
    let mut copy = ComputedStyle::clone(style);
    if drop[0] {
        copy.border_style.top = BorderStyle::None;
    }
    if drop[1] {
        copy.border_style.right = BorderStyle::None;
    }
    if drop[2] {
        copy.border_style.bottom = BorderStyle::None;
    }
    if drop[3] {
        copy.border_style.left = BorderStyle::None;
    }
    Arc::new(copy)
}

/// Déplace une boîte et son contenu.
fn shift(fragment: &mut BoxFragment, dx: f32, dy: f32) {
    fragment.border_box.x += dx;
    fragment.border_box.y += dy;
    for child in Arc::make_mut(&mut fragment.children) {
        child.translate(dx, dy);
    }
}

/// Largeur des colonnes d'un tableau automatique de largeur de grille
/// `target` (espacements exclus), d'après CSS 2 §17.5.2.2.
fn distribute(sizes: &ColumnSizes, target: f32) -> Vec<f32> {
    let count = sizes.min.len();
    let mut percent_left = 100.0_f32;
    let mut widths: Vec<f32> = (0..count)
        .map(|i| {
            if sizes.percent[i] > 0.0 {
                let share = sizes.percent[i].min(percent_left);
                percent_left -= share;
                (target * share / 100.0).max(sizes.min[i])
            } else {
                sizes.max[i]
            }
        })
        .collect();
    let total: f32 = widths.iter().sum();
    let is_auto = |i: usize| sizes.percent[i] <= 0.0 && !sizes.fixed[i];
    let is_fixed = |i: usize| sizes.percent[i] <= 0.0 && sizes.fixed[i];
    let is_percent = |i: usize| sizes.percent[i] > 0.0;
    if total < target {
        // La place en trop va aux colonnes automatiques, à défaut aux
        // colonnes de largeur imposée, à défaut aux colonnes en pourcentage.
        let extra = target - total;
        let pick: Vec<usize> = [
            (0..count).filter(|i| is_auto(*i)).collect::<Vec<_>>(),
            (0..count).filter(|i| is_fixed(*i)).collect(),
            (0..count).filter(|i| is_percent(*i)).collect(),
        ]
        .into_iter()
        .find(|group| !group.is_empty())
        .unwrap_or_default();
        let weights: Vec<f32> = pick
            .iter()
            .map(|i| {
                if is_percent(*i) {
                    sizes.percent[*i]
                } else {
                    sizes.max[*i]
                }
            })
            .collect();
        let mut grown: Vec<f32> = pick.iter().map(|i| widths[*i]).collect();
        spread(&mut grown, extra, &weights);
        for (i, value) in pick.into_iter().zip(grown) {
            widths[i] = value;
        }
    } else if total > target {
        // La place manquante est prise aux colonnes automatiques d'abord,
        // sans descendre sous leur largeur minimale.
        let mut over = total - target;
        let groups: [&dyn Fn(usize) -> bool; 3] = [&is_auto, &is_fixed, &is_percent];
        for belongs in groups {
            if over <= 0.0 {
                break;
            }
            let slack: f32 = (0..count)
                .filter(|i| belongs(*i))
                .map(|i| (widths[i] - sizes.min[i]).max(0.0))
                .sum();
            if slack <= 0.0 {
                continue;
            }
            let take = over.min(slack);
            for i in (0..count).filter(|i| belongs(*i)) {
                let own = (widths[i] - sizes.min[i]).max(0.0);
                widths[i] -= take * own / slack;
            }
            over -= take;
        }
    }
    widths
}

/// Whether a box of this kind only stands in a table.
fn is_table_part(display: Display) -> bool {
    matches!(
        display,
        Display::TableRowGroup | Display::TableRow | Display::TableCell | Display::TableCaption
    )
}

impl Engine<'_> {
    /// Children of `node` that have a box, text included.
    fn table_boxes(&self, node: NodeId, depth: usize) -> Vec<NodeId> {
        let mut all = Vec::new();
        self.flow_children(node, &mut all, depth);
        all
    }

    /// Row of the element `node`, or anonymous, made of the boxes `children`:
    /// what lies between two cells goes in an anonymous one.
    fn table_row_of(&self, node: Option<NodeId>, children: Vec<NodeId>) -> RowSource {
        let mut row = RowSource {
            node,
            ..RowSource::default()
        };
        let mut loose = Vec::new();
        for child in children {
            if self.display_of(child) == Display::TableCell {
                self.flush_loose(&mut loose, &mut row);
                row.cells.push(CellSource::Cell(child));
            } else {
                loose.push(child);
            }
        }
        self.flush_loose(&mut loose, &mut row);
        row
    }

    /// Puts `loose` in an anonymous cell of `row`, unless there is nothing
    /// in flow in it but spaces.
    fn flush_loose(&self, loose: &mut Vec<NodeId>, row: &mut RowSource) {
        let nodes = std::mem::take(loose);
        let out = |node: &NodeId| self.style(*node).is_some_and(|s| s.is_out_of_flow());
        if nodes.iter().any(|node| !out(node) && !self.is_blank(*node)) {
            row.cells.push(CellSource::Loose(nodes));
        } else {
            row.out_of_flow.extend(nodes.into_iter().filter(out));
        }
    }

    /// True for a text made of spaces only.
    fn is_blank(&self, node: NodeId) -> bool {
        self.doc
            .text(node)
            .is_some_and(|text| text.chars().all(|c| c.is_ascii_whitespace()))
    }

    /// Adds to `rows` the anonymous row of the boxes `loose`, if it holds
    /// something.
    fn flush_row(&self, loose: &mut Vec<NodeId>, rows: &mut Vec<RowSource>) {
        let row = self.table_row_of(None, std::mem::take(loose));
        match rows.last_mut() {
            // No row for boxes that take no place.
            Some(last) if row.cells.is_empty() => last.out_of_flow.extend(row.out_of_flow),
            None if row.cells.is_empty() && row.out_of_flow.is_empty() => {}
            _ => rows.push(row),
        }
    }

    /// `display` of `node` in a table: what floats or is out of flow is not
    /// a part of it, nor is a `<fieldset>` (HTML §15.3.13).
    fn display_of(&self, node: NodeId) -> Display {
        self.style(node).map_or(Display::None, |s| {
            let fieldset = || {
                self.doc
                    .element(node)
                    .is_some_and(|e| e.is_html("fieldset"))
            };
            let outside = s.float != Float::None || s.is_out_of_flow();
            if is_table_part(s.display) && (outside || fieldset()) {
                Display::Block
            } else {
                s.display
            }
        })
    }

    /// Whether `node` is a part of a table: a cell, a row, a group of them or
    /// a caption.
    pub(crate) fn is_table_part(&self, node: NodeId) -> bool {
        is_table_part(self.display_of(node))
    }

    /// Whether the percentages of the columns of the table of `node` do not
    /// widen it: in the cell of a table or in an item of a flex or grid
    /// container, of automatic width, they would widen the container.
    fn ignores_percentages(&self, node: NodeId) -> bool {
        let mut node = node;
        for _ in 0..crate::MAX_DEPTH {
            let Some(parent) = self.doc.flat_parent(node) else {
                return false;
            };
            let Some(style) = self.style(parent) else {
                return false;
            };
            if style.flex_container || style.grid_container {
                return true;
            }
            if style.width != Size::Auto || style.is_out_of_flow() {
                return false;
            }
            if self.display_of(parent) == Display::TableCell {
                return true;
            }
            node = parent;
        }
        false
    }

    /// Rangée faite des enfants de `node`.
    pub(crate) fn table_row_source(&self, node: NodeId, depth: usize) -> RowSource {
        self.table_row_of(Some(node), self.table_boxes(node, depth))
    }

    /// Rangées d'un groupe ; les cellules orphelines forment des rangées
    /// anonymes.
    fn table_rows_of(&self, group: NodeId, depth: usize) -> Vec<RowSource> {
        let mut rows = Vec::new();
        let mut loose = Vec::new();
        for child in self.table_boxes(group, depth) {
            if self.display_of(child) == Display::TableRow {
                self.flush_row(&mut loose, &mut rows);
                rows.push(self.table_row_source(child, depth + 1));
            } else {
                loose.push(child);
            }
        }
        self.flush_row(&mut loose, &mut rows);
        rows
    }

    /// Structure du tableau `node` : légendes, puis groupes de rangées avec
    /// l'en-tête (`<thead>`) en premier et le pied (`<tfoot>`) en dernier.
    fn table_source(&self, node: NodeId, depth: usize) -> TableSource {
        self.table_source_of(self.table_boxes(node, depth), depth)
    }

    /// Structure of the table made of the boxes `children`.
    fn table_source_of(&self, children: Vec<NodeId>, depth: usize) -> TableSource {
        fn flush_rows(rows: &mut Vec<RowSource>, groups: &mut Vec<GroupSource>) {
            if !rows.is_empty() {
                groups.push(GroupSource {
                    node: None,
                    rows: std::mem::take(rows),
                });
            }
        }
        let mut captions = Vec::new();
        let mut header = None;
        let mut footer = None;
        let mut bodies = Vec::new();
        let mut loose_rows = Vec::new();
        let mut loose_cells = Vec::new();
        for child in children {
            match self.display_of(child) {
                Display::TableCaption => captions.push(child),
                Display::TableRowGroup => {
                    self.flush_row(&mut loose_cells, &mut loose_rows);
                    flush_rows(&mut loose_rows, &mut bodies);
                    let group = GroupSource {
                        node: Some(child),
                        rows: self.table_rows_of(child, depth + 1),
                    };
                    let name = self.doc.element(child).map(|e| e.name.as_str());
                    match name {
                        Some("thead") if header.is_none() => header = Some(group),
                        Some("tfoot") if footer.is_none() => footer = Some(group),
                        _ => bodies.push(group),
                    }
                }
                Display::TableRow => {
                    self.flush_row(&mut loose_cells, &mut loose_rows);
                    loose_rows.push(self.table_row_source(child, depth + 1));
                }
                _ => loose_cells.push(child),
            }
        }
        self.flush_row(&mut loose_cells, &mut loose_rows);
        flush_rows(&mut loose_rows, &mut bodies);
        let groups = header.into_iter().chain(bodies).chain(footer).collect();
        TableSource { captions, groups }
    }

    /// Largeur demandée pour chaque colonne par les éléments `<col>` et
    /// `<colgroup>` du tableau `node`, dans l'ordre des colonnes ; `Auto`
    /// pour une colonne déclarée sans largeur.
    fn table_column_widths(&self, node: NodeId) -> Vec<Size> {
        let width_of = |element: NodeId| self.style(element).map_or(Size::Auto, |s| s.width);
        let named = |element: NodeId, name: &str| {
            self.doc.element(element).is_some_and(|e| e.is_html(name))
        };
        let mut widths: Vec<Size> = Vec::new();
        let declare = |element: NodeId, width: Size, widths: &mut Vec<Size>| {
            let span = self
                .span_attribute(element, "span")
                .clamp(1, MAX_COLUMNS.saturating_sub(widths.len()).max(1));
            if widths.len() + span <= MAX_COLUMNS {
                widths.extend(std::iter::repeat_n(width, span));
            }
        };
        for child in self.doc.children(node) {
            if named(child, "col") {
                declare(child, width_of(child), &mut widths);
            } else if named(child, "colgroup") {
                let columns: Vec<NodeId> = self
                    .doc
                    .children(child)
                    .filter(|c| named(*c, "col"))
                    .collect();
                if columns.is_empty() {
                    declare(child, width_of(child), &mut widths);
                }
                // Une colonne sans largeur prend celle de son groupe.
                let group = width_of(child);
                for column in columns {
                    let width = match width_of(column) {
                        Size::Auto => group,
                        own => own,
                    };
                    declare(column, width, &mut widths);
                }
            }
        }
        widths
    }

    /// Valeur de l'attribut `colspan` ou `rowspan` de `node` ; 1 à défaut.
    fn span_attribute(&self, node: NodeId, name: &str) -> usize {
        self.doc
            .element(node)
            .and_then(|e| e.attr(name))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(1)
    }

    /// Largeurs de contenu minimale et maximale d'une cellule, sans ses
    /// marges intérieures ni ses bordures. Le résultat ne dépend pas de la
    /// place disponible : il est gardé d'une passe à l'autre, ce qui évite
    /// de mesurer un tableau imbriqué à chaque niveau.
    fn table_cell_content(
        &mut self,
        source: &CellSource,
        table: NodeId,
        style: &Arc<ComputedStyle>,
        depth: usize,
    ) -> (f32, f32) {
        let Some(key) = source.key() else {
            return (0.0, 0.0);
        };
        if let Some(sizes) = self.cell_sizes.get(&key) {
            return *sizes;
        }
        let unbounded = 1.0e6;
        let waiting = self.out_of_flow.len();
        let outer_floats = std::mem::take(&mut self.floats);
        let (children, node) = match source {
            CellSource::Cell(node) => {
                let (children, _) =
                    self.layout_children(*node, style, 0.0, 0.0, unbounded, None, depth + 1);
                (children, Some(*node))
            }
            CellSource::Loose(nodes) => {
                let nodes = nodes.clone();
                // An anonymous cell has no margins above it.
                self.strut = crate::margins::Strut::default();
                let (children, _) =
                    self.layout_flow(table, style, nodes, 0.0, 0.0, unbounded, None, depth + 1);
                (children, None)
            }
        };
        self.floats = outer_floats;
        self.out_of_flow.truncate(waiting);
        let max = fitting(self.max_content_of(style, &children, unbounded));
        let min = self.min_content_of(node, style, &children).min(max);
        self.cell_sizes.insert(key, (min, max));
        (min, max)
    }

    /// Planifie le tableau porté par l'élément `node` ; voir
    /// [`Engine::plan_table`].
    #[inline(never)]
    pub(crate) fn plan_table_box(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        wanted: Option<f32>,
        available: f32,
        floor: f32,
        depth: usize,
    ) -> f32 {
        let source = self.table_source(node, depth);
        self.plan_table(node, style, source, wanted, available, floor, depth)
    }

    /// Planifie un tableau : place les cellules sur la grille et dimensionne
    /// les colonnes. `wanted` est la largeur de contenu imposée, s'il y en a
    /// une ; sinon le tableau s'ajuste à son contenu dans la limite de
    /// `available`, sans descendre sous `floor`. Renvoie la largeur de
    /// contenu retenue ; le plan attend [`Engine::layout_table`].
    #[expect(
        clippy::too_many_arguments,
        reason = "contraintes de largeur explicites"
    )]
    pub(crate) fn plan_table(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        source: TableSource,
        wanted: Option<f32>,
        available: f32,
        floor: f32,
        depth: usize,
    ) -> f32 {
        let TableSource { captions, groups } = source;
        // Une légende de largeur imposée élargit le tableau au besoin.
        let floor = captions
            .iter()
            .filter_map(|c| self.style(*c))
            .filter_map(|s| match s.width {
                Size::Px(v) => Some(
                    outer_width(s, v, horizontal_extras(s))
                        + px(s.margin.left, 0.0)
                        + px(s.margin.right, 0.0),
                ),
                _ => None,
            })
            .fold(floor, f32::max);
        // Grille : `owner[rangée][colonne]` est la cellule qui occupe la case.
        let mut owner: Vec<Vec<Option<usize>>> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut cells: Vec<Cell> = Vec::new();
        let mut placed_groups: Vec<Group> = Vec::new();
        for group in groups {
            let start = rows.len();
            let end = start + group.rows.len();
            owner.resize_with(end, Vec::new);
            for (offset, row) in group.rows.into_iter().enumerate() {
                let r = start + offset;
                rows.push(Row {
                    node: row.node,
                    out_of_flow: row.out_of_flow,
                    style: row.node.and_then(|n| self.style(n).cloned()),
                });
                let mut col = 0;
                let mut anonymous = None;
                for cell in row.cells {
                    let cell_style = match &cell {
                        CellSource::Cell(cell) => self.style(*cell).cloned(),
                        CellSource::Loose(_) => {
                            Some(Arc::clone(anonymous.get_or_insert_with(|| {
                                let parent = row.node.or(group.node);
                                let parent = parent.and_then(|node| self.style(node));
                                let parent = parent.unwrap_or(style);
                                Arc::new(ComputedStyle::inherit_from(parent))
                            })))
                        }
                    };
                    let Some(cell_style) = cell_style else {
                        continue;
                    };
                    let span = |name| match &cell {
                        CellSource::Cell(cell) => self.span_attribute(*cell, name),
                        CellSource::Loose(_) => 1,
                    };
                    while owner[r].get(col).is_some_and(Option::is_some) {
                        col += 1;
                    }
                    if col >= MAX_COLUMNS {
                        break;
                    }
                    let col_span = span("colspan").clamp(1, MAX_COLUMNS - col);
                    // `rowspan=0` : jusqu'à la fin du groupe de rangées.
                    let row_span = match span("rowspan") {
                        0 => end - r,
                        n => n.min(end - r),
                    };
                    let index = cells.len();
                    for line in &mut owner[r..r + row_span] {
                        if line.len() < col + col_span {
                            line.resize(col + col_span, None);
                        }
                        for slot in &mut line[col..col + col_span] {
                            slot.get_or_insert(index);
                        }
                    }
                    cells.push(Cell {
                        source: cell,
                        style: cell_style,
                        row: r,
                        col,
                        row_span,
                        col_span,
                    });
                    col += col_span;
                }
            }
            placed_groups.push(Group {
                node: group.node,
                style: group.node.and_then(|n| self.style(n).cloned()),
                rows: start..end,
            });
        }
        // Les colonnes déclarées comptent même sans cellule. En disposition
        // automatique, une colonne sans cellule ni largeur est fusionnée
        // avec ses voisines : elle disparaît (CSS Tables 3 §3.5).
        let cell_columns = owner.iter().map(Vec::len).max().unwrap_or(0);
        let mut declared = self.table_column_widths(node);
        let fixed_layout = wanted.is_some() && style.table_layout_fixed;
        if !fixed_layout && declared.len() > cell_columns {
            let kept: Vec<Size> = declared
                .split_off(cell_columns)
                .into_iter()
                .filter(|width| match *width {
                    Size::Px(v) => v > 0.0,
                    Size::Percent(p) => p > 0.0,
                    _ => false,
                })
                .collect();
            declared.extend(kept);
        }
        let count = cell_columns.max(declared.len());
        let collapse = style.border_collapse;
        if collapse {
            Self::collapse_borders(style, &rows, &mut cells, &owner, count);
        }
        let spacing = if collapse {
            (0.0, 0.0)
        } else {
            style.border_spacing
        };
        let gaps = if count == 0 {
            0.0
        } else {
            spacing.0 * float(count + 1)
        };

        let (columns, width) = match wanted {
            Some(wanted) if style.table_layout_fixed => {
                let target = (wanted - gaps).max(0.0);
                let columns = Self::fixed_columns(&cells, &declared, count, target, spacing.0);
                let used = columns.iter().sum::<f32>() + gaps;
                self.table_sizes.insert(node, (used, used));
                self.table_log.push(node);
                (columns, wanted.max(used).max(floor))
            }
            _ => {
                let sizes = self.measure_columns(node, &cells, &declared, count, spacing.0, depth);
                let min_total = sizes.min.iter().sum::<f32>() + gaps;
                let max_total = sizes.max.iter().sum::<f32>() + gaps;
                let natural = sizes.natural_width(gaps);
                let wished = if natural > max_total && self.ignores_percentages(node) {
                    max_total
                } else {
                    natural
                };
                self.table_sizes
                    .insert(node, (min_total, wished.min(crate::UNLIMITED)));
                self.table_log.push(node);
                let width = wanted.unwrap_or_else(|| natural.min(available).max(floor));
                let width = width.max(min_total).max(floor);
                (distribute(&sizes, (width - gaps).max(0.0)), width)
            }
        };
        self.tables.insert(
            node,
            TablePlan {
                captions,
                groups: placed_groups,
                rows,
                cells,
                columns,
                spacing,
                collapse,
            },
        );
        width
    }

    /// Bordures fusionnées : sur chaque arête partagée, une seule bordure
    /// reste — celle de la cellule de gauche ou du dessus, celle de la rangée
    /// ou celle du tableau sur le pourtour.
    fn collapse_borders(
        table: &ComputedStyle,
        rows: &[Row],
        cells: &mut [Cell],
        owner: &[Vec<Option<usize>>],
        count: usize,
    ) {
        let table_bw = table.border_widths();
        let originals: Vec<Edges<f32>> = cells.iter().map(|c| c.style.border_widths()).collect();
        let row_bw: Vec<Edges<f32>> = rows
            .iter()
            .map(|r| {
                r.style
                    .as_ref()
                    .map_or(Edges::all(0.0), |s| s.border_widths())
            })
            .collect();
        for (index, cell) in cells.iter_mut().enumerate() {
            let neighbour = |r: usize, c: usize| {
                owner
                    .get(r)
                    .and_then(|line| line.get(c))
                    .copied()
                    .flatten()
                    .filter(|other| *other != index)
            };
            let (row, col) = (cell.row, cell.col);
            let last_row = row + cell.row_span - 1;
            let last_col = col + cell.col_span - 1;
            let drop_left = if col == 0 {
                table_bw.left > 0.0
            } else {
                neighbour(row, col - 1).is_some_and(|other| originals[other].right > 0.0)
            };
            let above = if row == 0 {
                table_bw.top > 0.0
            } else {
                neighbour(row - 1, col).is_some_and(|other| originals[other].bottom > 0.0)
                    || row_bw[row - 1].bottom > 0.0
            };
            let drop_top = above || row_bw[row].top > 0.0;
            let drop_right = last_col + 1 == count && table_bw.right > 0.0;
            let drop_bottom = (last_row + 1 == rows.len() && table_bw.bottom > 0.0)
                || row_bw[last_row].bottom > 0.0;
            cell.style =
                without_borders(&cell.style, [drop_top, drop_right, drop_bottom, drop_left]);
        }
    }

    /// Colonnes d'un tableau en disposition fixe (CSS 2 §17.5.2.1) : les
    /// largeurs `declared` par les éléments de colonne d'abord, puis les
    /// cellules de la première rangée pour les colonnes restantes.
    fn fixed_columns(
        cells: &[Cell],
        declared: &[Size],
        count: usize,
        target: f32,
        spacing: f32,
    ) -> Vec<f32> {
        let mut widths: Vec<Option<f32>> = vec![None; count];
        for (slot, width) in widths.iter_mut().zip(declared) {
            *slot = match *width {
                Size::Px(v) => Some(v.max(0.0)),
                Size::Percent(p) => Some((target * p / 100.0).max(0.0)),
                _ => None,
            };
        }
        let from_columns: Vec<bool> = widths.iter().map(Option::is_some).collect();
        for cell in cells.iter().filter(|c| c.row == 0) {
            let extras = horizontal_extras(&cell.style);
            let width = match cell.style.width {
                Size::Px(v) => Some(outer_width(&cell.style, v, extras)),
                Size::Percent(p) => Some(target * p / 100.0),
                _ => None,
            };
            if let Some(width) = width {
                let each =
                    ((width - spacing * float(cell.col_span - 1)) / float(cell.col_span)).max(0.0);
                let range = cell.col..cell.col + cell.col_span;
                for (slot, taken) in widths[range.clone()].iter_mut().zip(&from_columns[range]) {
                    if !taken {
                        *slot = Some(each);
                    }
                }
            }
        }
        let known: f32 = widths.iter().flatten().sum();
        let unknown = widths.iter().filter(|w| w.is_none()).count();
        if unknown > 0 {
            let share = ((target - known) / float(unknown)).max(0.0);
            widths.into_iter().map(|w| w.unwrap_or(share)).collect()
        } else if known < target && known > 0.0 {
            widths
                .into_iter()
                .map(|w| w.unwrap_or(0.0) * target / known)
                .collect()
        } else {
            widths.into_iter().map(|w| w.unwrap_or(0.0)).collect()
        }
    }

    /// Largeurs minimale et maximale de chaque colonne, d'après le contenu
    /// des cellules (CSS 2 §17.5.2.2).
    fn measure_columns(
        &mut self,
        table: NodeId,
        cells: &[Cell],
        declared: &[Size],
        count: usize,
        spacing: f32,
        depth: usize,
    ) -> ColumnSizes {
        let mut sizes = ColumnSizes {
            min: vec![0.0; count],
            max: vec![0.0; count],
            percent: vec![0.0; count],
            fixed: vec![false; count],
        };
        // Cellules fusionnées : (rang, largeur minimale, largeur maximale).
        let mut spanning: Vec<(usize, f32, f32)> = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let (content_min, content_max) =
                self.table_cell_content(&cell.source, table, &cell.style, depth);
            let style = &cell.style;
            let extras = horizontal_extras(style);
            let mut min = content_min + extras;
            let mut max = content_max + extras;
            let mut percent = 0.0;
            let mut fixed = false;
            match style.width {
                // Une largeur imposée fixe la largeur souhaitée ; le contenu
                // insécable reste un plancher.
                Size::Px(v) => {
                    max = outer_width(style, v, extras);
                    fixed = true;
                }
                Size::Percent(p) => percent = p.max(0.0),
                _ => {}
            }
            if let Size::Px(v) = style.max_width {
                let most = outer_width(style, v, extras);
                (min, max) = (min.min(most), max.min(most));
            }
            if let Size::Px(v) = style.min_width {
                min = min.max(outer_width(style, v, extras));
            }
            max = max.max(min);
            if cell.col_span == 1 {
                let c = cell.col;
                sizes.min[c] = sizes.min[c].max(min);
                sizes.max[c] = sizes.max[c].max(max);
                sizes.percent[c] = sizes.percent[c].max(percent);
                sizes.fixed[c] |= fixed;
            } else {
                spanning.push((index, min, max));
            }
        }
        // Une largeur portée par un élément de colonne vaut pour la colonne
        // comme celle d'une cellule de plus : la plus grande l'emporte.
        for (c, width) in declared.iter().enumerate().take(count) {
            match *width {
                Size::Px(v) => {
                    sizes.max[c] = if sizes.fixed[c] {
                        sizes.max[c].max(v)
                    } else {
                        v.max(sizes.min[c])
                    };
                    sizes.fixed[c] = true;
                }
                Size::Percent(p) => sizes.percent[c] = sizes.percent[c].max(p.max(0.0)),
                _ => {}
            }
        }
        // Les cellules fusionnées élargissent les colonnes qu'elles couvrent
        // si celles-ci ne leur suffisent pas ; les moins étendues d'abord.
        spanning.sort_by_key(|(index, _, _)| cells[*index].col_span);
        for (index, min, max) in spanning {
            let cell = &cells[index];
            let range = cell.col..cell.col + cell.col_span;
            let inner_gaps = spacing * float(cell.col_span - 1);
            let weights: Vec<f32> = sizes.max[range.clone()].to_vec();
            let have_min = sizes.min[range.clone()].iter().sum::<f32>() + inner_gaps;
            if min > have_min {
                spread(&mut sizes.min[range.clone()], min - have_min, &weights);
            }
            let have_max = sizes.max[range.clone()].iter().sum::<f32>() + inner_gaps;
            if max > have_max {
                spread(&mut sizes.max[range], max - have_max, &weights);
            }
        }
        for (max, min) in sizes.max.iter_mut().zip(&sizes.min) {
            *max = max.max(*min);
        }
        sizes
    }

    /// Met en page une légende de tableau sous l'ordonnée `cursor` ; renvoie
    /// l'ordonnée qui la suit.
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    fn table_caption(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        x: f32,
        cursor: f32,
        width: f32,
        depth: usize,
        fragments: &mut Vec<Fragment>,
    ) -> f32 {
        let space = Space {
            cb_w: width,
            cb_x: x,
            y: cursor + px(style.margin.top, width),
            mode: Width::Stretch,
            cb_h: None,
            fixed_h: None,
            soft_h: false,
            through: false,
        };
        let fragment = self.layout_box(node, style, space, depth);
        let end = fragment.border_box.y + fragment.border_box.h + px(style.margin.bottom, width);
        fragments.push(Fragment::Box(fragment));
        end
    }

    /// Whether `node` is in so many tables that the percentage heights in
    /// its cells stay without effect: each table gives one more height to
    /// lay out all those inside at.
    fn deep_in_tables(&self, node: NodeId) -> bool {
        const MOST: usize = 12;
        let mut around = std::iter::successors(Some(node), |node| {
            let host = self.doc.shadow_host(*node);
            host.or_else(|| self.doc.flat_parent(*node))
        });
        let is_table = |node: NodeId| {
            match self.display_of(node) {
                Display::Table => true,
                // In an anonymous table.
                Display::TableCell => {
                    let parent = self.doc.flat_parent(node);
                    parent.is_none_or(|parent| {
                        let display = self.display_of(parent);
                        display != Display::Table && !is_table_part(display)
                    })
                }
                _ => false,
            }
        };
        around
            .by_ref()
            .filter(|node| is_table(*node))
            .nth(MOST)
            .is_some()
    }

    /// Anonymous cell around `nodes`, in the table of `node`, at the top of
    /// its row.
    fn loose_cell(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        nodes: Vec<NodeId>,
        x: f32,
        (width, height): (f32, Option<f32>),
        depth: usize,
    ) -> BoxFragment {
        let outer_floats = std::mem::take(&mut self.floats);
        // An anonymous cell has no margins above it.
        self.strut = crate::margins::Strut::default();
        let (children, content) =
            self.layout_flow(node, style, nodes, x, 0.0, width, height, depth + 1);
        let floats = self.float_bottom().unwrap_or(0.0);
        self.floats = outer_floats;
        BoxFragment {
            forgotten: None,
            adrift: false,
            node: None,
            style: Arc::clone(style),
            border_box: Rect {
                x,
                y: 0.0,
                w: width,
                h: height.unwrap_or_else(|| content.max(floats)),
            },
            children: Arc::new(children),
        }
    }

    /// Number of the first boxes of `children` that go in one anonymous table
    /// (CSS 2 §17.2.1): parts of a table that are not in one, whatever spaces
    /// and boxes out of flow there are between them.
    pub(crate) fn stray_table_parts(&self, children: &[NodeId]) -> usize {
        let mut count = 0;
        for (i, child) in children.iter().enumerate() {
            match self.style(*child) {
                // The first one is a part of the table.
                style if count == 0 && style.is_none_or(|s| s.is_out_of_flow()) => break,
                Some(style) if style.is_out_of_flow() => {}
                Some(_) if self.is_table_part(*child) => count = i + 1,
                None if self.is_blank(*child) => {}
                _ => break,
            }
        }
        count
    }

    /// Lays out `parts` in an anonymous table, in a container of style
    /// `style`, at `top` or under the floats that leave it too little room.
    pub(crate) fn layout_anonymous_table(
        &mut self,
        style: &ComputedStyle,
        parts: Vec<NodeId>,
        (x, width): (f32, f32),
        top: f32,
        depth: usize,
    ) -> Option<BoxFragment> {
        // The table is known by its first part: see `table_widths`.
        let node = *parts.first()?;
        let mut style = ComputedStyle::inherit_from(style);
        style.display = Display::Table;
        let style = Arc::new(style);
        let (mut top, mut left, mut right) = self.float_fit(top, 1.0, 0.0, x, width);
        let source = self.table_source_of(parts.clone(), depth);
        let mut inner = self.plan_table(node, &style, source, None, right - left, 0.0, depth);
        if inner > right - left {
            let room = right - left;
            (top, left, right) = self.float_fit(top, 1.0, inner, x, width);
            if right - left > room {
                let source = self.table_source_of(parts, depth);
                inner = self.plan_table(node, &style, source, None, right - left, 0.0, depth);
            }
        }
        // The cells have a context of their own.
        let floats = std::mem::take(&mut self.floats);
        let (children, height) = self.layout_table(node, left, top, inner, None, depth);
        self.floats = floats;
        Some(BoxFragment {
            forgotten: None,
            adrift: false,
            node: None,
            style,
            border_box: Rect {
                x: left,
                y: top,
                w: inner,
                h: height,
            },
            children: Arc::new(children),
        })
    }

    /// Smallest and largest widths of the content of the table `b`; `None`
    /// for another box.
    pub(crate) fn table_widths(&self, b: &BoxFragment) -> Option<(f32, f32)> {
        if b.style.display != Display::Table {
            return None;
        }
        let Some(node) = b.node else {
            return self.anonymous_table_widths(&b.children);
        };
        self.table_sizes.get(&node).copied()
    }

    /// The same for an anonymous table of which these are groups, rows or
    /// cells.
    fn anonymous_table_widths(&self, parts: &[Fragment]) -> Option<(f32, f32)> {
        parts.iter().find_map(|part| {
            let Fragment::Box(b) = part else {
                return None;
            };
            let known = b.node.and_then(|node| self.table_sizes.get(&node).copied());
            known.or_else(|| match b.style.display {
                Display::TableRowGroup | Display::TableRow => {
                    self.anonymous_table_widths(&b.children)
                }
                _ => None,
            })
        })
    }

    /// Rangée hors de tout tableau : elle forme un tableau anonyme.
    #[inline(never)]
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    pub(crate) fn layout_stray_row(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        x: f32,
        y: f32,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (Vec<Fragment>, f32) {
        let mut row = self.table_row_source(node, depth);
        row.node = None;
        let source = TableSource {
            captions: Vec::new(),
            groups: vec![GroupSource {
                node: None,
                rows: vec![row],
            }],
        };
        self.plan_table(node, style, source, None, width, 0.0, depth);
        self.layout_table(node, x, y, width, height, depth)
    }

    /// Met en page le tableau planifié pour `node` dans la boîte de contenu
    /// d'origine (`x`, `y`) et de largeur `width` ; `height` est sa hauteur
    /// de contenu si elle est imposée. Renvoie les fragments et la hauteur.
    #[inline(never)]
    pub(crate) fn layout_table(
        &mut self,
        node: NodeId,
        x: f32,
        y: f32,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (Vec<Fragment>, f32) {
        let Some(plan) = self.tables.remove(&node) else {
            return (Vec::new(), 0.0);
        };
        let TablePlan {
            captions,
            groups,
            rows,
            cells,
            columns,
            spacing: (hs, vs),
            collapse,
        } = plan;
        let mut fragments = Vec::new();
        let mut cursor = y;
        let mut bottom_captions = Vec::new();
        for caption in captions {
            let Some(style) = self.style(caption).cloned() else {
                continue;
            };
            if style.caption_bottom {
                bottom_captions.push((caption, style));
            } else {
                cursor =
                    self.table_caption(caption, &style, x, cursor, width, depth, &mut fragments);
            }
        }

        let mut column_x = Vec::with_capacity(columns.len());
        let mut next_x = x + hs;
        for column in &columns {
            column_x.push(next_x);
            next_x += column + hs;
        }
        let grid_w = columns.iter().sum::<f32>() + hs * float(columns.len().saturating_sub(1));

        // Première passe : chaque cellule à la largeur de ses colonnes, pour
        // connaître sa hauteur.
        struct Placed {
            fragment: BoxFragment,
            out_of_flow: Vec<OutOfFlow>,
            /// Hauteur de la cellule à la hauteur de son contenu.
            natural: f32,
            /// Hauteur qu'elle demande à ses rangées.
            wanted: f32,
            /// Its content has heights in percentages of its own.
            awaits: bool,
            /// Pour une cellule alignée sur la ligne de base : distance de son
            /// bord haut à sa ligne de base (CSS 2 §17.5.3) — celle de sa
            /// première ligne de texte, à défaut le bas de son contenu.
            baseline: Option<f32>,
        }
        let mut placed: Vec<Placed> = Vec::with_capacity(cells.len());
        for cell in &cells {
            let span = cell.col..cell.col + cell.col_span;
            let outer = columns[span].iter().sum::<f32>() + hs * float(cell.col_span - 1);
            let pad = edges_px(cell.style.padding, outer);
            let bw = cell.style.border_widths();
            let inner = (outer - pad.left - pad.right - bw.left - bw.right).max(0.0);
            let waiting = self.out_of_flow.len();
            let space = Space {
                cb_w: outer,
                cb_x: column_x[cell.col],
                y: 0.0,
                mode: Width::Fixed(inner),
                cb_h: None,
                fixed_h: None,
                soft_h: false,
                through: false,
            };
            // La hauteur demandée par la cellule est un minimum pour sa
            // rangée : la cellule est mise en page à la hauteur de son
            // contenu, que l'alignement vertical place ensuite.
            let wanted_h = match cell.style.height {
                Size::Px(h) if cell.style.border_box => h,
                Size::Px(h) => h + pad.top + pad.bottom + bw.top + bw.bottom,
                _ => 0.0,
            };
            let auto_height = if cell.style.height == Size::Auto {
                Arc::clone(&cell.style)
            } else {
                let mut copy = ComputedStyle::clone(&cell.style);
                copy.height = Size::Auto;
                Arc::new(copy)
            };
            let outer_awaits = std::mem::take(&mut self.awaits_height);
            let mut fragment = match &cell.source {
                CellSource::Cell(cell) => self.layout_box(*cell, &auto_height, space, depth),
                CellSource::Loose(nodes) => {
                    let (nodes, size) = (nodes.clone(), (inner, None));
                    self.loose_cell(node, &auto_height, nodes, space.cb_x, size, depth)
                }
            };
            let awaits = std::mem::replace(&mut self.awaits_height, outer_awaits);
            let mut out_of_flow = self.out_of_flow.split_off(waiting);
            // Une cellule n'a pas de marge : elle occupe toute sa case.
            let dx = column_x[cell.col] - fragment.border_box.x;
            shift(&mut fragment, dx, 0.0);
            for waiting in &mut out_of_flow {
                waiting.static_x += dx;
            }
            let natural = fragment.border_box.h;
            // Une cellule sans contenu dans le flux ne s'aligne pas : il n'y
            // a rien à descendre, et la position d'une boîte hors flux
            // qu'elle contiendrait ne doit pas bouger.
            let content_h = natural - pad.top - pad.bottom - bw.top - bw.bottom;
            let baseline = (!matches!(
                cell.style.vertical_align,
                VerticalAlign::Top | VerticalAlign::Middle | VerticalAlign::Bottom
            ))
            .then(|| {
                first_baseline(&fragment.children)
                    .map(|line| line - fragment.border_box.y)
                    .or_else(|| (content_h > 0.0).then_some(natural - pad.bottom - bw.bottom))
            })
            .flatten();
            placed.push(Placed {
                fragment,
                out_of_flow,
                natural,
                wanted: natural.max(wanted_h),
                awaits: awaits && (height.is_some() || matches!(cell.style.height, Size::Px(_))),
                baseline,
            });
        }
        // Ligne de base de chaque rangée : la plus basse de ses cellules
        // alignées sur elle. Une cellule que cet alignement descend demande
        // d'autant plus de hauteur.
        let mut row_baseline = vec![0.0_f32; rows.len()];
        for (cell, item) in cells.iter().zip(&placed) {
            if let Some(baseline) = item.baseline {
                row_baseline[cell.row] = row_baseline[cell.row].max(baseline);
            }
        }
        for (cell, item) in cells.iter().zip(&mut placed) {
            if let Some(baseline) = item.baseline {
                let lowered = row_baseline[cell.row] - baseline + item.natural;
                item.wanted = item.wanted.max(lowered);
            }
        }

        // Hauteur des rangées : la plus haute cellule, ou la hauteur imposée.
        let mut row_h: Vec<f32> = rows
            .iter()
            .map(|row| match row.style.as_ref().map(|s| s.height) {
                Some(Size::Px(h)) => h.max(0.0),
                _ => 0.0,
            })
            .collect();
        for (cell, item) in cells.iter().zip(&placed) {
            if cell.row_span == 1 {
                row_h[cell.row] = row_h[cell.row].max(item.wanted);
            }
        }
        for (cell, item) in cells.iter().zip(&placed) {
            if cell.row_span > 1 {
                let span = cell.row..cell.row + cell.row_span;
                let have = row_h[span.clone()].iter().sum::<f32>() + vs * float(cell.row_span - 1);
                if item.wanted > have {
                    let each = (item.wanted - have) / float(cell.row_span);
                    for h in &mut row_h[span] {
                        *h += each;
                    }
                }
            }
        }

        // Bordures de rangée : peintes seulement en mode fusionné, au-dessus
        // et au-dessous des cellules.
        let row_styles: Vec<Option<Arc<ComputedStyle>>> = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let style = row.style.as_ref()?;
                let doubled = r > 0
                    && rows[r - 1]
                        .style
                        .as_ref()
                        .is_some_and(|s| s.border_widths().bottom > 0.0);
                let drop = [!collapse || doubled, true, !collapse, true];
                Some(without_borders(style, drop))
            })
            .collect();
        let row_border: Vec<(f32, f32)> = row_styles
            .iter()
            .map(|style| {
                style.as_ref().map_or((0.0, 0.0), |s| {
                    let bw = s.border_widths();
                    (bw.top, bw.bottom)
                })
            })
            .collect();

        // Une hauteur imposée au tableau se répartit entre les rangées.
        if let Some(wanted) = height
            && !rows.is_empty()
        {
            let borders: f32 = row_border.iter().map(|(top, bottom)| top + bottom).sum();
            let used =
                (cursor - y) + row_h.iter().sum::<f32>() + borders + vs * float(rows.len() + 1);
            if wanted > used {
                // The rows that ask for no height take it all, if there are any.
                let mut weights = row_h.clone();
                for cell in &cells {
                    if cell.row_span == 1 && matches!(cell.style.height, Size::Px(_)) {
                        weights[cell.row] = 0.0;
                    }
                }
                for (weight, row) in weights.iter_mut().zip(&rows) {
                    let style = row.style.as_ref();
                    if style.is_some_and(|style| matches!(style.height, Size::Px(_))) {
                        *weight = 0.0;
                    }
                }
                if weights.iter().all(|weight| *weight == 0.0) {
                    weights.clone_from(&row_h);
                }
                spread(&mut row_h, wanted - used, &weights);
            }
        }

        let grid_top = cursor;
        let mut row_y = Vec::with_capacity(rows.len());
        if !rows.is_empty() {
            cursor += vs;
        }
        for (h, (top, bottom)) in row_h.iter().zip(&row_border) {
            cursor += top;
            row_y.push(cursor);
            cursor += h + bottom + vs;
        }

        // Style of the group of each row.
        let moved_groups: Vec<Option<Arc<ComputedStyle>>> = groups
            .iter()
            .flat_map(|group| group.rows.clone().map(|_| group.style.clone()))
            .collect();

        // Seconde passe : chaque cellule prend la hauteur de ses rangées et
        // son contenu s'aligne verticalement.
        let mut row_children: Vec<Vec<Fragment>> = rows.iter().map(|_| Vec::new()).collect();
        for (cell, mut item) in cells.iter().zip(placed) {
            let last = cell.row + cell.row_span - 1;
            let top = row_y[cell.row];
            let total = row_y[last] + row_h[last] - top;
            if item.awaits && total > 0.0 && !self.deep_in_tables(node) {
                // The percentage heights inside now refer to something.
                let dx = item.fragment.border_box.x;
                let outer = item.fragment.border_box.w;
                let pad = edges_px(cell.style.padding, outer);
                let bw = cell.style.border_widths();
                let inner = (outer - pad.left - pad.right - bw.left - bw.right).max(0.0);
                let inner_h = (total - pad.top - pad.bottom - bw.top - bw.bottom).max(0.0);
                let space = Space {
                    cb_w: outer,
                    cb_x: dx,
                    y: 0.0,
                    mode: Width::Fixed(inner),
                    cb_h: None,
                    fixed_h: Some(inner_h),
                    soft_h: false,
                    through: false,
                };
                let waiting = self.out_of_flow.len();
                let outer_awaits = self.awaits_height;
                // Its content is aligned below, with the rest of its row.
                let mut style = ComputedStyle::clone(&cell.style);
                style.vertical_align = VerticalAlign::Top;
                let style = Arc::new(style);
                item.fragment = match &cell.source {
                    CellSource::Cell(node) => self.layout_box(*node, &style, space, depth),
                    CellSource::Loose(nodes) => {
                        let (nodes, size) = (nodes.clone(), (inner, Some(inner_h)));
                        self.loose_cell(node, &style, nodes, dx, size, depth)
                    }
                };
                self.awaits_height = outer_awaits;
                item.out_of_flow = self.out_of_flow.split_off(waiting);
                let dx = dx - item.fragment.border_box.x;
                shift(&mut item.fragment, dx, 0.0);
                for waiting in &mut item.out_of_flow {
                    waiting.static_x += dx;
                }
                let content = item
                    .fragment
                    .children
                    .iter()
                    .map(|child| match child {
                        Fragment::Box(child) => {
                            let margin = px(child.style.margin.bottom, inner);
                            child.border_box.y + child.border_box.h + margin
                        }
                        Fragment::Text(text) => text.y + text.layout.height(),
                    })
                    .fold(0.0, f32::max);
                item.natural = content + pad.bottom + bw.bottom;
            }
            let free = (total - item.natural).max(0.0);
            let offset = match (cell.style.vertical_align, item.baseline) {
                (VerticalAlign::Middle, _) => free / 2.0,
                (VerticalAlign::Bottom, _) => free,
                (_, Some(baseline)) => (row_baseline[cell.row] - baseline).clamp(0.0, free),
                _ => 0.0,
            };
            // `position: relative` moves the cell, and its row and group do.
            let (dx, dy) = [Some(&cell.style), rows[cell.row].style.as_ref()]
                .into_iter()
                .flatten()
                .chain(moved_groups[cell.row].as_ref())
                .map(|style| relative_offset(style, (width, height)))
                .fold((0.0, 0.0), |sum, own| (sum.0 + own.0, sum.1 + own.1));
            shift(&mut item.fragment, dx, top + dy);
            for child in Arc::make_mut(&mut item.fragment.children) {
                child.translate(0.0, offset);
            }
            item.fragment.border_box.h = total.max(item.natural);
            for mut waiting in item.out_of_flow {
                waiting.static_x += dx;
                waiting.static_y += top + offset + dy;
                self.out_of_flow.push(waiting);
            }
            row_children[cell.row].push(Fragment::Box(item.fragment));
        }

        let grid_x = x + hs;
        for (row, top) in rows.iter().zip(&row_y) {
            for child in &row.out_of_flow {
                let Some(style) = self.style(*child).cloned() else {
                    continue;
                };
                self.out_of_flow.push(OutOfFlow {
                    node: *child,
                    style,
                    static_x: grid_x,
                    static_y: *top,
                    settled: Default::default(),
                    depth,
                });
            }
        }
        for group in groups {
            let mut children = Vec::new();
            let moved = |style: &ComputedStyle| relative_offset(style, (width, height));
            let (group_x, group_y) = group.style.as_deref().map(moved).unwrap_or_default();
            for r in group.rows.clone() {
                let cells = std::mem::take(&mut row_children[r]);
                match &row_styles[r] {
                    Some(style) => {
                        let (top, bottom) = row_border[r];
                        let (dx, dy) = moved(style);
                        children.push(Fragment::Box(BoxFragment {
                            forgotten: None,
                            adrift: false,
                            node: rows[r].node,
                            style: Arc::clone(style),
                            border_box: Rect {
                                x: grid_x + group_x + dx,
                                y: row_y[r] - top + group_y + dy,
                                w: grid_w,
                                h: row_h[r] + top + bottom,
                            },
                            children: Arc::new(cells),
                        }));
                    }
                    None => children.extend(cells),
                }
            }
            match &group.style {
                Some(style) if !group.rows.is_empty() => {
                    let (first, last) = (group.rows.start, group.rows.end - 1);
                    let top = row_y[first] - row_border[first].0;
                    let bottom = row_y[last] + row_h[last] + row_border[last].1;
                    fragments.push(Fragment::Box(BoxFragment {
                        forgotten: None,
                        adrift: false,
                        node: group.node,
                        style: without_borders(style, [true; 4]),
                        border_box: Rect {
                            x: grid_x + group_x,
                            y: top + group_y,
                            w: grid_w,
                            h: bottom - top,
                        },
                        children: Arc::new(children),
                    }));
                }
                _ => fragments.extend(children),
            }
        }

        // La hauteur imposée vaut pour la grille, légendes exclues.
        if let Some(wanted) = height {
            cursor = cursor.max(grid_top + wanted);
        }
        for (caption, style) in bottom_captions {
            cursor = self.table_caption(caption, &style, x, cursor, width, depth, &mut fragments);
        }
        (fragments, (cursor - y).max(0.0))
    }
}
