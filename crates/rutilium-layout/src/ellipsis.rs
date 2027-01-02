//! Lines cut short: `text-overflow: ellipsis` and `-webkit-line-clamp`.
//!
//! The lines keep all their content, which scripts, the selection and the
//! search in the page still see; the fragment says where the painting of
//! each one stops, and carries the ellipsis that comes next.
//!
//! LIMITS: lines are cut at their right edge, whatever their direction. A box
//! that the user can scroll keeps its lines whole: the painting does not know
//! how far it is scrolled, and the end of the lines would never show.

use std::sync::Arc;

use brookite::{ComputedStyle, Overflow};
use rutilium_dom::NodeId;
use rutilium_text::parley::{Alignment, AlignmentOptions, PositionedLayoutItem};
use rutilium_text::{TextLayout, css_font_family};

use crate::{ANCHOR_BASE, Engine, TextFragment, brush, text_style};

/// A line whose end is replaced by an ellipsis.
#[derive(Clone)]
pub struct LineCut {
    /// Rank of the line.
    pub line: usize,
    /// Where its content stops, from the left of the fragment.
    pub x: f32,
    /// The ellipsis.
    pub ellipsis: Arc<TextLayout>,
    /// Top of the ellipsis, from the top of the fragment.
    pub y: f32,
}

/// What is not painted of a text.
#[derive(Clone, Default)]
pub struct Cuts {
    /// Lines cut short, in order.
    pub lines: Vec<LineCut>,
    /// Number of lines that show, if not all of them do.
    pub shown: Option<usize>,
    /// Ranks of the inline boxes that do not show.
    pub boxes: Vec<usize>,
}

/// Clamp on the lines of a block formatting context, while it is laid out.
pub(crate) struct Clamp {
    /// Lines left before the last one shown.
    pub(crate) left: usize,
    /// Bottom of the last line shown, once it is reached.
    pub(crate) bottom: Option<f32>,
    /// True if that line is also the last one of its block.
    pub(crate) ends_whole: bool,
    /// True if there are lines after the block of that line.
    pub(crate) left_out: bool,
    /// The same, known from a first layout: the line ends with an ellipsis.
    pub(crate) goes_on: bool,
}

impl Clamp {
    pub(crate) fn new(left: usize, goes_on: bool) -> Self {
        Self {
            left,
            bottom: None,
            ends_whole: false,
            left_out: false,
            goes_on,
        }
    }
}

