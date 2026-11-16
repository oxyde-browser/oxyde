//! Fonds et ombres : `background-image` (adresses et dégradés),
//! `background-position`, `background-size`, `background-repeat`,
//! `background-origin`, `background-clip`, le raccourci `background`, et
//! `box-shadow` (CSS Backgrounds and Borders 3, CSS Images 3).
//!
//! Les types sont génériques sur la longueur `L` : spécifiée
//! ([`crate::values::Length`]), puis calculée ([`crate::Size`]).
//!
//! LIMITES CONNUES : `conic-gradient`, `image-set`, `cross-fade` et
//! `element` sont lus et ne dessinent rien ; les indications de milieu entre
//! deux arrêts de couleur sont ignorées ; `space` et `round` valent
//! `repeat` ; `background-attachment` est lu et sans effet ; pas de
//! `background-position-x` ni `-y` ; l'ancienne syntaxe `-webkit-gradient`
//! n'est pas lue.

use std::sync::Arc;

use crate::style::Size;
use crate::syntax::{Token, matching_close, split_top_level, trim};
use crate::values::{Color, Length, ParsedColor, parse_color, parse_length};

/// Image d'une couche de fond.
#[derive(Clone, Debug, PartialEq)]
pub enum BgImage<L> {
    /// `none`, ou une image d'un genre qui n'est pas dessiné.
    None,
    /// `url(…)` : l'adresse, telle qu'écrite.
    Url(Arc<str>),
    /// Dégradé.
    Gradient(Arc<Gradient<L>>),
}

/// Dégradé linéaire ou radial.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient<L> {
    /// Forme et placement.
    pub shape: GradientShape<L>,
    /// Arrêts de couleur, dans l'ordre.
    pub stops: Vec<ColorStop<L>>,
    /// `repeating-…` : le motif se répète au-delà du dernier arrêt.
    pub repeating: bool,
}

/// Forme d'un dégradé.
#[derive(Clone, Debug, PartialEq)]
pub enum GradientShape<L> {
    /// Le long d'une droite.
    Linear(LineDirection),
    /// Autour d'un centre.
    Radial {
        /// Vrai pour un cercle, faux pour une ellipse.
        circle: bool,
        /// Taille de la forme finale.
        extent: RadialExtent<L>,
        /// Centre (`at …`).
        center: (BgPosition<L>, BgPosition<L>),
    },
}

/// Direction d'un dégradé linéaire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineDirection {
    /// Angle en radians ; 0 pointe vers le haut, le sens est horaire.
    Angle(f32),
    /// `to <côté ou coin>` : -1 (gauche, haut), 0 ou 1 (droite, bas) par axe.
    Corner {
        /// Sens horizontal.
        horizontal: i8,
        /// Sens vertical.
        vertical: i8,
    },
}

/// Taille de la forme finale d'un dégradé radial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadialExtent<L> {
    /// `closest-side`
    ClosestSide,
    /// `farthest-side`
    FarthestSide,
    /// `closest-corner`
    ClosestCorner,
    /// `farthest-corner`
    FarthestCorner,
    /// Rayon horizontal, et rayon vertical s'il est donné.
    Explicit(L, Option<L>),
}

/// Arrêt de couleur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop<L> {
    /// Couleur ; `None` : `currentcolor`.
    pub color: Option<Color>,
    /// Position le long du dégradé, si elle est donnée.
    pub position: Option<L>,
}

/// Position sur un axe : `percent` % de la place libre, plus (ou moins,
/// depuis l'autre bord) un décalage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BgPosition<L> {
    /// Part de la place libre (zone moins image), en pourcentage.
    pub percent: f32,
    /// Décalage ajouté.
    pub offset: Option<L>,
    /// Vrai si le décalage se compte depuis le bord opposé (`right 10px`).
    pub from_end: bool,
}

impl<L> BgPosition<L> {
    /// `percent` % de la place libre, sans décalage.
    #[must_use]
    pub fn percent(percent: f32) -> Self {
        Self {
            percent,
            offset: None,
            from_end: false,
        }
    }
}

/// `background-size`
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BgSize<L> {
    /// `cover`
    Cover,
    /// `contain`
    Contain,
    /// Largeur et hauteur ; `None` : `auto`.
    Explicit(Option<L>, Option<L>),
}

/// `background-repeat`, par axe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgRepeat {
    /// `repeat` (et `space`, `round`).
    Repeat,
    /// `no-repeat`
    NoRepeat,
}

/// Boîte de référence (`background-origin`, `background-clip`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgBox {
    /// `border-box`
    Border,
    /// `padding-box`
    Padding,
    /// `content-box`
    Content,
}

/// Une ombre de `box-shadow`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow<L> {
    /// Décalage horizontal.
    pub dx: L,
    /// Décalage vertical.
    pub dy: L,
    /// Rayon de flou.
    pub blur: L,
    /// Étalement.
    pub spread: L,
    /// Couleur ; `None` : `currentcolor`.
    pub color: Option<Color>,
    /// `inset`
    pub inset: bool,
}

