//! `filter` (CSS Filter Effects 1): the list of functions, and the effect of
//! those that change colours only.
//!
//! LIMITS: `url()` references to SVG filters are accepted and have no effect.

use std::sync::Arc;

use crate::syntax::{Token, matching_close, trim};
use crate::transform::{angle, number};
use crate::values::{Color, Length, parse_length};

/// The functions whose argument is an amount, a number or a percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    /// `brightness()`
    Brightness,
    /// `contrast()`
    Contrast,
    /// `grayscale()`
    Grayscale,
    /// `invert()`
    Invert,
    /// `opacity()`
    Opacity,
    /// `saturate()`
    Saturate,
    /// `sepia()`
    Sepia,
}

impl FilterKind {
    /// Amount that leaves the picture as it is.
    #[must_use]
    pub fn neutral(self) -> f32 {
        match self {
            Self::Brightness | Self::Contrast | Self::Opacity | Self::Saturate => 1.0,
            Self::Grayscale | Self::Invert | Self::Sepia => 0.0,
        }
    }

    /// Name of the function.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::Contrast => "contrast",
            Self::Grayscale => "grayscale",
            Self::Invert => "invert",
            Self::Opacity => "opacity",
            Self::Saturate => "saturate",
            Self::Sepia => "sepia",
        }
    }
}

/// One function of `filter`; `L` is the type of its lengths.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter<L> {
    /// `blur()`: the standard deviation.
    Blur(L),
    /// A function that takes an amount.
    Amount(FilterKind, f32),
    /// `hue-rotate()`, in radians.
    HueRotate(f32),
    /// `drop-shadow()`; without a colour, that of the text.
    DropShadow {
        /// Shift to the right.
        dx: L,
        /// Shift to the bottom.
        dy: L,
        /// Standard deviation of the blur.
        blur: L,
        /// Colour.
        color: Option<Color>,
    },
    /// `url()` and its address.
    Reference(Arc<str>),
}

impl<L: Copy> Filter<L> {
    /// The same function, its lengths converted.
    pub fn map<M>(self, convert: impl Fn(L) -> M) -> Filter<M> {
        match self {
            Self::Blur(radius) => Filter::Blur(convert(radius)),
            Self::Amount(kind, amount) => Filter::Amount(kind, amount),
            Self::HueRotate(angle) => Filter::HueRotate(angle),
            Self::DropShadow {
                dx,
                dy,
                blur,
                color,
            } => Filter::DropShadow {
                dx: convert(dx),
                dy: convert(dy),
                blur: convert(blur),
                color,
            },
            Self::Reference(address) => Filter::Reference(address),
        }
    }

