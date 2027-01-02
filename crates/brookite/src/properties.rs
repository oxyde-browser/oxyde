//! Propriétés CSS prises en charge : analyse des déclarations et
//! développement des propriétés raccourcies en propriétés longues.
//!
//! Une valeur invalide fait écarter la déclaration entière, comme l'exige le
//! standard (la déclaration précédente de la cascade reste alors en vigueur).

use crate::syntax::{Token, split_top_level, trim};
use crate::values::{Length, ParsedColor, parse_color, parse_length};

/// Côté d'une boîte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Haut.
    Top,
    /// Droite.
    Right,
    /// Bas.
    Bottom,
    /// Gauche.
    Left,
}

/// Corner of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Top left.
    TopLeft,
    /// Top right.
    TopRight,
    /// Bottom right.
    BottomRight,
    /// Bottom left.
    BottomLeft,
}

pub(crate) const CORNERS: [Corner; 4] = [
    Corner::TopLeft,
    Corner::TopRight,
    Corner::BottomRight,
    Corner::BottomLeft,
];

const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

/// Propriété longue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    missing_docs,
    reason = "les variantes portent le nom de la propriété CSS"
)]
pub enum Longhand {
    /// Every property: the cascade spells it out.
    All,
    Display,
    Color,
    BackgroundColor,
    FontSize,
    FontWeight,
    FontStyle,
    FontFamily,
    LineHeight,
    TextAlign,
    WhiteSpace,
    TextDecorationLine,
    Margin(Side),
    Padding(Side),
    BorderWidth(Side),
    BorderColor(Side),
    BorderStyle(Side),
    BorderRadius(Corner),
    Width,
    Height,
    MinWidth,
    MaxWidth,
    MinHeight,
    MaxHeight,
    BoxSizing,
    ListStyleType,
    ListStylePosition,
    Position,
    Inset(Side),
    Float,
    Clear,
    ZIndex,
    OverflowX,
    OverflowY,
    OverscrollX,
    OverscrollY,
    ObjectFit,
    TransformStyle,
    BackfaceVisibility,
    Perspective,
    PerspectiveOriginX,
    PerspectiveOriginY,
    ObjectPosition,
    ContainerType,
    ContainerName,
    Visibility,
    /// `pointer-events`
    PointerEvents,
    Opacity,
    FlexDirection,
    FlexWrap,
    FlexGrow,
    FlexShrink,
    FlexBasis,
    JustifyContent,
    AlignItems,
    AlignSelf,
    AlignContent,
    Order,
    RowGap,
    ColumnGap,
    GridTemplateColumns,
    GridTemplateRows,
    GridAutoColumns,
    GridAutoRows,
    GridAutoFlow,
    GridRowStart,
    GridRowEnd,
    GridColumnStart,
    GridColumnEnd,
    GridTemplateAreas,
    JustifyItems,
    JustifySelf,
    TextOverflow,
    LineClamp,
    BoxOrient,
    BorderSpacingH,
    BorderSpacingV,
    BorderCollapse,
    TableLayout,
    CaptionSide,
    VerticalAlign,
    AspectRatio,
    Transform,
    /// `filter`
    Filter,
    Translate,
    Rotate,
    Scale,
    TransformOriginX,
    TransformOriginY,
    AnimationName,
    AnimationDuration,
    AnimationDelay,
    AnimationTimingFunction,
    AnimationIterationCount,
    AnimationDirection,
    AnimationFillMode,
    AnimationPlayState,
    TransitionProperty,
    TransitionDuration,
    TransitionDelay,
    TransitionTimingFunction,
    TransitionBehavior,
    TransformBox,
    /// Propriété personnalisée (`--nom`) : son nom est dans la valeur.
    Custom,
    /// Déclaration qui contient `var()` : sa propriété, pas encore
    /// analysée, est dans la valeur.
    Pending,
    TextTransform,
    LetterSpacing,
    WordSpacing,
    TextIndent,
    TextIndentEachLine,
    WordBreak,
    OverflowWrap,
    Content,
    BackgroundImage,
    BackgroundPosition,
    BackgroundSize,
    BackgroundRepeat,
    BackgroundOrigin,
    BackgroundClip,
    MaskImage,
    MaskPosition,
    MaskSize,
    MaskRepeat,
    BoxShadow,
    Fill,
    Stroke,
    StrokeWidth,
    FillOpacity,
    StrokeOpacity,
    /// `stop-color`
    StopColor,
    /// `stop-opacity`
    StopOpacity,
    FillRule,
    StrokeLinecap,
    StrokeLinejoin,
    StrokeMiterlimit,
    StrokeDasharray,
    StrokeDashoffset,
}

/// Morceau du contenu généré d'un pseudo-élément (`content`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentItem {
    /// Texte.
    Text(String),
    /// `attr(nom)` : la valeur d'un attribut de l'élément.
    Attr(String),
}

/// Valeur d'une déclaration, déjà validée pour sa propriété.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Mot-clé (minuscules), valide pour la propriété.
    Ident(String),
    /// Longueur ou pourcentage.
    Length(Length),
    /// Horizontal and vertical radius of a corner.
    LengthPair(Length, Length),
    /// Nombre sans unité.
    Number(f32),
    /// Couleur absolue.
    Color(crate::values::Color),
    /// `currentcolor`
    CurrentColor,
    /// Liste de familles de polices.
    FontFamily(Vec<String>),
    /// Liste de pistes de grille.
    Tracks(crate::grid::TrackList<Length>),
    /// Tailles de pistes implicites.
    TrackSizes(Vec<crate::grid::TrackSize<Length>>),
    /// Ligne de placement dans une grille.
    Line(crate::grid::GridLine),
    /// Zones nommées d'une grille.
    Areas(crate::grid::GridAreas),
    /// Valeur d'une propriété personnalisée, `var()` non résolus.
    Custom {
        /// Nom, avec ses deux tirets.
        name: std::sync::Arc<str>,
        /// Jetons de la valeur.
        tokens: crate::custom::Tokens,
    },
    /// Valeur qui contient `var()` : à substituer puis à analyser pendant
    /// la cascade.
    Pending {
        /// Nom de la propriété (longue ou raccourcie), en minuscules.
        name: std::sync::Arc<str>,
        /// Jetons de la valeur.
        tokens: crate::custom::Tokens,
    },
    /// Contenu généré ; `None` pour `none` et `normal`.
    Content(Option<Vec<ContentItem>>),
    /// Images de fond, une par couche.
    Images(Vec<crate::background::BgImage<Length>>),
    /// Positions de fond, une par couche.
    Positions(
        Vec<(
            crate::background::BgPosition<Length>,
            crate::background::BgPosition<Length>,
        )>,
    ),
    /// Tailles de fond, une par couche.
    BgSizes(Vec<crate::background::BgSize<Length>>),
    /// Répétitions de fond, une par couche.
    Repeats(Vec<(crate::background::BgRepeat, crate::background::BgRepeat)>),
    /// Boîtes de référence de fond, une par couche.
    Boxes(Vec<crate::background::BgBox>),
    /// Ombres de boîte ; liste vide pour `none`.
    Shadows(Vec<crate::background::BoxShadow<Length>>),
    /// Peinture SVG (`fill`, `stroke`).
    Paint(crate::svg::SvgPaint),
    /// Fonctions de transformation ; liste vide pour `none`.
    Transform(Vec<crate::transform::TransformFunction<Length>>),
    /// `filter`; an empty list for `none`.
    Filter(Vec<crate::filter::Filter<Length>>),
    /// Liste de noms ou de mots-clés (`animation-name`, `transition-property`…).
    Names(Vec<String>),
    /// Liste de durées, en millisecondes.
    Times(Vec<f32>),
    /// Liste de fonctions de temporisation.
    Easings(Vec<crate::animation::Easing>),
    /// Liste de nombres (`animation-iteration-count`).
    Numbers(Vec<f32>),
    /// `inherit`
    Inherit,
    /// `initial`
    Initial,
    /// `unset`
    Unset,
    /// `revert`: the declarations of the page have no effect, and those of the
    /// browser apply.
    Revert,
    /// `revert-layer` : la déclaration est sans effet, celles qui la
    /// précèdent dans la cascade valent (les couches ne sont pas distinguées).
    RevertLayer,
}

/// Déclaration d'une propriété longue.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    /// Propriété.
    pub property: Longhand,
    /// Valeur.
    pub value: Value,
    /// `!important`
    pub important: bool,
}

/// Analyse le contenu d'un bloc de déclarations (`a: b; c: d`).
#[must_use]
pub fn parse_declarations(tokens: &[Token]) -> Vec<Declaration> {
    let mut out = Vec::new();
    for part in split_top_level(tokens, &Token::Semicolon) {
        let part = trim(part);
        let [Token::Ident(name), rest @ ..] = part else {
            continue;
        };
        let rest = trim(rest);
        let [Token::Colon, value @ ..] = rest else {
            continue;
        };
        let mut value = trim(value);
        let mut important = false;
        if let [head @ .., Token::Delim('!'), Token::Ident(word)] = value
            && word.eq_ignore_ascii_case("important")
        {
            important = true;
            value = trim(head);
        } else if let [
            head @ ..,
            Token::Delim('!'),
            Token::Whitespace,
            Token::Ident(word),
        ] = value
            && word.eq_ignore_ascii_case("important")
        {
            important = true;
            value = trim(head);
        }
        // Une propriété personnalisée admet une valeur vide ou un bloc.
        let custom = name.starts_with("--");
        if !custom && (value.is_empty() || value.iter().any(|t| matches!(t, Token::OpenBrace))) {
            continue;
        }
        if (custom || crate::custom::has_var(value)) && !crate::custom::is_valid_value(value) {
            continue;
        }
        // Une propriété personnalisée garde ses jetons ; son nom est
        // sensible à la casse.
        if name.starts_with("--") {
            // `--` seul est un nom réservé.
            if name.len() == 2 {
                continue;
            }
            out.push(Declaration {
                property: Longhand::Custom,
                value: Value::Custom {
                    name: name.as_str().into(),
                    tokens: value.into(),
                },
                important,
            });
            continue;
        }
        let name = name.to_ascii_lowercase();
        // `var()` : la valeur ne sera connue que pendant la cascade.
        if crate::custom::has_var(value) {
            out.push(Declaration {
                property: Longhand::Pending,
                value: Value::Pending {
                    name: name.as_str().into(),
                    tokens: value.into(),
                },
                important,
            });
            continue;
        }
        parse_value(&name, value, important, &mut out);
    }
    out
}

/// Analyse la valeur `value` de la propriété `name` (en minuscules) et
/// ajoute à `out` les déclarations longues qu'elle donne ; rien si elle
/// est invalide.
pub(crate) fn parse_value(
    name: &str,
    value: &[Token],
    important: bool,
    out: &mut Vec<Declaration>,
) {
    // Les `calc()` sont évalués avant l'analyse de la propriété.
    let Some(folded) = crate::values::fold_calc(value) else {
        return;
    };
    if let Some(pairs) = parse_property(name, &folded) {
        out.extend(pairs.into_iter().map(|(property, value)| Declaration {
            property,
            value,
            important,
        }));
    }
}

type Pairs = Vec<(Longhand, Value)>;

