//! `transform` : fonctions de transformation et matrices affines (CSS
//! Transforms 1).
//!
//! The functions of a box compose in space ([`Solid`]), and the box is then
//! flattened onto the page ([`Solid::plane`]).
//!
//! KNOWN LIMITS: a box seen in perspective stays a parallelogram; the boxes that turn together in space are painted in
//! their order on the page, and not by depth; the third value of
//! `transform-origin` has no effect.

use crate::syntax::{Token, matching_close, split_top_level, trim};
use crate::values::{Length, parse_length};

/// Transformation affine du plan, notée comme `matrix(a, b, c, d, e, f)` :
/// `x' = a·x + c·y + e` et `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [f32; 6]);

impl Affine {
    /// La transformation identité.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// Translation de (`x`, `y`).
    #[must_use]
    pub fn translate(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// Mise à l'échelle.
    #[must_use]
    pub fn scale(x: f32, y: f32) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// Rotation de `radians` dans le sens des aiguilles d'une montre.
    #[must_use]
    pub fn rotate(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// Inclinaison d'angles `x` et `y`, en radians.
    #[must_use]
    pub fn skew(x: f32, y: f32) -> Self {
        Self([1.0, y.tan(), x.tan(), 1.0, 0.0, 0.0])
    }

    /// Composition : applique `inner` d'abord, puis `self`.
    #[must_use]
    pub fn then_inner(self, inner: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = inner.0;
        Self([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    /// Image du point (`x`, `y`).
    #[must_use]
    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Transformation réciproque ; `None` si la matrice n'est pas inversible
    /// (échelle nulle).
    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        Some(Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]))
    }

    /// Vrai pour l'identité.
    #[must_use]
    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// Plus petit rectangle (`x`, `y`, largeur, hauteur) aligné sur les axes
    /// qui contient l'image du rectangle donné.
    #[must_use]
    pub fn bounds(self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let corners = [
            self.apply(x, y),
            self.apply(x + w, y),
            self.apply(x, y + h),
            self.apply(x + w, y + h),
        ];
        let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
        let max_x = corners
            .iter()
            .map(|c| c.0)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
        let max_y = corners
            .iter()
            .map(|c| c.1)
            .fold(f32::NEG_INFINITY, f32::max);
        (min_x, min_y, max_x - min_x, max_y - min_y)
    }
}

/// Transformation of space: a 4 × 4 matrix by columns, as `matrix3d()` has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid(pub [f32; 16]);

impl Solid {
    /// The identity.
    pub const IDENTITY: Self = Self([
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);

    /// Translation.
    #[must_use]
    pub fn translate(x: f32, y: f32, z: f32) -> Self {
        let mut out = Self::IDENTITY;
        out.0[12..15].copy_from_slice(&[x, y, z]);
        out
    }

    /// Scale along each axis.
    #[must_use]
    pub fn scale(x: f32, y: f32, z: f32) -> Self {
        let mut out = Self::IDENTITY;
        (out.0[0], out.0[5], out.0[10]) = (x, y, z);
        out
    }

    /// Rotation of `radians` around `axis`; none around a null axis.
    #[must_use]
    pub fn turn(axis: [f32; 3], radians: f32) -> Self {
        let length = axis.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length == 0.0 || !length.is_finite() {
            return Self::IDENTITY;
        }
        let [x, y, z] = axis.map(|v| v / length);
        // A right angle leaves nothing of a side.
        let clean = |v: f32| if v.abs() < 2e-6 { 0.0 } else { v };
        let (sin, cos) = radians.sin_cos();
        let (sin, cos) = (clean(sin), clean(cos));
        let rest = 1.0 - cos;
        Self([
            x * x * rest + cos,
            x * y * rest + z * sin,
            x * z * rest - y * sin,
            0.0,
            x * y * rest - z * sin,
            y * y * rest + cos,
            y * z * rest + x * sin,
            0.0,
            x * z * rest + y * sin,
            y * z * rest - x * sin,
            z * z * rest + cos,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ])
    }

    /// View from `distance` in front of the page, one pixel at least.
    #[must_use]
    pub fn perspective(distance: f32) -> Self {
        let mut out = Self::IDENTITY;
        out.0[11] = -1.0 / distance.max(1.0);
        out
    }

    /// Composition: applies `inner` first, then `self`.
    #[must_use]
    pub fn then_inner(self, inner: Self) -> Self {
        let mut out = [0.0; 16];
        for (at, slot) in out.iter_mut().enumerate() {
            let (column, row) = (at / 4, at % 4);
            *slot = (0..4)
                .map(|k| self.0[4 * k + row] * inner.0[4 * column + k])
                .sum();
        }
        Self(out)
    }

    /// The same transformation, with (`x`, `y`) for origin.
    #[must_use]
    pub fn around(self, x: f32, y: f32) -> Self {
        Self::translate(x, y, 0.0)
            .then_inner(self)
            .then_inner(Self::translate(-x, -y, 0.0))
    }

    /// Effect on the page of its rectangle that starts at (`x`, `y`) and is
    /// `w` × `h` large. A perspective makes it a trapezium: the parallelogram
    /// closest to its corners stands for it.
    #[must_use]
    pub fn plane_over(self, x: f32, y: f32, w: f32, h: f32) -> Affine {
        let m = self.0;
        if (m[3], m[7]) == (0.0, 0.0) {
            return self.plane();
        }
        let corner = |x: f32, y: f32| {
            let depth = m[3] * x + m[7] * y + m[15];
            (depth > 1e-3).then(|| {
                let at = |row: usize| (m[row] * x + m[4 + row] * y + m[12 + row]) / depth;
                [at(0), at(1)]
            })
        };
        let corners = (
            corner(x, y),
            corner(x + w, y),
            corner(x, y + h),
            corner(x + w, y + h),
        );
        let (Some(a), Some(b), Some(c), Some(d)) = corners else {
            return self.plane_at(x + w / 2.0, y + h / 2.0);
        };
        if w <= 0.0 || h <= 0.0 {
            return self.plane_at(x, y);
        }
        let across = |i: usize| (b[i] - a[i] + d[i] - c[i]) / (2.0 * w);
        let down = |i: usize| (c[i] - a[i] + d[i] - b[i]) / (2.0 * h);
        let middle = |i: usize| (a[i] + b[i] + c[i] + d[i]) / 4.0;
        let (right, below) = ([across(0), across(1)], [down(0), down(1)]);
        let start = |i: usize| middle(i) - right[i] * (x + w / 2.0) - below[i] * (y + h / 2.0);
        Affine([right[0], right[1], below[0], below[1], start(0), start(1)])
    }

    /// Effect on the page of what surrounds its point (`x`, `y`).
    fn plane_at(self, x: f32, y: f32) -> Affine {
        // What holds at the origin, moved there and back.
        self.then_inner(Self::translate(x, y, 0.0))
            .plane()
            .then_inner(Affine::translate(-x, -y))
    }

    /// The same at the origin.
    #[must_use]
    pub fn plane(self) -> Affine {
        let m = self.0;
        let depth = m[15];
        if depth <= 0.0 {
            // Behind the eye.
            return Affine([0.0; 6]);
        }
        let (e, f) = (m[12] / depth, m[13] / depth);
        Affine([
            (m[0] - e * m[3]) / depth,
            (m[1] - f * m[3]) / depth,
            (m[4] - e * m[7]) / depth,
            (m[5] - f * m[7]) / depth,
            e,
            f,
        ])
    }

    /// True if the transformation does not leave the page (`matrix()` is
    /// enough to write it).
    #[must_use]
    pub fn is_flat(self) -> bool {
        let m = self.0;
        // A whole turn leaves a little behind it.
        let none = |v: f32| v.abs() < 1e-6;
        [m[2], m[3], m[6], m[7], m[8], m[9], m[11], m[14]]
            .into_iter()
            .all(none)
            && none(m[10] - 1.0)
            && none(m[15] - 1.0)
    }

    /// True if it shows the back of a box of the page.
    #[must_use]
    pub fn faces_away(self) -> bool {
        let m = self.0;
        // Depth of the vector that stands on the box, once transformed: a
        // mirror turns the plane around, and not the box.
        let minor = m[0] * m[5] - m[1] * m[4];
        let volume =
            m[10] * minor - m[9] * (m[0] * m[6] - m[2] * m[4]) + m[8] * (m[1] * m[6] - m[2] * m[5]);
        minor * volume < 0.0
    }
}

impl From<Affine> for Solid {
    fn from(plane: Affine) -> Self {
        let [a, b, c, d, e, f] = plane.0;
        let mut out = Self::IDENTITY;
        (out.0[0], out.0[1], out.0[4], out.0[5]) = (a, b, c, d);
        (out.0[12], out.0[13]) = (e, f);
        out
    }
}

/// Fonction de transformation ; `L` est le type des longueurs (spécifiées,
/// puis calculées).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransformFunction<L> {
    /// `translate(x, y)` ; un pourcentage se rapporte à la boîte de bordure.
    Translate(L, L),
    /// `scale(x, y)`
    Scale(f32, f32),
    /// `rotate(angle)`, en radians.
    Rotate(f32),
    /// `skew(x, y)`, en radians.
    Skew(f32, f32),
    /// `matrix(a, b, c, d, e, f)`
    Matrix([f32; 6]),
    /// `translate3d(x, y, z)`
    Translate3(L, L, L),
    /// `scale3d(x, y, z)`
    Scale3([f32; 3]),
    /// `rotate3d(x, y, z, angle)`, in radians.
    Turn([f32; 3], f32),
    /// `perspective(distance)`
    Perspective(L),
    /// `matrix3d(…)`
    Solid([f32; 16]),
}

impl<L: Copy> TransformFunction<L> {
    /// La même fonction, ses longueurs converties par `convert`.
    pub fn map<M>(self, convert: impl Fn(L) -> M) -> TransformFunction<M> {
        match self {
            Self::Translate(x, y) => TransformFunction::Translate(convert(x), convert(y)),
            Self::Scale(x, y) => TransformFunction::Scale(x, y),
            Self::Rotate(angle) => TransformFunction::Rotate(angle),
            Self::Skew(x, y) => TransformFunction::Skew(x, y),
            Self::Matrix(m) => TransformFunction::Matrix(m),
            Self::Translate3(x, y, z) => {
                TransformFunction::Translate3(convert(x), convert(y), convert(z))
            }
            Self::Scale3(scale) => TransformFunction::Scale3(scale),
            Self::Turn(axis, angle) => TransformFunction::Turn(axis, angle),
            Self::Perspective(distance) => TransformFunction::Perspective(convert(distance)),
            Self::Solid(m) => TransformFunction::Solid(m),
        }
    }
}

/// Angle en radians.
pub(crate) fn angle(token: &Token) -> Option<f32> {
    match token {
        Token::Number(v) if *v == 0.0 => Some(0.0),
        Token::Dimension(v, unit) => match unit.as_str() {
            "deg" => Some(v.to_radians()),
            "grad" => Some((v * 0.9).to_radians()),
            "rad" => Some(*v),
            "turn" => Some(v * std::f32::consts::TAU),
            _ => None,
        },
        _ => None,
    }
}

/// Nombre ; un pourcentage vaut sa fraction (`scale(50%)`).
pub(crate) fn number(token: &Token) -> Option<f32> {
    match token {
        Token::Number(v) => Some(*v),
        Token::Percentage(v) => Some(v / 100.0),
        _ => None,
    }
}

/// Arguments d'une fonction : un jeton par argument, séparés par des virgules.
fn arguments(inner: &[Token]) -> Option<Vec<&Token>> {
    split_top_level(inner, &Token::Comma)
        .into_iter()
        .map(|part| match trim(part) {
            [single] => Some(single),
            _ => None,
        })
        .collect()
}

/// Analyse la valeur de `transform` : `none` (liste vide) ou une suite de
/// fonctions.
#[must_use]
pub fn parse_transform(tokens: &[Token]) -> Option<Vec<TransformFunction<Length>>> {
    let tokens = trim(tokens);
    if let [Token::Ident(word)] = tokens
        && word.eq_ignore_ascii_case("none")
    {
        return Some(Vec::new());
    }
    let zero = Length::Px(0.0);
    let mut out = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let Token::Function(name) = &tokens[at] else {
            if tokens[at] == Token::Whitespace {
                at += 1;
                continue;
            }
            return None;
        };
        let close = matching_close(tokens, at);
        let args = arguments(tokens.get(at + 1..close)?)?;
        let lengths: Option<Vec<Length>> = args.iter().map(|t| parse_length(t)).collect();
        let numbers: Option<Vec<f32>> = args.iter().map(|t| number(t)).collect();
        let angles: Option<Vec<f32>> = args.iter().map(|t| angle(t)).collect();
        let function = match (name.as_str(), args.len()) {
            ("translate", 1) => TransformFunction::Translate(lengths?[0], zero),
            ("translate", 2) => {
                let l = lengths?;
                TransformFunction::Translate(l[0], l[1])
            }
            ("translatex", 1) => TransformFunction::Translate(lengths?[0], zero),
            ("translatey", 1) => TransformFunction::Translate(zero, lengths?[0]),
            ("translate3d", 3) => {
                let x = parse_length(args[0])?;
                let y = parse_length(args[1])?;
                match parse_length(args[2])? {
                    Length::Percent(_) => return None,
                    z => TransformFunction::Translate3(x, y, z),
                }
            }
            ("translatez", 1) => match lengths?[0] {
                Length::Percent(_) => return None,
                z => TransformFunction::Translate3(zero, zero, z),
            },
            ("scale", 1) => {
                let n = numbers?[0];
                TransformFunction::Scale(n, n)
            }
            ("scale", 2) => {
                let n = numbers?;
                TransformFunction::Scale(n[0], n[1])
            }
            ("scale3d", 3) => {
                let n = numbers?;
                TransformFunction::Scale3([n[0], n[1], n[2]])
            }
            ("scalex", 1) => TransformFunction::Scale(numbers?[0], 1.0),
            ("scaley", 1) => TransformFunction::Scale(1.0, numbers?[0]),
            ("scalez", 1) => TransformFunction::Scale3([1.0, 1.0, numbers?[0]]),
            ("rotate" | "rotatez", 1) => TransformFunction::Rotate(angles?[0]),
            ("rotatex", 1) => TransformFunction::Turn([1.0, 0.0, 0.0], angles?[0]),
            ("rotatey", 1) => TransformFunction::Turn([0.0, 1.0, 0.0], angles?[0]),
            ("rotate3d", 4) => {
                let axis = [number(args[0])?, number(args[1])?, number(args[2])?];
                TransformFunction::Turn(axis, angle(args[3])?)
            }
            ("skew", 1) => TransformFunction::Skew(angles?[0], 0.0),
            ("skew", 2) => {
                let a = angles?;
                TransformFunction::Skew(a[0], a[1])
            }
            ("skewx", 1) => TransformFunction::Skew(angles?[0], 0.0),
            ("skewy", 1) => TransformFunction::Skew(0.0, angles?[0]),
            ("matrix", 6) => {
                let n = numbers?;
                TransformFunction::Matrix([n[0], n[1], n[2], n[3], n[4], n[5]])
            }
            ("matrix3d", 16) => TransformFunction::Solid(numbers?.try_into().ok()?),
            ("perspective", 1) => match args[0] {
                // No perspective.
                Token::Ident(word) if word.eq_ignore_ascii_case("none") => {
                    TransformFunction::Solid(Solid::IDENTITY.0)
                }
                _ => match lengths?[0] {
                    Length::Percent(_) => return None,
                    Length::Px(distance) if distance < 0.0 => return None,
                    distance => TransformFunction::Perspective(distance),
                },
            },
            _ => return None,
        };
        out.push(function);
        at = close + 1;
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Jetons d'une valeur, les blancs retirés.
fn words(tokens: &[Token]) -> Vec<&Token> {
    tokens
        .iter()
        .filter(|token| **token != Token::Whitespace)
        .collect()
}

/// Vrai si la valeur est le seul mot-clé `none`.
fn is_none(words: &[&Token]) -> bool {
    matches!(words, [Token::Ident(word)] if word.eq_ignore_ascii_case("none"))
}

/// Analyse la valeur de `translate` : `none` (liste vide) ou une à trois
/// longueurs.
#[must_use]
pub fn parse_translate(tokens: &[Token]) -> Option<Vec<TransformFunction<Length>>> {
    let words = words(tokens);
    if is_none(&words) {
        return Some(Vec::new());
    }
    let lengths: Vec<Length> = words
        .iter()
        .map(|token| parse_length(token))
        .collect::<Option<_>>()?;
    let function = match lengths[..] {
        [x] => TransformFunction::Translate(x, Length::Px(0.0)),
        [x, y] => TransformFunction::Translate(x, y),
        // Pas de pourcentage sur l'axe z.
        [x, y, Length::Px(0.0)] => TransformFunction::Translate(x, y),
        [x, y, z] if !matches!(z, Length::Percent(_)) => TransformFunction::Translate3(x, y, z),
        _ => return None,
    };
    Some(vec![function])
}

/// Analyse la valeur de `scale` : `none` (liste vide) ou un à trois
/// nombres ou pourcentages.
#[must_use]
pub fn parse_scale(tokens: &[Token]) -> Option<Vec<TransformFunction<Length>>> {
    let words = words(tokens);
    if is_none(&words) {
        return Some(Vec::new());
    }
    let numbers: Vec<f32> = words
        .iter()
        .map(|token| number(token))
        .collect::<Option<_>>()?;
    let function = match numbers[..] {
        [n] => TransformFunction::Scale(n, n),
        [x, y] => TransformFunction::Scale(x, y),
        [x, y, 1.0] => TransformFunction::Scale(x, y),
        [x, y, z] => TransformFunction::Scale3([x, y, z]),
        _ => return None,
    };
    Some(vec![function])
}

/// Analyse la valeur de `rotate` : `none` (liste vide), un angle, ou un
/// axe (`x`, `y`, `z` ou trois nombres) et un angle, dans un ordre ou
/// l'autre.
#[must_use]
pub fn parse_rotate(tokens: &[Token]) -> Option<Vec<TransformFunction<Length>>> {
    let words = words(tokens);
    if is_none(&words) {
        return Some(Vec::new());
    }
    // Un zéro sans unité n'est pas un angle ici : il se confondrait avec
    // une coordonnée de l'axe.
    let turn = |token: &Token| match token {
        Token::Dimension(..) => angle(token),
        _ => None,
    };
    let (axis, radians) = match words[..] {
        [only] => (&words[..0], turn(only)?),
        [first, ..] if turn(first).is_some() => (&words[1..], turn(first)?),
        [.., last] => (&words[..words.len() - 1], turn(last)?),
        [] => return None,
    };
    let function = match axis {
        [] => TransformFunction::Rotate(radians),
        [Token::Ident(name)] => match name.to_ascii_lowercase().as_str() {
            "z" => TransformFunction::Rotate(radians),
            "x" => TransformFunction::Turn([1.0, 0.0, 0.0], radians),
            "y" => TransformFunction::Turn([0.0, 1.0, 0.0], radians),
            _ => return None,
        },
        [Token::Number(x), Token::Number(y), Token::Number(z)] => {
            if *x == 0.0 && *y == 0.0 && *z != 0.0 {
                TransformFunction::Rotate(radians * z.signum())
            } else {
                TransformFunction::Turn([*x, *y, *z], radians)
            }
        }
        _ => return None,
    };
    Some(vec![function])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    #[test]
    fn parses_function_lists() {
        let list = parse_transform(&tokenize("translate(10px, 50%) rotate(90deg) scale(2)"))
            .expect("liste valide");
        assert_eq!(
            list,
            vec![
                TransformFunction::Translate(Length::Px(10.0), Length::Percent(50.0)),
                TransformFunction::Rotate(std::f32::consts::FRAC_PI_2),
                TransformFunction::Scale(2.0, 2.0),
            ]
        );
        assert_eq!(parse_transform(&tokenize("none")), Some(Vec::new()));
        assert_eq!(parse_transform(&tokenize("rotate(10px)")), None);
        assert_eq!(parse_transform(&tokenize("translate(1px 2px)")), None);
    }

    #[test]
    fn parses_individual_properties() {
        let quarter = std::f32::consts::FRAC_PI_2;
        assert_eq!(
            parse_translate(&tokenize("10px 50%")),
            Some(vec![TransformFunction::Translate(
                Length::Px(10.0),
                Length::Percent(50.0)
            )])
        );
        assert_eq!(parse_translate(&tokenize("none")), Some(Vec::new()));
        assert_eq!(parse_translate(&tokenize("1px 2px 3%")), None);
        assert_eq!(
            parse_scale(&tokenize("2 50%")),
            Some(vec![TransformFunction::Scale(2.0, 0.5)])
        );
        assert_eq!(parse_scale(&tokenize("1 2 3 4")), None);
        assert_eq!(
            parse_rotate(&tokenize("90deg")),
            Some(vec![TransformFunction::Rotate(quarter)])
        );
        assert_eq!(
            parse_rotate(&tokenize("0 0 -1 90deg")),
            Some(vec![TransformFunction::Rotate(-quarter)])
        );
        assert_eq!(
            parse_rotate(&tokenize("90deg z")),
            Some(vec![TransformFunction::Rotate(quarter)])
        );
        assert_eq!(
            parse_rotate(&tokenize("x 90deg")),
            Some(vec![TransformFunction::Turn([1.0, 0.0, 0.0], quarter)])
        );
        assert_eq!(parse_rotate(&tokenize("90")), None);
        assert_eq!(parse_rotate(&tokenize("w 90deg")), None);
    }

    #[test]
    fn composes_and_inverts() {
        // Translation puis échelle, dans l'ordre CSS : l'échelle s'applique d'abord.
        let m = Affine::translate(10.0, 0.0).then_inner(Affine::scale(2.0, 2.0));
        assert_eq!(m.apply(1.0, 1.0), (12.0, 2.0));
        let back = m.inverse().expect("inversible");
        assert_eq!(back.apply(12.0, 2.0), (1.0, 1.0));
        assert!(Affine::scale(0.0, 1.0).inverse().is_none());
        let quarter = Affine::rotate(std::f32::consts::FRAC_PI_2);
        let (x, y, w, h) = quarter.bounds(0.0, 0.0, 10.0, 20.0);
        assert!((x + 20.0).abs() < 1e-4 && y.abs() < 1e-4);
        assert!((w - 20.0).abs() < 1e-4 && (h - 10.0).abs() < 1e-4);
    }

    #[test]
    fn flattens_what_turns_in_space() {
        let close = |a: Affine, b: Affine| a.0.iter().zip(&b.0).all(|(a, b)| (a - b).abs() < 1e-5);
        let angle = 50.0_f32.to_radians();
        let x = Solid::turn([1.0, 0.0, 0.0], angle);
        assert!(close(x.plane(), Affine::scale(1.0, angle.cos())));
        // Turned twice, half way each time, it has turned whole.
        let half = Solid::turn([0.0, 2.0, 0.0], angle / 2.0);
        let whole = Solid::turn([0.0, 1.0, 0.0], angle);
        assert!(close(half.then_inner(half).plane(), whole.plane()));
        assert!(!x.faces_away());
        assert!(Solid::turn([1.0, 0.0, 0.0], 2.0 * angle).faces_away());
        // A mirror still shows the front.
        assert!(!Solid::scale(-1.0, 1.0, 1.0).faces_away());
        // Half way to the eye, it is twice as large.
        let near = Solid::perspective(100.0).then_inner(Solid::translate(10.0, 0.0, 50.0));
        assert!(close(near.plane(), Affine([2.0, 0.0, 0.0, 2.0, 20.0, 0.0])));
        // The side that comes closer is taller: what stands for the box is as
        // wide as it is, and as tall as the middle of its two sides.
        let door = Solid::perspective(200.0)
            .then_inner(Solid::turn([0.0, 1.0, 0.0], 45.0_f32.to_radians()))
            .around(100.0, 50.0);
        let (_, _, w, h) = door
            .plane_over(0.0, 0.0, 200.0, 100.0)
            .bounds(0.0, 0.0, 200.0, 100.0);
        assert!((w - 161.6).abs() < 0.1, "{w}");
        assert!((h - 114.3).abs() < 0.1, "{h}");
    }
}
