//! Vertical margins that touch each other (CSS 2 §8.3.1).
//!
//! The margins of a box and of its first and last children are one when
//! nothing lies between them: no border, no padding, no line. Where a box
//! goes then depends on what it holds, which is not laid out yet: the
//! margins above a box are read from the styles first, going down its first
//! children. Those below it are known once it is laid out.
//!
//! LIMITS: in quirks mode, the margins that the browser gives to the first
//! paragraph of a page or of a cell count like any other.

use brookite::{Clear, ComputedStyle, Display, Float};
use rutilium_dom::NodeId;

use crate::{Engine, MAX_DEPTH, Width, edges_px, px, resolve_height, without_box};

/// Margins that touch each other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Margins {
    /// The largest one.
    most: f32,
    /// The most negative one.
    least: f32,
}

impl Margins {
    /// The same with one more.
    pub(crate) fn and(self, margin: f32) -> Self {
        Self {
            most: self.most.max(margin),
            least: self.least.min(margin),
        }
    }

    /// Both sets in one.
    pub(crate) fn with(self, other: Self) -> Self {
        self.and(other.most).and(other.least)
    }

    /// The distance that they make together.
    pub(crate) fn sum(self) -> f32 {
        self.most + self.least
    }
}

/// Edges of a box that the margins of its children go through.
#[derive(Clone, Copy, Default)]
pub(crate) struct Open {
    pub(crate) top: bool,
    pub(crate) bottom: bool,
    /// True if nothing but its content keeps its top from its bottom.
    flat: bool,
}

/// What there is above a box.
#[derive(Clone, Copy)]
pub(crate) struct Above {
    /// Its top margin, and those of its content that touch it.
    pub(crate) margins: Margins,
    /// The same without its bottom margin, if it is one of them.
    pub(crate) top: Margins,
    /// True if the box takes no height: its bottom margin is then one of
    /// them, as are all those of its content.
    pub(crate) through: bool,
    /// Width of the floats among its first children, where it is known.
    floats: f32,
}

/// Where the margins above a box start: the height at which nothing keeps
/// them apart any more, and those met so far.
#[derive(Clone, Copy, Default)]
pub(crate) struct Strut {
    pub(crate) from: f32,
    pub(crate) margins: Margins,
}

impl Strut {
    /// The same with other margins.
    pub(crate) fn with(self, margins: Margins) -> Self {
        Self {
            from: self.from,
            margins: self.margins.with(margins),
        }
    }

    /// Where the margins end.
    pub(crate) fn end(self) -> f32 {
        self.from + self.margins.sum()
    }
}

/// [`Above`], with the width and height it was worked out for.
pub(crate) type Known = ((u32, Option<u32>), Above);

impl Engine<'_> {
    /// Edges of the box of `node` that are open, in a parent of content
    /// height `cb_h`.
    pub(crate) fn open_edges(
        &self,
        node: NodeId,
        style: &ComputedStyle,
        mode: Width,
        (cb_w, cb_h): (f32, Option<f32>),
    ) -> Open {
        let flows = matches!(
            style.display,
            Display::Block | Display::ListItem | Display::Inline
        );
        if !flows
            || self.establishes_bfc(node, style, mode)
            || self.intrinsic_size(node, style).is_some()
            || self
                .doc
                .element(node)
                .is_some_and(|e| e.is_html("fieldset") || e.is_html("button"))
        {
            return Open::default();
        }
        let bw = style.border_widths();
        let pad = edges_px(style.padding, cb_w);
        let top = bw.top == 0.0 && pad.top == 0.0;
        let bottom = bw.bottom == 0.0 && pad.bottom == 0.0;
        let height = resolve_height(style.height, cb_h);
        let free = style.aspect_ratio.is_none()
            && resolve_height(style.min_height, cb_h).is_none_or(|least| least <= 0.0);
        let none = height.is_none_or(|height| height <= 0.0)
            || resolve_height(style.max_height, cb_h).is_some_and(|most| most <= 0.0);
        Open {
            top,
            bottom: bottom && height.is_none() && style.aspect_ratio.is_none(),
            flat: top && bottom && free && none,
        }
    }

    /// Margins above the block `node`, of style `style`, in a parent of
    /// content width `width` and height `height`, after the margins `strut`.
    pub(crate) fn margins_above(
        &mut self,
        node: NodeId,
        style: &ComputedStyle,
        (width, height): (f32, Option<f32>),
        strut: Strut,
        depth: usize,
    ) -> Above {
        let space = (width.to_bits(), height.map(f32::to_bits));
        // Floats hold down what has `clear`, from one place and not another.
        let keep = self.floats.is_empty();
        if keep
            && let Some((known, above)) = self.tops.get(&node)
            && *known == space
        {
            return *above;
        }
        let open = self.open_edges(node, style, Width::Stretch, (width, height));
        let own = Margins::default().and(px(style.margin.top, width));
        let mut above = Above {
            margins: own,
            top: own,
            through: open.flat,
            floats: 0.0,
        };
        if open.top && depth < MAX_DEPTH {
            self.margins_of_first(node, style, (width, height), strut, depth, &mut above);
        }
        above.top = above.margins;
        if above.through {
            above.margins = above.margins.and(px(style.margin.bottom, width));
        }
        if keep {
            self.tops.insert(node, (space, above));
        }
        above
    }

    /// Adds to `above` the margins of the first children of `node`.
    fn margins_of_first(
        &mut self,
        node: NodeId,
        style: &ComputedStyle,
        (width, height): (f32, Option<f32>),
        strut: Strut,
        depth: usize,
        above: &mut Above,
    ) {
        let pad = edges_px(style.padding, width);
        let bw = style.border_widths();
        let extras = pad.left + pad.right + bw.left + bw.right;
        let inner = match style.width.resolve(width) {
            Some(own) if style.border_box => own - extras,
            Some(own) => own,
            None => width - extras - px(style.margin.left, width) - px(style.margin.right, width),
        }
        .max(0.0);
        let inner_h = resolve_height(style.height, height);
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);
        let mut floating = false;
        for child in children {
            if let Some(float) = self.style(child).filter(|s| s.float != Float::None)
                && !float.is_out_of_flow()
            {
                floating = true;
                above.floats += float.width.resolve(inner).unwrap_or(0.0);
                continue;
            }
            if self.makes_no_line(child, style.white_space, &mut Vec::new(), depth) {
                continue;
            }
            let Some(mut child_style) = self.style(child).cloned() else {
                above.through = false;
                return;
            };
            if !self.is_block_level(child, depth) || floating && child_style.clear != Clear::None {
                above.through = false;
                return;
            }
            if self.is_table_part(child) {
                // In an anonymous table, which has no margins.
                above.through = false;
                return;
            }
            if child_style.display == Display::Inline {
                without_box(&mut child_style);
            }
            let size = (inner, inner_h);
            let strut = strut.with(above.margins);
            let first = self.margins_above(child, &child_style, size, strut, depth + 1);
            if self
                .float_clearance(child_style.clear)
                .is_some_and(|clear| clear > strut.with(first.top).end())
            {
                above.through = false;
                return;
            }
            let beside = |width: f32| width + above.floats <= inner + 0.01;
            if above.floats > 0.0
                && self.avoids_floats(child, &child_style)
                && !child_style.width.resolve(inner).is_none_or(beside)
            {
                above.through = false;
                return;
            }
            above.floats += first.floats;
            above.margins = above.margins.with(first.margins);
            if !first.through {
                above.through = false;
                return;
            }
        }
    }
}