    /// Effect on colours: for each of red, green and blue, from 0 to 1, the
    /// factors of the three components and a constant. `None` if the function
    /// does not change colours.
    #[must_use]
    pub fn color_matrix(&self) -> Option<ColorMatrix> {
        // `start + k × slope`, component by component.
        let mix = |k: f32, start: [[f32; 3]; 3], slope: [[f32; 3]; 3]| {
            ColorMatrix(std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    if column == 3 {
                        0.0
                    } else {
                        start[row][column] + k * slope[row][column]
                    }
                })
            }))
        };
        let same = |slope: f32, constant: f32| {
            ColorMatrix(std::array::from_fn(|row| {
                std::array::from_fn(|column| match column {
                    3 => constant,
                    _ if column == row => slope,
                    _ => 0.0,
                })
            }))
        };
        // Share of each component in the luminance, as the specification
        // rounds it.
        let gray = [[0.2126, 0.7152, 0.0722]; 3];
        let rest = [
            [0.7874, -0.7152, -0.0722],
            [-0.2126, 0.2848, -0.0722],
            [-0.2126, -0.7152, 0.9278],
        ];
        Some(match *self {
            Self::Amount(FilterKind::Brightness, k) => same(k, 0.0),
            Self::Amount(FilterKind::Contrast, k) => same(k, 0.5 - 0.5 * k),
            Self::Amount(FilterKind::Invert, k) => same(1.0 - 2.0 * k, k),
            Self::Amount(FilterKind::Grayscale, k) => mix(1.0 - k, gray, rest),
            Self::Amount(FilterKind::Saturate, k) => {
                let gray = [[0.213, 0.715, 0.072]; 3];
                let rest = [
                    [0.787, -0.715, -0.072],
                    [-0.213, 0.285, -0.072],
                    [-0.213, -0.715, 0.928],
                ];
                mix(k, gray, rest)
            }
            Self::Amount(FilterKind::Sepia, k) => {
                let sepia = [
                    [0.393, 0.769, 0.189],
                    [0.349, 0.686, 0.168],
                    [0.272, 0.534, 0.131],
                ];
                let rest = [
                    [0.607, -0.769, -0.189],
                    [-0.349, 0.314, -0.168],
                    [-0.272, -0.534, 0.869],
                ];
                mix(1.0 - k, sepia, rest)
            }
            Self::HueRotate(angle) => {
                let (sin, cos) = angle.sin_cos();
                let base = [[0.213, 0.715, 0.072]; 3];
                let by_cos = [
                    [0.787, -0.715, -0.072],
                    [-0.213, 0.285, -0.072],
                    [-0.213, -0.715, 0.928],
                ];
                let by_sin = [
                    [-0.213, -0.715, 0.928],
                    [0.143, 0.140, -0.283],
                    [-0.787, 0.715, 0.072],
                ];
                ColorMatrix(std::array::from_fn(|row| {
                    std::array::from_fn(|column| {
                        if column == 3 {
                            0.0
                        } else {
                            base[row][column]
                                + cos * by_cos[row][column]
                                + sin * by_sin[row][column]
                        }
                    })
                }))
            }
            Self::Amount(FilterKind::Opacity, _)
            | Self::Blur(_)
            | Self::DropShadow { .. }
            | Self::Reference(_) => return None,
        })
    }
}

/// See [`Filter::color_matrix`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorMatrix(pub [[f32; 4]; 3]);

impl ColorMatrix {
    /// The colour after the filter; its opacity does not change.
    #[must_use]
    pub fn apply(&self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        let input = [f32::from(r), f32::from(g), f32::from(b)];
        self.0.map(|[x, y, z, constant]| {
            let value = x * input[0] + y * input[1] + z * input[2] + constant * 255.0;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped between 0 and 255"
            )]
            {
                value.round().clamp(0.0, 255.0) as u8
            }
        })
    }
}

/// Parses `filter`: `none` (an empty list) or a list of functions.
#[must_use]
pub fn parse_filter(tokens: &[Token]) -> Option<Vec<Filter<Length>>> {
    let tokens = trim(tokens);
    if let [Token::Ident(word)] = tokens
        && word.eq_ignore_ascii_case("none")
    {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let name = match &tokens[at] {
            Token::Whitespace => {
                at += 1;
                continue;
            }
            Token::Url(address) => {
                out.push(Filter::Reference(Arc::from(address.trim())));
                at += 1;
                continue;
            }
            Token::Function(name) => name.to_ascii_lowercase(),
            _ => return None,
        };
        let close = matching_close(tokens, at);
        let inner = trim(tokens.get(at + 1..close)?);
        out.push(parse_function(&name, inner)?);
        at = close + 1;
    }
    (!out.is_empty()).then_some(out)
}

