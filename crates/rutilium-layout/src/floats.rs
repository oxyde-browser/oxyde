//! Flottants (CSS 2 §9.5).
//!
//! Chaque contexte de formatage de blocs tient la liste de ses flottants, en
//! coordonnées de page. Un flottant se place au plus haut et au plus près du
//! bord demandé ; les lignes de texte se raccourcissent à son niveau, les
//! boîtes qui établissent leur propre contexte se rangent à côté de lui, et
//! `clear` fait passer une boîte dessous.
//!
//! A float that comes after content in a line stands beside it, or under that
//! line if it does not fit.
//!
//! LIMITES CONNUES : un flottant imbriqué dans un élément
//! en ligne est traité comme une boîte en ligne-bloc ; `shape-outside` n'est
//! pas pris en charge.

use std::sync::Arc;

use brookite::{Clear, ComputedStyle, Display, Float, Overflow};
use rutilium_dom::NodeId;
use rutilium_text::TextLayout;
use rutilium_text::parley::{BreakReason, InlineBox, InlineBoxKind, VerticalAlign, YieldData};

use crate::{Engine, Fragment, Rect, Space, Width, edges_px};

/// Trials of lines inside each other: each level lays out its boxes twice.
const MAX_LINE_TRIALS: usize = 3;

/// Lengths are to the 64th of a pixel in other browsers: two that differ by less
/// are the same.
const PIXEL_PART: f32 = 1.0 / 64.0;

/// The content of a line that ends in the middle of a word is laid out again
/// with what follows it, but for that many nodes.
const MAX_WORD_NODES: usize = 32;

/// The line that a float comes in the middle of.
#[derive(Clone, Copy)]
pub(crate) struct LineBefore {
    top: f32,
    bottom: f32,
    /// Width of what it holds already.
    used: f32,
    /// True if a space that is not counted in that width comes next.
    spaced: bool,
}

impl LineBefore {
    /// The box that stands for what the line holds already, and whether a space
    /// follows it.
    pub(crate) fn start(&self) -> (InlineBox, bool) {
        let held = InlineBox {
            id: crate::ANCHOR_BASE - 1,
            kind: InlineBoxKind::InFlow,
            index: 0,
            width: self.used,
            height: self.bottom - self.top,
            baseline: None,
            vertical_align: VerticalAlign::TOP,
        };
        (held, self.spaced)
    }
}

/// The last line known of a run of inline content, kept from one float to the
/// next: what comes before is not laid out again.
#[derive(Default)]
pub(crate) struct RunLines {
    /// First node of the run, and the number of those already laid out.
    run: Option<(NodeId, usize)>,
    line: Option<LineBefore>,
}

/// How the content before a float ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// With a `<br>`.
    Line,
    /// With a word that may go on after the float.
    Word,
    /// With something that a line may break after.
    Apart,
}

/// Nombre maximal de reprises pour placer une même ligne à côté de flottants.
const MAX_LINE_RETRIES: usize = 64;

/// Flottant placé dans le contexte de formatage en cours.
pub(crate) struct FloatBox {
    /// Boîte de marge, en coordonnées de page.
    rect: Rect,
    /// Vrai pour `float: left`.
    left: bool,
}

