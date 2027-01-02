//! Mise en page flexible (CSS Flexible Box Layout Level 1, §9).
//!
//! L'algorithme suit le standard : tailles de base et tailles hypothétiques
//! des éléments, répartition en lignes, résolution des longueurs flexibles
//! (avec gel des éléments qui butent sur leur minimum ou leur maximum),
//! tailles transversales, étirement, puis alignement sur les deux axes.
//!
//! LIMITES CONNUES : écriture horizontale seulement ; `align-items: baseline`
//! aligne en haut de ligne ; la taille minimale automatique d'un élément
//! (`min-width: auto`) est approchée par son contenu le plus étroit sans
//! tenir compte d'un rapport d'aspect ; les marges d'un élément ne
//! fusionnent pas (c'est conforme) mais son contenu n'est mesuré qu'une fois
//! par passe.

use std::sync::Arc;

use brookite::{Alignment, ComputedStyle, FlexWrap, Overflow, Size};
use rutilium_dom::NodeId;

use crate::{
    BoxFragment, Engine, Fragment, OutOfFlow, Rect, Space, Width, edges_px, fitting, resolve_height,
};

/// Élément flexible en cours de mise en page.
struct Item {
    /// Nœud de l'élément ; `None` pour une suite de texte anonyme.
    node: Option<NodeId>,
    /// Nœuds de texte d'un élément anonyme.
    text: Vec<NodeId>,
    style: Arc<ComputedStyle>,
    /// Marges résolues (les marges automatiques valent 0 ici).
    margin: [f32; 4],
    /// Marges automatiques : haut, droite, bas, gauche.
    auto_margin: [bool; 4],
    /// Marge intérieure et bordure sur l'axe principal et sur l'axe transversal.
    main_extras: f32,
    cross_extras: f32,
    /// Whether the container, a column, has a height that may be too small.
    may_shrink: bool,
    /// Height of the line, where the item takes it and it is known before the
    /// layout.
    stretched_height: Option<f32>,
    /// Whether the item takes the width of its column.
    stretched_width: bool,
    /// A percentage height inside has found nothing to refer to.
    awaits_height: bool,
    /// Taille de base, taille hypothétique et bornes, en boîte de bordure,
    /// sur l'axe principal.
    base: f32,
    hypothetical: f32,
    min: f32,
    max: f32,
    /// Taille principale retenue (boîte de bordure).
    main: f32,
    /// Taille transversale retenue (boîte de bordure).
    cross: f32,
    frozen: bool,
    fragment: Option<BoxFragment>,
    /// Conteneur flexible : le nœud auquel le texte anonyme est attribué.
    parent: NodeId,
    /// Boîtes hors flux rencontrées dans l'élément, en attente de leur bloc
    /// conteneur ; leur position statique suit l'élément quand il est placé.
    out_of_flow: Vec<OutOfFlow>,
}

impl Item {
    /// Somme des marges sur l'axe principal (`row`) ou vertical.
    fn main_margins(&self, row: bool) -> f32 {
        if row {
            self.margin[1] + self.margin[3]
        } else {
            self.margin[0] + self.margin[2]
        }
    }

    fn cross_margins(&self, row: bool) -> f32 {
        self.main_margins(!row)
    }
}

/// Répartition de l'espace libre selon `justify-content` ou `align-content` :
/// décalage initial et espace entre deux éléments.
pub(crate) fn distribute(alignment: Alignment, free: f32, count: usize) -> (f32, f32) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "nombre d'éléments petit devant 2^24"
    )]
    let n = count as f32;
    let positive = free.max(0.0);
    match alignment {
        Alignment::End => (free, 0.0),
        Alignment::Center => (free / 2.0, 0.0),
        Alignment::SafeEnd => (positive, 0.0),
        Alignment::SafeCenter => (positive / 2.0, 0.0),
        Alignment::SpaceBetween if count > 1 => (0.0, positive / (n - 1.0)),
        Alignment::SpaceAround if count > 0 && free > 0.0 => (positive / n / 2.0, positive / n),
        Alignment::SpaceEvenly if count > 0 && free > 0.0 => {
            (positive / (n + 1.0), positive / (n + 1.0))
        }
        // Without room to share, these fall back to the start (`safe center`).
        _ => (0.0, 0.0),
    }
}