fn parse_function(name: &str, inner: &[Token]) -> Option<Filter<Length>> {
    let amount = |kind: FilterKind| {
        let amount = match inner {
            [] => 1.0,
            [token] => number(token).filter(|n| *n >= 0.0)?,
            _ => return None,
        };
        // Beyond 100 %, these functions do no more.
        let whole = matches!(
            kind,
            FilterKind::Grayscale | FilterKind::Invert | FilterKind::Opacity | FilterKind::Sepia
        );
        Some(Filter::Amount(
            kind,
            if whole { amount.min(1.0) } else { amount },
        ))
    };
    match name {
        "brightness" => amount(FilterKind::Brightness),
        "contrast" => amount(FilterKind::Contrast),
        "grayscale" => amount(FilterKind::Grayscale),
        "invert" => amount(FilterKind::Invert),
        "opacity" => amount(FilterKind::Opacity),
        "saturate" => amount(FilterKind::Saturate),
        "sepia" => amount(FilterKind::Sepia),
        "hue-rotate" => match inner {
            [] => Some(Filter::HueRotate(0.0)),
            [token] => angle(token).map(Filter::HueRotate),
            _ => None,
        },
        "blur" => match inner {
            [] => Some(Filter::Blur(Length::Px(0.0))),
            [token] => blur_radius(parse_length(token)?).map(Filter::Blur),
            _ => None,
        },
        // `box-shadow` takes a fourth length.
        "drop-shadow" if lengths(inner) > 3 => None,
        "drop-shadow" => match crate::background::parse_box_shadow(inner)?.as_slice() {
            [shadow] if !shadow.inset && shadow.spread == Length::Px(0.0) => {
                Some(Filter::DropShadow {
                    dx: shadow.dx,
                    dy: shadow.dy,
                    blur: blur_radius(shadow.blur)?,
                    color: shadow.color,
                })
            }
            _ => None,
        },
        "url" => match inner {
            [Token::Str(address)] => Some(Filter::Reference(Arc::from(address.as_str()))),
            _ => None,
        },
        _ => None,
    }
}

/// Number of lengths among the values of a shadow; a colour may have some
/// between its parentheses.
fn lengths(inner: &[Token]) -> usize {
    let mut count = 0;
    let mut at = 0;
    while let Some(token) = inner.get(at) {
        count += usize::from(parse_length(token).is_some());
        at = match token {
            Token::Function(_) => matching_close(inner, at),
            _ => at,
        } + 1;
    }
    count
}

/// A blur radius is neither negative nor a percentage.
fn blur_radius(length: Length) -> Option<Length> {
    match length {
        Length::Percent(_) => None,
        Length::Px(px) if px < 0.0 => None,
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    fn parse(text: &str) -> Option<Vec<Filter<Length>>> {
        parse_filter(&tokenize(text))
    }

    #[test]
    fn lists_of_functions_are_read() {
        assert_eq!(parse("none"), Some(vec![]));
        assert_eq!(
            parse("brightness(50%) invert() blur(3px)"),
            Some(vec![
                Filter::Amount(FilterKind::Brightness, 0.5),
                Filter::Amount(FilterKind::Invert, 1.0),
                Filter::Blur(Length::Px(3.0)),
            ])
        );
        assert_eq!(
            parse("grayscale(3)"),
            Some(vec![Filter::Amount(FilterKind::Grayscale, 1.0)])
        );
        for invalid in [
            "",
            "alpha(opacity=50)",
            "brightness(-1)",
            "blur(-1px)",
            "blur(10%)",
            "blur(1px, 2px)",
            "drop-shadow(1px 2px 3px 0px red)",
            "invert(1) none",
            "drop-shadow(inset 1px 1px)",
        ] {
            assert_eq!(parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn colors_change_as_in_chromium() {
        let color = |text: &str| {
            parse(text)
                .expect("filter")
                .iter()
                .filter_map(Filter::color_matrix)
                .fold([200, 100, 50], |color, matrix| matrix.apply(color))
        };
        assert_eq!(color("brightness(0) invert(1)"), [255, 255, 255]);
        assert_eq!(color("brightness(2)"), [255, 200, 100]);
        assert_eq!(color("invert(1)"), [55, 155, 205]);
        assert_eq!(color("grayscale(1)"), [118, 118, 118]);
        assert_eq!(color("contrast(0)"), [128, 128, 128]);
        assert_eq!(color("hue-rotate(360deg)"), [200, 100, 50]);
        assert_eq!(color("blur(2px)"), [200, 100, 50]);
    }
}