impl<L: Copy> BgPosition<L> {
    /// La même position, ses longueurs converties par `convert`.
    pub fn map<M>(self, convert: impl Fn(L) -> M) -> BgPosition<M> {
        BgPosition {
            percent: self.percent,
            offset: self.offset.map(convert),
            from_end: self.from_end,
        }
    }
}

impl<L: Copy> BgSize<L> {
    /// La même taille, ses longueurs converties par `convert`.
    pub fn map<M>(self, convert: impl Fn(L) -> M) -> BgSize<M> {
        match self {
            Self::Cover => BgSize::Cover,
            Self::Contain => BgSize::Contain,
            Self::Explicit(w, h) => BgSize::Explicit(w.map(&convert), h.map(&convert)),
        }
    }
}

impl<L: Copy> BoxShadow<L> {
    /// La même ombre, ses longueurs converties par `convert`.
    pub fn map<M>(self, convert: impl Fn(L) -> M) -> BoxShadow<M> {
        BoxShadow {
            dx: convert(self.dx),
            dy: convert(self.dy),
            blur: convert(self.blur),
            spread: convert(self.spread),
            color: self.color,
            inset: self.inset,
        }
    }
}

impl<L: Copy> BgImage<L> {
    /// La même image, ses longueurs converties par `convert`.
    pub fn map<M>(&self, convert: impl Fn(L) -> M) -> BgImage<M> {
        match self {
            Self::None => BgImage::None,
            Self::Url(url) => BgImage::Url(Arc::clone(url)),
            Self::Gradient(gradient) => {
                let shape = match &gradient.shape {
                    GradientShape::Linear(direction) => GradientShape::Linear(*direction),
                    GradientShape::Radial {
                        circle,
                        extent,
                        center,
                    } => GradientShape::Radial {
                        circle: *circle,
                        extent: match *extent {
                            RadialExtent::ClosestSide => RadialExtent::ClosestSide,
                            RadialExtent::FarthestSide => RadialExtent::FarthestSide,
                            RadialExtent::ClosestCorner => RadialExtent::ClosestCorner,
                            RadialExtent::FarthestCorner => RadialExtent::FarthestCorner,
                            RadialExtent::Explicit(rx, ry) => {
                                RadialExtent::Explicit(convert(rx), ry.map(&convert))
                            }
                        },
                        center: (center.0.map(&convert), center.1.map(&convert)),
                    },
                };
                BgImage::Gradient(Arc::new(Gradient {
                    shape,
                    stops: gradient
                        .stops
                        .iter()
                        .map(|stop| ColorStop {
                            color: stop.color,
                            position: stop.position.map(&convert),
                        })
                        .collect(),
                    repeating: gradient.repeating,
                }))
            }
        }
    }
}

/// Valeurs calculées des propriétés `background-*` autres que la couleur.
/// Une liste vide vaut la valeur initiale de la propriété.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackgroundStyle {
    /// `background-image` : une entrée par couche, la première au-dessus.
    pub images: Vec<BgImage<Size>>,
    /// `background-position`
    pub positions: Vec<(BgPosition<Size>, BgPosition<Size>)>,
    /// `background-size`
    pub sizes: Vec<BgSize<Size>>,
    /// `background-repeat`
    pub repeats: Vec<(BgRepeat, BgRepeat)>,
    /// `background-origin`
    pub origins: Vec<BgBox>,
    /// `background-clip`
    pub clips: Vec<BgBox>,
}

/// Une couche de fond, ses propriétés réunies.
#[derive(Clone, Copy, Debug)]
pub struct BgLayer<'a> {
    /// Image.
    pub image: &'a BgImage<Size>,
    /// Position de l'image dans sa zone.
    pub position: (BgPosition<Size>, BgPosition<Size>),
    /// Taille de l'image.
    pub size: BgSize<Size>,
    /// Répétition, par axe.
    pub repeat: (BgRepeat, BgRepeat),
    /// Zone où l'image se place.
    pub origin: BgBox,
    /// Zone où elle se voit.
    pub clip: BgBox,
}