impl Engine<'_> {
    /// Met en page les enfants d'un conteneur flexible dont la boîte de
    /// contenu est en (`x`, `y`), de largeur `width` et de hauteur `height`
    /// si elle est imposée. Renvoie les fragments et la hauteur de contenu.
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    pub(crate) fn layout_flex(
        &mut self,
        style: &Arc<ComputedStyle>,
        parent: NodeId,
        children: &[NodeId],
        x: f32,
        y: f32,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (Vec<Fragment>, f32) {
        // Height of the container as its limits set it: known, but not one
        // that percentages refer to.
        let room_h = height.or(self.room_h.take());
        let row = style.flex_direction.is_row();
        let reverse = style.flex_direction.is_reverse();
        let main_gap = if row { style.column_gap } else { style.row_gap }
            .resolve(width)
            .unwrap_or(0.0);
        let cross_gap = if row { style.row_gap } else { style.column_gap }
            .resolve(width)
            .unwrap_or(0.0);

        let waiting = self.out_of_flow.len();
        let mut items = self.flex_items(style, parent, children, x, y, depth);
        let waiting = waiting..self.out_of_flow.len();
        items.sort_by_key(|item| item.style.order);
        for item in &mut items {
            // On the only line of a row whose height is set, a stretched
            // item has its height from the start.
            let alignment = match item.style.align_self {
                Alignment::Normal => style.align_items,
                own => own,
            };
            item.stretched_height = height.filter(|_| {
                row && style.flex_wrap == FlexWrap::NoWrap
                    && matches!(alignment, Alignment::Normal | Alignment::Stretch)
                    && item.style.height == Size::Auto
            });
            item.may_shrink = !row && room_h.is_some();
            // So has one of a column its width.
            item.stretched_width = !row
                && style.flex_wrap == FlexWrap::NoWrap
                && matches!(alignment, Alignment::Normal | Alignment::Stretch)
                && item.style.width == Size::Auto;
            self.flex_base_size(item, row, width, height, depth);
        }

        // Taille principale du conteneur : sa largeur, ou sa hauteur si elle
        // est imposée ; sinon la somme des éléments.
        let container_main = if row { Some(width) } else { room_h };

        // Répartition en lignes.
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let wraps = style.flex_wrap != FlexWrap::NoWrap;
        let mut current: Vec<usize> = Vec::new();
        let mut used = 0.0_f32;
        for (index, item) in items.iter().enumerate() {
            let outer = item.hypothetical + item.main_margins(row);
            let gap = if current.is_empty() { 0.0 } else { main_gap };
            if wraps
                && !current.is_empty()
                && container_main.is_some_and(|limit| used + gap + outer > limit + 0.01)
            {
                lines.push(std::mem::take(&mut current));
                used = 0.0;
            }
            used += if current.is_empty() {
                outer
            } else {
                main_gap + outer
            };
            current.push(index);
        }
        if !current.is_empty() {
            lines.push(current);
        }

        // Tailles principales, puis mise en page de chaque élément à cette taille.
        let mut line_main_used: Vec<f32> = Vec::with_capacity(lines.len());
        for line in &lines {
            #[expect(
                clippy::cast_precision_loss,
                reason = "nombre d'éléments petit devant 2^24"
            )]
            let gaps = main_gap * (line.len().saturating_sub(1)) as f32;
            match container_main {
                Some(available) => {
                    resolve_flexible_lengths(&mut items, line, available - gaps, row)
                }
                None => {
                    for index in line {
                        items[*index].main = items[*index].hypothetical;
                    }
                }
            }
            let total: f32 = line
                .iter()
                .map(|i| items[*i].main + items[*i].main_margins(row))
                .sum();
            line_main_used.push(total + gaps);
        }
        for item in &mut items {
            self.flex_layout_item(item, row, width, height, None, depth);
        }

        // So are percentage bases, when a row stretches this column.
        self.awaits_height |= !row
            && height.is_none()
            && items.iter().any(|i| {
                matches!(
                    i.style.flex_basis,
                    Some(Size::Percent(_) | Size::Calc { .. })
                )
            });

        // Tailles transversales des lignes.
        let container_cross = if row { room_h } else { Some(width) };
        let mut line_cross: Vec<f32> = lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|i| items[*i].cross + items[*i].cross_margins(row))
                    .fold(0.0_f32, f32::max)
            })
            .collect();
        if let (Some(cross), [only]) = (container_cross, line_cross.as_mut_slice())
            && !wraps
        {
            // Une seule ligne : elle prend toute la taille transversale.
            *only = cross;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "nombre de lignes petit devant 2^24"
        )]
        let cross_gaps = cross_gap * (lines.len().saturating_sub(1)) as f32;
        let lines_total: f32 = line_cross.iter().sum::<f32>() + cross_gaps;
        // `align-content: stretch` (par défaut) : les lignes se partagent le reste.
        let mut cross_free = container_cross.map_or(0.0, |cross| cross - lines_total);
        if wraps
            && cross_free > 0.0
            && matches!(style.align_content, Alignment::Normal | Alignment::Stretch)
            && !lines.is_empty()
        {
            #[expect(
                clippy::cast_precision_loss,
                reason = "nombre de lignes petit devant 2^24"
            )]
            let share = cross_free / lines.len() as f32;
            for cross in &mut line_cross {
                *cross += share;
            }
            cross_free = 0.0;
        }

        // Étirement : un élément sans taille transversale prend celle de sa ligne.
        for (line, cross) in lines.iter().zip(&line_cross) {
            for index in line {
                let item = &mut items[*index];
                let alignment = match item.style.align_self {
                    Alignment::Normal => style.align_items,
                    own => own,
                };
                let cross_size = if row {
                    item.style.height
                } else {
                    item.style.width
                };
                let auto_cross_margin = if row {
                    item.auto_margin[0] || item.auto_margin[2]
                } else {
                    item.auto_margin[1] || item.auto_margin[3]
                };
                if matches!(alignment, Alignment::Normal | Alignment::Stretch)
                    && cross_size == Size::Auto
                    && !auto_cross_margin
                {
                    let stretched = (*cross - item.cross_margins(row)).max(0.0);
                    let stretched = self.flex_clamp_cross(item, row, stretched, width, height);
                    // The height of a stretched item is definite: percentages
                    // inside that had nothing to refer to now do.
                    if (stretched - item.cross).abs() > 0.01 || (row && item.awaits_height) {
                        self.flex_layout_item(item, row, width, height, Some(stretched), depth);
                    }
                }
            }
        }

        // Placement.
        let (content_main, content_cross) = {
            let longest = line_main_used.iter().copied().fold(0.0_f32, f32::max);
            let main = container_main.unwrap_or(longest);
            let cross = container_cross.unwrap_or(line_cross.iter().sum::<f32>() + cross_gaps);
            (main, cross)
        };
        let wrap_reverse = style.flex_wrap == FlexWrap::WrapReverse;
        let (mut cross_cursor, line_spacing) = if wraps {
            distribute(
                style.align_content.along(!row, wrap_reverse),
                cross_free,
                lines.len(),
            )
        } else {
            (0.0, 0.0)
        };
        let mut fragments: Vec<Fragment> = Vec::with_capacity(items.len());
        let mut placed: Vec<(usize, Fragment)> = Vec::with_capacity(items.len());
        for ((line, cross), used) in lines.iter().zip(&line_cross).zip(&line_main_used) {
            let free = content_main - used;
            // Les marges automatiques de l'axe principal absorbent l'espace libre.
            let autos: usize = line
                .iter()
                .map(|i| {
                    let m = items[*i].auto_margin;
                    if row {
                        usize::from(m[1]) + usize::from(m[3])
                    } else {
                        usize::from(m[0]) + usize::from(m[2])
                    }
                })
                .sum();
            #[expect(
                clippy::cast_precision_loss,
                reason = "nombre de marges petit devant 2^24"
            )]
            let auto_share = if autos > 0 && free > 0.0 {
                free / autos as f32
            } else {
                0.0
            };
            let (mut main_cursor, spacing) = if autos > 0 && free > 0.0 {
                (0.0, 0.0)
            } else {
                distribute(style.justify_content.along(row, reverse), free, line.len())
            };
            for index in line {
                let item = &mut items[*index];
                let (start_auto, end_auto) = if row {
                    (item.auto_margin[3], item.auto_margin[1])
                } else {
                    (item.auto_margin[0], item.auto_margin[2])
                };
                let (margin_start, margin_end) = if row {
                    (item.margin[3], item.margin[1])
                } else {
                    (item.margin[0], item.margin[2])
                };
                // A reversed axis is laid out from its far side.
                let (start_auto, end_auto, margin_start, margin_end) = if reverse {
                    (end_auto, start_auto, margin_end, margin_start)
                } else {
                    (start_auto, end_auto, margin_start, margin_end)
                };
                if start_auto {
                    main_cursor += auto_share;
                }
                let main_position = main_cursor + margin_start;
                main_cursor = main_position + item.main + margin_end + main_gap + spacing;
                if end_auto {
                    main_cursor += auto_share;
                }

                // Axe transversal : alignement dans la ligne.
                let (cross_start_margin, cross_end_margin, cross_start_auto, cross_end_auto) =
                    if row {
                        (
                            item.margin[0],
                            item.margin[2],
                            item.auto_margin[0],
                            item.auto_margin[2],
                        )
                    } else {
                        (
                            item.margin[3],
                            item.margin[1],
                            item.auto_margin[3],
                            item.auto_margin[1],
                        )
                    };
                let (cross_start_margin, cross_end_margin, cross_start_auto, cross_end_auto) =
                    if wrap_reverse {
                        (
                            cross_end_margin,
                            cross_start_margin,
                            cross_end_auto,
                            cross_start_auto,
                        )
                    } else {
                        (
                            cross_start_margin,
                            cross_end_margin,
                            cross_start_auto,
                            cross_end_auto,
                        )
                    };
                let cross_free_item = *cross - item.cross - cross_start_margin - cross_end_margin;
                let alignment = match item.style.align_self {
                    Alignment::Normal => style.align_items,
                    own => own,
                };
                let offset = match (cross_start_auto, cross_end_auto) {
                    (true, true) => cross_free_item.max(0.0) / 2.0,
                    (true, false) => cross_free_item.max(0.0),
                    (false, true) => 0.0,
                    (false, false) => match alignment.along(!row, wrap_reverse) {
                        Alignment::End => cross_free_item,
                        Alignment::Center => cross_free_item / 2.0,
                        Alignment::SafeEnd => cross_free_item.max(0.0),
                        Alignment::SafeCenter => cross_free_item.max(0.0) / 2.0,
                        _ => 0.0,
                    },
                };
                let cross_position = cross_cursor + cross_start_margin + offset;

                // Sens inversés : la position se lit depuis l'autre bord.
                let main_final = if reverse {
                    content_main - main_position - item.main
                } else {
                    main_position
                };
                let cross_final = if wrap_reverse {
                    content_cross - cross_position - item.cross
                } else {
                    cross_position
                };
                let (target_x, target_y) = if row {
                    (x + main_final, y + cross_final)
                } else {
                    (x + cross_final, y + main_final)
                };
                if let Some(fragment) = item.fragment.take() {
                    let (rx, ry) = crate::relative_offset(&item.style, (width, height));
                    let (dx, dy) = (
                        target_x - fragment.border_box.x + rx,
                        target_y - fragment.border_box.y + ry,
                    );
                    let mut fragment = Fragment::Box(fragment);
                    fragment.translate(dx, dy);
                    // Les boîtes hors flux de l'élément le suivent.
                    for mut waiting in item.out_of_flow.drain(..) {
                        waiting.static_x += dx;
                        waiting.static_y += dy;
                        self.out_of_flow.push(waiting);
                    }
                    placed.push((*index, fragment));
                }
            }
            cross_cursor += *cross + cross_gap + line_spacing;
        }
        // Ordre de peinture : celui du document modifié par `order`.
        placed.sort_by_key(|(index, _)| *index);
        fragments.extend(placed.into_iter().map(|(_, fragment)| fragment));

        let content_height = if row { content_cross } else { content_main };
        for waiting in &mut self.out_of_flow[waiting] {
            let alignment = match waiting.style.align_self {
                Alignment::Normal => style.align_items,
                own => own,
            };
            let (main_room, cross_room) = if row {
                (width, content_height)
            } else {
                (content_height, width)
            };
            let main = crate::Settled::new(style.justify_content, row, reverse, main_room);
            let cross = crate::Settled::new(alignment, !row, wrap_reverse, cross_room);
            waiting.settled = if row { [main, cross] } else { [cross, main] };
        }
        (fragments, content_height.max(0.0))
    }

    /// Whether `child`, in a flex or grid container, goes with the text around
    /// it in one anonymous item: a line break is not a box.
    pub(crate) fn is_text_item(&self, child: NodeId) -> bool {
        self.doc.text(child).is_some()
            || self
                .doc
                .element(child)
                .is_some_and(|el| el.is_html("br") || el.is_html("wbr"))
                && self
                    .style(child)
                    .is_some_and(|style| style.display != brookite::Display::None)
    }

    /// Éléments flexibles de `children` : les éléments, et les suites de
    /// texte non vides, chacune dans un élément anonyme. Les boîtes hors flux
    /// sont mises en attente avec pour position statique l'origine du contenu.
    fn flex_items(
        &mut self,
        style: &Arc<ComputedStyle>,
        parent: NodeId,
        children: &[NodeId],
        x: f32,
        y: f32,
        depth: usize,
    ) -> Vec<Item> {
        let mut items = Vec::new();
        let mut text: Vec<NodeId> = Vec::new();
        let blank = |engine: &Self, nodes: &[NodeId]| {
            nodes.iter().all(|n| {
                engine
                    .doc
                    .text(*n)
                    .is_some_and(|t| t.chars().all(crate::collapsible_ws))
            })
        };
        let new_item = |node: Option<NodeId>, text: Vec<NodeId>, style: Arc<ComputedStyle>| Item {
            node,
            text,
            style,
            margin: [0.0; 4],
            auto_margin: [false; 4],
            main_extras: 0.0,
            cross_extras: 0.0,
            may_shrink: false,
            awaits_height: false,
            stretched_height: None,
            stretched_width: false,
            base: 0.0,
            hypothetical: 0.0,
            min: 0.0,
            max: f32::INFINITY,
            main: 0.0,
            cross: 0.0,
            frozen: false,
            fragment: None,
            parent,
            out_of_flow: Vec::new(),
        };
        // Style d'un élément anonyme : celui du conteneur, sans sa boîte.
        let anonymous = Arc::new(ComputedStyle::inherit_from(style));
        for child in children {
            // An old flex box (`-webkit-box`) holds its text together with the
            // inline elements around.
            let goes_with_text = style.legacy_box
                && self.style(*child).is_some_and(|child| {
                    matches!(
                        child.display,
                        brookite::Display::Inline | brookite::Display::InlineBlock
                    ) && child.float == brookite::Float::None
                        && !child.is_out_of_flow()
                })
                && !self.is_block_level(*child, depth);
            if self.is_text_item(*child) || goes_with_text {
                text.push(*child);
                continue;
            }
            if !text.is_empty() {
                let run = std::mem::take(&mut text);
                if !blank(self, &run) {
                    items.push(new_item(None, run, Arc::clone(&anonymous)));
                }
            }
            let Some(child_style) = self.style(*child).cloned() else {
                continue;
            };
            if child_style.is_out_of_flow() {
                self.out_of_flow.push(OutOfFlow {
                    node: *child,
                    style: child_style,
                    static_x: x,
                    static_y: y,
                    settled: Default::default(),
                    depth,
                });
                continue;
            }
            items.push(new_item(Some(*child), Vec::new(), child_style));
        }
        if !text.is_empty() && !blank(self, &text) {
            items.push(new_item(None, text, anonymous));
        }
        items
    }

    /// Marges, taille de base, taille hypothétique et bornes de `item`.
    fn flex_base_size(
        &mut self,
        item: &mut Item,
        row: bool,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) {
        let style = Arc::clone(&item.style);
        let margin = style.margin;
        let sides = [margin.top, margin.right, margin.bottom, margin.left];
        for (index, side) in sides.into_iter().enumerate() {
            item.auto_margin[index] = side == Size::Auto;
            item.margin[index] = side.resolve(width).unwrap_or(0.0);
        }
        let pad = edges_px(style.padding, width);
        let bw = style.border_widths();
        let horizontal = pad.left + pad.right + bw.left + bw.right;
        let vertical = pad.top + pad.bottom + bw.top + bw.bottom;
        (item.main_extras, item.cross_extras) = if row {
            (horizontal, vertical)
        } else {
            (vertical, horizontal)
        };
        let extras = item.main_extras;
        // Taille de boîte de bordure d'une taille CSS sur l'axe principal.
        let outer = |size: f32| {
            if style.border_box {
                size.max(extras)
            } else {
                size + extras
            }
        };
        let resolve_main = |size: Size| {
            if row {
                size.resolve(width)
            } else {
                resolve_height(size, height)
            }
        };
        let main_size = if row { style.width } else { style.height };
        let specified = match style.flex_basis {
            Some(Size::Auto) => resolve_main(main_size),
            Some(basis) => resolve_main(basis),
            None => None,
        };

        // Mesure du contenu : la plus grande et la plus petite taille possibles.
        let (max_content, min_content) = self.flex_measure(item, row, width, height, depth);
        item.base = specified.map_or(max_content, outer);
        // Minimum automatique : le contenu le plus étroit, plafonné par la
        // taille demandée ; nul si le contenu peut défiler.
        let min_size = if row {
            style.min_width
        } else {
            style.min_height
        };
        // `clip` rogne sans faire défiler : le minimum automatique demeure.
        let scrollable = !matches!(
            if row {
                style.overflow_x
            } else {
                style.overflow_y
            },
            Overflow::Visible | Overflow::Clip
        );
        let max_size = if row {
            style.max_width
        } else {
            style.max_height
        };
        item.max = resolve_main(max_size).map_or(f32::INFINITY, outer);
        item.min = match resolve_main(min_size) {
            Some(min) => outer(min),
            None if scrollable => extras,
            None => {
                let content = min_content.min(item.max);
                match resolve_main(main_size) {
                    Some(size) => content.min(outer(size)),
                    None => content,
                }
            }
        };
        item.hypothetical = item.base.min(item.max).max(item.min);
    }

    /// Tailles de contenu maximale et minimale de `item` sur l'axe principal,
    /// en boîte de bordure.
    fn flex_measure(
        &mut self,
        item: &mut Item,
        row: bool,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        let Some(node) = item.node else {
            // Texte anonyme.
            let waiting = self.out_of_flow.len();
            let layout = self.layout_inline(
                &item.text,
                &item.style,
                item.parent,
                0.0,
                0.0,
                (width, None),
                crate::first_line_indent(&item.style, width),
                depth,
            );
            self.out_of_flow.truncate(waiting);
            if row {
                let widths = layout.layout.calculate_content_widths();
                return (fitting(widths.max), fitting(widths.min));
            }
            let h = layout.layout.height();
            return (h, h);
        };
        let style = Arc::clone(&item.style);
        let waiting = self.out_of_flow.len();
        let space = Space {
            cb_w: width,
            cb_x: 0.0,
            y: 0.0,
            mode: if row || style.width != Size::Auto {
                Width::ShrinkToFit
            } else {
                Width::Stretch
            },
            cb_h: height,
            fixed_h: None,
            soft_h: false,
            through: false,
        };
        // En rangée, la mesure se fait sans limite de largeur : la taille de
        // base est celle du contenu le plus large.
        let space = if row {
            Space {
                cb_w: 1.0e6,
                ..space
            }
        } else {
            space
        };
        let space = if row && self.has_only_a_ratio(node, &style) {
            // Nothing but a ratio: the room of the container.
            Space {
                cb_w: width,
                ..space
            }
        } else {
            space
        };
        // The height gives the width of what has a ratio.
        let fixed_h = item
            .stretched_height
            .filter(|_| {
                !(item.auto_margin[0] || item.auto_margin[2])
                    && (style.aspect_ratio.is_some()
                        || self
                            .intrinsic_dimensions(node, &style, None)
                            .is_some_and(|(_, _, ratio)| ratio))
            })
            .map(|h| (h - item.cross_margins(row) - item.cross_extras).max(0.0));
        // The width gives the height of an image.
        let mode = if item.stretched_width
            && !(item.auto_margin[1] || item.auto_margin[3])
            && self.intrinsic_size(node, &style).is_some()
        {
            let outer = (width - item.cross_margins(row)).max(0.0);
            let outer = self.flex_clamp_cross(item, row, outer, width, height);
            Width::Fixed((outer - item.cross_extras).max(0.0))
        } else {
            space.mode
        };
        let space = Space {
            fixed_h,
            mode,
            ..space
        };
        // The base size of an image leaves its own limits out: they only hold
        // the size that it ends up with.
        let limited = style.min_width != Size::Auto || style.max_width != Size::Auto;
        let measured = if row && limited && self.intrinsic_size(node, &style).is_some() {
            let mut free = (*style).clone();
            (free.min_width, free.max_width) = (Size::Auto, Size::Auto);
            Arc::new(free)
        } else {
            Arc::clone(&style)
        };
        let fragment = self.layout_box(node, &measured, space, depth);
        // Mesure seulement : les boîtes hors flux seront revues à la passe finale.
        self.out_of_flow.truncate(waiting);
        if !row {
            let h = fragment.border_box.h;
            // The automatic minimum is the height of the content, not the one
            // that the item asks for.
            if item.may_shrink
                && style.height != Size::Auto
                && style.min_height == Size::Auto
                && self.intrinsic_size(node, &style).is_none()
            {
                let mut free = (*style).clone();
                free.height = Size::Auto;
                let content = self.layout_box(node, &Arc::new(free), space, depth);
                self.out_of_flow.truncate(waiting);
                return (h, content.border_box.h.min(h));
            }
            return (h, h);
        }
        let inner_min = self.min_content_of(Some(node), &style, &fragment.children);
        // Le contenu le plus étroit ne dépend pas de la largeur demandée :
        // c'est lui qui borne le rétrécissement.
        let min = if self.intrinsic_size(node, &style).is_some() {
            // Élément remplacé ou champ de formulaire : sa taille par défaut.
            // A control sized by its container shrinks with it; an image keeps
            // its natural width as its content size, if it has one.
            let keeps_ratio = self
                .intrinsic_dimensions(node, &style, None)
                .is_some_and(|(_, _, ratio)| ratio);
            self.compressed_width(&fragment)
                .filter(|_| !keeps_ratio || self.is_picture_without_size(node))
                .unwrap_or(fragment.border_box.w)
        } else {
            inner_min + item.main_extras
        };
        // A width that the height gives does not hold back the content.
        let cap = if space.fixed_h.is_some() && self.intrinsic_size(node, &style).is_none() {
            f32::INFINITY
        } else {
            fragment.border_box.w
        };
        (fragment.border_box.w, min.min(cap))
    }

    /// Met en page `item` à sa taille principale, et à la taille transversale
    /// `cross` si elle est imposée (étirement).
    fn flex_layout_item(
        &mut self,
        item: &mut Item,
        row: bool,
        width: f32,
        height: Option<f32>,
        cross: Option<f32>,
        depth: usize,
    ) {
        let style = Arc::clone(&item.style);
        let inner_main = (item.main - item.main_extras).max(0.0);
        let inner_cross = cross.map(|c| (c - item.cross_extras).max(0.0));
        let (content_w, fixed_h) = if row {
            (Some(inner_main), inner_cross)
        } else {
            (inner_cross, Some(inner_main))
        };
        let Some(node) = item.node else {
            // Texte anonyme : une boîte sans nœud autour des lignes.
            let w = content_w.unwrap_or(width);
            let waiting = self.out_of_flow.len();
            let layout = self.layout_inline(
                &item.text,
                &style,
                item.parent,
                0.0,
                0.0,
                (w, None),
                crate::first_line_indent(&style, w),
                depth,
            );
            item.out_of_flow = self.out_of_flow.split_off(waiting);
            let used_w = if row || cross.is_some() {
                w
            } else {
                fitting(layout.layout.calculate_content_widths().max).min(width)
            };
            let h = fixed_h.unwrap_or_else(|| layout.layout.height());
            item.fragment = Some(BoxFragment {
                forgotten: None,
                adrift: false,
                moved: (0.0, 0.0),
                node: None,
                style,
                border_box: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: used_w,
                    h,
                },
                children: Arc::new(vec![Fragment::Text(Box::new(layout))]),
            });
            item.cross = if row { h } else { used_w };
            return;
        };
        let waiting = self.out_of_flow.len();
        let mode = match content_w {
            Some(w) => Width::Fixed(w),
            // Colonne sans étirement : largeur demandée, ou ajustée au contenu.
            None if style.width == Size::Auto => Width::ShrinkToFit,
            None => Width::Stretch,
        };
        let space = Space {
            cb_w: width,
            cb_x: 0.0,
            y: 0.0,
            mode,
            cb_h: height,
            fixed_h,
            soft_h: !row && height.is_none() && !has_definite_height(&style),
            through: false,
        };
        let outer = std::mem::take(&mut self.awaits_height);
        let fragment = self.layout_box(node, &style, space, depth);
        item.awaits_height = self.awaits_height;
        self.awaits_height |= outer;
        // Les boîtes hors flux de cette passe remplacent celles de la précédente.
        item.out_of_flow = self.out_of_flow.split_off(waiting);
        item.cross = if row {
            fragment.border_box.h
        } else {
            fragment.border_box.w
        };
        if !row && fixed_h.is_none() {
            item.main = fragment.border_box.h;
        }
        item.fragment = Some(fragment);
    }

    /// Borne la taille transversale étirée `cross` par les minimums et
    /// maximums de l'élément.
    fn flex_clamp_cross(
        &self,
        item: &Item,
        row: bool,
        cross: f32,
        width: f32,
        height: Option<f32>,
    ) -> f32 {
        let style = &item.style;
        let extras = item.cross_extras;
        let outer = |size: f32| {
            if style.border_box {
                size.max(extras)
            } else {
                size + extras
            }
        };
        let (min, max) = if row {
            (
                resolve_height(style.min_height, height),
                resolve_height(style.max_height, height),
            )
        } else {
            (
                style.min_width.resolve(width),
                style.max_width.resolve(width),
            )
        };
        cross
            .min(max.map_or(f32::INFINITY, outer))
            .max(min.map_or(0.0, outer))
    }

    /// Width that a replaced element or a form control asks for at least when
    /// its width or its maximum width depends on its container: it shrinks
    /// with it, so percentages count against zero (CSS Sizing 3 §5.2.2).
    /// `None` for any other box.
    pub(crate) fn compressed_width(&self, b: &BoxFragment) -> Option<f32> {
        let relative = |size: Size| !matches!(size, Size::Auto | Size::Px(_));
        if !relative(b.style.width) && !relative(b.style.max_width)
            || b.node
                .is_none_or(|n| self.intrinsic_size(n, &b.style).is_none())
        {
            return None;
        }
        let at_zero = |size: Size| size.resolve(0.0).map(|w| w.max(0.0));
        let pad = edges_px(b.style.padding, 0.0);
        let bw = b.style.border_widths();
        let extras = pad.left + pad.right + bw.left + bw.right;
        let content = |outer: f32| {
            if b.style.border_box {
                (outer - extras).max(0.0)
            } else {
                outer
            }
        };
        let laid_out = (b.border_box.w - extras).max(0.0);
        let mut inner = at_zero(b.style.width)
            .filter(|_| relative(b.style.width))
            .map_or(laid_out, content);
        if relative(b.style.max_width)
            && let Some(max) = at_zero(b.style.max_width)
        {
            inner = inner.min(content(max));
        }
        Some(crate::bounded_width(&b.style, inner, extras))
    }

    /// Min-content width of the box of `node`, of style `style`, holding
    /// `children`: that of its widest child or, for a flex row that cannot
    /// wrap, the sum of its items and gaps (Flexbox §9.9.1). A grid asks for
    /// its columns.
    pub(crate) fn min_content_of(
        &self,
        node: Option<NodeId>,
        style: &ComputedStyle,
        children: &[Fragment],
    ) -> f32 {
        if style.contains_width() {
            return 0.0;
        }
        let single_line = style.flex_container
            && style.flex_direction.is_row()
            && style.flex_wrap == FlexWrap::NoWrap;
        let mut widest = 0.0_f32;
        let mut sum = 0.0_f32;
        let mut gap = 0.0_f32;
        for child in children {
            if matches!(child, Fragment::Box(b) if b.style.is_out_of_flow()) {
                continue;
            }
            let width = item_contribution(style, child, self.min_content(child));
            widest = widest.max(width);
            sum += gap + width;
            gap = style.column_gap.resolve(0.0).unwrap_or(0.0);
        }
        let columns = node
            .filter(|_| style.grid_container)
            .and_then(|n| self.grids.get(&n))
            .and_then(|tracks| tracks.min_content);
        if single_line {
            sum
        } else {
            columns.unwrap_or(widest)
        }
    }

    /// Largeur minimale de contenu de `fragment` : celle du mot le plus long
    /// pour un texte, la plus grande de ses enfants pour une boîte.
    pub(crate) fn min_content(&self, fragment: &Fragment) -> f32 {
        match fragment {
            Fragment::Text(t) => {
                // An inline-level box counts for its own minimum, not for the
                // width it was laid out at.
                let compressed: Vec<(u64, f32)> = t
                    .boxes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, inline)| {
                        let Fragment::Box(b) = inline else {
                            return None;
                        };
                        if b.style.is_out_of_flow() {
                            return None;
                        }
                        let margins = b.style.margin.left.resolve(0.0).unwrap_or(0.0)
                            + b.style.margin.right.resolve(0.0).unwrap_or(0.0);
                        let min = self.min_content(inline);
                        (min < b.border_box.w + margins).then_some((i as u64, min))
                    })
                    .collect();
                if compressed.is_empty() {
                    return fitting(t.layout.calculate_content_widths().min);
                }
                let mut layout = (*t.layout).clone();
                for inline in layout.inline_boxes_mut() {
                    if let Some((_, width)) = compressed.iter().find(|(id, _)| *id == inline.id) {
                        inline.width = *width;
                    }
                }
                fitting(layout.calculate_content_widths().min)
            }
            Fragment::Box(b) => {
                let margins = b.style.margin.left.resolve(0.0).unwrap_or(0.0)
                    + b.style.margin.right.resolve(0.0).unwrap_or(0.0);
                if let Some(width) = self.compressed_width(b) {
                    return width + margins;
                }
                if let Some(width) = specified_width(b) {
                    return width + margins;
                }
                if let Some(width) = self.natural_width(b) {
                    return width + margins;
                }
                if matches!(b.style.width, Size::Px(_)) {
                    return b.border_box.w + margins;
                }
                let pad = edges_px(b.style.padding, 0.0);
                let bw = b.style.border_widths();
                let inner = match self.table_widths(b) {
                    Some((min, _)) => min,
                    None => self.min_content_of(b.node, &b.style, &b.children),
                };
                let extras = pad.left + pad.right + bw.left + bw.right;
                crate::bounded_width(&b.style, inner, extras) + margins
            }
        }
    }
}