impl Engine<'_> {
    /// Cuts the lines of `fragment`, in a block of style `style` and of width
    /// `width`, that go past it or past the clamp in force. Returns the
    /// height that the lines take.
    pub(crate) fn cut_lines(
        &mut self,
        fragment: &mut TextFragment,
        style: &ComputedStyle,
        parent: NodeId,
        width: f32,
    ) -> f32 {
        let count = fragment.layout.len();
        let mut height = fragment.layout.height();
        if !self.floats.is_empty()
            && let Some(line) = fragment.layout.lines().last()
        {
            // The lines may have gone down under a float.
            height = height.max(line.metrics().block_max_coord);
        }
        let mut last = None;
        if let Some(clamp) = &mut self.clamp {
            let left = clamp.left;
            clamp.left_out |= left == 0 && count > 0;
            if count > left {
                fragment.cuts.shown = Some(left);
                last = left.checked_sub(1);
                height = last
                    .and_then(|last| fragment.layout.get(last))
                    .map_or(0.0, |line| line.metrics().block_max_coord);
            } else if count == left && left > 0 {
                clamp.ends_whole = true;
                last = clamp.goes_on.then_some(left - 1);
            }
            clamp.left = left.saturating_sub(count);
        }
        let ends = style.ellipsis
            && matches!(style.overflow_x, Overflow::Hidden | Overflow::Clip)
            && !self.is_edited(parent);
        if !ends && fragment.cuts.shown.is_none() && last.is_none() {
            return height;
        }
        let layout = Arc::clone(&fragment.layout);
        let mut ellipsis: Option<Arc<TextLayout>> = None;
        for (rank, line) in layout.lines().enumerate() {
            let hidden = fragment.cuts.shown.is_some_and(|shown| rank >= shown);
            let boxes = line.items().filter_map(|item| match item {
                PositionedLayoutItem::InlineBox(placed) => {
                    Some((usize::try_from(placed.id).ok()?, placed.x + placed.width))
                }
                PositionedLayoutItem::GlyphRun(_) => None,
            });
            if hidden {
                fragment.cuts.boxes.extend(boxes.map(|(index, _)| index));
                continue;
            }
            // Right edges of the pieces of the line, from left to right.
            let mut edges: Vec<f32> = Vec::new();
            // The white space at the end, if what is out of the flow hides it
            // from the text library.
            let (mut spaces, mut hides) = (0.0, false);
            for item in line.items() {
                match item {
                    // A spacer: room, but nothing to see.
                    PositionedLayoutItem::GlyphRun(run) if run.run().font_size() == 0.0 => {}
                    PositionedLayoutItem::GlyphRun(run) => {
                        (spaces, hides) = (0.0, false);
                        for cluster in run.run().clusters() {
                            spaces = if cluster.is_space_or_nbsp() {
                                spaces + cluster.advance()
                            } else {
                                0.0
                            };
                        }
                        let mut x = run.offset();
                        for glyph in run.glyphs() {
                            x += glyph.advance;
                            edges.push(x);
                        }
                    }
                    PositionedLayoutItem::InlineBox(placed) if placed.id >= ANCHOR_BASE => {
                        hides = true;
                    }
                    PositionedLayoutItem::InlineBox(placed) => {
                        (spaces, hides) = (0.0, false);
                        edges.push(placed.x + placed.width);
                    }
                }
            }
            let hanging = if hides {
                spaces
            } else {
                line.metrics().hanging_advance
            };
            let end = edges.iter().copied().fold(0.0, f32::max) - hanging;
            let clamped = last == Some(rank);
            if !clamped && (!ends || end <= width + 0.05) {
                continue;
            }
            let mark = Arc::clone(
                ellipsis.get_or_insert_with(|| Arc::new(self.ellipsis_of(style, parent))),
            );
            let room = (width - mark.width()).max(0.0);
            // The first piece always shows, even if it leaves no room.
            let first = edges.iter().copied().find(|edge| *edge > 0.0);
            let x = if end <= room {
                end
            } else {
                edges
                    .iter()
                    .copied()
                    .filter(|edge| *edge <= room + 0.05)
                    .fold(first.unwrap_or(0.0), f32::max)
            };
            fragment.cuts.boxes.extend(
                boxes
                    .filter(|(_, edge)| *edge > x + 0.05)
                    .map(|(index, _)| index),
            );
            let baseline = mark.last_baseline().unwrap_or(0.0);
            fragment.cuts.lines.push(LineCut {
                line: rank,
                x,
                y: line.metrics().baseline - baseline,
                ellipsis: mark,
            });
        }
        height
    }

    /// True if the user is writing in `node`: its whole text shows.
    fn is_edited(&self, node: NodeId) -> bool {
        let Some(focus) = self.doc.focus() else {
            return false;
        };
        let editable = self.doc.element(focus).is_some_and(|element| {
            element.is_html("textarea") || element.has_attr("contenteditable")
        });
        editable
            && std::iter::successors(Some(node), |node| self.doc.flat_parent(*node))
                .any(|node| node == focus)
    }

    /// The ellipsis, in the style of the block that it ends the lines of.
    fn ellipsis_of(&mut self, style: &ComputedStyle, parent: NodeId) -> TextLayout {
        let family = css_font_family(&style.font_family);
        let root = text_style(style, &family, brush(style, parent, false));
        let mut builder = self
            .text
            .layouts
            .tree_builder(&mut self.text.fonts, 1.0, true, &root);
        builder.push_text("\u{2026}");
        let (mut layout, _) = builder.build();
        layout.break_all_lines(None);
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    }
}