impl BackgroundStyle {
    /// Les couches, la première au-dessus : autant que d'images, les autres
    /// listes étant répétées au besoin.
    #[must_use]
    pub fn layers(&self) -> Vec<BgLayer<'_>> {
        fn pick<T: Copy>(list: &[T], index: usize, default: T) -> T {
            if list.is_empty() {
                default
            } else {
                list[index % list.len()]
            }
        }
        let start = BgPosition::percent(0.0);
        self.images
            .iter()
            .enumerate()
            .map(|(index, image)| BgLayer {
                image,
                position: pick(&self.positions, index, (start, start)),
                size: pick(&self.sizes, index, BgSize::Explicit(None, None)),
                repeat: pick(&self.repeats, index, (BgRepeat::Repeat, BgRepeat::Repeat)),
                origin: pick(&self.origins, index, BgBox::Padding),
                clip: pick(&self.clips, index, BgBox::Border),
            })
            .collect()
    }

    /// Boîte où se voit la couleur de fond : celle de la dernière couche.
    #[must_use]
    pub fn color_clip(&self) -> BgBox {
        match (self.clips.as_slice(), self.images.len()) {
            ([], _) => BgBox::Border,
            (clips, 0) => clips[0],
            (clips, count) => clips[(count - 1) % clips.len()],
        }
    }
}

/// Ce que le raccourci `background` donne à chaque propriété longue.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundShorthand {
    /// `background-color` ; `None` : `currentcolor`.
    pub color: Option<Color>,
    /// `background-image`, une entrée par couche.
    pub images: Vec<BgImage<Length>>,
    /// `background-position`
    pub positions: Vec<(BgPosition<Length>, BgPosition<Length>)>,
    /// `background-size`
    pub sizes: Vec<BgSize<Length>>,
    /// `background-repeat`
    pub repeats: Vec<(BgRepeat, BgRepeat)>,
    /// `background-origin`
    pub origins: Vec<BgBox>,
    /// `background-clip`
    pub clips: Vec<BgBox>,
}

/// Mot-clé (en minuscules) d'un jeton identifiant.
fn word(token: &Token) -> Option<String> {
    match token {
        Token::Ident(name) => Some(name.to_ascii_lowercase()),
        _ => None,
    }
}

