//! Couleurs de CSS Color 4 et 5 : `hwb()`, `lab()`, `lch()`, `oklab()`,
//! `oklch()`, `color()`, `color-mix()` et `light-dark()`.
//!
//! Tout est ramené à du sRGB 8 bits ([`Color`]) dès l'analyse : c'est ce que
//! le reste du moteur sait peindre. Une couleur hors du gamut sRGB y est
//! ramenée par réduction de chroma.
//!
//! LIMITES : `color()` ne connaît que `srgb`, `srgb-linear`, `display-p3`
//! et les espaces `xyz` ; pas de syntaxe
//! relative (`rgb(from …)`) ; `currentcolor` n'est pas admis dans
//! `color-mix()` ; `light-dark()` rend toujours la couleur claire, comme
//! `prefers-color-scheme` répond `light`.

use crate::syntax::{Token, trim};
use crate::values::{Color, ParsedColor, parse_color};

type Triple = [f32; 3];
type Matrix = [Triple; 3];

fn apply(m: &Matrix, v: Triple) -> Triple {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

const SRGB_TO_XYZ: Matrix = [
    [0.412_390_8, 0.357_584_33, 0.180_480_8],
    [0.212_639, 0.715_168_65, 0.072_192_32],
    [0.019_330_818, 0.119_194_78, 0.950_532_14],
];
const XYZ_TO_SRGB: Matrix = [
    [3.240_97, -1.537_383_2, -0.498_610_76],
    [-0.969_243_65, 1.875_967_5, 0.041_555_06],
    [0.055_630_08, -0.203_976_96, 1.056_971_5],
];
const P3_TO_XYZ: Matrix = [
    [0.486_570_95, 0.265_667_7, 0.198_217_29],
    [0.228_974_56, 0.691_738_5, 0.079_286_91],
    [0.0, 0.045_113_38, 1.043_944_4],
];
const D50_TO_D65: Matrix = [
    [0.955_473_4, -0.023_098_537, 0.063_259_31],
    [-0.028_369_706, 1.009_995_5, 0.021_041_399],
    [0.012_314_002, -0.020_507_696, 1.330_365_9],
];
const D65_TO_D50: Matrix = [
    [1.047_929_8, 0.022_946_793, -0.050_192_23],
    [0.029_627_816, 0.990_434_4, -0.017_073_825],
    [-0.009_243_058, 0.015_055_145, 0.751_874_3],
];
/// Blanc D50, référence de `lab()`.
const D50: Triple = [0.964_296, 1.0, 0.825_105];

fn to_linear(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.040_45 {
        v / 12.92
    } else {
        v.signum() * ((a + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gamma(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.003_130_8 {
        v * 12.92
    } else {
        v.signum() * (1.055 * a.powf(1.0 / 2.4) - 0.055)
    }
}

fn linear_to_oklab(rgb: Triple) -> Triple {
    let lms = apply(
        &[
            [0.412_221_46, 0.536_332_55, 0.051_445_995],
            [0.211_903_5, 0.680_699_5, 0.107_396_96],
            [0.088_302_46, 0.281_718_85, 0.629_978_7],
        ],
        rgb,
    )
    .map(f32::cbrt);
    apply(
        &[
            [0.210_454_26, 0.793_617_8, -0.004_072_047],
            [1.977_998_5, -2.428_592_2, 0.450_593_7],
            [0.025_904_037, 0.782_771_77, -0.808_675_77],
        ],
        lms,
    )
}

fn oklab_to_linear(lab: Triple) -> Triple {
    let lms = apply(
        &[
            [1.0, 0.396_337_78, 0.215_803_76],
            [1.0, -0.105_561_346, -0.063_854_17],
            [1.0, -0.089_484_18, -1.291_485_5],
        ],
        lab,
    )
    .map(|v| v * v * v);
    apply(
        &[
            [4.076_741_7, -3.307_711_6, 0.230_969_94],
            [-1.268_438, 2.609_757_4, -0.341_319_38],
            [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
        ],
        lms,
    )
}

const LAB_EPSILON: f32 = 216.0 / 24389.0;
const LAB_KAPPA: f32 = 24389.0 / 27.0;

fn xyz_d50_to_lab(xyz: Triple) -> Triple {
    let f = |i: usize| {
        let t = xyz[i] / D50[i];
        if t > LAB_EPSILON {
            t.cbrt()
        } else {
            (LAB_KAPPA * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(0), f(1), f(2));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_to_xyz_d50(lab: Triple) -> Triple {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = lab[1] / 500.0 + fy;
    let fz = fy - lab[2] / 200.0;
    let cube = |f: f32| {
        let c = f * f * f;
        if c > LAB_EPSILON {
            c
        } else {
            (116.0 * f - 16.0) / LAB_KAPPA
        }
    };
    let y = if lab[0] > LAB_KAPPA * LAB_EPSILON {
        fy * fy * fy
    } else {
        lab[0] / LAB_KAPPA
    };
    [cube(fx) * D50[0], y * D50[1], cube(fz) * D50[2]]
}

/// Coordonnées rectangulaires `(l, a, b)` en polaires `(l, c, h)`, la
/// teinte en degrés.
fn to_polar(lab: Triple) -> Triple {
    let hue = lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0);
    [lab[0], lab[1].hypot(lab[2]), hue]
}

fn from_polar(lch: Triple) -> Triple {
    let hue = lch[2].to_radians();
    [lch[0], lch[1] * hue.cos(), lch[1] * hue.sin()]
}

fn hsl_to_srgb(hsl: Triple) -> Triple {
    let (h, s, l) = (hsl[0].rem_euclid(360.0), hsl[1], hsl[2]);
    let f = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        let a = s * l.min(1.0 - l);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0)]
}

fn srgb_to_hsl(rgb: Triple) -> Triple {
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d.abs() < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if (max - rgb[0]).abs() < f32::EPSILON {
        ((rgb[1] - rgb[2]) / d).rem_euclid(6.0)
    } else if (max - rgb[1]).abs() < f32::EPSILON {
        (rgb[2] - rgb[0]) / d + 2.0
    } else {
        (rgb[0] - rgb[1]) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn hwb_to_srgb(hwb: Triple) -> Triple {
    let (w, b) = (hwb[1], hwb[2]);
    if w + b >= 1.0 {
        let gray = w / (w + b);
        return [gray; 3];
    }
    hsl_to_srgb([hwb[0], 1.0, 0.5]).map(|v| v * (1.0 - w - b) + w)
}

fn srgb_to_hwb(rgb: Triple) -> Triple {
    let hue = srgb_to_hsl(rgb)[0];
    let white = rgb[0].min(rgb[1]).min(rgb[2]);
    let black = 1.0 - rgb[0].max(rgb[1]).max(rgb[2]);
    [hue, white, black]
}

/// Espace de couleur d'une fonction ou d'un mélange.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Srgb,
    SrgbLinear,
    DisplayP3,
    Hsl,
    Hwb,
    Lab,
    Lch,
    Oklab,
    Oklch,
    XyzD65,
    XyzD50,
}

impl Space {
    fn named(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "srgb" => Self::Srgb,
            "srgb-linear" => Self::SrgbLinear,
            "display-p3" => Self::DisplayP3,
            "hsl" => Self::Hsl,
            "hwb" => Self::Hwb,
            "lab" => Self::Lab,
            "lch" => Self::Lch,
            "oklab" => Self::Oklab,
            "oklch" => Self::Oklch,
            "xyz" | "xyz-d65" => Self::XyzD65,
            "xyz-d50" => Self::XyzD50,
            _ => return None,
        })
    }

    /// Rang de la teinte parmi les composantes, pour les espaces polaires.
    fn hue_index(self) -> Option<usize> {
        match self {
            Self::Hsl | Self::Hwb => Some(0),
            Self::Lch | Self::Oklch => Some(2),
            _ => None,
        }
    }

    /// Composantes dans cet espace vers du sRGB linéaire.
    fn to_linear(self, c: Triple) -> Triple {
        match self {
            Self::Srgb => c.map(to_linear),
            Self::SrgbLinear => c,
            Self::DisplayP3 => apply(&XYZ_TO_SRGB, apply(&P3_TO_XYZ, c.map(to_linear))),
            Self::Hsl => hsl_to_srgb(c).map(to_linear),
            Self::Hwb => hwb_to_srgb(c).map(to_linear),
            Self::Lab => Self::XyzD50.to_linear(lab_to_xyz_d50(c)),
            Self::Lch => Self::Lab.to_linear(from_polar(c)),
            Self::Oklab => oklab_to_linear(c),
            Self::Oklch => oklab_to_linear(from_polar(c)),
            Self::XyzD65 => apply(&XYZ_TO_SRGB, c),
            Self::XyzD50 => apply(&XYZ_TO_SRGB, apply(&D50_TO_D65, c)),
        }
    }

    /// Du sRGB linéaire vers les composantes dans cet espace.
    fn convert_linear(self, c: Triple) -> Triple {
        match self {
            Self::Srgb => c.map(to_gamma),
            Self::SrgbLinear => c,
            // Jamais une destination : `color-mix()` ne mélange pas dans P3.
            Self::DisplayP3 => c.map(to_gamma),
            Self::Hsl => srgb_to_hsl(c.map(to_gamma)),
            Self::Hwb => srgb_to_hwb(c.map(to_gamma)),
            Self::Lab => xyz_d50_to_lab(Self::XyzD50.convert_linear(c)),
            Self::Lch => to_polar(Self::Lab.convert_linear(c)),
            Self::Oklab => linear_to_oklab(c),
            Self::Oklch => to_polar(linear_to_oklab(c)),
            Self::XyzD65 => apply(&SRGB_TO_XYZ, c),
            Self::XyzD50 => apply(&D65_TO_D50, apply(&SRGB_TO_XYZ, c)),
        }
    }

    /// Vrai si la teinte de `c` ne veut rien dire (couleur sans chroma).
    fn hue_is_powerless(self, c: Triple) -> bool {
        match self {
            Self::Hsl => c[1] < 1e-4,
            Self::Hwb => c[1] + c[2] > 1.0 - 1e-4,
            Self::Lch => c[1] < 1e-2,
            Self::Oklch => c[1] < 1e-4,
            _ => false,
        }
    }
}

fn clamp_u8(v: f32) -> u8 {
    // `as` sature pour les flottants ; NaN donne 0.
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Ramène une couleur en sRGB linéaire dans le gamut sRGB : la chroma est
/// réduite dans OKLCH, à clarté et teinte égales, jusqu'à ce que la couleur
/// tronquée ne s'en distingue plus (algorithme de CSS Color 4).
fn gamut_map(linear: Triple) -> Triple {
    const JND: f32 = 0.02;
    const EPSILON: f32 = 0.0001;
    let in_gamut = |c: Triple| c.iter().all(|v| (-1e-5..=1.0 + 1e-5).contains(v));
    if in_gamut(linear) {
        return linear;
    }
    let origin = to_polar(linear_to_oklab(linear));
    if origin[0] >= 1.0 {
        return [1.0; 3];
    }
    if origin[0] <= 0.0 {
        return [0.0; 3];
    }
    let clip = |c: Triple| c.map(|v| v.clamp(0.0, 1.0));
    let delta = |a: Triple, b: Triple| {
        let (a, b) = (linear_to_oklab(a), linear_to_oklab(b));
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let mut clipped = clip(linear);
    if delta(clipped, linear) < JND {
        return clipped;
    }
    let (mut min, mut max) = (0.0, origin[1]);
    let mut min_in_gamut = true;
    while max - min > EPSILON {
        let chroma = (min + max) / 2.0;
        let current = oklab_to_linear(from_polar([origin[0], chroma, origin[2]]));
        if min_in_gamut && in_gamut(current) {
            min = chroma;
            continue;
        }
        clipped = clip(current);
        let e = delta(clipped, current);
        if e < JND {
            if JND - e < EPSILON {
                break;
            }
            min_in_gamut = false;
            min = chroma;
        } else {
            max = chroma;
        }
    }
    clipped
}

fn linear_to_color(linear: Triple, alpha: f32) -> Color {
    let [r, g, b] = gamut_map(linear).map(to_gamma).map(clamp_u8);
    Color {
        r,
        g,
        b,
        a: clamp_u8(alpha),
    }
}

fn color_to_linear(color: Color) -> (Triple, f32) {
    (
        [color.r, color.g, color.b].map(|v| to_linear(f32::from(v) / 255.0)),
        f32::from(color.a) / 255.0,
    )
}

/// Composantes d'une fonction de couleur, sans les blancs, et l'opacité
/// qui suit la barre oblique.
fn components(tokens: &[Token]) -> Option<(Vec<&Token>, f32)> {
    let mut parts = Vec::new();
    let mut alpha = None;
    let mut after_slash = false;
    for token in tokens {
        match token {
            Token::Whitespace => {}
            Token::Delim('/') if !after_slash => after_slash = true,
            Token::Number(_) | Token::Percentage(_) | Token::Dimension(..) | Token::Ident(_) => {
                if after_slash {
                    if alpha.is_some() {
                        return None;
                    }
                    alpha = Some(match token {
                        Token::Number(v) => v.clamp(0.0, 1.0),
                        Token::Percentage(v) => (v / 100.0).clamp(0.0, 1.0),
                        Token::Ident(word) if word.eq_ignore_ascii_case("none") => 0.0,
                        _ => return None,
                    });
                } else {
                    parts.push(token);
                }
            }
            _ => return None,
        }
    }
    if after_slash && alpha.is_none() {
        return None;
    }
    Some((parts, alpha.unwrap_or(1.0)))
}

/// Une composante : un nombre, ou un pourcentage dont 100 % vaut `full` ;
/// `none` vaut zéro.
fn component(token: &Token, full: f32) -> Option<f32> {
    match token {
        Token::Number(v) => Some(*v),
        Token::Percentage(v) => Some(v / 100.0 * full),
        Token::Ident(word) if word.eq_ignore_ascii_case("none") => Some(0.0),
        _ => None,
    }
}

/// Une teinte, en degrés.
fn hue(token: &Token) -> Option<f32> {
    match token {
        Token::Number(v) => Some(*v),
        Token::Dimension(v, unit) => Some(match unit.to_ascii_lowercase().as_str() {
            "deg" => *v,
            "grad" => v * 0.9,
            "rad" => v.to_degrees(),
            "turn" => v * 360.0,
            _ => return None,
        }),
        Token::Ident(word) if word.eq_ignore_ascii_case("none") => Some(0.0),
        _ => None,
    }
}

/// Vrai pour le nom d'une fonction de couleur analysée ici.
pub(crate) fn handles(name: &str) -> bool {
    [
        "hwb",
        "lab",
        "lch",
        "oklab",
        "oklch",
        "color",
        "color-mix",
        "light-dark",
    ]
    .iter()
    .any(|known| name.eq_ignore_ascii_case(known))
}

/// Analyse la fonction de couleur `name`, dont `args` sont les arguments.
pub(crate) fn function(name: &str, args: &[Token]) -> Option<Color> {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "color-mix" => return mix(args),
        "light-dark" => return light_dark(args),
        _ => {}
    }
    let (parts, alpha) = components(args)?;
    let (space, values) = match (name.as_str(), parts.as_slice()) {
        ("hwb", [h, w, b]) => (
            Space::Hwb,
            [
                hue(h)?,
                component(w, 1.0)?.max(0.0)
                    / if matches!(w, Token::Number(_)) {
                        100.0
                    } else {
                        1.0
                    },
                component(b, 1.0)?.max(0.0)
                    / if matches!(b, Token::Number(_)) {
                        100.0
                    } else {
                        1.0
                    },
            ],
        ),
        ("lab", [l, a, b]) => (
            Space::Lab,
            [
                component(l, 100.0)?.clamp(0.0, 100.0),
                component(a, 125.0)?,
                component(b, 125.0)?,
            ],
        ),
        ("lch", [l, c, h]) => (
            Space::Lch,
            [
                component(l, 100.0)?.clamp(0.0, 100.0),
                component(c, 150.0)?.max(0.0),
                hue(h)?,
            ],
        ),
        ("oklab", [l, a, b]) => (
            Space::Oklab,
            [
                component(l, 1.0)?.clamp(0.0, 1.0),
                component(a, 0.4)?,
                component(b, 0.4)?,
            ],
        ),
        ("oklch", [l, c, h]) => (
            Space::Oklch,
            [
                component(l, 1.0)?.clamp(0.0, 1.0),
                component(c, 0.4)?.max(0.0),
                hue(h)?,
            ],
        ),
        ("color", [Token::Ident(space), x, y, z]) => {
            let space = Space::named(space)?;
            if space.hue_index().is_some() || matches!(space, Space::Lab | Space::Oklab) {
                return None;
            }
            (
                space,
                [component(x, 1.0)?, component(y, 1.0)?, component(z, 1.0)?],
            )
        }
        _ => return None,
    };
    Some(linear_to_color(space.to_linear(values), alpha))
}

/// Découpe `tokens` sur les virgules de premier niveau.
fn split_commas(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let (mut level, mut start) = (0usize, 0usize);
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::OpenParen | Token::Function(_) => level += 1,
            Token::CloseParen => level = level.saturating_sub(1),
            Token::Comma if level == 0 => {
                parts.push(trim(&tokens[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(trim(&tokens[start..]));
    parts
}

/// Une couleur absolue qui occupe tout `tokens`.
fn whole_color(tokens: &[Token]) -> Option<Color> {
    match parse_color(tokens)? {
        (ParsedColor::Color(color), used) if used == tokens.len() => Some(color),
        _ => None,
    }
}

/// `light-dark(claire, sombre)` : le thème est toujours clair.
fn light_dark(args: &[Token]) -> Option<Color> {
    let [light, dark] = split_commas(args)[..] else {
        return None;
    };
    whole_color(dark)?;
    whole_color(light)
}

/// Sens de parcours du cercle des teintes dans un mélange.
#[derive(Clone, Copy)]
enum HueArc {
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// Un terme de `color-mix()` : une couleur et, peut-être, son pourcentage.
fn mix_term(tokens: &[Token]) -> Option<(Color, Option<f32>)> {
    let (percent, rest) = match tokens {
        [Token::Percentage(p), rest @ ..] | [rest @ .., Token::Percentage(p)] => {
            (Some(*p), trim(rest))
        }
        _ => (None, tokens),
    };
    if percent.is_some_and(|p| !(0.0..=100.0).contains(&p)) {
        return None;
    }
    Some((whole_color(rest)?, percent))
}

/// `color-mix(in <espace>, <couleur> <%>?, <couleur> <%>?)`.
fn mix(args: &[Token]) -> Option<Color> {
    let [method, first, second] = split_commas(args)[..] else {
        return None;
    };
    let words: Vec<String> = method
        .iter()
        .filter(|t| !matches!(t, Token::Whitespace))
        .map(|t| match t {
            Token::Ident(word) => Some(word.to_ascii_lowercase()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let (space, arc) = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["in", space] => (Space::named(space)?, HueArc::Shorter),
        ["in", space, arc, "hue"] => (
            Space::named(space)?,
            match arc {
                "shorter" => HueArc::Shorter,
                "longer" => HueArc::Longer,
                "increasing" => HueArc::Increasing,
                "decreasing" => HueArc::Decreasing,
                _ => return None,
            },
        ),
        _ => return None,
    };
    if space == Space::DisplayP3 || (space.hue_index().is_none() && words.len() > 2) {
        return None;
    }
    let (a, pa) = mix_term(first)?;
    let (b, pb) = mix_term(second)?;
    let (pa, pb) = match (pa, pb) {
        (None, None) => (50.0, 50.0),
        (Some(p), None) => (p, 100.0 - p),
        (None, Some(p)) => (100.0 - p, p),
        (Some(p), Some(q)) => (p, q),
    };
    let sum = pa + pb;
    if sum <= 0.0 {
        return None;
    }
    // Des parts qui ne font pas 100 % sont ramenées à 100 % ; en dessous,
    // le résultat perd en opacité.
    let t = pb / sum;
    let alpha_scale = (sum / 100.0).min(1.0);

    let (la, alpha_a) = color_to_linear(a);
    let (lb, alpha_b) = color_to_linear(b);
    let (mut ca, mut cb) = (space.convert_linear(la), space.convert_linear(lb));
    let hue_index = space.hue_index();
    if let Some(h) = hue_index {
        // Une couleur sans chroma prend la teinte de l'autre.
        match (space.hue_is_powerless(ca), space.hue_is_powerless(cb)) {
            (true, false) => ca[h] = cb[h],
            (false, true) => cb[h] = ca[h],
            _ => {}
        }
        let diff = cb[h] - ca[h];
        match arc {
            HueArc::Shorter if diff > 180.0 => ca[h] += 360.0,
            HueArc::Shorter if diff < -180.0 => cb[h] += 360.0,
            HueArc::Longer if (0.0..180.0).contains(&diff) => ca[h] += 360.0,
            HueArc::Longer if diff > -180.0 && diff <= 0.0 => cb[h] += 360.0,
            HueArc::Increasing if diff < 0.0 => cb[h] += 360.0,
            HueArc::Decreasing if diff > 0.0 => ca[h] += 360.0,
            _ => {}
        }
    }
    // Les composantes sont mélangées prémultipliées par l'opacité, sauf la
    // teinte.
    let alpha = alpha_a + (alpha_b - alpha_a) * t;
    let mut mixed = [0.0; 3];
    for i in 0..3 {
        mixed[i] = if hue_index == Some(i) {
            ca[i] + (cb[i] - ca[i]) * t
        } else if alpha > 0.0 {
            (ca[i] * alpha_a * (1.0 - t) + cb[i] * alpha_b * t) / alpha
        } else {
            0.0
        };
    }
    Some(linear_to_color(space.to_linear(mixed), alpha * alpha_scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    fn color(s: &str) -> Option<Color> {
        whole_color(&tokenize(s))
    }

    /// Vrai si `s` donne la couleur `(r, g, b)` à une unité près par canal.
    fn near(s: &str, r: u8, g: u8, b: u8) -> bool {
        color(s)
            .is_some_and(|c| c.r.abs_diff(r) <= 1 && c.g.abs_diff(g) <= 1 && c.b.abs_diff(b) <= 1)
    }

    #[test]
    fn color_spaces() {
        assert_eq!(color("hwb(120 0% 0%)"), Some(Color::rgb(0, 255, 0)));
        assert_eq!(color("hwb(0 100% 100%)"), Some(Color::rgb(128, 128, 128)));
        assert!(near("hwb(210deg 20% 40%)", 51, 102, 153));
        assert!(near("lab(100% 0 0)", 255, 255, 255));
        assert!(near("lab(50 0 0)", 119, 119, 119));
        assert!(near("lab(54.29 80.8 69.89)", 255, 0, 0));
        assert!(near("lch(54.29 106.84 40.85)", 255, 0, 0));
        assert!(near("oklab(0.62796 0.22486 0.12585)", 255, 0, 0));
        assert!(near("oklch(62.796% 0.25768 29.234)", 255, 0, 0));
        assert!(near("oklch(0.51975 0.17686 142.5)", 0, 128, 0));
        assert!(near("oklch(1 0 0)", 255, 255, 255));
        assert_eq!(color("color(srgb 1 0.5 0)"), Some(Color::rgb(255, 128, 0)));
        assert_eq!(
            color("color(srgb-linear 1 1 1)"),
            Some(Color::rgb(255, 255, 255))
        );
        assert!(near("color(display-p3 1 1 1)", 255, 255, 255));
        // Hors du gamut sRGB : ramenée par réduction de chroma.
        assert!(near("oklch(80% 0.35 300)", 204, 167, 255));
        assert!(near("oklch(40% 0.35 90)", 93, 68, 0));
        assert!(near("oklch(1.54% 0.90 275.02)", 0, 0, 2));
        assert!(near("color(xyz-d65 0.9505 1 1.089)", 255, 255, 255));
        assert!(near("color(xyz-d50 0.9643 1 0.8251)", 255, 255, 255));
        assert_eq!(
            color("oklch(0.628 0.2577 29.23 / 50%)").map(|c| c.a),
            Some(128)
        );
        assert_eq!(color("lab(50 0)"), None);
        assert_eq!(color("color(inconnu 1 1 1)"), None);
        assert_eq!(color("oklch(1 0 0 /)"), None);
    }

    #[test]
    fn mixes() {
        assert!(near("color-mix(in srgb, red, blue)", 128, 0, 128));
        assert!(near("color-mix(in srgb, red 25%, blue)", 64, 0, 191));
        assert!(near("color-mix(in srgb, red, blue 25%)", 191, 0, 64));
        assert!(near("color-mix(in srgb, white 10%, black 30%)", 64, 64, 64));
        assert_eq!(
            color("color-mix(in srgb, white 10%, black 30%)").map(|c| c.a),
            Some(102)
        );
        // Mélange avec `transparent` : la couleur reste, l'opacité baisse.
        assert_eq!(
            color("color-mix(in srgb, red 40%, transparent)"),
            Some(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 102
            })
        );
        assert!(near(
            "color-mix(in srgb-linear, black, white)",
            188,
            188,
            188
        ));
        assert!(near("color-mix(in oklab, black, white)", 99, 99, 99));
        // Le plus court chemin entre rouge (0°) et bleu (240°) passe par 300°.
        assert!(near("color-mix(in hsl, red, blue)", 255, 0, 255));
        assert!(near("color-mix(in hsl longer hue, red, blue)", 0, 255, 0));
        // Un gris prend la teinte de l'autre couleur.
        assert!(near("color-mix(in hsl, white, red)", 223, 159, 159));
        assert!(near(
            "color-mix(in oklch, oklch(0.6 0.2 30), oklch(0.6 0.2 30))",
            222,
            62,
            45
        ));
        assert_eq!(color("color-mix(in srgb, red 0%, blue 0%)"), None);
        assert_eq!(color("color-mix(red, blue)"), None);
        assert_eq!(color("color-mix(in srgb, red, currentcolor)"), None);
        assert_eq!(color("color-mix(in srgb longer hue, red, blue)"), None);
    }

    #[test]
    fn light_dark_is_light() {
        assert_eq!(color("light-dark(#fff, #000)"), Some(Color::WHITE));
        assert_eq!(color("light-dark(#fff)"), None);
        assert_eq!(color("light-dark(#fff, 12px)"), None);
    }
}