impl Engine<'_> {
    /// Whether what goes out of the box of `node` is hidden or scrolled;
    /// `clip` is for the painting only.
    /// The `overflow` of `<body>` is that of the window, unless the root
    /// element has one.
    fn hides_overflow(&self, node: NodeId, style: &ComputedStyle) -> bool {
        let clips = |style: &ComputedStyle| {
            style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible
        };
        let hides = [style.overflow_x, style.overflow_y]
            .iter()
            .any(|way| !matches!(way, Overflow::Visible | Overflow::Clip));
        let body = || {
            let root = self.doc.node(node).parent?;
            (self.doc.element(node)?.is_html("body") && self.doc.element(root)?.is_html("html"))
                .then(|| self.style(root))?
        };
        hides && body().is_none_or(|root| clips(root))
    }

    /// Vrai si la boîte établit un contexte de formatage de blocs : ses
    /// flottants ne débordent pas d'elle et ceux de l'extérieur ne
    /// l'atteignent pas.
    pub(crate) fn establishes_bfc(&self, node: NodeId, style: &ComputedStyle, mode: Width) -> bool {
        if mode != Width::Stretch
            || style.float != Float::None
            || style.is_out_of_flow()
            || style.flex_container
            || style.grid_container
            || style.flow_root
            || style.align_content != brookite::Alignment::Normal
            || self.hides_overflow(node, style)
            || style.clamped_lines().is_some()
            || style.contains_width()
            || matches!(
                style.display,
                Display::InlineBlock | Display::Table | Display::TableCell | Display::TableCaption
            )
        {
            return true;
        }
        // Élément racine, ou élément d'un conteneur flexible ou en grille.
        self.doc
            .node(node)
            .parent
            .and_then(|parent| self.style(parent))
            .is_none_or(|parent| parent.flex_container || parent.grid_container)
    }

    /// Vrai si un enfant de niveau bloc doit se ranger à côté des flottants
    /// plutôt que passer dessous.
    pub(crate) fn avoids_floats(&self, node: NodeId, style: &ComputedStyle) -> bool {
        style.flex_container
            || style.grid_container
            || style.display == Display::Table
            || self.hides_overflow(node, style)
            || style.contains_width()
            || self.intrinsic_size(node, style).is_some()
    }

    /// Bande libre entre les flottants sur la tranche verticale
    /// [`top`, `bottom`[ d'une boîte de contenu d'abscisse `x` et de largeur
    /// `width` : abscisses de ses bords gauche et droit.
    pub(crate) fn float_band(&self, top: f32, bottom: f32, x: f32, width: f32) -> (f32, f32) {
        let mut left = x;
        let mut right = x + width;
        for float in &self.floats {
            let rect = float.rect;
            if rect.h <= 0.0 || rect.y >= bottom || rect.y + rect.h <= top {
                continue;
            }
            if float.left {
                left = left.max(rect.x + rect.w);
            } else {
                right = right.min(rect.x);
            }
        }
        (left, right)
    }

    /// Ordonnée du bas des flottants que `clear` demande de dépasser.
    pub(crate) fn float_clearance(&self, clear: Clear) -> Option<f32> {
        self.floats
            .iter()
            .filter(|float| match clear {
                Clear::None => false,
                Clear::Left => float.left,
                Clear::Right => !float.left,
                Clear::Both => true,
            })
            .map(|float| float.rect.y + float.rect.h)
            .reduce(f32::max)
    }

    /// Ordonnée du bas du flottant le plus bas, s'il y en a.
    pub(crate) fn float_bottom(&self) -> Option<f32> {
        self.float_clearance(Clear::Both)
    }

    /// Plus petite ordonnée de bas de flottant située sous `y` : là où la
    /// bande libre peut s'élargir.
    fn float_next_edge(&self, y: f32) -> Option<f32> {
        self.floats
            .iter()
            .map(|float| float.rect.y + float.rect.h)
            .filter(|bottom| *bottom > y)
            .reduce(f32::min)
    }

    /// Ordonnée, à partir de `top`, où une boîte de largeur `needed` tient
    /// entre les flottants, et la bande libre à cet endroit.
    pub(crate) fn float_fit(
        &self,
        mut top: f32,
        height: f32,
        needed: f32,
        x: f32,
        width: f32,
    ) -> (f32, f32, f32) {
        loop {
            let (left, right) = self.float_band(top, top + height.max(1.0), x, width);
            let unobstructed = left <= x && right >= x + width;
            if unobstructed || right - left >= needed - 0.01 {
                return (top, left, right);
            }
            match self.float_next_edge(top) {
                Some(next) => top = next,
                None => return (top, left, right),
            }
        }
    }

    /// Lays out `run`, the content of the lines before a float, to know the
    /// last of them. `first` is true if they start the block. Only what came
    /// since the last float is, after the line that `known` holds.
    #[expect(clippy::too_many_arguments, reason = "explicit content box")]
    pub(crate) fn line_before_float(
        &mut self,
        run: &[NodeId],
        known: &mut RunLines,
        style: &Arc<ComputedStyle>,
        parent: NodeId,
        (x, y): (f32, f32),
        (width, height): (f32, Option<f32>),
        first: bool,
        depth: usize,
    ) -> Option<LineBefore> {
        let start = *run.first()?;
        if known.run.is_none_or(|(node, _)| node != start) {
            *known = RunLines::default();
        }
        let from = known.run.map_or(0, |(_, count)| count);
        let (before, new) = (known.line, run.get(from..)?);
        let mut waiting = Vec::new();
        if self.line_trials >= MAX_LINE_TRIALS
            || new
                .iter()
                .all(|node| self.makes_no_line(*node, style.white_space, &mut waiting, depth))
        {
            let spaced = new.iter().any(|node| self.doc.text(*node).is_some());
            if let Some(line) = &mut known.line {
                line.spaced |= spaced && line.used > 0.0;
            }
            return before;
        }
        let indent = if (first && before.is_none()) || style.text_indent_each_line {
            crate::first_line_indent(style, width)
        } else {
            0.0
        };
        let (waiting, floats) = (self.out_of_flow.len(), self.floats.len());
        let clamp = self.clamp.take();
        self.line_trials += 1;
        self.line_start = before.filter(|line| line.used > 0.0);
        let top = before.map_or(y, |line| line.top);
        let text = self.layout_inline(new, style, parent, x, top, (width, height), indent, depth);
        self.line_trials -= 1;
        self.clamp = clamp;
        self.out_of_flow.truncate(waiting);
        self.floats.truncate(floats);
        let line = text.layout.lines().last()?;
        let metrics = line.metrics();
        let bottom = top + metrics.block_max_coord;
        let mut spaced = false;
        let end = new
            .iter()
            .rev()
            .find_map(|node| self.end_of(*node, &mut spaced, depth))
            .unwrap_or(End::Apart);
        let line = if end == End::Line || line.break_reason() == BreakReason::Explicit {
            LineBefore {
                top: bottom,
                bottom,
                used: 0.0,
                spaced: false,
            }
        } else {
            LineBefore {
                top: top + metrics.block_min_coord,
                bottom,
                used: metrics.advance - metrics.hanging_advance,
                spaced: spaced && style.white_space.collapses(),
            }
        };
        if end != End::Word || spaced || new.len() > MAX_WORD_NODES {
            *known = RunLines {
                run: Some((start, run.len())),
                line: Some(line),
            };
        }
        Some(line)
    }

    /// How `node`, the last content before a float, ends; none if it has no
    /// content. `spaced` becomes true if a space comes after that content.
    fn end_of(&self, node: NodeId, spaced: &mut bool, depth: usize) -> Option<End> {
        if let Some(text) = self.doc.text(node) {
            *spaced |= text.ends_with(|c: char| c.is_ascii_whitespace());
            return (!text.trim_ascii().is_empty()).then_some(End::Word);
        }
        let style = self.style(node)?;
        if style.is_out_of_flow() {
            return None;
        }
        if style.display != Display::Inline {
            return Some(End::Apart);
        }
        let element = self.doc.element(node)?;
        if element.is_html("br") {
            return Some(End::Line);
        }
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);
        let inside = children
            .into_iter()
            .rev()
            .find_map(|child| self.end_of(child, spaced, depth + 1));
        // An image has a box and no content.
        inside.or_else(|| {
            (!self.makes_no_line(node, style.white_space, &mut Vec::new(), depth))
                .then_some(End::Apart)
        })
    }

    /// Met en page le flottant `node` et le place dans la boîte de contenu
    /// d'abscisse `x` et de largeur `width`, au plus haut à partir de `top`.
    /// It is not above the line `before`, if it comes after the start of one.
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    #[inline(never)]
    pub(crate) fn place_float(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        x: f32,
        width: f32,
        (top, before): (f32, Option<LineBefore>),
        cb_h: Option<f32>,
        depth: usize,
    ) -> Fragment {
        let margin = edges_px(style.margin, width);
        let waiting = self.out_of_flow.len();
        let space = Space {
            cb_w: width,
            cb_x: 0.0,
            y: 0.0,
            mode: Width::ShrinkToFit,
            cb_h,
            fixed_h: None,
            soft_h: false,
            through: false,
        };
        let fragment = self.layout_box(node, style, space, depth);
        let outer_w = fragment.border_box.w + margin.left + margin.right;
        let outer_h = fragment.border_box.h + margin.top + margin.bottom;
        let top = before.map_or(top, |line| {
            let (left, right) = self.float_band(line.top, line.bottom, x, width);
            if right - left - line.used >= outer_w - PIXEL_PART {
                line.top
            } else {
                line.bottom
            }
        });
        // Un flottant ne monte pas au-dessus de ceux qui le précèdent.
        let mut top = self
            .floats
            .iter()
            .map(|float| float.rect.y)
            .fold(top, f32::max);
        if let Some(clear) = self.float_clearance(style.clear) {
            top = top.max(clear);
        }
        let (top, left, right) = self.float_fit(top, outer_h, outer_w, x, width);
        let is_left = style.float == Float::Left;
        let outer_x = if is_left { left } else { right - outer_w };
        let dx = outer_x + margin.left - fragment.border_box.x;
        let dy = top + margin.top - fragment.border_box.y;
        let mut fragment = Fragment::Box(fragment);
        // Its place among the floats is the one it has without its offset.
        let (rx, ry) = crate::relative_offset(style, (width, cb_h));
        fragment.translate(dx + rx, dy + ry);
        self.shift_out_of_flow(waiting, dx + rx, dy + ry);
        self.floats.push(FloatBox {
            rect: Rect {
                x: outer_x,
                y: top,
                w: outer_w,
                h: outer_h,
            },
            left: is_left,
        });
        fragment
    }

    /// Coupe les lignes de `layout`, d'origine (`x`, `y`) et de largeur
    /// `width`, en raccourcissant celles qui passent à côté d'un flottant ;
    /// `line_height` est la hauteur de ligne attendue. `last` is the rank of the
    /// line to stop at, when what follows holds nothing. `wraps` is false in a
    /// block whose text does not wrap: its lines never go down under a float.
    pub(crate) fn break_lines_around_floats(
        &self,
        layout: &mut TextLayout,
        x: f32,
        y: f32,
        width: f32,
        line_height: f32,
        wraps: bool,
        last: Option<usize>,
    ) {
        let mut rank = 0;
        let expected = line_height.max(1.0);
        let mut breaker = layout.break_lines();
        breaker.state_mut().set_layout_max_advance(width);
        let mut height = expected;
        let mut retries = 0;
        loop {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "ordonnée de ligne : précision d'un f32 suffisante"
            )]
            let top = y + breaker.state().line_y() as f32;
            let (left, right) = self.float_band(top, top + height, x, width);
            let state = breaker.state_mut();
            state.set_line_x(left - x);
            state.set_line_max_advance((right - left).max(0.0) + crate::SLACK);
            let Some(data) = breaker.break_next() else {
                break;
            };
            let YieldData::LineBreak(line) = data else {
                continue;
            };
            let narrowed = left > x + 0.01 || right < x + width - 0.01;
            if narrowed && retries < MAX_LINE_RETRIES {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "hauteur de ligne : précision d'un f32 suffisante"
                )]
                let real = (line.line_y_end - line.line_y_start) as f32;
                let content = line.metrics.advance - line.metrics.hanging_advance;
                if wraps
                    && content > right - left + 0.5
                    && let Some(next) = self.float_next_edge(top)
                {
                    // Le premier mot ne tient pas à côté du flottant : la
                    // ligne descend là où la bande s'élargit.
                    breaker.revert();
                    breaker.state_mut().set_line_y(f64::from(next - y));
                    retries += 1;
                    height = expected;
                    continue;
                }
                if real > height + 0.01 {
                    // Ligne plus haute que prévu : elle peut croiser d'autres
                    // flottants.
                    let (real_left, real_right) = self.float_band(top, top + real, x, width);
                    if real_left > left + 0.01 || real_right < right - 0.01 {
                        breaker.revert();
                        retries += 1;
                        height = real;
                        continue;
                    }
                }
            }
            if last == Some(rank) {
                break;
            }
            retries = 0;
            rank += 1;
            height = expected;
        }
        breaker.finish();
    }
}