/// Replaces `all` by a declaration of each property.
pub(crate) fn spell_out(declarations: Vec<Declaration>) -> Vec<Declaration> {
    if declarations.iter().all(|d| d.property != Longhand::All) {
        return declarations;
    }
    let mut out = Vec::new();
    for declaration in declarations {
        if declaration.property == Longhand::All {
            out.extend(all_longhands().iter().map(|property| Declaration {
                property: *property,
                ..declaration.clone()
            }));
        } else {
            out.push(declaration);
        }
    }
    out
}

/// The longhands that `all` stands for: every property but the custom ones.
pub(crate) fn all_longhands() -> &'static [Longhand] {
    static ALL: std::sync::LazyLock<Vec<Longhand>> = std::sync::LazyLock::new(list_longhands);
    &ALL
}

fn list_longhands() -> Vec<Longhand> {
    let mut all = vec![
        Longhand::Display,
        Longhand::Color,
        Longhand::BackgroundColor,
        Longhand::FontSize,
        Longhand::FontWeight,
        Longhand::FontStyle,
        Longhand::FontFamily,
        Longhand::LineHeight,
        Longhand::TextAlign,
        Longhand::WhiteSpace,
        Longhand::TextDecorationLine,
        Longhand::Width,
        Longhand::Height,
        Longhand::MinWidth,
        Longhand::MaxWidth,
        Longhand::MinHeight,
        Longhand::MaxHeight,
        Longhand::BoxSizing,
        Longhand::ListStyleType,
        Longhand::ListStylePosition,
        Longhand::Position,
        Longhand::Float,
        Longhand::Clear,
        Longhand::ZIndex,
        Longhand::OverflowX,
        Longhand::OverflowY,
        Longhand::OverscrollX,
        Longhand::OverscrollY,
        Longhand::ObjectFit,
        Longhand::TransformStyle,
        Longhand::BackfaceVisibility,
        Longhand::Perspective,
        Longhand::PerspectiveOriginX,
        Longhand::PerspectiveOriginY,
        Longhand::ObjectPosition,
        Longhand::ContainerType,
        Longhand::ContainerName,
        Longhand::Visibility,
        Longhand::PointerEvents,
        Longhand::Opacity,
        Longhand::FlexDirection,
        Longhand::FlexWrap,
        Longhand::FlexGrow,
        Longhand::FlexShrink,
        Longhand::FlexBasis,
        Longhand::JustifyContent,
        Longhand::AlignItems,
        Longhand::AlignSelf,
        Longhand::AlignContent,
        Longhand::Order,
        Longhand::RowGap,
        Longhand::ColumnGap,
        Longhand::GridTemplateColumns,
        Longhand::GridTemplateRows,
        Longhand::GridAutoColumns,
        Longhand::GridAutoRows,
        Longhand::GridAutoFlow,
        Longhand::GridRowStart,
        Longhand::GridRowEnd,
        Longhand::GridColumnStart,
        Longhand::GridColumnEnd,
        Longhand::GridTemplateAreas,
        Longhand::JustifyItems,
        Longhand::JustifySelf,
        Longhand::TextOverflow,
        Longhand::LineClamp,
        Longhand::BoxOrient,
        Longhand::BorderSpacingH,
        Longhand::BorderSpacingV,
        Longhand::BorderCollapse,
        Longhand::TableLayout,
        Longhand::CaptionSide,
        Longhand::VerticalAlign,
        Longhand::AspectRatio,
        Longhand::Transform,
        Longhand::Filter,
        Longhand::Translate,
        Longhand::Rotate,
        Longhand::Scale,
        Longhand::TransformOriginX,
        Longhand::TransformOriginY,
        Longhand::AnimationName,
        Longhand::AnimationDuration,
        Longhand::AnimationDelay,
        Longhand::AnimationTimingFunction,
        Longhand::AnimationIterationCount,
        Longhand::AnimationDirection,
        Longhand::AnimationFillMode,
        Longhand::AnimationPlayState,
        Longhand::TransitionProperty,
        Longhand::TransitionDuration,
        Longhand::TransitionDelay,
        Longhand::TransitionTimingFunction,
        Longhand::TransitionBehavior,
        Longhand::TransformBox,
        Longhand::TextTransform,
        Longhand::LetterSpacing,
        Longhand::WordSpacing,
        Longhand::TextIndent,
        Longhand::TextIndentEachLine,
        Longhand::WordBreak,
        Longhand::OverflowWrap,
        Longhand::Content,
        Longhand::BackgroundImage,
        Longhand::BackgroundPosition,
        Longhand::BackgroundSize,
        Longhand::BackgroundRepeat,
        Longhand::BackgroundOrigin,
        Longhand::BackgroundClip,
        Longhand::MaskImage,
        Longhand::MaskPosition,
        Longhand::MaskSize,
        Longhand::MaskRepeat,
        Longhand::BoxShadow,
        Longhand::Fill,
        Longhand::Stroke,
        Longhand::StrokeWidth,
        Longhand::FillOpacity,
        Longhand::StrokeOpacity,
        Longhand::StopColor,
        Longhand::StopOpacity,
        Longhand::FillRule,
        Longhand::StrokeLinecap,
        Longhand::StrokeLinejoin,
        Longhand::StrokeMiterlimit,
        Longhand::StrokeDasharray,
        Longhand::StrokeDashoffset,
    ];
    all.extend(CORNERS.map(Longhand::BorderRadius));
    for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
        all.extend([
            Longhand::Margin(side),
            Longhand::Padding(side),
            Longhand::BorderWidth(side),
            Longhand::BorderColor(side),
            Longhand::BorderStyle(side),
            Longhand::Inset(side),
        ]);
    }
    all
}

fn css_wide(tokens: &[Token]) -> Option<Value> {
    let [Token::Ident(word)] = tokens else {
        return None;
    };
    match word.to_ascii_lowercase().as_str() {
        "inherit" => Some(Value::Inherit),
        "initial" => Some(Value::Initial),
        "unset" => Some(Value::Unset),
        "revert" => Some(Value::Revert),
        "revert-layer" => Some(Value::RevertLayer),
        _ => None,
    }
}

fn ident_of(token: &Token) -> Option<String> {
    match token {
        Token::Ident(s) => Some(s.to_ascii_lowercase()),
        _ => None,
    }
}

fn keyword(tokens: &[Token], allowed: &[&str]) -> Option<Value> {
    let [token] = tokens else { return None };
    let word = ident_of(token)?;
    allowed
        .contains(&word.as_str())
        .then_some(Value::Ident(word))
}

/// Value of an alignment property: see [`alignments`].
fn alignment(tokens: &[Token], allowed: &[&str]) -> Option<Value> {
    match alignments(tokens, allowed)?.as_slice() {
        [single] => Some(single.clone()),
        _ => None,
    }
}

/// See [`alignments`].
fn is_baseline(value: &Value) -> bool {
    matches!(value, Value::Ident(word) if word.ends_with("baseline"))
}

/// True for an alignment that only the horizontal axis has.
fn is_horizontal(value: &Value) -> bool {
    matches!(value, Value::Ident(word)
        if word == "legacy" || word.ends_with("left") || word.ends_with("right"))
}

/// Alignments written one after the other (CSS Box Alignment): a word of
/// `allowed`, a baseline, or a position after `safe` or `unsafe`.
fn alignments(tokens: &[Token], allowed: &[&str]) -> Option<Vec<Value>> {
    let words: Vec<String> = components(tokens)
        .into_iter()
        .map(ident_of)
        .collect::<Option<_>>()?;
    let mut words = words.into_iter();
    let mut out = Vec::new();
    while let Some(word) = words.next() {
        let value = match word.as_str() {
            "safe" | "unsafe" => {
                let position = words.next()?;
                let places = !matches!(
                    position.as_str(),
                    "auto" | "normal" | "stretch" | "baseline"
                ) && !position.starts_with("space-");
                if !places || !allowed.contains(&position.as_str()) {
                    return None;
                }
                format!("{word} {position}")
            }
            "first" | "last" => {
                if words.next()? != "baseline" {
                    return None;
                }
                if word == "first" {
                    "baseline".to_owned()
                } else {
                    "last baseline".to_owned()
                }
            }
            "baseline" => word,
            _ if allowed.contains(&word.as_str()) => word,
            _ => return None,
        };
        out.push(Value::Ident(value));
    }
    (!out.is_empty()).then_some(out)
}

/// `container-type`; of `scroll-state`, only the size that may go with it is
/// kept.
fn container_type(tokens: &[Token]) -> Option<Value> {
    let words: Vec<String> = components(tokens)
        .into_iter()
        .map(ident_of)
        .collect::<Option<_>>()?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let kind = match words.as_slice() {
        ["scroll-state"] => "normal",
        [kind] | ["scroll-state", kind] | [kind, "scroll-state"] => kind,
        _ => return None,
    };
    let known = kind == "inline-size" || kind == "size" || (kind == "normal" && words.len() == 1);
    (known || words == ["scroll-state"]).then(|| Value::Ident(kind.to_owned()))
}

