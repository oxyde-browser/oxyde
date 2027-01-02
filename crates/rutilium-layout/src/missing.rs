//! Images that are not to come: their `alt` stands for them.

use std::sync::Arc;

use brookite::{Display, Float, Overflow, Size, SizeKeyword};
use rutilium_dom::QuirksMode;

use crate::{Engine, MISSING_IMAGE};

impl Engine<'_> {
    /// Notes the text of each image that failed, and makes its box that of an
    /// element that holds this text. The size of the image only applies if it
    /// is not in a line.
    ///
    /// An image without `alt` keeps its box if it has a width and a height. In
    /// quirks mode, one with an `alt` does too.
    ///
    /// LIMIT: the icon that browsers put before the text is not drawn, nor the
    /// text in the boxes that stay.
    pub(super) fn replace_missing_images(&mut self) {
        let quirks = self.doc.quirks_mode == QuirksMode::Quirks;
        for index in 0..self.doc.len() {
            let Some(node) = self.doc.id_from_index(index) else {
                continue;
            };
            let Some(element) = self.doc.element(node).filter(|el| el.is_html("img")) else {
                continue;
            };
            let Some(style) = self.style(node) else {
                continue;
            };
            if (self.intrinsic)(node) != Some(MISSING_IMAGE) {
                continue;
            }
            let alt = element.attr("alt");
            let Some(text) = alt
                .or_else(|| element.attr("title"))
                .filter(|text| !text.is_empty())
            else {
                continue;
            };
            let text = text.to_owned();
            let item = self
                .doc
                .flat_parent(node)
                .and_then(|parent| self.style(parent))
                .is_some_and(|parent| crate::holds_items(parent));
            let inline = (style.replaced_inline || style.display == Display::Inline)
                && style.float == Float::None
                && !style.is_out_of_flow()
                && !item;
            let sized = style.width != Size::Auto && style.height != Size::Auto;
            if sized && (quirks || alt.is_none()) {
                continue;
            }
            let mut shown = (**style).clone();
            if inline {
                (shown.width, shown.height) = (Size::Auto, Size::Auto);
                shown.width_keyword = SizeKeyword::None;
                shown.aspect_ratio = None;
                shown.display = Display::InlineBlock;
            } else {
                // The text does not go out of the box of the image.
                (shown.overflow_x, shown.overflow_y) = (Overflow::Clip, Overflow::Clip);
            }
            (shown.flex_container, shown.grid_container) = (false, false);
            self.limits.insert(node, Arc::new(shown));
            self.missing.insert(node, text);
        }
    }
}
