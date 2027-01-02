//! `min-width` and `max-width` that the content gives (`fit-content`…).
//!
//! The boxes around an element ask for its limits before they know its
//! content: these widths are measured first, from the inside out, and take
//! the place of the keywords in the styles that the layout reads.

use std::sync::Arc;

use brookite::{ComputedStyle, Display, Size, SizeKeyword};
use rutilium_dom::NodeId;

use crate::{Engine, MAX_DEPTH, Space, Width, edges_px};

impl Engine<'_> {
    /// Measures the content of the elements that have such a limit.
    pub(super) fn measure_limits(&mut self, width: f32) {
        let mut nodes: Vec<(usize, NodeId)> = (0..self.doc.len())
            .filter_map(|index| self.doc.id_from_index(index))
            .filter(|node| {
                self.styles.get(*node).is_some_and(|style| {
                    (is_content(style.min_width) || is_content(style.max_width))
                        && !matches!(
                            style.display,
                            Display::None | Display::Contents | Display::Inline
                        )
                })
            })
            .filter_map(|node| Some((self.shown_depth(node)?, node)))
            .collect();
        nodes.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        for (depth, node) in nodes {
            if let Some(style) = self.styles.get(node).cloned() {
                let measured = self.with_limits(node, &style, (width, depth));
                self.limits.insert(node, Arc::new(measured));
            }
        }
    }

    /// How deep `node` is in the flat tree, if it is shown.
    fn shown_depth(&self, node: NodeId) -> Option<usize> {
        let mut depth = 0;
        let mut at = node;
        while let Some(parent) = self.doc.flat_parent(at) {
            if self
                .styles
                .get(parent)
                .is_some_and(|style| style.display == Display::None)
            {
                return None;
            }
            depth += 1;
            at = parent;
        }
        (at == self.doc.root() && depth < MAX_DEPTH).then_some(depth)
    }

    /// `style`, that of `node`, with its limits in pixels.
    fn with_limits(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        (width, depth): (f32, usize),
    ) -> ComputedStyle {
        let mut free = (**style).clone();
        (free.min_width, free.max_width) = (Size::Auto, Size::Auto);
        free.width = Size::Auto;
        free.width_keyword = SizeKeyword::MaxContent;
        let free = Arc::new(free);
        let space = Space {
            cb_w: width,
            cb_x: 0.0,
            y: 0.0,
            mode: Width::ShrinkToFit,
            cb_h: None,
            fixed_h: None,
            soft_h: false,
            through: false,
        };
        let fragment = self.layout_box(node, &free, space, depth);
        // Only a measure: nothing of it stays.
        self.out_of_flow.clear();
        self.floats.clear();
        self.overlays.clear();
        self.escaping = crate::margins::Margins::default();
        self.awaits_height = false;

        let pad = edges_px(free.padding, width);
        let bw = free.border_widths();
        let extras = pad.left + pad.right + bw.left + bw.right;
        let max = (fragment.border_box.w - extras).max(0.0);
        let min = if fragment.children.is_empty() || self.intrinsic_size(node, &free).is_some() {
            max
        } else {
            self.min_content_of(Some(node), &free, &fragment.children)
                .min(max)
        };
        let outer = if style.border_box { extras } else { 0.0 };
        let (min, max) = (min + outer, max + outer);
        let margin = edges_px(free.margin, width);
        let around = margin.left + margin.right + extras - outer;
        let limit = |size: Size| match size {
            Size::Content(SizeKeyword::MinContent) => Size::Px(min),
            Size::Content(SizeKeyword::MaxContent) => Size::Px(max),
            Size::Content(_) => Size::Fit { min, max, around },
            _ => size,
        };
        let mut measured = (**style).clone();
        measured.min_width = limit(style.min_width);
        measured.max_width = limit(style.max_width);
        measured
    }
}

fn is_content(size: Size) -> bool {
    matches!(size, Size::Content(_))
}