/// `container-name`: an empty list for `none`.
fn container_names(tokens: &[Token]) -> Option<Value> {
    let names: Vec<String> = components(tokens)
        .into_iter()
        .map(|token| match token {
            Token::Ident(name) => Some(name.clone()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if let [only] = names.as_slice()
        && only.eq_ignore_ascii_case("none")
    {
        return Some(Value::Names(Vec::new()));
    }
    let reserved = |name: &String| {
        ["none", "and", "or", "not", "default"]
            .iter()
            .any(|word| name.eq_ignore_ascii_case(word))
    };
    (!names.is_empty() && !names.iter().any(reserved)).then_some(Value::Names(names))
}

fn non_negative(length: Length) -> Option<Length> {
    let v = match length {
        Length::Px(v)
        | Length::Em(v)
        | Length::Rem(v)
        | Length::Percent(v)
        | Length::Vw(v)
        | Length::Vh(v)
        | Length::Cqw(v)
        | Length::Cqh(v) => v,
        // Le signe d'une somme d'unités mêlées dépend du contexte.
        Length::Calc(_) | Length::Math(_) => return Some(length),
    };
    (v >= 0.0).then_some(length)
}

fn length_value(token: &Token, allow_negative: bool) -> Option<Value> {
    let length = parse_length(token)?;
    let length = if allow_negative {
        length
    } else {
        non_negative(length)?
    };
    Some(Value::Length(length))
}

/// `transform-origin` : une ou deux positions (mots-clés, longueurs ou
/// pourcentages) ; une troisième valeur, la profondeur, est lue et ignorée.
fn transform_origin(tokens: &[Token]) -> Option<(Length, Length)> {
    // (valeur, axe imposé par le mot-clé : `Some(true)` pour l'horizontale)
    let position = |token: &Token| -> Option<(Length, Option<bool>)> {
        match ident_of(token).as_deref() {
            Some("left") => Some((Length::Percent(0.0), Some(true))),
            Some("right") => Some((Length::Percent(100.0), Some(true))),
            Some("top") => Some((Length::Percent(0.0), Some(false))),
            Some("bottom") => Some((Length::Percent(100.0), Some(false))),
            Some("center") => Some((Length::Percent(50.0), None)),
            Some(_) => None,
            None => parse_length(token).map(|length| (length, None)),
        }
    };
    let center = Length::Percent(50.0);
    let parts = components(tokens);
    match parts.as_slice() {
        [one] => match position(one)? {
            (value, Some(false)) => Some((center, value)),
            (value, _) => Some((value, center)),
        },
        [first, second, depth @ ..] if depth.len() <= 1 => {
            if let [depth] = depth {
                parse_length(depth)?;
            }
            let (a, a_axis) = position(first)?;
            let (b, b_axis) = position(second)?;
            // Un mot-clé, par opposition à une longueur ou à un pourcentage.
            let keyword = |token: &Token| ident_of(token).is_some();
            match (a_axis, b_axis) {
                (Some(false), Some(false)) | (Some(true), Some(true)) => None,
                // L'ordre inverse (vertical d'abord) n'est permis qu'entre
                // deux mots-clés.
                (Some(false), _) | (_, Some(true)) => {
                    (keyword(first) && keyword(second)).then_some((b, a))
                }
                _ => Some((a, b)),
            }
        }
        _ => None,
    }
}

/// Mots-clés de `width`, `height`, `min-width` et `min-height`.
const AUTO_SIZES: &[&str] = &[
    "auto",
    "min-content",
    "max-content",
    "fit-content",
    "-webkit-min-content",
    "-webkit-max-content",
    "-webkit-fit-content",
    "stretch",
    "-webkit-fill-available",
];

/// Mots-clés de `max-width` et `max-height`.
const NONE_SIZES: &[&str] = &[
    "none",
    "min-content",
    "max-content",
    "fit-content",
    "-webkit-min-content",
    "-webkit-max-content",
    "-webkit-fit-content",
    "stretch",
    "-webkit-fill-available",
];

/// `aspect-ratio` : `auto`, un rapport `<largeur> / <hauteur>`, ou les deux.
/// Le rapport est rendu sous forme d'un nombre ; un rapport dégénéré vaut
/// `auto`. Next to `auto`, the ratio is a list of one number.
fn aspect_ratio(tokens: &[Token]) -> Option<Value> {
    let mut numbers = Vec::new();
    let mut auto = false;
    for token in components(tokens) {
        match token {
            Token::Number(v) if *v >= 0.0 => numbers.push(*v),
            Token::Delim('/') if numbers.len() == 1 => {}
            other if ident_of(other).as_deref() == Some("auto") && !auto => auto = true,
            _ => return None,
        }
    }
    let auto_value = || Value::Ident("auto".to_owned());
    let value = |ratio: f32| {
        if auto {
            Value::Numbers(vec![ratio])
        } else {
            Value::Number(ratio)
        }
    };
    match numbers.as_slice() {
        [] if auto => Some(auto_value()),
        [width] if *width > 0.0 => Some(value(*width)),
        [width, height] if *width > 0.0 && *height > 0.0 => Some(value(width / height)),
        [_] | [_, _] => Some(auto_value()),
        _ => None,
    }
}

fn length_or_keywords(token: &Token, keywords: &[&str], allow_negative: bool) -> Option<Value> {
    if let Some(word) = ident_of(token) {
        return keywords
            .contains(&word.as_str())
            .then_some(Value::Ident(word));
    }
    length_value(token, allow_negative)
}

fn color_value(tokens: &[Token]) -> Option<Value> {
    let (color, used) = parse_color(tokens)?;
    if used != tokens.len() {
        return None;
    }
    Some(match color {
        ParsedColor::Color(c) => Value::Color(c),
        ParsedColor::CurrentColor => Value::CurrentColor,
    })
}

const BORDER_STYLES: &[&str] = &[
    "none", "hidden", "dotted", "dashed", "solid", "double", "groove", "ridge", "inset", "outset",
];
const BORDER_WIDTHS: &[&str] = &["thin", "medium", "thick"];
const FONT_SIZES: &[&str] = &[
    "xx-small",
    "x-small",
    "small",
    "medium",
    "large",
    "x-large",
    "xx-large",
    "xxx-large",
    "smaller",
    "larger",
];
const DISPLAYS: &[&str] = &[
    "none",
    "block",
    "inline",
    "inline-block",
    "list-item",
    "flex",
    "inline-flex",
    "grid",
    "inline-grid",
    "table",
    "inline-table",
    "table-row",
    "table-cell",
    "table-row-group",
    "table-header-group",
    "table-footer-group",
    "table-column",
    "table-column-group",
    "table-caption",
    "flow-root",
    "contents",
    "-webkit-box",
    "-webkit-inline-box",
    // Of the style sheet of the browser.
    "-rutilium-replaced",
];

/// Composants hors blancs.
fn components(tokens: &[Token]) -> Vec<&Token> {
    tokens.iter().filter(|t| **t != Token::Whitespace).collect()
}

/// Développe 1 à 4 valeurs en haut / droite / bas / gauche.
fn four_sides(values: &[Value]) -> Option<[Value; 4]> {
    Some(match values {
        [a] => [a.clone(), a.clone(), a.clone(), a.clone()],
        [a, b] => [a.clone(), b.clone(), a.clone(), b.clone()],
        [a, b, c] => [a.clone(), b.clone(), c.clone(), b.clone()],
        [a, b, c, d] => [a.clone(), b.clone(), c.clone(), d.clone()],
        _ => return None,
    })
}

fn sides(make: fn(Side) -> Longhand, values: [Value; 4]) -> Pairs {
    SIDES
        .iter()
        .copied()
        .zip(values)
        .map(|(side, v)| (make(side), v))
        .collect()
}

fn all_sides(make: fn(Side) -> Longhand, value: &Value) -> Pairs {
    SIDES
        .iter()
        .map(|side| (make(*side), value.clone()))
        .collect()
}

/// The two sides a logical shorthand such as `padding-inline` or
/// `border-block-color` sets, start first.
fn axis_sides(name: &str) -> [Side; 2] {
    if name.contains("-inline") {
        [Side::Left, Side::Right]
    } else {
        [Side::Top, Side::Bottom]
    }
}

fn side_of(name: &str) -> Option<Side> {
    Some(match name {
        "top" | "block-start" => Side::Top,
        "right" | "inline-end" => Side::Right,
        "bottom" | "block-end" => Side::Bottom,
        "left" | "inline-start" => Side::Left,
        _ => return None,
    })
}

const OVERFLOWS: &[&str] = &["visible", "hidden", "clip", "scroll", "auto"];
const OVERSCROLLS: &[&str] = &["auto", "contain", "none"];
const FLEX_DIRECTIONS: &[&str] = &["row", "row-reverse", "column", "column-reverse"];
const FLEX_WRAPS: &[&str] = &["nowrap", "wrap", "wrap-reverse"];
const CONTENT_ALIGNMENTS: &[&str] = &[
    "normal",
    "stretch",
    "flex-start",
    "start",
    "flex-end",
    "end",
    "center",
    "space-between",
    "space-around",
    "space-evenly",
    "left",
    "right",
];
const ITEM_ALIGNMENTS: &[&str] = &[
    "auto",
    "normal",
    "stretch",
    "flex-start",
    "start",
    "self-start",
    "flex-end",
    "end",
    "self-end",
    "center",
    "baseline",
];

/// Alignements d'un élément dans sa zone (`justify-self`, `justify-items`).
const SELF_ALIGNMENTS: &[&str] = &[
    "auto",
    "normal",
    "stretch",
    "flex-start",
    "start",
    "self-start",
    "flex-end",
    "end",
    "self-end",
    "center",
    "baseline",
    "left",
    "right",
    "legacy",
];

fn grid_line(tokens: &[Token]) -> Option<Value> {
    crate::grid::parse_grid_line(tokens).map(Value::Line)
}

/// Ligne de fin sous-entendue par une ligne de début : le même nom si le
/// début est un nom, `auto` sinon.
fn implied_line(start: &Value) -> Value {
    match start {
        Value::Line(crate::grid::GridLine::Named(name)) => {
            Value::Line(crate::grid::GridLine::Named(name.clone()))
        }
        _ => Value::Line(crate::grid::GridLine::Auto),
    }
}

/// Entier (`z-index`, `order`).
fn integer(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) if v.fract() == 0.0 => Some(Value::Number(*v)),
        _ => None,
    }
}

fn integer_or_auto(token: &Token) -> Option<Value> {
    match ident_of(token).as_deref() {
        Some("auto") => Some(Value::Ident("auto".to_owned())),
        Some(_) => None,
        None => integer(token),
    }
}

/// Longueur SVG : un nombre sans unité compte en unités de l'utilisateur
/// (des pixels).
fn user_length(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) => Some(Value::Length(Length::Px(*v))),
        other => parse_length(other).map(Value::Length),
    }
}

/// Opacité : un nombre ou un pourcentage, ramené entre 0 et 1.
fn alpha_value(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) => Some(Value::Number(v.clamp(0.0, 1.0))),
        Token::Percentage(v) => Some(Value::Number((v / 100.0).clamp(0.0, 1.0))),
        _ => None,
    }
}

/// `stroke-dasharray` : `none` (liste vide) ou des longueurs positives,
/// séparées par des blancs ou des virgules. Seules les longueurs en
/// pixels (ou sans unité) sont gardées ; les autres valent zéro.
fn dash_array(tokens: &[Token]) -> Option<Value> {
    if let [Token::Ident(word)] = tokens
        && word.eq_ignore_ascii_case("none")
    {
        return Some(Value::Numbers(Vec::new()));
    }
    let mut out = Vec::new();
    for token in tokens {
        let value = match token {
            Token::Whitespace | Token::Comma => continue,
            Token::Number(v) => *v,
            other => match parse_length(other)? {
                Length::Px(v) => v,
                _ => 0.0,
            },
        };
        if value < 0.0 {
            return None;
        }
        out.push(value);
    }
    (!out.is_empty()).then_some(Value::Numbers(out))
}

/// Analyse `content`. Les compteurs valent un texte vide ; une image
/// (`url(…)`, dégradé) ne donne aucun contenu.
/// A value of `list-style-type`: a marker that is drawn, or a text.
fn list_marker(token: &Token) -> Option<Value> {
    const NAMES: &[&str] = &[
        "none",
        "disc",
        "circle",
        "square",
        "decimal",
        "disclosure-open",
        "disclosure-closed",
    ];
    if let Token::Str(text) = token {
        return Some(Value::Content(Some(vec![ContentItem::Text(text.clone())])));
    }
    keyword(std::slice::from_ref(token), NAMES)
}

fn parse_content(tokens: &[Token]) -> Option<Value> {
    if let [Token::Ident(word)] = tokens
        && matches!(word.to_ascii_lowercase().as_str(), "none" | "normal")
    {
        return Some(Value::Content(None));
    }
    let mut items = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        match &tokens[at] {
            Token::Whitespace => {}
            Token::Str(text) => items.push(ContentItem::Text(text.clone())),
            Token::Ident(word) => match word.to_ascii_lowercase().as_str() {
                "open-quote" => items.push(ContentItem::Text("\u{201c}".to_owned())),
                "close-quote" => items.push(ContentItem::Text("\u{201d}".to_owned())),
                "no-open-quote" | "no-close-quote" => {}
                _ => return None,
            },
            Token::Function(name) => {
                let close = crate::syntax::matching_close(tokens, at);
                match name.as_str() {
                    "attr" => {
                        // Le nom de l'attribut ; son type et son repli sont ignorés.
                        let Some(Token::Ident(attr)) = tokens
                            .get(at + 1..close)?
                            .iter()
                            .find(|token| **token != Token::Whitespace)
                        else {
                            return None;
                        };
                        items.push(ContentItem::Attr(attr.clone()));
                    }
                    "counter" | "counters" => {}
                    // Une image : aucun contenu.
                    _ => return Some(Value::Content(None)),
                }
                at = close;
            }
            Token::Url(_) => return Some(Value::Content(None)),
            // `/ texte de remplacement` : ignoré.
            Token::Delim('/') => break,
            _ => return None,
        }
        at += 1;
    }
    Some(Value::Content(Some(items)))
}