/// Contribution of `fragment`, whose outer width for its own sake is `width`,
/// to the intrinsic width of its container of style `container` (Flexbox
/// §9.9.3): in a row, an item sized in pixels counts for no more than its
/// `flex-basis` if it cannot grow, for no less if it cannot shrink.
pub(crate) fn item_contribution(container: &ComputedStyle, fragment: &Fragment, width: f32) -> f32 {
    let Fragment::Box(b) = fragment else {
        return width;
    };
    if !container.flex_container || !container.flex_direction.is_row() {
        return width;
    }
    let basis = match b.style.flex_basis {
        Some(Size::Px(basis)) => basis,
        // `flex: 0` and `flex: 1` give a basis of zero.
        Some(Size::Percent(0.0)) => 0.0,
        _ => return width,
    };
    let Some(own) = specified_width(b) else {
        return width;
    };
    let based = border_box_width(b, basis);
    let mut clamped = own;
    if b.style.flex_grow <= 0.0 {
        clamped = clamped.min(based);
    }
    if b.style.flex_shrink <= 0.0 {
        clamped = clamped.max(based);
    }
    width - own + clamped
}

/// Whether an item of a column without a height still has a definite one
/// (Flexbox §9.8): given in pixels, by its ratio, or by a basis that it
/// keeps.
fn has_definite_height(style: &ComputedStyle) -> bool {
    matches!(style.height, Size::Px(_))
        || style.aspect_ratio.is_some()
        || (style.flex_grow <= 0.0
            && style.flex_shrink <= 0.0
            && matches!(style.flex_basis, Some(Size::Px(_))))
}

