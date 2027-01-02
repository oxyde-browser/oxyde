//! Computed values of backgrounds, masks, shadows and spacing, for
//! `getComputedStyle`.

use brookite::{
    BackgroundStyle, BgBox, BgImage, BgRepeat, BgSize, ComputedStyle, Gradient, GradientShape,
    LineDirection, RadialExtent, Size, TextTransform, VerticalAlign,
};

use super::geometry::{color, position_text, px, radius_text};

/// The properties that [`value`] gives.
pub(super) const NAMES: &[&str] = &[
    "background-attachment",
    "background-clip",
    "background-image",
    "background-origin",
    "background-position",
    "background-position-x",
    "background-position-y",
    "background-repeat",
    "background-size",
    "box-shadow",
    "letter-spacing",
    "mask-image",
    "mask-position",
    "mask-size",
    "overflow-wrap",
    "text-indent",
    "text-transform",
    "vertical-align",
    "word-break",
    "list-style-type",
    "list-style-position",
    "word-spacing",
];

/// Computed value of the property `name`; none if it is not one of [`NAMES`].
/// `absolute` gives the address of an image from the one that is written.
pub(super) fn value(
    style: &ComputedStyle,
    name: &str,
    absolute: &dyn Fn(&str) -> String,
) -> Option<String> {
    let layers = if name.starts_with("mask") {
        style.mask.as_deref()
    } else {
        style.background.as_deref()
    };
    Some(match name {
        "background-attachment" => "scroll".to_owned(),
        "background-image" | "mask-image" => list(
            layers,
            |l| &l.images,
            "none",
            |image| image_text(image, style, absolute),
        ),
        "background-position" | "mask-position" => list(
            layers,
            |l| &l.positions,
            "0% 0%",
            |(x, y)| format!("{} {}", position_text(*x), position_text(*y)),
        ),
        "background-position-x" => list(layers, |l| &l.positions, "0%", |(x, _)| position_text(*x)),
        "background-position-y" => list(layers, |l| &l.positions, "0%", |(_, y)| position_text(*y)),
        "background-size" | "mask-size" => list(
            layers,
            |l| &l.sizes,
            "auto",
            |size| match size {
                BgSize::Cover => "cover".to_owned(),
                BgSize::Contain => "contain".to_owned(),
                BgSize::Explicit(None, None) => "auto".to_owned(),
                BgSize::Explicit(w, h) => {
                    let side = |side: &Option<Size>| side.map_or_else(|| "auto".to_owned(), length);
                    format!("{} {}", side(w), side(h))
                }
            },
        ),
        "background-repeat" => list(
            layers,
            |l| &l.repeats,
            "repeat",
            |repeat| {
                match repeat {
                    (BgRepeat::Repeat, BgRepeat::Repeat) => "repeat",
                    (BgRepeat::NoRepeat, BgRepeat::NoRepeat) => "no-repeat",
                    (BgRepeat::Repeat, BgRepeat::NoRepeat) => "repeat-x",
                    (BgRepeat::NoRepeat, BgRepeat::Repeat) => "repeat-y",
                }
                .to_owned()
            },
        ),
        "background-origin" => list(layers, |l| &l.origins, "padding-box", box_text),
        "background-clip" => list(layers, |l| &l.clips, "border-box", box_text),
        "box-shadow" => match style.box_shadow.as_deref() {
            Some(shadows) if !shadows.is_empty() => shadows
                .iter()
                .map(|shadow| {
                    format!(
                        "{} {} {} {} {}{}",
                        color(shadow.color.unwrap_or(style.color)),
                        length(shadow.dx),
                        length(shadow.dy),
                        length(shadow.blur),
                        length(shadow.spread),
                        if shadow.inset { " inset" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "none".to_owned(),
        },
        "letter-spacing" if style.letter_spacing == 0.0 => "normal".to_owned(),
        "letter-spacing" => px(style.letter_spacing),
        "word-spacing" => px(style.word_spacing),
        "text-indent" => length(style.text_indent),
        "text-transform" => match style.text_transform {
            TextTransform::None => "none",
            TextTransform::Uppercase => "uppercase",
            TextTransform::Lowercase => "lowercase",
            TextTransform::Capitalize => "capitalize",
        }
        .to_owned(),
        "vertical-align" => match style.vertical_align {
            VerticalAlign::Baseline => "baseline",
            VerticalAlign::Top => "top",
            VerticalAlign::TextTop => "text-top",
            VerticalAlign::Middle => "middle",
            VerticalAlign::Bottom => "bottom",
            VerticalAlign::TextBottom => "text-bottom",
            VerticalAlign::Sub => "sub",
            VerticalAlign::Super => "super",
            VerticalAlign::Offset(offset) => return Some(px(offset)),
        }
        .to_owned(),
        "list-style-type" => match style.list_text.as_deref() {
            Some([brookite::ContentItem::Text(text)]) => format!("{text:?}"),
            _ => style.list_style.name().to_owned(),
        },
        "list-style-position" => if style.list_inside {
            "inside"
        } else {
            "outside"
        }
        .to_owned(),
        "word-break" => match style.word_break {
            brookite::WordBreak::Normal => "normal",
            brookite::WordBreak::BreakAll => "break-all",
            brookite::WordBreak::KeepAll => "keep-all",
        }
        .to_owned(),
        "overflow-wrap" => match style.overflow_wrap {
            brookite::OverflowWrap::Normal => "normal",
            brookite::OverflowWrap::Anywhere => "anywhere",
            brookite::OverflowWrap::BreakWord => "break-word",
        }
        .to_owned(),
        _ => return None,
    })
}

/// A length or a percentage, as it is computed.
fn length(size: Size) -> String {
    match size {
        Size::Calc { px: fixed, percent } => {
            let sign = if fixed < 0.0 { '-' } else { '+' };
            format!("calc({percent}% {sign} {})", px(fixed.abs()))
        }
        other => radius_text(other),
    }
}

/// The values of one property for each layer, or `initial` without a layer.
fn list<T>(
    layers: Option<&BackgroundStyle>,
    values: impl Fn(&BackgroundStyle) -> &Vec<T>,
    initial: &str,
    text: impl Fn(&T) -> String,
) -> String {
    match layers.map(values) {
        Some(values) if !values.is_empty() => {
            values.iter().map(text).collect::<Vec<_>>().join(", ")
        }
        _ => initial.to_owned(),
    }
}

fn box_text(area: &BgBox) -> String {
    match area {
        BgBox::Border => "border-box",
        BgBox::Padding => "padding-box",
        BgBox::Content => "content-box",
    }
    .to_owned()
}

fn image_text(
    image: &BgImage<Size>,
    style: &ComputedStyle,
    absolute: &dyn Fn(&str) -> String,
) -> String {
    match image {
        BgImage::None => "none".to_owned(),
        BgImage::Url(url) => {
            let url = absolute(url).replace('\\', "\\\\").replace('"', "\\\"");
            format!("url(\"{url}\")")
        }
        BgImage::Gradient(gradient) => gradient_text(gradient, style),
    }
}

fn gradient_text(gradient: &Gradient<Size>, style: &ComputedStyle) -> String {
    let mut parts = Vec::new();
    let kind = match &gradient.shape {
        GradientShape::Linear(direction) => {
            parts.extend(direction_text(*direction));
            "linear"
        }
        GradientShape::Radial {
            circle,
            extent,
            center: (x, y),
        } => {
            let extent = match extent {
                RadialExtent::ClosestSide => "closest-side".to_owned(),
                RadialExtent::FarthestSide => "farthest-side".to_owned(),
                RadialExtent::ClosestCorner => "closest-corner".to_owned(),
                RadialExtent::FarthestCorner => String::new(),
                RadialExtent::Explicit(x, None) => length(*x),
                RadialExtent::Explicit(x, Some(y)) => format!("{} {}", length(*x), length(*y)),
            };
            let (x, y) = (position_text(*x), position_text(*y));
            let place = if (x.as_str(), y.as_str()) == ("50%", "50%") {
                String::new()
            } else {
                format!("at {x} {y}")
            };
            // A single length is the radius of a circle.
            let shape = if *circle && !extent.ends_with("px") {
                "circle"
            } else {
                ""
            };
            let words: Vec<_> = [shape, extent.as_str(), place.as_str()]
                .into_iter()
                .filter(|word| !word.is_empty())
                .collect();
            parts.extend((!words.is_empty()).then(|| words.join(" ")));
            "radial"
        }
    };
    parts.extend(gradient.stops.iter().map(|stop| {
        let own = color(stop.color.unwrap_or(style.color));
        match stop.position {
            Some(position) => format!("{own} {}", length(position)),
            None => own,
        }
    }));
    let repeating = if gradient.repeating { "repeating-" } else { "" };
    format!("{repeating}{kind}-gradient({})", parts.join(", "))
}

/// The direction of a linear gradient; none for the initial one, downwards.
fn direction_text(direction: LineDirection) -> Option<String> {
    match direction {
        LineDirection::Angle(radians) => {
            let degrees = (f64::from(radians.to_degrees()) * 1000.0).round() / 1000.0;
            (degrees != 180.0).then(|| format!("{degrees}deg"))
        }
        LineDirection::Corner {
            horizontal,
            vertical,
        } => {
            let horizontal = match horizontal {
                0 => "",
                side if side < 0 => "left",
                _ => "right",
            };
            let vertical = match vertical {
                0 => "",
                side if side < 0 => "top",
                _ => "bottom",
            };
            if horizontal.is_empty() && vertical == "bottom" {
                return None;
            }
            let both = format!("to {horizontal} {vertical}");
            Some(both.split_whitespace().collect::<Vec<_>>().join(" "))
        }
    }
}