/// `letter-spacing` ou `word-spacing` : `normal` ou une longueur, qui
/// peut être négative.
fn spacing(token: &Token) -> Option<Value> {
    if let Token::Ident(word) = token {
        return word
            .eq_ignore_ascii_case("normal")
            .then_some(Value::Length(Length::Px(0.0)));
    }
    match parse_length(token)? {
        Length::Percent(_) => None,
        length => Some(Value::Length(length)),
    }
}

fn non_negative_number(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) if *v >= 0.0 => Some(Value::Number(*v)),
        _ => None,
    }
}

/// Valeur de `row-gap` ou `column-gap` : `normal` ou une longueur positive.
fn gap_value(token: &Token) -> Option<Value> {
    length_or_keywords(token, &["normal"], false)
}

fn font_weight(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) if (1.0..=1000.0).contains(v) => Some(Value::Number(*v)),
        Token::Ident(s) => match s.to_ascii_lowercase().as_str() {
            "normal" => Some(Value::Number(400.0)),
            "bold" => Some(Value::Number(700.0)),
            w @ ("bolder" | "lighter") => Some(Value::Ident(w.to_owned())),
            _ => None,
        },
        _ => None,
    }
}

fn font_family(tokens: &[Token]) -> Option<Value> {
    let mut families = Vec::new();
    for part in split_top_level(tokens, &Token::Comma) {
        let part = trim(part);
        match part {
            [Token::Str(name)] => families.push(name.clone()),
            [] => return None,
            idents => {
                let words: Option<Vec<&str>> = idents
                    .iter()
                    .filter(|t| **t != Token::Whitespace)
                    .map(|t| match t {
                        Token::Ident(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .collect();
                families.push(words?.join(" "));
            }
        }
    }
    Some(Value::FontFamily(families))
}

fn line_height(token: &Token) -> Option<Value> {
    match token {
        Token::Number(v) if *v >= 0.0 => Some(Value::Number(*v)),
        Token::Ident(s) if s.eq_ignore_ascii_case("normal") => Some(Value::Ident("normal".into())),
        other => length_value(other, false),
    }
}

/// `border`, `border-top`… : largeur, style et couleur dans un ordre quelconque.
fn border_shorthand(tokens: &[Token]) -> Option<(Value, Value, Value)> {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if *t == Token::Whitespace {
            i += 1;
            continue;
        }
        if width.is_none()
            && let Some(v) = length_or_keywords(t, BORDER_WIDTHS, false)
        {
            width = Some(v);
            i += 1;
        } else if style.is_none()
            && let Some(word) = ident_of(t).filter(|w| BORDER_STYLES.contains(&w.as_str()))
        {
            style = Some(Value::Ident(word));
            i += 1;
        } else if color.is_none()
            && let Some((c, used)) = parse_color(&tokens[i..])
        {
            color = Some(match c {
                ParsedColor::Color(c) => Value::Color(c),
                ParsedColor::CurrentColor => Value::CurrentColor,
            });
            i += used;
        } else {
            return None;
        }
    }
    Some((
        width.unwrap_or_else(|| Value::Ident("medium".into())),
        style.unwrap_or_else(|| Value::Ident("none".into())),
        color.unwrap_or(Value::CurrentColor),
    ))
}

fn border_pairs(side_list: &[Side], (width, style, color): (Value, Value, Value)) -> Pairs {
    let mut out = Pairs::new();
    for side in side_list {
        out.push((Longhand::BorderWidth(*side), width.clone()));
        out.push((Longhand::BorderStyle(*side), style.clone()));
        out.push((Longhand::BorderColor(*side), color.clone()));
    }
    out
}

/// `font: [style] [weight] taille[/interligne] famille`.
fn font_shorthand(tokens: &[Token]) -> Option<Pairs> {
    let mut out: Pairs = vec![
        (Longhand::FontStyle, Value::Ident("normal".into())),
        (Longhand::FontWeight, Value::Number(400.0)),
        (Longhand::LineHeight, Value::Ident("normal".into())),
    ];
    let mut i = 0;
    // Préambule : style, graisse, variantes ignorées.
    loop {
        let t = tokens.get(i)?;
        if *t == Token::Whitespace {
            i += 1;
            continue;
        }
        if let Some(word) = ident_of(t) {
            match word.as_str() {
                "italic" | "oblique" => {
                    out.push((Longhand::FontStyle, Value::Ident("italic".into())))
                }
                "normal" | "small-caps" => {}
                "bold" | "bolder" | "lighter" => out.push((Longhand::FontWeight, font_weight(t)?)),
                _ => break,
            }
            i += 1;
        } else if let Token::Number(_) = t {
            out.push((Longhand::FontWeight, font_weight(t)?));
            i += 1;
        } else {
            break;
        }
    }
    let size = length_or_keywords(tokens.get(i)?, FONT_SIZES, false)?;
    out.push((Longhand::FontSize, size));
    i += 1;
    if tokens.get(i) == Some(&Token::Delim('/')) {
        out.push((Longhand::LineHeight, line_height(tokens.get(i + 1)?)?));
        i += 2;
    }
    out.push((Longhand::FontFamily, font_family(trim(tokens.get(i..)?))?));
    Some(out)
}

fn parse_property(name: &str, tokens: &[Token]) -> Option<Pairs> {
    use crate::animation;
    let wide = css_wide(tokens);
    let single = |property: Longhand, parsed: Option<Value>| -> Option<Pairs> {
        Some(vec![(property, wide.clone().or(parsed)?)])
    };
    let one = || -> Option<&Token> {
        let [t] = tokens else { return None };
        Some(t)
    };
    let size = |keywords: &[&str]| one().and_then(|t| length_or_keywords(t, keywords, false));

    match name {
        "display" => single(Longhand::Display, keyword(tokens, DISPLAYS)),
        "color" => single(Longhand::Color, color_value(tokens)),
        "background-color" => single(Longhand::BackgroundColor, color_value(tokens)),
        "background" => {
            if let Some(w) = wide {
                return Some(
                    [
                        Longhand::BackgroundColor,
                        Longhand::BackgroundImage,
                        Longhand::BackgroundPosition,
                        Longhand::BackgroundSize,
                        Longhand::BackgroundRepeat,
                        Longhand::BackgroundOrigin,
                        Longhand::BackgroundClip,
                    ]
                    .into_iter()
                    .map(|p| (p, w.clone()))
                    .collect(),
                );
            }
            let parsed = crate::background::parse_background(tokens);
            Some(vec![
                (
                    Longhand::BackgroundColor,
                    match parsed.color {
                        Some(c) => Value::Color(c),
                        None => Value::CurrentColor,
                    },
                ),
                (Longhand::BackgroundImage, Value::Images(parsed.images)),
                (
                    Longhand::BackgroundPosition,
                    Value::Positions(parsed.positions),
                ),
                (Longhand::BackgroundSize, Value::BgSizes(parsed.sizes)),
                (Longhand::BackgroundRepeat, Value::Repeats(parsed.repeats)),
                (Longhand::BackgroundOrigin, Value::Boxes(parsed.origins)),
                (Longhand::BackgroundClip, Value::Boxes(parsed.clips)),
            ])
        }
        "content" => single(Longhand::Content, parse_content(tokens)),
        // Raccourci `mask` : les couches se lisent comme celles d'un fond. Le
        // mode, la composition et les boîtes ne sont pas retenus.
        "mask" | "-webkit-mask" => {
            if let Some(w) = wide {
                return Some(
                    [
                        Longhand::MaskImage,
                        Longhand::MaskPosition,
                        Longhand::MaskSize,
                        Longhand::MaskRepeat,
                    ]
                    .into_iter()
                    .map(|p| (p, w.clone()))
                    .collect(),
                );
            }
            let parsed = crate::background::parse_background(tokens);
            Some(vec![
                (Longhand::MaskImage, Value::Images(parsed.images)),
                (Longhand::MaskPosition, Value::Positions(parsed.positions)),
                (Longhand::MaskSize, Value::BgSizes(parsed.sizes)),
                (Longhand::MaskRepeat, Value::Repeats(parsed.repeats)),
            ])
        }
        "mask-image" | "-webkit-mask-image" => single(
            Longhand::MaskImage,
            crate::background::parse_images(tokens).map(Value::Images),
        ),
        "mask-position" | "-webkit-mask-position" => single(
            Longhand::MaskPosition,
            crate::background::parse_positions(tokens).map(Value::Positions),
        ),
        "mask-size" | "-webkit-mask-size" => single(
            Longhand::MaskSize,
            crate::background::parse_sizes(tokens).map(Value::BgSizes),
        ),
        "mask-repeat" | "-webkit-mask-repeat" => single(
            Longhand::MaskRepeat,
            crate::background::parse_repeats(tokens).map(Value::Repeats),
        ),
        "background-image" => single(
            Longhand::BackgroundImage,
            crate::background::parse_images(tokens).map(Value::Images),
        ),
        "background-position" => single(
            Longhand::BackgroundPosition,
            crate::background::parse_positions(tokens).map(Value::Positions),
        ),
        "background-size" | "-webkit-background-size" => single(
            Longhand::BackgroundSize,
            crate::background::parse_sizes(tokens).map(Value::BgSizes),
        ),
        "background-repeat" => single(
            Longhand::BackgroundRepeat,
            crate::background::parse_repeats(tokens).map(Value::Repeats),
        ),
        "background-origin" => single(
            Longhand::BackgroundOrigin,
            crate::background::parse_boxes(tokens).map(Value::Boxes),
        ),
        "background-clip" | "-webkit-background-clip" => single(
            Longhand::BackgroundClip,
            crate::background::parse_boxes(tokens).map(Value::Boxes),
        ),
        "box-shadow" | "-webkit-box-shadow" => single(
            Longhand::BoxShadow,
            crate::background::parse_box_shadow(tokens).map(Value::Shadows),
        ),
        "font-size" => single(Longhand::FontSize, size(FONT_SIZES)),
        "font-weight" => single(Longhand::FontWeight, one().and_then(font_weight)),
        "font-style" => single(
            Longhand::FontStyle,
            keyword(tokens, &["normal", "italic", "oblique"]),
        ),
        "font-family" => single(Longhand::FontFamily, font_family(tokens)),
        "font" => match wide {
            Some(w) => Some(
                [
                    Longhand::FontStyle,
                    Longhand::FontWeight,
                    Longhand::FontSize,
                    Longhand::LineHeight,
                    Longhand::FontFamily,
                ]
                .into_iter()
                .map(|p| (p, w.clone()))
                .collect(),
            ),
            None => font_shorthand(tokens),
        },
        "line-height" => single(Longhand::LineHeight, one().and_then(line_height)),
        "text-align" => single(
            Longhand::TextAlign,
            keyword(
                tokens,
                &[
                    "left",
                    "right",
                    "center",
                    "justify",
                    "start",
                    "end",
                    "-webkit-left",
                    "-webkit-right",
                    "-webkit-center",
                ],
            ),
        ),
        "text-transform" => single(
            Longhand::TextTransform,
            keyword(
                tokens,
                &[
                    "none",
                    "uppercase",
                    "lowercase",
                    "capitalize",
                    "full-width",
                    "full-size-kana",
                ],
            ),
        ),
        "letter-spacing" => single(Longhand::LetterSpacing, one().and_then(spacing)),
        "word-spacing" => single(Longhand::WordSpacing, one().and_then(spacing)),
        // Une longueur et, au plus une fois, `each-line`, dans un ordre
        // quelconque. `hanging` n'est pas géré : la déclaration tombe.
        "text-indent" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::TextIndent, w.clone()),
                    (Longhand::TextIndentEachLine, w),
                ]);
            }
            let (mut length, mut each_line) = (None, false);
            for token in tokens.iter().filter(|t| **t != Token::Whitespace) {
                match ident_of(token).as_deref() {
                    Some("each-line") if !each_line => each_line = true,
                    _ if length.is_none() => length = Some(length_value(token, true)?),
                    _ => return None,
                }
            }
            let line = if each_line { "each-line" } else { "normal" };
            Some(vec![
                (Longhand::TextIndent, length?),
                (Longhand::TextIndentEachLine, Value::Ident(line.to_owned())),
            ])
        }
        "word-break" => {
            // `break-word`, ancienne valeur : c'est `overflow-wrap: anywhere`.
            if let [Token::Ident(word)] = tokens
                && word.eq_ignore_ascii_case("break-word")
            {
                return Some(vec![
                    (Longhand::WordBreak, Value::Ident("normal".to_owned())),
                    (Longhand::OverflowWrap, Value::Ident("anywhere".to_owned())),
                ]);
            }
            single(
                Longhand::WordBreak,
                keyword(tokens, &["normal", "break-all", "keep-all"]),
            )
        }
        "overflow-wrap" | "word-wrap" => single(
            Longhand::OverflowWrap,
            keyword(tokens, &["normal", "anywhere", "break-word"]),
        ),
        "white-space" => single(
            Longhand::WhiteSpace,
            keyword(
                tokens,
                &[
                    "normal",
                    "nowrap",
                    "pre",
                    "pre-wrap",
                    "pre-line",
                    "break-spaces",
                ],
            ),
        ),
        "text-decoration" | "text-decoration-line" => {
            if let Some(w) = wide {
                return Some(vec![(Longhand::TextDecorationLine, w)]);
            }
            // Seule la ligne est retenue (couleur, style et épaisseur ignorés).
            let mut lines = Vec::new();
            for t in components(tokens) {
                if let Some(word) = ident_of(t)
                    && matches!(
                        word.as_str(),
                        "none" | "underline" | "line-through" | "overline"
                    )
                {
                    lines.push(word);
                }
            }
            if lines.is_empty() {
                return None;
            }
            Some(vec![(
                Longhand::TextDecorationLine,
                Value::Ident(lines.join(" ")),
            )])
        }
        "margin" | "padding" => {
            let (make, keywords, negative): (fn(Side) -> Longhand, &[&str], bool) =
                if name == "margin" {
                    (Longhand::Margin, &["auto"], true)
                } else {
                    (Longhand::Padding, &[], false)
                };
            if let Some(w) = wide {
                return Some(all_sides(make, &w));
            }
            let values: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| length_or_keywords(t, keywords, negative))
                .collect();
            Some(sides(make, four_sides(&values?)?))
        }
        "border-width" | "border-style" | "border-color" => {
            let make: fn(Side) -> Longhand = match name {
                "border-width" => Longhand::BorderWidth,
                "border-style" => Longhand::BorderStyle,
                _ => Longhand::BorderColor,
            };
            if let Some(w) = wide {
                return Some(all_sides(make, &w));
            }
            let mut values = Vec::new();
            let mut i = 0;
            while i < tokens.len() {
                if tokens[i] == Token::Whitespace {
                    i += 1;
                    continue;
                }
                match name {
                    "border-width" => {
                        values.push(length_or_keywords(&tokens[i], BORDER_WIDTHS, false)?);
                        i += 1;
                    }
                    "border-style" => {
                        values.push(keyword(&tokens[i..=i], BORDER_STYLES)?);
                        i += 1;
                    }
                    _ => {
                        let (c, used) = parse_color(&tokens[i..])?;
                        values.push(match c {
                            ParsedColor::Color(c) => Value::Color(c),
                            ParsedColor::CurrentColor => Value::CurrentColor,
                        });
                        i += used;
                    }
                }
            }
            Some(sides(make, four_sides(&values)?))
        }
        "border" | "outline-ignored" => match wide {
            Some(w) => Some(border_pairs(&SIDES, (w.clone(), w.clone(), w))),
            None => Some(border_pairs(&SIDES, border_shorthand(tokens)?)),
        },
        "border-radius" => {
            if let Some(w) = wide {
                return Some(
                    CORNERS
                        .iter()
                        .map(|corner| (Longhand::BorderRadius(*corner), w.clone()))
                        .collect(),
                );
            }
            // One to four values, in the order of the corners, for the
            // horizontal radii, then for the vertical ones after a slash.
            let mut parts = tokens.split(|t| *t == Token::Delim('/'));
            let radii = |part: &[Token]| -> Option<[Value; 4]> {
                let values: Option<Vec<Value>> = components(part)
                    .into_iter()
                    .map(|t| length_value(t, false))
                    .collect();
                four_sides(&values?)
            };
            let horizontal = radii(parts.next()?)?;
            let vertical = match parts.next() {
                Some(part) => radii(part)?,
                None => horizontal.clone(),
            };
            if parts.next().is_some() {
                return None;
            }
            CORNERS
                .iter()
                .zip(horizontal.into_iter().zip(vertical))
                .map(|(corner, pair)| match pair {
                    (Value::Length(x), Value::Length(y)) => {
                        Some((Longhand::BorderRadius(*corner), Value::LengthPair(x, y)))
                    }
                    _ => None,
                })
                .collect()
        }
        // The logical corners are those of horizontal, left-to-right text.
        "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-right-radius"
        | "border-bottom-left-radius"
        | "border-start-start-radius"
        | "border-start-end-radius"
        | "border-end-end-radius"
        | "border-end-start-radius" => {
            let corner = match name {
                "border-top-left-radius" | "border-start-start-radius" => Corner::TopLeft,
                "border-top-right-radius" | "border-start-end-radius" => Corner::TopRight,
                "border-bottom-right-radius" | "border-end-end-radius" => Corner::BottomRight,
                _ => Corner::BottomLeft,
            };
            let length = |t: &Token| parse_length(t).and_then(non_negative);
            let pair = match components(tokens)[..] {
                [both] => length(both).map(|l| (l, l)),
                [x, y] => length(x).zip(length(y)),
                _ => None,
            };
            single(
                Longhand::BorderRadius(corner),
                pair.map(|(x, y)| Value::LengthPair(x, y)),
            )
        }
        // Logical names map to the physical ones of horizontal, left-to-right
        // text, the only writing mode laid out.
        "width" | "inline-size" => single(Longhand::Width, size(AUTO_SIZES)),
        "height" | "block-size" => single(Longhand::Height, size(AUTO_SIZES)),
        "min-width" | "min-inline-size" => single(Longhand::MinWidth, size(AUTO_SIZES)),
        "min-height" | "min-block-size" => single(Longhand::MinHeight, size(AUTO_SIZES)),
        "max-width" | "max-inline-size" => single(Longhand::MaxWidth, size(NONE_SIZES)),
        "max-height" | "max-block-size" => single(Longhand::MaxHeight, size(NONE_SIZES)),
        "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline"
        | "inset-block" => {
            let (make, keywords, negative): (fn(Side) -> Longhand, &[&str], bool) =
                if name.starts_with("margin") {
                    (Longhand::Margin, &["auto"], true)
                } else if name.starts_with("padding") {
                    (Longhand::Padding, &[], false)
                } else {
                    (Longhand::Inset, &["auto"], true)
                };
            let [start, end] = axis_sides(name);
            if let Some(w) = wide {
                return Some(vec![(make(start), w.clone()), (make(end), w)]);
            }
            let values: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| length_or_keywords(t, keywords, negative))
                .collect();
            match values?.as_slice() {
                [both] => Some(vec![(make(start), both.clone()), (make(end), both.clone())]),
                [first, second] => Some(vec![
                    (make(start), first.clone()),
                    (make(end), second.clone()),
                ]),
                _ => None,
            }
        }
        "border-inline" | "border-block" => {
            let pair = axis_sides(name);
            match wide {
                Some(w) => Some(border_pairs(&pair, (w.clone(), w.clone(), w))),
                None => Some(border_pairs(&pair, border_shorthand(tokens)?)),
            }
        }
        "border-inline-width"
        | "border-block-width"
        | "border-inline-style"
        | "border-block-style"
        | "border-inline-color"
        | "border-block-color" => {
            let [start, end] = axis_sides(name);
            let parts = components(tokens);
            let (first, second) = match (wide.is_some(), parts.as_slice()) {
                (true, _) => (None, None),
                (false, [both]) => (Some(*both), Some(*both)),
                (false, [first, second]) => (Some(*first), Some(*second)),
                _ => return None,
            };
            let mut pairs = Vec::new();
            for (side, token) in [(start, first), (end, second)] {
                let token = token.map(std::slice::from_ref);
                let (property, parsed) = if name.ends_with("-width") {
                    (
                        Longhand::BorderWidth(side),
                        token.and_then(|t| length_or_keywords(&t[0], BORDER_WIDTHS, false)),
                    )
                } else if name.ends_with("-style") {
                    (
                        Longhand::BorderStyle(side),
                        token.and_then(|t| keyword(t, BORDER_STYLES)),
                    )
                } else {
                    (Longhand::BorderColor(side), token.and_then(color_value))
                };
                pairs.push((property, wide.clone().or(parsed)?));
            }
            Some(pairs)
        }
        "aspect-ratio" => single(Longhand::AspectRatio, aspect_ratio(tokens)),
        "animation-name" | "-webkit-animation-name" => single(
            Longhand::AnimationName,
            animation::parse_names(tokens, &[]).map(Value::Names),
        ),
        "animation-duration" | "-webkit-animation-duration" => single(
            Longhand::AnimationDuration,
            animation::parse_times(tokens, false).map(Value::Times),
        ),
        "animation-delay" | "-webkit-animation-delay" => single(
            Longhand::AnimationDelay,
            animation::parse_times(tokens, true).map(Value::Times),
        ),
        "animation-timing-function" | "-webkit-animation-timing-function" => single(
            Longhand::AnimationTimingFunction,
            animation::parse_easings(tokens).map(Value::Easings),
        ),
        "animation-iteration-count" | "-webkit-animation-iteration-count" => single(
            Longhand::AnimationIterationCount,
            animation::parse_iterations(tokens).map(Value::Numbers),
        ),
        "animation-direction" | "-webkit-animation-direction" => single(
            Longhand::AnimationDirection,
            animation::parse_names(tokens, animation::DIRECTIONS).map(Value::Names),
        ),
        "animation-fill-mode" | "-webkit-animation-fill-mode" => single(
            Longhand::AnimationFillMode,
            animation::parse_names(tokens, animation::FILL_MODES).map(Value::Names),
        ),
        "animation-play-state" | "-webkit-animation-play-state" => single(
            Longhand::AnimationPlayState,
            animation::parse_names(tokens, animation::PLAY_STATES).map(Value::Names),
        ),
        "animation" | "-webkit-animation" => {
            const ALL: [Longhand; 8] = [
                Longhand::AnimationName,
                Longhand::AnimationDuration,
                Longhand::AnimationDelay,
                Longhand::AnimationTimingFunction,
                Longhand::AnimationIterationCount,
                Longhand::AnimationDirection,
                Longhand::AnimationFillMode,
                Longhand::AnimationPlayState,
            ];
            if let Some(w) = wide {
                return Some(ALL.iter().map(|l| (*l, w.clone())).collect());
            }
            let entries = animation::parse_animation_shorthand(tokens)?;
            let names = |pick: fn(&animation::AnimationEntry) -> String| {
                Value::Names(entries.iter().map(pick).collect())
            };
            Some(vec![
                (Longhand::AnimationName, names(|e| e.name.clone())),
                (
                    Longhand::AnimationDuration,
                    Value::Times(entries.iter().map(|e| e.duration).collect()),
                ),
                (
                    Longhand::AnimationDelay,
                    Value::Times(entries.iter().map(|e| e.delay).collect()),
                ),
                (
                    Longhand::AnimationTimingFunction,
                    Value::Easings(entries.iter().map(|e| e.easing).collect()),
                ),
                (
                    Longhand::AnimationIterationCount,
                    Value::Numbers(entries.iter().map(|e| e.iterations).collect()),
                ),
                (Longhand::AnimationDirection, names(|e| e.direction.clone())),
                (Longhand::AnimationFillMode, names(|e| e.fill_mode.clone())),
                (
                    Longhand::AnimationPlayState,
                    names(|e| e.play_state.clone()),
                ),
            ])
        }
        "transition-property" | "-webkit-transition-property" => single(
            Longhand::TransitionProperty,
            animation::parse_names(tokens, &[])
                .filter(|names| names.len() == 1 || names.iter().all(|n| n != "none"))
                .map(|names| Value::Names(names.iter().map(|n| n.to_ascii_lowercase()).collect())),
        ),
        "transition-duration" | "-webkit-transition-duration" => single(
            Longhand::TransitionDuration,
            animation::parse_times(tokens, false).map(Value::Times),
        ),
        "transition-delay" | "-webkit-transition-delay" => single(
            Longhand::TransitionDelay,
            animation::parse_times(tokens, true).map(Value::Times),
        ),
        "transition-timing-function" | "-webkit-transition-timing-function" => single(
            Longhand::TransitionTimingFunction,
            animation::parse_easings(tokens).map(Value::Easings),
        ),
        "transition" | "-webkit-transition" => {
            const ALL: [Longhand; 5] = [
                Longhand::TransitionProperty,
                Longhand::TransitionDuration,
                Longhand::TransitionDelay,
                Longhand::TransitionTimingFunction,
                Longhand::TransitionBehavior,
            ];
            if let Some(w) = wide {
                return Some(ALL.iter().map(|l| (*l, w.clone())).collect());
            }
            let entries = animation::parse_transition_shorthand(tokens)?;
            Some(vec![
                (
                    Longhand::TransitionProperty,
                    Value::Names(entries.iter().map(|e| e.property.clone()).collect()),
                ),
                (
                    Longhand::TransitionDuration,
                    Value::Times(entries.iter().map(|e| e.duration).collect()),
                ),
                (
                    Longhand::TransitionDelay,
                    Value::Times(entries.iter().map(|e| e.delay).collect()),
                ),
                (
                    Longhand::TransitionTimingFunction,
                    Value::Easings(entries.iter().map(|e| e.easing).collect()),
                ),
                (
                    Longhand::TransitionBehavior,
                    Value::Names(entries.iter().map(|e| e.behavior.clone()).collect()),
                ),
            ])
        }
        "transition-behavior" => single(
            Longhand::TransitionBehavior,
            animation::parse_names(tokens, animation::BEHAVIORS).map(Value::Names),
        ),
        "transform" | "-webkit-transform" => single(
            Longhand::Transform,
            crate::transform::parse_transform(tokens).map(Value::Transform),
        ),
        "filter" | "-webkit-filter" => single(
            Longhand::Filter,
            crate::filter::parse_filter(tokens).map(Value::Filter),
        ),
        "transform-box" => single(
            Longhand::TransformBox,
            keyword(
                tokens,
                &[
                    "view-box",
                    "fill-box",
                    "stroke-box",
                    "content-box",
                    "border-box",
                ],
            ),
        ),
        "fill" => single(
            Longhand::Fill,
            crate::svg::parse_paint(tokens).map(Value::Paint),
        ),
        "stroke" => single(
            Longhand::Stroke,
            crate::svg::parse_paint(tokens).map(Value::Paint),
        ),
        "stroke-width" => single(Longhand::StrokeWidth, one().and_then(user_length)),
        "stroke-dashoffset" => single(Longhand::StrokeDashoffset, one().and_then(user_length)),
        "fill-opacity" => single(Longhand::FillOpacity, one().and_then(alpha_value)),
        "stroke-opacity" => single(Longhand::StrokeOpacity, one().and_then(alpha_value)),
        "stop-color" => single(Longhand::StopColor, color_value(tokens)),
        "stop-opacity" => single(Longhand::StopOpacity, one().and_then(alpha_value)),
        "fill-rule" => single(Longhand::FillRule, keyword(tokens, &["nonzero", "evenodd"])),
        "stroke-linecap" => single(
            Longhand::StrokeLinecap,
            keyword(tokens, &["butt", "round", "square"]),
        ),
        "stroke-linejoin" => single(
            Longhand::StrokeLinejoin,
            keyword(tokens, &["miter", "round", "bevel", "miter-clip", "arcs"]),
        ),
        "stroke-miterlimit" => single(
            Longhand::StrokeMiterlimit,
            one().and_then(|t| match t {
                Token::Number(v) if *v >= 1.0 => Some(Value::Number(*v)),
                _ => None,
            }),
        ),
        "stroke-dasharray" => single(Longhand::StrokeDasharray, dash_array(tokens)),
        "translate" => single(
            Longhand::Translate,
            crate::transform::parse_translate(tokens).map(Value::Transform),
        ),
        "rotate" => single(
            Longhand::Rotate,
            crate::transform::parse_rotate(tokens).map(Value::Transform),
        ),
        "scale" => single(
            Longhand::Scale,
            crate::transform::parse_scale(tokens).map(Value::Transform),
        ),
        "transform-origin" | "-webkit-transform-origin" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::TransformOriginX, w.clone()),
                    (Longhand::TransformOriginY, w),
                ]);
            }
            let (x, y) = transform_origin(tokens)?;
            Some(vec![
                (Longhand::TransformOriginX, Value::Length(x)),
                (Longhand::TransformOriginY, Value::Length(y)),
            ])
        }
        "perspective" | "-webkit-perspective" => single(
            Longhand::Perspective,
            keyword(tokens, &["none"]).or_else(|| match components(tokens).as_slice() {
                [one] => match parse_length(one)? {
                    Length::Percent(_) => None,
                    Length::Px(distance) if distance < 0.0 => None,
                    distance => Some(Value::Length(distance)),
                },
                _ => None,
            }),
        ),
        "perspective-origin" | "-webkit-perspective-origin" => {
            let (x, y) = if let Some(w) = wide {
                (w.clone(), w)
            } else {
                let parts = components(tokens);
                let (x, y) = transform_origin(tokens).filter(|_| parts.len() <= 2)?;
                (Value::Length(x), Value::Length(y))
            };
            Some(vec![
                (Longhand::PerspectiveOriginX, x),
                (Longhand::PerspectiveOriginY, y),
            ])
        }
        "box-sizing" => single(
            Longhand::BoxSizing,
            keyword(tokens, &["content-box", "border-box"]),
        ),
        "position" => single(
            Longhand::Position,
            keyword(
                tokens,
                &["static", "relative", "absolute", "fixed", "sticky"],
            ),
        ),
        "top" | "right" | "bottom" | "left" | "inset-block-start" | "inset-inline-end"
        | "inset-block-end" | "inset-inline-start" => single(
            Longhand::Inset(side_of(name.strip_prefix("inset-").unwrap_or(name))?),
            one().and_then(|t| length_or_keywords(t, &["auto"], true)),
        ),
        "inset" => {
            if let Some(w) = wide {
                return Some(all_sides(Longhand::Inset, &w));
            }
            let values: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| length_or_keywords(t, &["auto"], true))
                .collect();
            Some(sides(Longhand::Inset, four_sides(&values?)?))
        }
        "float" => single(
            Longhand::Float,
            keyword(
                tokens,
                &["none", "left", "right", "inline-start", "inline-end"],
            ),
        ),
        "clear" => single(
            Longhand::Clear,
            keyword(
                tokens,
                &[
                    "none",
                    "left",
                    "right",
                    "both",
                    "inline-start",
                    "inline-end",
                ],
            ),
        ),
        "text-overflow" => single(
            Longhand::TextOverflow,
            keyword(tokens, &["clip", "ellipsis"]),
        ),
        "-webkit-line-clamp" => single(
            Longhand::LineClamp,
            keyword(tokens, &["none"]).or_else(|| {
                one()
                    .and_then(integer)
                    .filter(|value| matches!(value, Value::Number(n) if *n >= 1.0))
            }),
        ),
        "-webkit-box-orient" => single(
            Longhand::BoxOrient,
            keyword(
                tokens,
                &["horizontal", "vertical", "inline-axis", "block-axis"],
            ),
        ),
        "z-index" => single(Longhand::ZIndex, one().and_then(integer_or_auto)),
        "order" => single(Longhand::Order, one().and_then(integer)),
        "overflow" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::OverflowX, w.clone()),
                    (Longhand::OverflowY, w),
                ]);
            }
            let words: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| keyword(std::slice::from_ref(t), OVERFLOWS))
                .collect();
            match words?.as_slice() {
                [both] => Some(vec![
                    (Longhand::OverflowX, both.clone()),
                    (Longhand::OverflowY, both.clone()),
                ]),
                [x, y] => Some(vec![
                    (Longhand::OverflowX, x.clone()),
                    (Longhand::OverflowY, y.clone()),
                ]),
                _ => None,
            }
        }
        "all" => {
            // One declaration, that the cascade spells out at the end: this
            // is much cheaper than one for each property on each element.
            Some(vec![(Longhand::All, wide?)])
        }
        "overscroll-behavior" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::OverscrollX, w.clone()),
                    (Longhand::OverscrollY, w),
                ]);
            }
            let words: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| keyword(std::slice::from_ref(t), OVERSCROLLS))
                .collect();
            match words?.as_slice() {
                [both] => Some(vec![
                    (Longhand::OverscrollX, both.clone()),
                    (Longhand::OverscrollY, both.clone()),
                ]),
                [x, y] => Some(vec![
                    (Longhand::OverscrollX, x.clone()),
                    (Longhand::OverscrollY, y.clone()),
                ]),
                _ => None,
            }
        }
        "transform-style" => single(
            Longhand::TransformStyle,
            keyword(tokens, &["flat", "preserve-3d"]),
        ),
        "backface-visibility" | "-webkit-backface-visibility" => single(
            Longhand::BackfaceVisibility,
            keyword(tokens, &["visible", "hidden"]),
        ),
        "object-fit" => single(
            Longhand::ObjectFit,
            keyword(tokens, &["fill", "contain", "cover", "none", "scale-down"]),
        ),
        "object-position" => single(
            Longhand::ObjectPosition,
            crate::background::parse_position(&components(tokens))
                .map(|position| Value::Positions(vec![position])),
        ),
        "container-type" => single(Longhand::ContainerType, container_type(tokens)),
        "container-name" => single(Longhand::ContainerName, container_names(tokens)),
        "container" => {
            let (name, kind) = if let Some(wide) = wide {
                (wide.clone(), wide)
            } else {
                match split_top_level(tokens, &Token::Delim('/')).as_slice() {
                    [name] => (container_names(name)?, Value::Ident("normal".into())),
                    [name, kind] => (container_names(name)?, container_type(trim(kind))?),
                    _ => return None,
                }
            };
            Some(vec![
                (Longhand::ContainerName, name),
                (Longhand::ContainerType, kind),
            ])
        }
        "overscroll-behavior-x" => single(Longhand::OverscrollX, keyword(tokens, OVERSCROLLS)),
        "overscroll-behavior-y" => single(Longhand::OverscrollY, keyword(tokens, OVERSCROLLS)),
        "overflow-x" => single(Longhand::OverflowX, keyword(tokens, OVERFLOWS)),
        "overflow-y" => single(Longhand::OverflowY, keyword(tokens, OVERFLOWS)),
        "pointer-events" => single(
            Longhand::PointerEvents,
            keyword(
                tokens,
                &[
                    "auto",
                    "none",
                    "bounding-box",
                    "visiblepainted",
                    "visiblefill",
                    "visiblestroke",
                    "visible",
                    "painted",
                    "fill",
                    "stroke",
                    "all",
                ],
            ),
        ),
        "visibility" => single(
            Longhand::Visibility,
            keyword(tokens, &["visible", "hidden", "collapse"]),
        ),
        "opacity" => single(
            Longhand::Opacity,
            one().and_then(|t| match t {
                Token::Number(v) => Some(Value::Number(v.clamp(0.0, 1.0))),
                Token::Percentage(v) => Some(Value::Number((v / 100.0).clamp(0.0, 1.0))),
                _ => None,
            }),
        ),
        "flex-direction" => single(Longhand::FlexDirection, keyword(tokens, FLEX_DIRECTIONS)),
        "flex-wrap" => single(Longhand::FlexWrap, keyword(tokens, FLEX_WRAPS)),
        "flex-flow" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::FlexDirection, w.clone()),
                    (Longhand::FlexWrap, w),
                ]);
            }
            let mut pairs = Vec::new();
            for token in components(tokens) {
                let one = std::slice::from_ref(token);
                if let Some(direction) = keyword(one, FLEX_DIRECTIONS) {
                    pairs.push((Longhand::FlexDirection, direction));
                } else {
                    pairs.push((Longhand::FlexWrap, keyword(one, FLEX_WRAPS)?));
                }
            }
            (!pairs.is_empty() && pairs.len() <= 2).then_some(pairs)
        }
        "flex-grow" => single(Longhand::FlexGrow, one().and_then(non_negative_number)),
        "flex-shrink" => single(Longhand::FlexShrink, one().and_then(non_negative_number)),
        "flex-basis" => single(
            Longhand::FlexBasis,
            one().and_then(|t| length_or_keywords(t, &["auto", "content"], false)),
        ),
        "flex" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::FlexGrow, w.clone()),
                    (Longhand::FlexShrink, w.clone()),
                    (Longhand::FlexBasis, w),
                ]);
            }
            let parts = components(tokens);
            let auto = || Value::Ident("auto".to_owned());
            // Base omise : 0 %, qui vaut `content` quand la taille principale
            // du conteneur n'est pas imposée.
            let zero = || Value::Length(Length::Percent(0.0));
            let (grow, shrink, basis) = match parts.as_slice() {
                [Token::Ident(word)] if word.eq_ignore_ascii_case("none") => {
                    (Value::Number(0.0), Value::Number(0.0), auto())
                }
                [Token::Ident(word)] if word.eq_ignore_ascii_case("auto") => {
                    (Value::Number(1.0), Value::Number(1.0), auto())
                }
                [one] => match non_negative_number(one) {
                    // `flex: 2` vaut `2 1 0`.
                    Some(grow) => (grow, Value::Number(1.0), zero()),
                    None => (
                        Value::Number(1.0),
                        Value::Number(1.0),
                        length_or_keywords(one, &["auto", "content"], false)?,
                    ),
                },
                [first, second] => {
                    let grow = non_negative_number(first)?;
                    match non_negative_number(second) {
                        Some(shrink) => (grow, shrink, zero()),
                        None => (
                            grow,
                            Value::Number(1.0),
                            length_or_keywords(second, &["auto", "content"], false)?,
                        ),
                    }
                }
                [first, second, third] => (
                    non_negative_number(first)?,
                    non_negative_number(second)?,
                    // Une base nulle peut s'écrire `0`, sans unité.
                    match third {
                        Token::Number(v) if *v == 0.0 => Value::Length(Length::Px(0.0)),
                        other => length_or_keywords(other, &["auto", "content"], false)?,
                    },
                ),
                _ => return None,
            };
            Some(vec![
                (Longhand::FlexGrow, grow),
                (Longhand::FlexShrink, shrink),
                (Longhand::FlexBasis, basis),
            ])
        }
        "justify-content" => single(
            Longhand::JustifyContent,
            alignment(tokens, CONTENT_ALIGNMENTS).filter(|value| !is_baseline(value)),
        ),
        "align-content" => single(
            Longhand::AlignContent,
            alignment(tokens, CONTENT_ALIGNMENTS).filter(|value| !is_horizontal(value)),
        ),
        "align-items" => single(Longhand::AlignItems, alignment(tokens, ITEM_ALIGNMENTS)),
        "align-self" => single(Longhand::AlignSelf, alignment(tokens, ITEM_ALIGNMENTS)),
        "grid-template-columns" => single(
            Longhand::GridTemplateColumns,
            crate::grid::parse_track_list(tokens).map(Value::Tracks),
        ),
        "grid-template-rows" => single(
            Longhand::GridTemplateRows,
            crate::grid::parse_track_list(tokens).map(Value::Tracks),
        ),
        "grid-auto-columns" => single(
            Longhand::GridAutoColumns,
            crate::grid::parse_track_sizes(tokens).map(Value::TrackSizes),
        ),
        "grid-auto-rows" => single(
            Longhand::GridAutoRows,
            crate::grid::parse_track_sizes(tokens).map(Value::TrackSizes),
        ),
        "grid-auto-flow" => {
            let words: Vec<String> = components(tokens)
                .into_iter()
                .filter_map(ident_of)
                .collect();
            let valid = !words.is_empty()
                && words.len() == components(tokens).len()
                && words.len() <= 2
                && words
                    .iter()
                    .all(|w| matches!(w.as_str(), "row" | "column" | "dense"))
                && words.iter().filter(|w| *w != "dense").count() <= 1;
            let parsed = valid.then(|| {
                let column = words.iter().any(|w| w == "column");
                let dense = words.iter().any(|w| w == "dense");
                Value::Ident(
                    match (column, dense) {
                        (false, false) => "row",
                        (false, true) => "row dense",
                        (true, false) => "column",
                        (true, true) => "column dense",
                    }
                    .to_owned(),
                )
            });
            single(Longhand::GridAutoFlow, parsed)
        }
        "grid-row-start" => single(Longhand::GridRowStart, grid_line(tokens)),
        "grid-row-end" => single(Longhand::GridRowEnd, grid_line(tokens)),
        "grid-column-start" => single(Longhand::GridColumnStart, grid_line(tokens)),
        "grid-column-end" => single(Longhand::GridColumnEnd, grid_line(tokens)),
        "grid-row" | "grid-column" => {
            let (start, end) = if name == "grid-row" {
                (Longhand::GridRowStart, Longhand::GridRowEnd)
            } else {
                (Longhand::GridColumnStart, Longhand::GridColumnEnd)
            };
            if let Some(w) = wide {
                return Some(vec![(start, w.clone()), (end, w)]);
            }
            let parts: Vec<&[Token]> = tokens.split(|t| *t == Token::Delim('/')).collect();
            let first = grid_line(parts.first()?)?;
            let second = match parts.as_slice() {
                [_] => implied_line(&first),
                [_, second] => grid_line(second)?,
                _ => return None,
            };
            Some(vec![(start, first), (end, second)])
        }
        "grid-area" => {
            let properties = [
                Longhand::GridRowStart,
                Longhand::GridColumnStart,
                Longhand::GridRowEnd,
                Longhand::GridColumnEnd,
            ];
            if let Some(w) = wide {
                return Some(properties.iter().map(|p| (*p, w.clone())).collect());
            }
            let parts: Vec<&[Token]> = tokens.split(|t| *t == Token::Delim('/')).collect();
            if parts.is_empty() || parts.len() > 4 {
                return None;
            }
            let given: Option<Vec<Value>> = parts.iter().map(|part| grid_line(part)).collect();
            let given = given?;
            // Valeurs omises : le nom de la valeur dont elles dépendent, sinon `auto`.
            let row_start = given.first()?.clone();
            let column_start = given
                .get(1)
                .cloned()
                .unwrap_or_else(|| implied_line(&row_start));
            let row_end = given
                .get(2)
                .cloned()
                .unwrap_or_else(|| implied_line(&row_start));
            let column_end = given
                .get(3)
                .cloned()
                .unwrap_or_else(|| implied_line(&column_start));
            Some(
                properties
                    .into_iter()
                    .zip([row_start, column_start, row_end, column_end])
                    .collect(),
            )
        }
        "grid-template-areas" => single(
            Longhand::GridTemplateAreas,
            crate::grid::parse_areas(tokens).map(Value::Areas),
        ),
        "grid-template" | "grid" => {
            // Forme simple : `none`, ou `rangées / colonnes`.
            let none = || Value::Tracks(crate::grid::TrackList::default());
            let no_areas = || Value::Areas(crate::grid::GridAreas::default());
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::GridTemplateRows, w.clone()),
                    (Longhand::GridTemplateColumns, w.clone()),
                    (Longhand::GridTemplateAreas, w),
                ]);
            }
            let parts: Vec<&[Token]> = tokens.split(|t| *t == Token::Delim('/')).collect();
            let (rows, columns) = match parts.as_slice() {
                [only] if keyword(crate::syntax::trim(only), &["none"]).is_some() => {
                    (none(), none())
                }
                [rows, columns] => (
                    Value::Tracks(crate::grid::parse_track_list(rows)?),
                    Value::Tracks(crate::grid::parse_track_list(columns)?),
                ),
                _ => return None,
            };
            Some(vec![
                (Longhand::GridTemplateRows, rows),
                (Longhand::GridTemplateColumns, columns),
                (Longhand::GridTemplateAreas, no_areas()),
            ])
        }
        "border-spacing" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::BorderSpacingH, w.clone()),
                    (Longhand::BorderSpacingV, w),
                ]);
            }
            let values: Option<Vec<Value>> = components(tokens)
                .into_iter()
                .map(|t| length_value(t, false))
                .collect();
            match values?.as_slice() {
                [both] => Some(vec![
                    (Longhand::BorderSpacingH, both.clone()),
                    (Longhand::BorderSpacingV, both.clone()),
                ]),
                [horizontal, vertical] => Some(vec![
                    (Longhand::BorderSpacingH, horizontal.clone()),
                    (Longhand::BorderSpacingV, vertical.clone()),
                ]),
                _ => None,
            }
        }
        "border-collapse" => single(
            Longhand::BorderCollapse,
            keyword(tokens, &["separate", "collapse"]),
        ),
        "table-layout" => single(Longhand::TableLayout, keyword(tokens, &["auto", "fixed"])),
        "caption-side" => single(Longhand::CaptionSide, keyword(tokens, &["top", "bottom"])),
        "vertical-align" => single(
            Longhand::VerticalAlign,
            one().and_then(|t| {
                length_or_keywords(
                    t,
                    &[
                        "baseline",
                        "top",
                        "middle",
                        "bottom",
                        "text-top",
                        "text-bottom",
                        "sub",
                        "super",
                    ],
                    true,
                )
            }),
        ),
        "justify-items" => single(Longhand::JustifyItems, alignment(tokens, SELF_ALIGNMENTS)),
        "justify-self" => single(Longhand::JustifySelf, alignment(tokens, SELF_ALIGNMENTS)),
        "place-items" | "place-self" | "place-content" => {
            let (block, inline, allowed) = match name {
                "place-items" => (
                    Longhand::AlignItems,
                    Longhand::JustifyItems,
                    SELF_ALIGNMENTS,
                ),
                "place-self" => (Longhand::AlignSelf, Longhand::JustifySelf, SELF_ALIGNMENTS),
                _ => (
                    Longhand::AlignContent,
                    Longhand::JustifyContent,
                    CONTENT_ALIGNMENTS,
                ),
            };
            if let Some(w) = wide {
                return Some(vec![(block, w.clone()), (inline, w)]);
            }
            match alignments(tokens, allowed)?.as_slice() {
                [first, ..] if is_horizontal(first) => None,
                // `justify-content` has no baseline: it takes `start`.
                [both] if inline == Longhand::JustifyContent && is_baseline(both) => Some(vec![
                    (block, both.clone()),
                    (inline, Value::Ident("start".to_owned())),
                ]),
                [_, second] if inline == Longhand::JustifyContent && is_baseline(second) => None,
                [both] => Some(vec![(block, both.clone()), (inline, both.clone())]),
                [first, second] => Some(vec![(block, first.clone()), (inline, second.clone())]),
                _ => None,
            }
        }
        "row-gap" | "grid-row-gap" => single(Longhand::RowGap, one().and_then(gap_value)),
        "column-gap" | "grid-column-gap" => single(Longhand::ColumnGap, one().and_then(gap_value)),
        "gap" | "grid-gap" => {
            if let Some(w) = wide {
                return Some(vec![
                    (Longhand::RowGap, w.clone()),
                    (Longhand::ColumnGap, w),
                ]);
            }
            let values: Option<Vec<Value>> =
                components(tokens).into_iter().map(gap_value).collect();
            match values?.as_slice() {
                [both] => Some(vec![
                    (Longhand::RowGap, both.clone()),
                    (Longhand::ColumnGap, both.clone()),
                ]),
                [row, column] => Some(vec![
                    (Longhand::RowGap, row.clone()),
                    (Longhand::ColumnGap, column.clone()),
                ]),
                _ => None,
            }
        }
        "list-style-type" => single(Longhand::ListStyleType, one().and_then(list_marker)),
        "list-style-position" => single(
            Longhand::ListStylePosition,
            keyword(tokens, &["inside", "outside"]),
        ),
        // LIMIT: images and the names of `@counter-style` are left out: the
        // items then have the initial bullet.
        "list-style" => {
            let both = [Longhand::ListStyleType, Longhand::ListStylePosition];
            if let Some(w) = wide {
                return Some(both.into_iter().map(|p| (p, w.clone())).collect());
            }
            let parts = components(tokens);
            let kind = parts.iter().find_map(|t| list_marker(t));
            let place = parts
                .iter()
                .find_map(|t| keyword(std::slice::from_ref(*t), &["inside", "outside"]));
            if kind.is_none() && place.is_none() {
                return None;
            }
            let initial = |word: &str| Value::Ident(word.to_owned());
            Some(vec![
                (
                    Longhand::ListStyleType,
                    kind.unwrap_or_else(|| initial("disc")),
                ),
                (
                    Longhand::ListStylePosition,
                    place.unwrap_or_else(|| initial("outside")),
                ),
            ])
        }
        _ => {
            // margin-top, padding-inline-start, border-left, border-top-width, …
            if let Some(side) = name.strip_prefix("margin-").and_then(side_of) {
                return single(
                    Longhand::Margin(side),
                    one().and_then(|t| length_or_keywords(t, &["auto"], true)),
                );
            }
            if let Some(side) = name.strip_prefix("padding-").and_then(side_of) {
                return single(
                    Longhand::Padding(side),
                    one().and_then(|t| length_value(t, false)),
                );
            }
            let rest = name.strip_prefix("border-")?;
            if let Some(side) = side_of(rest) {
                return match wide {
                    Some(w) => Some(border_pairs(&[side], (w.clone(), w.clone(), w))),
                    None => Some(border_pairs(&[side], border_shorthand(tokens)?)),
                };
            }
            if let Some(side) = rest.strip_suffix("-width").and_then(side_of) {
                return single(
                    Longhand::BorderWidth(side),
                    one().and_then(|t| length_or_keywords(t, BORDER_WIDTHS, false)),
                );
            }
            if let Some(side) = rest.strip_suffix("-style").and_then(side_of) {
                return single(Longhand::BorderStyle(side), keyword(tokens, BORDER_STYLES));
            }
            if let Some(side) = rest.strip_suffix("-color").and_then(side_of) {
                return single(Longhand::BorderColor(side), color_value(tokens));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;
    use crate::values::Color;

    fn decls(s: &str) -> Vec<Declaration> {
        parse_declarations(&tokenize(s))
    }

    #[test]
    fn all_stands_for_every_property() {
        let every = all_longhands();
        for name in [
            "animation",
            "background",
            "border",
            "border-radius",
            "font",
            "flex",
            "grid",
            "inset",
            "margin",
            "mask",
            "outline",
            "overflow",
            "padding",
            "perspective-origin",
            "text-decoration",
            "transform-origin",
            "transition",
        ] {
            for declaration in parse_declarations(&tokenize(&format!("{name}: inherit"))) {
                assert!(every.contains(&declaration.property), "{name}");
            }
        }
    }

    #[test]
    fn longhands_and_important() {
        let d = decls("color: red !important; display:block; width: 50%; bogus: 1; color: 12px");
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].property, Longhand::Color);
        assert_eq!(d[0].value, Value::Color(Color::rgb(255, 0, 0)));
        assert!(d[0].important);
        assert_eq!(d[1].value, Value::Ident("block".into()));
        assert_eq!(d[2].value, Value::Length(Length::Percent(50.0)));
    }

    #[test]
    fn logical_shorthands_set_both_sides_of_their_axis() {
        let got = |s: &str| -> Vec<_> {
            decls(s)
                .iter()
                .map(|d| (d.property, d.value.clone()))
                .collect()
        };
        let px = |n: f32| Value::Length(Length::Px(n));
        assert_eq!(
            got("padding-inline: 16px"),
            vec![
                (Longhand::Padding(Side::Left), px(16.0)),
                (Longhand::Padding(Side::Right), px(16.0)),
            ]
        );
        assert_eq!(
            got("margin-block: 1px auto"),
            vec![
                (Longhand::Margin(Side::Top), px(1.0)),
                (Longhand::Margin(Side::Bottom), Value::Ident("auto".into())),
            ]
        );
        assert_eq!(
            got("inset-inline: 0 4px; inset-block-start: 2px"),
            vec![
                (Longhand::Inset(Side::Left), px(0.0)),
                (Longhand::Inset(Side::Right), px(4.0)),
                (Longhand::Inset(Side::Top), px(2.0)),
            ]
        );
        assert_eq!(
            got("border-block-width: 3px; inline-size: 10px; max-block-size: 5px"),
            vec![
                (Longhand::BorderWidth(Side::Top), px(3.0)),
                (Longhand::BorderWidth(Side::Bottom), px(3.0)),
                (Longhand::Width, px(10.0)),
                (Longhand::MaxHeight, px(5.0)),
            ]
        );
        assert_eq!(got("border-inline: 1px solid red").len(), 6);
        assert!(got("padding-inline: 1px 2px 3px").is_empty());
        assert!(got("padding-block: -1px").is_empty());
    }

    #[test]
    fn margin_shorthand() {
        let d = decls("margin: 1px auto 3px");
        let got: Vec<_> = d.iter().map(|d| (d.property, d.value.clone())).collect();
        assert_eq!(
            got,
            vec![
                (Longhand::Margin(Side::Top), Value::Length(Length::Px(1.0))),
                (Longhand::Margin(Side::Right), Value::Ident("auto".into())),
                (
                    Longhand::Margin(Side::Bottom),
                    Value::Length(Length::Px(3.0))
                ),
                (Longhand::Margin(Side::Left), Value::Ident("auto".into())),
            ]
        );
        assert!(decls("padding: -1px").is_empty());
        assert!(decls("margin: 1px 2px 3px 4px 5px").is_empty());
    }

    #[test]
    fn border_and_font_shorthands() {
        let d = decls("border: 1px solid #2A313B");
        assert_eq!(d.len(), 12);
        assert_eq!(d[2].property, Longhand::BorderColor(Side::Top));
        assert_eq!(d[2].value, Value::Color(Color::rgb(0x2a, 0x31, 0x3b)));

        let d = decls("font: italic 600 14px/20px Inter, 'Segoe UI', sans-serif");
        let last = d.last().expect("famille");
        assert_eq!(
            last.value,
            Value::FontFamily(vec!["Inter".into(), "Segoe UI".into(), "sans-serif".into()])
        );
        assert!(d.iter().any(
            |d| d.property == Longhand::FontSize && d.value == Value::Length(Length::Px(14.0))
        ));
        assert!(
            d.iter()
                .any(|d| d.property == Longhand::FontWeight && d.value == Value::Number(600.0))
        );
    }

    #[test]
    fn background_keeps_only_color() {
        let d = decls("background: url(x.png) no-repeat #0E1116");
        assert_eq!(d[0].value, Value::Color(Color::rgb(0x0e, 0x11, 0x16)));
        let d = decls("background: linear-gradient(red, blue)");
        assert_eq!(d[0].value, Value::Color(Color::TRANSPARENT));
    }

    #[test]
    fn the_vertical_axis_has_no_left_nor_right() {
        for (name, value, known) in [
            ("align-content", "left", false),
            ("align-content", "safe end", true),
            ("justify-content", "unsafe right", true),
            ("place-content", "unsafe right", false),
            ("place-content", "center right", true),
            ("place-items", "left", false),
            ("place-self", "legacy center", false),
        ] {
            assert_eq!(crate::supports(name, value), known, "{name}: {value}");
        }
    }
}