/// Border-box width of `b` for the value `width` of its `width` property,
/// within its minimum and maximum.
fn border_box_width(b: &BoxFragment, width: f32) -> f32 {
    let pad = edges_px(b.style.padding, 0.0);
    let bw = b.style.border_widths();
    let extras = pad.left + pad.right + bw.left + bw.right;
    let inner = if b.style.border_box {
        (width - extras).max(0.0)
    } else {
        width
    };
    crate::bounded_width(&b.style, inner, extras)
}

/// Border-box width that `b` asks for when its style gives it in pixels, as a
/// basis for intrinsic sizes: a flex item may have been laid out wider or
/// narrower than that (`width: 0; flex-grow: 1`). `None` for another width,
/// and for a table or a cell, which its content can widen.
pub(crate) fn specified_width(b: &BoxFragment) -> Option<f32> {
    let Size::Px(width) = b.style.width else {
        return None;
    };
    if matches!(
        b.style.display,
        brookite::Display::Table | brookite::Display::TableCell
    ) {
        return None;
    }
    Some(border_box_width(b, width))
}

/// « Resolving flexible lengths » (§9.7) pour les éléments `line`, dans
/// l'espace principal `available` (espaces entre éléments déjà retirés).
fn resolve_flexible_lengths(items: &mut [Item], line: &[usize], available: f32, row: bool) {
    let outer_hypothetical: f32 = line
        .iter()
        .map(|i| items[*i].hypothetical + items[*i].main_margins(row))
        .sum();
    let growing = outer_hypothetical < available;
    let factor = |item: &Item| {
        if growing {
            item.style.flex_grow
        } else {
            item.style.flex_shrink
        }
    };
    // Gel initial : les éléments inflexibles, et ceux que leur taille
    // hypothétique place déjà du mauvais côté de leur taille de base.
    for index in line {
        let item = &mut items[*index];
        item.frozen = factor(item) == 0.0
            || (growing && item.base > item.hypothetical)
            || (!growing && item.base < item.hypothetical);
        item.main = if item.frozen {
            item.hypothetical
        } else {
            item.base
        };
    }
    let used = |items: &[Item]| -> f32 {
        line.iter()
            .map(|i| {
                let item = &items[*i];
                let size = if item.frozen { item.main } else { item.base };
                size + item.main_margins(row)
            })
            .sum()
    };
    let initial_free = available - used(items);
    // Chaque tour gèle au moins un élément.
    for _ in 0..=line.len() {
        let unfrozen: Vec<usize> = line.iter().copied().filter(|i| !items[*i].frozen).collect();
        if unfrozen.is_empty() {
            break;
        }
        let mut free = available - used(items);
        let sum: f32 = unfrozen.iter().map(|i| factor(&items[*i])).sum();
        if sum < 1.0 {
            let scaled = initial_free * sum;
            if scaled.abs() < free.abs() {
                free = scaled;
            }
        }
        if growing {
            for index in &unfrozen {
                let item = &mut items[*index];
                item.main = item.base
                    + if sum > 0.0 {
                        free * item.style.flex_grow / sum
                    } else {
                        0.0
                    };
            }
        } else {
            // Le rétrécissement est proportionnel à la taille de base du contenu.
            let scaled_sum: f32 = unfrozen
                .iter()
                .map(|i| {
                    items[*i].style.flex_shrink * (items[*i].base - items[*i].main_extras).max(0.0)
                })
                .sum();
            for index in &unfrozen {
                let item = &mut items[*index];
                let scaled = item.style.flex_shrink * (item.base - item.main_extras).max(0.0);
                item.main = item.base
                    + if scaled_sum > 0.0 {
                        free.min(0.0) * scaled / scaled_sum
                    } else {
                        0.0
                    };
            }
        }
        // Bornes : la somme des dépassements dit qui geler.
        let mut violation = 0.0_f32;
        let mut clamped: Vec<(usize, f32)> = Vec::with_capacity(unfrozen.len());
        for index in &unfrozen {
            let item = &items[*index];
            let bounded = item.main.min(item.max).max(item.min).max(item.main_extras);
            violation += bounded - item.main;
            clamped.push((*index, bounded));
        }
        for (index, bounded) in clamped {
            let item = &mut items[index];
            let delta = bounded - item.main;
            let freeze = violation.abs() < 0.001
                || (violation > 0.0 && delta > 0.0)
                || (violation < 0.0 && delta < 0.0);
            if freeze {
                item.main = bounded;
                item.frozen = true;
            }
        }
    }
    for index in line {
        let item = &mut items[*index];
        if !item.frozen {
            item.main = item.main.min(item.max).max(item.min);
        }
    }
}
