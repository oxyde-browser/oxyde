//! Images that are not to come: their `alt` stands for them.

use std::sync::Arc;

use brookite::{Display, Size, SizeKeyword};
use rutilium_dom::QuirksMode;

use crate::{Engine, MISSING_IMAGE};

impl Engine<'_> {
    /// Notes the text of each image that failed, and makes its box that of an
    /// element that holds this text: the size of the image does not apply.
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
            let sized = style.width != Size::Auto && style.height != Size::Auto;
            if sized && (quirks || alt.is_none()) {
                continue;
            }
            let text = text.to_owned();
            let mut shown = (**style).clone();
            (shown.width, shown.height) = (Size::Auto, Size::Auto);
            shown.width_keyword = SizeKeyword::None;
            shown.aspect_ratio = None;
            (shown.flex_container, shown.grid_container) = (false, false);
            if shown.display == Display::Inline {
                shown.display = Display::InlineBlock;
            }
            self.limits.insert(node, Arc::new(shown));
            self.missing.insert(node, text);
        }
    }
}
