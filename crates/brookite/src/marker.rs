//! `::marker`: the bullet, the number or the triangle of a list item.

use std::sync::Arc;

use crate::properties::{ContentItem, Side};
use crate::style::{
    BorderStyle, ComputedStyle, Display, Edges, ListStyle, Size, TextTransform, WhiteSpace,
};

impl ComputedStyle {
    /// Whether the marker of this list item is the first thing in its text.
    #[must_use]
    pub fn has_inner_marker(&self) -> bool {
        self.display == Display::ListItem && self.list_inside && self.list_style != ListStyle::None
    }
}

/// Style of the marker of a list item of style `item`. `plain` is that of an
/// element in it that no rule reaches, and `declared` what the rules of the
/// page make of it: a marker only takes their colour, their font, their
/// spacing and their content (CSS Lists §3.1.1). LIMIT: not `text-transform`. An empty `content` stands for no marker, which
/// `hidden` asks for.
///
/// A marker with a shape is a box that stands on the base line, of the size
/// and at the place that Chromium gives it.
pub(crate) fn marker_style(
    item: &ComputedStyle,
    declared: &ComputedStyle,
    plain: ComputedStyle,
    hidden: bool,
) -> ComputedStyle {
    let mut style = ComputedStyle {
        display: Display::Inline,
        color: declared.color,
        font_size: declared.font_size,
        font_weight: declared.font_weight,
        italic: declared.italic,
        font_family: Arc::clone(&declared.font_family),
        letter_spacing: declared.letter_spacing,
        word_spacing: declared.word_spacing,
        content: declared.content.clone(),
        white_space: WhiteSpace::Pre,
        text_transform: TextTransform::None,
        ..plain
    };
    let nothing = |items: &[ContentItem]| {
        items
            .iter()
            .all(|item| matches!(item, ContentItem::Text(text) if text.is_empty()))
    };
    if hidden || style.content.as_deref().is_some_and(nothing) {
        style.content = Some(Arc::from(Vec::new()));
        return style;
    }
    if style.content.is_none() {
        style.content.clone_from(&item.list_text);
    }
    if style.content.is_some() || !item.list_inside {
        return style;
    }
    let em = style.font_size;
    let (size, color) = (0.66 * em, Some(style.color));
    match item.list_style {
        ListStyle::None | ListStyle::Decimal => return style,
        ListStyle::Disc | ListStyle::Circle | ListStyle::Square => {
            // In whole pixels, from the height of the letters.
            let ascent = (0.92 * em).round();
            let letter = (ascent * 2.0 / 3.0).floor();
            let side = ((letter + 1.0) / 2.0).floor();
            let below = ascent - (3.0 * (ascent - letter) / 2.0).floor() - side;
            style.width = Size::Px(side);
            style.height = Size::Px(side);
            style.border_box = true;
            style.margin.right = Size::Px(em + 1.0);
            style.margin.bottom = Size::Px(below);
            if item.list_style != ListStyle::Square {
                style.border_radius = [(Size::Percent(50.0), Size::Percent(50.0)); 4];
            }
            if item.list_style == ListStyle::Circle {
                style.border_width = Edges::all(1.0);
                style.border_style = Edges::all(BorderStyle::Solid);
                style.border_color = Edges::all(color);
            } else {
                style.background_color = style.color;
            }
        }
        // A triangle: one thick border between two others that do not show.
        ListStyle::DisclosureOpen | ListStyle::DisclosureClosed => {
            let open = item.list_style == ListStyle::DisclosureOpen;
            let (long, sides) = if open {
                (Side::Top, [Side::Left, Side::Right])
            } else {
                (Side::Left, [Side::Top, Side::Bottom])
            };
            let depth = 0.86 * size;
            style.width = Size::Px(0.0);
            style.height = Size::Px(0.0);
            style.border_style = Edges::all(BorderStyle::None);
            style.border_style.set(long, BorderStyle::Solid);
            style.border_width.set(long, depth);
            style.border_color.set(long, color);
            for side in sides {
                style.border_style.set(side, BorderStyle::Solid);
                style.border_width.set(side, size / 2.0);
                style
                    .border_color
                    .set(side, Some(crate::Color::TRANSPARENT));
            }
            style.margin.right = Size::Px(0.4 * em + if open { 0.0 } else { size - depth });
            if open {
                style.margin.bottom = Size::Px(0.07 * size);
            }
        }
    }
    style.display = Display::InlineBlock;
    style
}