/// Angle en radians.
fn angle(token: &Token) -> Option<f32> {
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

/// Jetons d'une valeur, les blancs retirés.
fn words(tokens: &[Token]) -> Vec<&Token> {
    tokens
        .iter()
        .filter(|token| **token != Token::Whitespace)
        .collect()
}

/// Élément d'une position : un mot-clé d'un axe, `center` ou une longueur.
#[derive(Clone, Copy)]
enum Place {
    Horizontal(f32),
    Vertical(f32),
    Center,
    Length(Length),
}

fn place(token: &Token) -> Option<Place> {
    if let Some(name) = word(token) {
        return match name.as_str() {
            "left" => Some(Place::Horizontal(0.0)),
            "right" => Some(Place::Horizontal(100.0)),
            "top" => Some(Place::Vertical(0.0)),
            "bottom" => Some(Place::Vertical(100.0)),
            "center" => Some(Place::Center),
            _ => None,
        };
    }
    parse_length(token).map(Place::Length)
}

/// Position d'un axe donnée par une longueur ou un pourcentage seuls.
fn plain(length: Length) -> BgPosition<Length> {
    match length {
        Length::Percent(p) => BgPosition::percent(p),
        other => BgPosition {
            percent: 0.0,
            offset: Some(other),
            from_end: false,
        },
    }
}

/// Analyse une position (`<bg-position>`) d'une à quatre composantes.
#[must_use]
pub fn parse_position(parts: &[&Token]) -> Option<(BgPosition<Length>, BgPosition<Length>)> {
    let places: Vec<Place> = parts.iter().map(|t| place(t)).collect::<Option<_>>()?;
    let center = BgPosition::percent(50.0);
    match places[..] {
        [Place::Horizontal(x)] => Some((BgPosition::percent(x), center)),
        [Place::Vertical(y)] => Some((center, BgPosition::percent(y))),
        [Place::Center] => Some((center, center)),
        [Place::Length(x)] => Some((plain(x), center)),
        [first, second] => {
            // `top left` : les deux mots-clés peuvent venir dans l'autre ordre.
            let (first, second) = match (first, second) {
                (Place::Vertical(_), Place::Horizontal(_) | Place::Center)
                | (Place::Center, Place::Horizontal(_)) => (second, first),
                other => other,
            };
            let x = match first {
                Place::Horizontal(x) => BgPosition::percent(x),
                Place::Center => center,
                Place::Length(l) => plain(l),
                Place::Vertical(_) => return None,
            };
            let y = match second {
                Place::Vertical(y) => BgPosition::percent(y),
                Place::Center => center,
                Place::Length(l) => plain(l),
                Place::Horizontal(_) => return None,
            };
            Some((x, y))
        }
        [_, _, _] | [_, _, _, _] => {
            // Mots-clés suivis chacun, ou non, de son décalage.
            let (mut x, mut y) = (None, None);
            let mut centers = 0;
            let mut at = 0;
            while at < places.len() {
                let offset = match places.get(at + 1) {
                    Some(Place::Length(l)) => Some(*l),
                    _ => None,
                };
                let edge = |percent: f32| BgPosition {
                    percent,
                    offset,
                    from_end: percent > 50.0,
                };
                match places[at] {
                    Place::Horizontal(p) if x.is_none() => x = Some(edge(p)),
                    Place::Vertical(p) if y.is_none() => y = Some(edge(p)),
                    Place::Center if offset.is_none() => centers += 1,
                    _ => return None,
                }
                at += if offset.is_some() { 2 } else { 1 };
            }
            match (x, y, centers) {
                (Some(x), Some(y), 0) => Some((x, y)),
                (Some(x), None, 1) => Some((x, center)),
                (None, Some(y), 1) => Some((center, y)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Analyse une taille de fond (`<bg-size>`).
#[must_use]
pub fn parse_size(parts: &[&Token]) -> Option<BgSize<Length>> {
    let side = |token: &Token| -> Option<Option<Length>> {
        if word(token).as_deref() == Some("auto") {
            return Some(None);
        }
        parse_length(token).map(Some)
    };
    match parts {
        [single] => match word(single).as_deref() {
            Some("cover") => Some(BgSize::Cover),
            Some("contain") => Some(BgSize::Contain),
            _ => Some(BgSize::Explicit(side(single)?, None)),
        },
        [width, height] => Some(BgSize::Explicit(side(width)?, side(height)?)),
        _ => None,
    }
}

/// Analyse `background-repeat` pour une couche.
#[must_use]
pub fn parse_repeat(parts: &[&Token]) -> Option<(BgRepeat, BgRepeat)> {
    let axis = |token: &Token| match word(token)?.as_str() {
        "repeat" | "space" | "round" => Some(BgRepeat::Repeat),
        "no-repeat" => Some(BgRepeat::NoRepeat),
        _ => None,
    };
    match parts {
        [single] => match word(single)?.as_str() {
            "repeat-x" => Some((BgRepeat::Repeat, BgRepeat::NoRepeat)),
            "repeat-y" => Some((BgRepeat::NoRepeat, BgRepeat::Repeat)),
            _ => axis(single).map(|both| (both, both)),
        },
        [x, y] => Some((axis(x)?, axis(y)?)),
        _ => None,
    }
}

/// Boîte de référence nommée par `token`.
fn parse_box(token: &Token) -> Option<BgBox> {
    match word(token)?.as_str() {
        "border-box" => Some(BgBox::Border),
        "padding-box" => Some(BgBox::Padding),
        "content-box" => Some(BgBox::Content),
        _ => None,
    }
}

/// Arrêts de couleur d'un dégradé : un par argument, une couleur suivie de
/// zéro, une ou deux positions.
fn parse_stops(args: &[&[Token]]) -> Option<Vec<ColorStop<Length>>> {
    let mut stops = Vec::new();
    for arg in args {
        let arg = trim(arg);
        let Some((color, used)) = parse_color(arg) else {
            // Une position seule est une indication de milieu : ignorée.
            let [single] = arg else { return None };
            parse_length(single)?;
            continue;
        };
        let color = match color {
            ParsedColor::Color(c) => Some(c),
            ParsedColor::CurrentColor => None,
        };
        let positions: Vec<Length> = words(arg.get(used..)?)
            .into_iter()
            .map(parse_length)
            .collect::<Option<_>>()?;
        match positions[..] {
            [] => stops.push(ColorStop {
                color,
                position: None,
            }),
            [one] => stops.push(ColorStop {
                color,
                position: Some(one),
            }),
            [from, to] => {
                stops.push(ColorStop {
                    color,
                    position: Some(from),
                });
                stops.push(ColorStop {
                    color,
                    position: Some(to),
                });
            }
            _ => return None,
        }
    }
    (stops.len() >= 2).then_some(stops)
}

/// Direction d'un dégradé linéaire écrite en premier argument ; `None` si
/// l'argument n'en est pas une. `legacy` : ancienne syntaxe à préfixe.
fn parse_direction(arg: &[Token], legacy: bool) -> Option<LineDirection> {
    let parts = words(arg);
    if let [single] = parts[..]
        && let Some(radians) = angle(single)
    {
        // Ancienne syntaxe : 0 pointe vers la droite, le sens est inverse.
        return Some(LineDirection::Angle(if legacy {
            std::f32::consts::FRAC_PI_2 - radians
        } else {
            radians
        }));
    }
    let sides = match (parts.split_first(), legacy) {
        (Some((first, rest)), false) if word(first).as_deref() == Some("to") => rest,
        (Some(_), true) => &parts[..],
        _ => return None,
    };
    if sides.is_empty() || sides.len() > 2 {
        return None;
    }
    let (mut horizontal, mut vertical) = (0_i8, 0_i8);
    for side in sides {
        match word(side)?.as_str() {
            "left" if horizontal == 0 => horizontal = -1,
            "right" if horizontal == 0 => horizontal = 1,
            "top" if vertical == 0 => vertical = -1,
            "bottom" if vertical == 0 => vertical = 1,
            _ => return None,
        }
    }
    // L'ancienne syntaxe nomme le côté de départ, pas celui d'arrivée.
    if legacy {
        horizontal = -horizontal;
        vertical = -vertical;
    }
    Some(LineDirection::Corner {
        horizontal,
        vertical,
    })
}

/// Forme, taille et centre d'un dégradé radial écrits en premier argument ;
/// `None` si l'argument n'en est pas.
fn parse_radial(arg: &[Token]) -> Option<GradientShape<Length>> {
    let parts = words(arg);
    let at = parts
        .iter()
        .position(|token| word(token).as_deref() == Some("at"));
    let (shape, position) = match at {
        Some(index) => (&parts[..index], Some(&parts[index + 1..])),
        None => (&parts[..], None),
    };
    let center = match position {
        Some(position) => parse_position(position)?,
        None => (BgPosition::percent(50.0), BgPosition::percent(50.0)),
    };
    let mut circle = None;
    let mut extent = None;
    let mut lengths = Vec::new();
    for token in shape {
        match word(token).as_deref() {
            Some("circle") if circle.is_none() => circle = Some(true),
            Some("ellipse") if circle.is_none() => circle = Some(false),
            Some("closest-side") if extent.is_none() => extent = Some(RadialExtent::ClosestSide),
            Some("farthest-side") if extent.is_none() => extent = Some(RadialExtent::FarthestSide),
            Some("closest-corner") if extent.is_none() => {
                extent = Some(RadialExtent::ClosestCorner);
            }
            Some("farthest-corner") if extent.is_none() => {
                extent = Some(RadialExtent::FarthestCorner);
            }
            Some(_) => return None,
            None => lengths.push(parse_length(token)?),
        }
    }
    let extent = match (extent, &lengths[..]) {
        (Some(extent), []) => extent,
        (None, []) => RadialExtent::FarthestCorner,
        (None, [radius]) => RadialExtent::Explicit(*radius, None),
        (None, [rx, ry]) => RadialExtent::Explicit(*rx, Some(*ry)),
        _ => return None,
    };
    if shape.is_empty() && position.is_none() {
        return None;
    }
    // Un seul rayon donne un cercle ; deux, une ellipse.
    let circle = circle.unwrap_or(matches!(extent, RadialExtent::Explicit(_, None)));
    Some(GradientShape::Radial {
        circle,
        extent,
        center,
    })
}

/// Analyse une fonction de dégradé nommée `name`, d'arguments `inner`.
/// `Some(BgImage::None)` pour un genre lu mais non dessiné.
fn parse_gradient(name: &str, inner: &[Token]) -> Option<BgImage<Length>> {
    let legacy = name.starts_with("-webkit-") || name.starts_with("-moz-");
    let bare = name
        .trim_start_matches("-webkit-")
        .trim_start_matches("-moz-");
    let (repeating, kind) = match bare.strip_prefix("repeating-") {
        Some(kind) => (true, kind),
        None => (false, bare),
    };
    let args = split_top_level(inner, &Token::Comma);
    let (shape, stops) = match kind {
        "linear-gradient" => {
            let first = args.first()?;
            match parse_direction(first, legacy) {
                Some(direction) => (GradientShape::Linear(direction), &args[1..]),
                None => (
                    GradientShape::Linear(LineDirection::Angle(std::f32::consts::PI)),
                    &args[..],
                ),
            }
        }
        "radial-gradient" => {
            let centered = GradientShape::Radial {
                circle: false,
                extent: RadialExtent::FarthestCorner,
                center: (BgPosition::percent(50.0), BgPosition::percent(50.0)),
            };
            let first = trim(args.first()?);
            if parse_color(first).is_some() {
                (centered, &args[..])
            } else {
                // Un premier argument illisible (ancienne syntaxe) est passé.
                (parse_radial(first).unwrap_or(centered), &args[1..])
            }
        }
        "conic-gradient" => return Some(BgImage::None),
        _ => return None,
    };
    Some(BgImage::Gradient(Arc::new(Gradient {
        shape,
        stops: parse_stops(stops)?,
        repeating,
    })))
}

/// Image qui commence à `tokens[at]` : l'image et l'index du jeton suivant.
fn parse_image_at(tokens: &[Token], at: usize) -> Option<(BgImage<Length>, usize)> {
    match tokens.get(at)? {
        Token::Url(url) => Some((BgImage::Url(Arc::from(url.trim())), at + 1)),
        Token::Ident(name) if name.eq_ignore_ascii_case("none") => Some((BgImage::None, at + 1)),
        Token::Function(name) => {
            let close = matching_close(tokens, at);
            let inner = tokens.get(at + 1..close)?;
            let image = match name.as_str() {
                "url" => match trim(inner) {
                    [Token::Str(url)] => BgImage::Url(Arc::from(url.trim())),
                    _ => return None,
                },
                "image-set" | "-webkit-image-set" | "cross-fade" | "element" | "image" => {
                    BgImage::None
                }
                other => parse_gradient(other, inner)?,
            };
            Some((image, close + 1))
        }
        _ => None,
    }
}

/// Découpe une valeur en couches (virgules de premier niveau) et applique
/// `parse` aux jetons, blancs retirés, de chacune.
fn layers<T>(tokens: &[Token], parse: impl Fn(&[&Token]) -> Option<T>) -> Option<Vec<T>> {
    split_top_level(tokens, &Token::Comma)
        .into_iter()
        .map(|layer| parse(&words(layer)))
        .collect()
}

/// Analyse `background-image`.
#[must_use]
pub fn parse_images(tokens: &[Token]) -> Option<Vec<BgImage<Length>>> {
    split_top_level(tokens, &Token::Comma)
        .into_iter()
        .map(|layer| {
            let layer = trim(layer);
            let (image, next) = parse_image_at(layer, 0)?;
            (next == layer.len()).then_some(image)
        })
        .collect()
}

/// Analyse `background-position`.
#[must_use]
pub fn parse_positions(tokens: &[Token]) -> Option<Vec<(BgPosition<Length>, BgPosition<Length>)>> {
    layers(tokens, parse_position)
}

/// Analyse `background-size`.
#[must_use]
pub fn parse_sizes(tokens: &[Token]) -> Option<Vec<BgSize<Length>>> {
    layers(tokens, parse_size)
}

/// Analyse `background-repeat`.
#[must_use]
pub fn parse_repeats(tokens: &[Token]) -> Option<Vec<(BgRepeat, BgRepeat)>> {
    layers(tokens, parse_repeat)
}

/// Analyse `background-origin` ou `background-clip` (`text` vaut
/// `border-box`).
#[must_use]
pub fn parse_boxes(tokens: &[Token]) -> Option<Vec<BgBox>> {
    layers(tokens, |parts| match parts {
        [single] if word(single).as_deref() == Some("text") => Some(BgBox::Border),
        [single] => parse_box(single),
        _ => None,
    })
}

/// Analyse le raccourci `background`. Ce qui n'est pas reconnu dans une
/// couche est passé : la couleur, au moins, est gardée.
#[must_use]
pub fn parse_background(tokens: &[Token]) -> BackgroundShorthand {
    let mut out = BackgroundShorthand {
        color: Some(Color::TRANSPARENT),
        images: Vec::new(),
        positions: Vec::new(),
        sizes: Vec::new(),
        repeats: Vec::new(),
        origins: Vec::new(),
        clips: Vec::new(),
    };
    for layer in split_top_level(tokens, &Token::Comma) {
        let layer = trim(layer);
        let mut image = BgImage::None;
        let mut position = None;
        let mut size = None;
        let mut repeat = None;
        let mut boxes: Vec<BgBox> = Vec::new();
        let mut at = 0;
        while at < layer.len() {
            if layer[at] == Token::Whitespace {
                at += 1;
                continue;
            }
            if let Some((found, next)) = parse_image_at(layer, at) {
                image = found;
                at = next;
                continue;
            }
            if let Some((color, used)) = parse_color(&layer[at..]) {
                out.color = match color {
                    ParsedColor::Color(c) => Some(c),
                    ParsedColor::CurrentColor => None,
                };
                at += used;
                continue;
            }
            if let Some(found) = parse_box(&layer[at]) {
                boxes.push(found);
                at += 1;
                continue;
            }
            // Répétition : un ou deux mots-clés.
            let run = |accept: &dyn Fn(&Token) -> bool| -> Vec<&Token> {
                let mut found = Vec::new();
                let mut index = at;
                while let Some(token) = layer.get(index) {
                    if *token == Token::Whitespace {
                        index += 1;
                    } else if accept(token) && found.len() < 4 {
                        found.push(token);
                        index += 1;
                    } else {
                        break;
                    }
                }
                found
            };
            let skip = |count: usize| {
                let mut index = at;
                let mut seen = 0;
                while seen < count {
                    if layer.get(index) != Some(&Token::Whitespace) {
                        seen += 1;
                    }
                    index += 1;
                }
                index
            };
            let repeats = run(&|token| parse_repeat(&[token]).is_some());
            if !repeats.is_empty() {
                let taken = repeats.len().min(2);
                repeat = parse_repeat(&repeats[..taken]).or_else(|| parse_repeat(&repeats[..1]));
                at = skip(if parse_repeat(&repeats[..taken]).is_some() {
                    taken
                } else {
                    1
                });
                continue;
            }
            let places = run(&|token| place(token).is_some());
            if !places.is_empty() {
                // La plus longue suite qui forme une position.
                let taken = (1..=places.len())
                    .rev()
                    .find(|count| parse_position(&places[..*count]).is_some());
                if let Some(taken) = taken {
                    position = parse_position(&places[..taken]);
                    at = skip(taken);
                    // `/ taille` suit la position.
                    let mut after = at;
                    while layer.get(after) == Some(&Token::Whitespace) {
                        after += 1;
                    }
                    if layer.get(after) == Some(&Token::Delim('/')) {
                        let rest: Vec<&Token> = layer[after + 1..]
                            .iter()
                            .filter(|token| **token != Token::Whitespace)
                            .take(2)
                            .collect();
                        let count = (1..=rest.len())
                            .rev()
                            .find(|count| parse_size(&rest[..*count]).is_some());
                        if let Some(count) = count {
                            size = parse_size(&rest[..count]);
                            let mut index = after + 1;
                            let mut seen = 0;
                            while seen < count {
                                if layer.get(index) != Some(&Token::Whitespace) {
                                    seen += 1;
                                }
                                index += 1;
                            }
                            at = index;
                        }
                    }
                    continue;
                }
            }
            // Jeton non reconnu (`fixed`, `scroll`, fonction inconnue…) : passé.
            at = if matches!(layer[at], Token::Function(_)) {
                matching_close(layer, at) + 1
            } else {
                at + 1
            };
        }
        out.images.push(image);
        out.positions
            .push(position.unwrap_or((BgPosition::percent(0.0), BgPosition::percent(0.0))));
        out.sizes.push(size.unwrap_or(BgSize::Explicit(None, None)));
        out.repeats
            .push(repeat.unwrap_or((BgRepeat::Repeat, BgRepeat::Repeat)));
        // Une boîte vaut pour l'origine et la découpe ; deux, l'une puis l'autre.
        out.origins
            .push(boxes.first().copied().unwrap_or(BgBox::Padding));
        out.clips.push(
            boxes
                .get(1)
                .or(boxes.first())
                .copied()
                .unwrap_or(BgBox::Border),
        );
    }
    out
}

/// Analyse `box-shadow` : `none` (liste vide) ou une suite d'ombres.
#[must_use]
pub fn parse_box_shadow(tokens: &[Token]) -> Option<Vec<BoxShadow<Length>>> {
    let tokens = trim(tokens);
    if let [Token::Ident(name)] = tokens
        && name.eq_ignore_ascii_case("none")
    {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for layer in split_top_level(tokens, &Token::Comma) {
        let layer = trim(layer);
        let mut lengths = Vec::new();
        let mut color = None;
        let mut inset = false;
        let mut at = 0;
        while at < layer.len() {
            let token = &layer[at];
            if *token == Token::Whitespace {
                at += 1;
            } else if word(token).as_deref() == Some("inset") && !inset {
                inset = true;
                at += 1;
            } else if let Some(length) = match token {
                // Un nombre sans unité n'est une longueur que s'il est nul.
                Token::Ident(_) | Token::Hash(_) | Token::Function(_) => None,
                other => parse_length(other),
            } {
                lengths.push(length);
                at += 1;
            } else if let Some((parsed, used)) = parse_color(&layer[at..])
                && color.is_none()
            {
                color = Some(match parsed {
                    ParsedColor::Color(c) => Some(c),
                    ParsedColor::CurrentColor => None,
                });
                at += used;
            } else {
                return None;
            }
        }
        let zero = Length::Px(0.0);
        let (dx, dy, blur, spread) = match lengths[..] {
            [dx, dy] => (dx, dy, zero, zero),
            [dx, dy, blur] => (dx, dy, blur, zero),
            [dx, dy, blur, spread] => (dx, dy, blur, spread),
            _ => return None,
        };
        out.push(BoxShadow {
            dx,
            dy,
            blur,
            spread,
            color: color.unwrap_or(None),
            inset,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    fn gradient(text: &str) -> Arc<Gradient<Length>> {
        match parse_images(&tokenize(text)).expect("image")[..] {
            [BgImage::Gradient(ref gradient)] => Arc::clone(gradient),
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn gradients_are_parsed_with_their_direction_and_stops() {
        let g = gradient("linear-gradient(to right, red, #00f 50%, rgba(0, 0, 0, .5) 60% 80%)");
        assert_eq!(
            g.shape,
            GradientShape::Linear(LineDirection::Corner {
                horizontal: 1,
                vertical: 0
            })
        );
        assert_eq!(g.stops.len(), 4);
        assert_eq!(g.stops[1].position, Some(Length::Percent(50.0)));
        assert_eq!(g.stops[3].position, Some(Length::Percent(80.0)));
        assert!(!g.repeating);
        // Sans direction : vers le bas.
        let g = gradient("repeating-linear-gradient(red, blue 10px)");
        assert_eq!(
            g.shape,
            GradientShape::Linear(LineDirection::Angle(std::f32::consts::PI))
        );
        assert!(g.repeating);
        let g = gradient("linear-gradient(45deg, currentColor, blue)");
        assert_eq!(g.stops[0].color, None);
        // L'ancienne syntaxe nomme le côté de départ.
        let g = gradient("-webkit-linear-gradient(top, red, blue)");
        assert_eq!(
            g.shape,
            GradientShape::Linear(LineDirection::Corner {
                horizontal: 0,
                vertical: 1
            })
        );
        let g = gradient("radial-gradient(circle closest-side at 10px 20%, red, blue)");
        let GradientShape::Radial {
            circle,
            extent,
            center,
        } = &g.shape
        else {
            panic!("{:?}", g.shape)
        };
        assert!(*circle);
        assert_eq!(*extent, RadialExtent::ClosestSide);
        assert_eq!(center.0.offset, Some(Length::Px(10.0)));
        assert_eq!(center.1.percent, 20.0);
        assert!(parse_images(&tokenize("linear-gradient(red)")).is_none());
        assert_eq!(
            parse_images(&tokenize("url(a.png), none, conic-gradient(red, blue)")),
            Some(vec![
                BgImage::Url(Arc::from("a.png")),
                BgImage::None,
                BgImage::None
            ])
        );
    }

    #[test]
    fn positions_sizes_and_repeats() {
        let position = |text: &str| parse_positions(&tokenize(text)).map(|list| list[0]);
        let (x, y) = position("right 10px bottom").expect("position");
        assert_eq!(
            (x.percent, x.offset, x.from_end),
            (100.0, Some(Length::Px(10.0)), true)
        );
        assert_eq!((y.percent, y.offset), (100.0, None));
        let (x, y) = position("top").expect("position");
        assert_eq!((x.percent, y.percent), (50.0, 0.0));
        let (x, y) = position("bottom left").expect("position");
        assert_eq!((x.percent, y.percent), (0.0, 100.0));
        let (x, y) = position("25% 5px").expect("position");
        assert_eq!((x.percent, y.offset), (25.0, Some(Length::Px(5.0))));
        assert!(position("left right").is_none());
        assert_eq!(
            parse_sizes(&tokenize("cover, 10px auto, 50%")),
            Some(vec![
                BgSize::Cover,
                BgSize::Explicit(Some(Length::Px(10.0)), None),
                BgSize::Explicit(Some(Length::Percent(50.0)), None)
            ])
        );
        assert_eq!(
            parse_repeats(&tokenize("repeat-x, no-repeat repeat")),
            Some(vec![
                (BgRepeat::Repeat, BgRepeat::NoRepeat),
                (BgRepeat::NoRepeat, BgRepeat::Repeat)
            ])
        );
    }

    #[test]
    fn the_shorthand_sorts_its_components() {
        let b = parse_background(&tokenize(
            "url(a.png) no-repeat right 5px top / 20px auto content-box, \
             linear-gradient(red, blue) fixed, #123",
        ));
        assert_eq!(b.images.len(), 3);
        assert_eq!(b.images[0], BgImage::Url(Arc::from("a.png")));
        assert!(matches!(b.images[1], BgImage::Gradient(_)));
        assert_eq!(b.images[2], BgImage::None);
        assert_eq!(b.repeats[0], (BgRepeat::NoRepeat, BgRepeat::NoRepeat));
        assert_eq!(b.repeats[1], (BgRepeat::Repeat, BgRepeat::Repeat));
        assert_eq!(b.positions[0].0.percent, 100.0);
        assert!(b.positions[0].0.from_end);
        assert_eq!(b.sizes[0], BgSize::Explicit(Some(Length::Px(20.0)), None));
        assert_eq!((b.origins[0], b.clips[0]), (BgBox::Content, BgBox::Content));
        assert_eq!((b.origins[1], b.clips[1]), (BgBox::Padding, BgBox::Border));
        assert_eq!(
            b.color,
            Some(Color {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 255
            })
        );
        // Une couleur seule, et une valeur que rien ne reconnaît.
        assert_eq!(
            parse_background(&tokenize("red")).color,
            Some(Color::rgb(255, 0, 0))
        );
        assert_eq!(
            parse_background(&tokenize("paint(truc)")).color,
            Some(Color::TRANSPARENT)
        );
    }

    #[test]
    fn box_shadows() {
        let shadows = parse_box_shadow(&tokenize(
            "0 1px 3px rgba(0, 0, 0, .2), inset 2px 2px 0 1px red, 1px 1px",
        ))
        .expect("ombres");
        assert_eq!(shadows.len(), 3);
        assert_eq!(shadows[0].blur, Length::Px(3.0));
        assert_eq!(shadows[0].color.map(|c| c.a), Some(51));
        assert!(shadows[1].inset);
        assert_eq!(shadows[1].spread, Length::Px(1.0));
        assert_eq!(shadows[2].color, None);
        assert_eq!(parse_box_shadow(&tokenize("none")), Some(Vec::new()));
        assert!(parse_box_shadow(&tokenize("1px")).is_none());
        assert!(parse_box_shadow(&tokenize("1px 1px bogus")).is_none());
    }
}
