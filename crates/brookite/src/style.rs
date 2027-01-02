//! Styles calculés et cascade (CSS Cascading and Inheritance Level 4).
//!
//! Équivalent de `StyleResolver` / `ComputedStyle` dans Blink, en version
//! directe : pour chaque élément, on rassemble les déclarations applicables,
//! on les trie (origine, importance, spécificité, ordre) et on les applique.
//!
//! [`compute_styles_cached`] garde les styles d'un calcul à l'autre et ne
//! refait que ceux qu'un changement du document peut toucher.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use rutilium_dom::{Change, Document, ElementData, NodeId};

use crate::animation::{AnimationStyle, Animator, Direction, FillMode, TransitionStyle};
use crate::background::{BackgroundStyle, BgImage, BgPosition, BoxShadow};
use crate::container::{Asked, Asker, ContainerSizes, ContainerType, Questions};
use crate::custom::Table;
use crate::grid::{GridAreas, GridLine, TrackList, TrackSize};
use crate::invalidation::{Dependencies, Stale, stale_elements};
use crate::properties::{ContentItem, Declaration, Longhand, Side, Value, parse_declarations};
use crate::selector::{Around, Names, PseudoElement, Selector, Wanted};
use crate::stylesheet::{Layer, Stylesheet, Viewport, parse_stylesheet};
use crate::svg::{SvgLineCap, SvgLineJoin, SvgStyle};
use crate::syntax::{Token, tokenize};
use crate::transform::{Affine, Solid, TransformFunction};
use crate::values::{Color, Length};

/// Valeurs par côté.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Edges<T> {
    /// Haut.
    pub top: T,
    /// Droite.
    pub right: T,
    /// Bas.
    pub bottom: T,
    /// Gauche.
    pub left: T,
}

/// Horizontal and vertical radius of each corner, in the order of
/// [`Corner`](crate::properties::Corner).
pub type Corners = [(Size, Size); 4];

impl<T: Copy> Edges<T> {
    /// Même valeur sur les quatre côtés.
    pub const fn all(v: T) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    /// Valeur du côté `side`.
    pub fn get(&self, side: Side) -> T {
        match side {
            Side::Top => self.top,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
        }
    }

    pub(crate) fn set(&mut self, side: Side, v: T) {
        match side {
            Side::Top => self.top = v,
            Side::Right => self.right = v,
            Side::Bottom => self.bottom = v,
            Side::Left => self.left = v,
        }
    }
}

/// Taille calculée : `auto` (ou `none` pour les maximums), pixels ou pourcentage.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Size {
    /// `auto` / `none`.
    #[default]
    Auto,
    /// Pixels CSS.
    Px(f32),
    /// Pourcentage du bloc conteneur.
    Percent(f32),
    /// Pixels plus un pourcentage du bloc conteneur (`calc(50% - 10px)`).
    Calc {
        /// Part fixe, en pixels.
        px: f32,
        /// Part relative, en pourcentage du bloc conteneur.
        percent: f32,
    },
    /// Comparaison qui dépend du bloc conteneur (`min(100%, 600px)`).
    Math(crate::math::MathId),
    /// Limit that the content gives (`min-width: fit-content`). Without a
    /// measure it counts as `auto`; the layout makes it a [`Size::Px`] or a
    /// [`Size::Fit`].
    Content(SizeKeyword),
    /// `fit-content`, measured: the room there is, between the widths of the
    /// content with and without all its line breaks.
    Fit {
        /// `min-content`, in pixels.
        min: f32,
        /// `max-content`, in pixels.
        max: f32,
        /// Room that the box takes around this width: its margins and, without
        /// `box-sizing: border-box`, its padding and its borders.
        around: f32,
    },
}

impl Size {
    /// Résout par rapport à `base` ; `None` pour `auto`.
    #[must_use]
    pub fn resolve(self, base: f32) -> Option<f32> {
        match self {
            Self::Auto | Self::Content(_) => None,
            Self::Fit { min, max, around } => Some((base - around).max(min).min(max)),
            Self::Px(v) => Some(v),
            Self::Percent(p) => Some(base * p / 100.0),
            Self::Calc { px, percent } => Some(px + base * percent / 100.0),
            Self::Math(id) => Some(id.resolve(base)),
        }
    }
}

/// Valeur calculée de `display`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Display {
    None,
    Block,
    Inline,
    InlineBlock,
    ListItem,
    Flex,
    Grid,
    Table,
    TableRowGroup,
    TableRow,
    TableCell,
    TableCaption,
    Contents,
}

/// Valeur calculée de `position`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Position {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

/// Valeur calculée de `float`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Float {
    #[default]
    None,
    Left,
    Right,
}

/// Valeur calculée de `clear`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Clear {
    #[default]
    None,
    Left,
    Right,
    Both,
}

/// Valeur calculée de `overflow-x` ou `overflow-y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Clip,
    Scroll,
    Auto,
}

/// Valeur calculée de `overscroll-behavior-x` ou `overscroll-behavior-y` :
/// hors de `auto`, un défilement arrivé en bout de course ne se propage pas
/// à la zone englobante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Overscroll {
    #[default]
    Auto,
    Contain,
    None,
}

/// Computed value of `object-fit`: how an image fills its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "the variants are named after the CSS value")]
pub enum ObjectFit {
    #[default]
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

/// Valeur calculée de `visibility`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum Visibility {
    #[default]
    Visible,
    Hidden,
    Collapse,
}

/// Largeur définie par le contenu (`width: min-content`…).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SizeKeyword {
    /// Aucun mot-clé : la largeur est une longueur ou `auto`.
    #[default]
    None,
    /// `min-content`
    MinContent,
    /// `max-content`
    MaxContent,
    /// `fit-content`
    FitContent,
}

impl SizeKeyword {
    fn parse(ident: &str) -> Self {
        match ident.strip_prefix("-webkit-").unwrap_or(ident) {
            "min-content" => Self::MinContent,
            "max-content" => Self::MaxContent,
            "fit-content" => Self::FitContent,
            _ => Self::None,
        }
    }

    /// The keyword, as it is written.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "auto",
            Self::MinContent => "min-content",
            Self::MaxContent => "max-content",
            Self::FitContent => "fit-content",
        }
    }
}

/// Valeur calculée de `vertical-align`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum VerticalAlign {
    /// `baseline`
    #[default]
    Baseline,
    /// `top`
    Top,
    /// `text-top`
    TextTop,
    /// `middle`
    Middle,
    /// `bottom`
    Bottom,
    /// `text-bottom`
    TextBottom,
    /// `sub`
    Sub,
    /// `super`
    Super,
    /// Décalage vers le haut, en pixels.
    Offset(f32),
}

/// Valeur calculée de `flex-direction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum FlexDirection {
    #[default]
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

impl FlexDirection {
    /// Vrai si l'axe principal est horizontal.
    #[must_use]
    pub fn is_row(self) -> bool {
        matches!(self, Self::Row | Self::RowReverse)
    }

    /// Vrai si l'axe principal est parcouru à rebours.
    #[must_use]
    pub fn is_reverse(self) -> bool {
        matches!(self, Self::RowReverse | Self::ColumnReverse)
    }
}

/// Valeur calculée de `flex-wrap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum FlexWrap {
    #[default]
    NoWrap,
    Wrap,
    WrapReverse,
}

/// Alignement (`justify-content`, `align-content`, `align-items`,
/// `align-self`), une fois les synonymes réunis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Alignment {
    /// `normal` ou `auto` : le comportement par défaut du conteneur.
    #[default]
    Normal,
    /// `stretch`
    Stretch,
    /// `start`, `self-start`
    Start,
    /// `end`, `self-end`
    End,
    /// `flex-start`: the start, or the end where the flex container turns
    /// that axis around.
    FlexStart,
    /// `flex-end`
    FlexEnd,
    /// `left`
    Left,
    /// `right`
    Right,
    /// `center`
    Center,
    /// `safe end`: the end, or the start if the content would overflow.
    SafeEnd,
    /// `safe flex-end`
    SafeFlexEnd,
    /// `safe center`
    SafeCenter,
    /// `baseline`
    Baseline,
    /// `space-between`
    SpaceBetween,
    /// `space-around`
    SpaceAround,
    /// `space-evenly`
    SpaceEvenly,
}

impl Alignment {
    fn parse(word: &str) -> Self {
        if let Some(position) = word.strip_prefix("safe ") {
            return match Self::parse(position) {
                Self::End => Self::SafeEnd,
                Self::FlexEnd => Self::SafeFlexEnd,
                Self::Center => Self::SafeCenter,
                other => other,
            };
        }
        match word.strip_prefix("unsafe ").unwrap_or(word) {
            // LIMIT: baselines are not aligned with one another.
            "last baseline" => Self::End,
            "stretch" => Self::Stretch,
            "start" | "self-start" => Self::Start,
            "end" | "self-end" => Self::End,
            "flex-start" => Self::FlexStart,
            "flex-end" => Self::FlexEnd,
            "left" => Self::Left,
            "right" => Self::Right,
            "center" => Self::Center,
            "baseline" => Self::Baseline,
            "space-between" => Self::SpaceBetween,
            "space-around" => Self::SpaceAround,
            "space-evenly" => Self::SpaceEvenly,
            _ => Self::Normal,
        }
    }

    /// That of `align-self`: `normal` is not that of the
    /// container, as `auto` is, and does what `stretch` does.
    fn parse_self(word: &str) -> Self {
        if word == "normal" {
            Self::Stretch
        } else {
            Self::parse(word)
        }
    }

    /// The same alignment with [`Self::Start`] and [`Self::End`] as the only
    /// sides, along an axis that is `horizontal` or not. `reversed`: the flex
    /// container turns the axis around, and its start is the far side.
    #[must_use]
    pub fn along(self, horizontal: bool, reversed: bool) -> Self {
        match self {
            Self::FlexStart => Self::Start,
            Self::FlexEnd => Self::End,
            Self::SafeFlexEnd => Self::SafeEnd,
            // Across the other axis, both mean the start.
            Self::Right if horizontal => Self::End.along(horizontal, reversed),
            Self::Left | Self::Right => Self::Start.along(horizontal, reversed),
            Self::Start if reversed => Self::End,
            Self::End | Self::SafeEnd if reversed => Self::Start,
            other => other,
        }
    }
}

/// Valeur calculée de `line-height`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    /// `normal`
    Normal,
    /// Multiple de la taille de police (hérité tel quel).
    Number(f32),
    /// Pixels.
    Px(f32),
}

/// Valeur calculée de `text-align`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum TextAlign {
    Start,
    End,
    Left,
    Right,
    Center,
    Justify,
    /// `-webkit-left`, `-webkit-right` and `-webkit-center`: they also place
    /// block-level children, as `<center>` and `align` do.
    WebkitLeft,
    WebkitRight,
    WebkitCenter,
}

/// Valeur calculée de `text-transform`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl TextTransform {
    /// `text` transformé ; `after_letter` dit si le caractère qui le
    /// précède dans la ligne est une lettre (pour `capitalize`).
    #[must_use]
    pub fn apply(self, text: &str, after_letter: bool) -> std::borrow::Cow<'_, str> {
        match self {
            Self::None => text.into(),
            Self::Uppercase => text.to_uppercase().into(),
            Self::Lowercase => text.to_lowercase().into(),
            Self::Capitalize => {
                let mut out = String::with_capacity(text.len());
                let mut inside = after_letter;
                for c in text.chars() {
                    if c.is_alphanumeric() {
                        if inside {
                            out.push(c);
                        } else {
                            out.extend(c.to_uppercase());
                        }
                        inside = true;
                    } else {
                        out.push(c);
                        // Une apostrophe ne commence pas un mot.
                        inside = inside && matches!(c, '\'' | '\u{2019}');
                    }
                }
                out.into()
            }
        }
    }
}

/// Valeur calculée de `word-break`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum WordBreak {
    #[default]
    Normal,
    BreakAll,
    KeepAll,
}

/// Valeur calculée de `overflow-wrap`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum OverflowWrap {
    #[default]
    Normal,
    Anywhere,
    BreakWord,
}

/// Valeur calculée de `white-space`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum WhiteSpace {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}

impl WhiteSpace {
    /// Vrai si les suites de blancs sont fusionnées.
    #[must_use]
    pub fn collapses(self) -> bool {
        matches!(self, Self::Normal | Self::Nowrap | Self::PreLine)
    }

    /// Vrai si les lignes peuvent être coupées automatiquement.
    #[must_use]
    pub fn wraps(self) -> bool {
        matches!(self, Self::Normal | Self::PreWrap | Self::PreLine)
    }

    /// Vrai si les sauts de ligne du source sont conservés.
    #[must_use]
    pub fn preserves_newlines(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::PreLine)
    }
}

/// Style de bordure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum BorderStyle {
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
    Groove,
    Ridge,
    Inset,
    Outset,
}

/// Puce de liste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "les variantes portent le nom de la valeur CSS")]
pub enum ListStyle {
    None,
    Disc,
    Circle,
    Square,
    Decimal,
    DisclosureOpen,
    DisclosureClosed,
}

impl ListStyle {
    /// The word of `list-style-type`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Disc => "disc",
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Decimal => "decimal",
            Self::DisclosureOpen => "disclosure-open",
            Self::DisclosureClosed => "disclosure-closed",
        }
    }
}

/// Style calculé d'un élément.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputedStyle {
    /// `display`
    pub display: Display,
    /// `color`
    pub color: Color,
    /// `background-color`
    pub background_color: Color,
    /// `stop-color` of a gradient stop.
    pub stop_color: Color,
    /// `stop-opacity` (0–1).
    pub stop_opacity: f32,
    /// `font-size`, en pixels.
    pub font_size: f32,
    /// `font-weight` (1–1000).
    pub font_weight: f32,
    /// `font-style: italic | oblique`
    pub italic: bool,
    /// `font-family`
    pub font_family: Arc<[String]>,
    /// `line-height`
    pub line_height: LineHeight,
    /// `text-align`
    pub text_align: TextAlign,
    /// Where the parent places this box when it is narrower than its
    /// container: the `-webkit-*` value of the parent's `text-align`.
    pub aligned_by_parent: Option<TextAlign>,
    /// `white-space`
    pub white_space: WhiteSpace,
    /// `text-transform`
    pub text_transform: TextTransform,
    /// `letter-spacing`, en pixels ajoutés entre deux caractères.
    pub letter_spacing: f32,
    /// `word-spacing`, en pixels ajoutés entre deux mots.
    pub word_spacing: f32,
    /// `text-indent` : retrait de la première ligne d'un bloc.
    pub text_indent: Size,
    /// `text-indent: … each-line` : le retrait vaut aussi après chaque saut
    /// de ligne forcé.
    pub text_indent_each_line: bool,
    /// `word-break`
    pub word_break: WordBreak,
    /// `overflow-wrap`
    pub overflow_wrap: OverflowWrap,
    /// `text-decoration-line: underline`
    pub underline: bool,
    /// `text-decoration-line: line-through`
    pub line_through: bool,
    /// `margin-*`
    pub margin: Edges<Size>,
    /// `padding-*`
    pub padding: Edges<Size>,
    /// `border-*-width` spécifiées ; voir [`ComputedStyle::border_widths`].
    pub border_width: Edges<f32>,
    /// `border-*-style`
    pub border_style: Edges<BorderStyle>,
    /// `border-*-color` ; `None` signifie `currentcolor`.
    pub border_color: Edges<Option<Color>>,
    /// `border-*-radius`: horizontal and vertical radius of each corner.
    pub border_radius: Corners,
    /// `width`
    pub width: Size,
    /// `height`
    pub height: Size,
    /// `min-width`
    pub min_width: Size,
    /// `min-height`
    pub min_height: Size,
    /// `max-width` (`Auto` = `none`)
    pub max_width: Size,
    /// `max-height` (`Auto` = `none`)
    pub max_height: Size,
    /// `box-sizing: border-box`
    pub border_box: bool,
    /// `list-style-type`
    pub list_style: ListStyle,
    /// The text of `list-style-type`, in place of a drawn marker.
    pub list_text: Option<Arc<[ContentItem]>>,
    /// `list-style-position: inside`
    pub list_inside: bool,
    /// `position`
    pub position: Position,
    /// `top`, `right`, `bottom`, `left`
    pub inset: Edges<Size>,
    /// `float`
    pub float: Float,
    /// `clear`
    pub clear: Clear,
    /// `z-index` ; `None` : `auto`.
    pub z_index: Option<i32>,
    /// Whether the parent lays this box out as a flex or grid item.
    pub is_item: bool,
    /// `overflow-x`
    pub overflow_x: Overflow,
    /// `overflow-y`
    pub overflow_y: Overflow,
    /// `overscroll-behavior-x`
    pub overscroll_x: Overscroll,
    /// `overscroll-behavior-y`
    pub overscroll_y: Overscroll,
    /// `object-fit`
    pub object_fit: ObjectFit,
    /// `transform-style: preserve-3d`, as specified: see
    /// [`Self::keeps_depth`].
    pub preserves_depth: bool,
    /// `backface-visibility: hidden`
    pub hides_back: bool,
    /// `perspective`, in pixels; `None` for `none`.
    pub perspective: Option<f32>,
    /// `perspective-origin`
    pub perspective_origin: (Size, Size),
    /// `object-position`, across then down.
    pub object_position: (BgPosition<Size>, BgPosition<Size>),
    /// `container-type`
    pub container_type: ContainerType,
    /// `container-name`; `None` for `none`.
    pub container_name: Option<Arc<[String]>>,
    /// `visibility`
    pub visibility: Visibility,
    /// False for `pointer-events: none`; the other values are not told apart.
    pub pointer_events: bool,
    /// `opacity`
    pub opacity: f32,
    /// `flex-direction`
    pub flex_direction: FlexDirection,
    /// `flex-wrap`
    pub flex_wrap: FlexWrap,
    /// `flex-grow`
    pub flex_grow: f32,
    /// `flex-shrink`
    pub flex_shrink: f32,
    /// `flex-basis` ; `None` : `content`, et [`Size::Auto`] : `auto`.
    pub flex_basis: Option<Size>,
    /// `justify-content`
    pub justify_content: Alignment,
    /// `align-items`
    pub align_items: Alignment,
    /// `align-self` ; [`Alignment::Normal`] : celui du conteneur.
    pub align_self: Alignment,
    /// `align-content`
    pub align_content: Alignment,
    /// `order`
    pub order: i32,
    /// `row-gap` (`Auto` : `normal`)
    pub row_gap: Size,
    /// `column-gap` (`Auto` : `normal`)
    pub column_gap: Size,
    /// `text-overflow: ellipsis`
    pub ellipsis: bool,
    /// `-webkit-line-clamp` (`None`: `none`)
    pub line_clamp: Option<u32>,
    /// `-webkit-box-orient: vertical`
    pub box_vertical: bool,
    /// True if `display` is `-webkit-box` or `-webkit-inline-box`.
    pub legacy_box: bool,
    /// Vrai si `display` vaut `flex` ou `inline-flex` : le contenu suit la
    /// mise en page flexible, que la boîte soit de niveau bloc ou en ligne.
    pub flex_container: bool,
    /// Vrai si `display` vaut `grid` ou `inline-grid`.
    pub grid_container: bool,
    /// `display: flow-root`: floats and margins stay inside the box.
    pub flow_root: bool,
    /// `display: inline` of a replaced element (an image, a frame): it is laid
    /// out as an inline block, which `display` says.
    pub replaced_inline: bool,
    /// `grid-template-columns`
    pub grid_template_columns: Arc<TrackList<Size>>,
    /// `grid-template-rows`
    pub grid_template_rows: Arc<TrackList<Size>>,
    /// `grid-auto-columns` ; vide : `auto`.
    pub grid_auto_columns: Arc<[TrackSize<Size>]>,
    /// `grid-auto-rows` ; vide : `auto`.
    pub grid_auto_rows: Arc<[TrackSize<Size>]>,
    /// `grid-auto-flow: column`
    pub grid_auto_flow_column: bool,
    /// `grid-auto-flow: dense`
    pub grid_auto_flow_dense: bool,
    /// `grid-row-start`
    pub grid_row_start: GridLine,
    /// `grid-row-end`
    pub grid_row_end: GridLine,
    /// `grid-column-start`
    pub grid_column_start: GridLine,
    /// `grid-column-end`
    pub grid_column_end: GridLine,
    /// `grid-template-areas`
    pub grid_template_areas: Arc<GridAreas>,
    /// `justify-items`
    pub justify_items: Alignment,
    /// `justify-self` ; [`Alignment::Normal`] : celui du conteneur.
    pub justify_self: Alignment,
    /// `border-spacing` : horizontal, vertical, en pixels.
    pub border_spacing: (f32, f32),
    /// `border-collapse: collapse`
    pub border_collapse: bool,
    /// `table-layout: fixed`
    pub table_layout_fixed: bool,
    /// `caption-side: bottom`
    pub caption_bottom: bool,
    /// `vertical-align`
    pub vertical_align: VerticalAlign,
    /// Mot-clé de `width`, quand la largeur est définie par le contenu ;
    /// [`ComputedStyle::width`] vaut alors [`Size::Auto`].
    pub width_keyword: SizeKeyword,
    /// Sizes declared as `stretch`, one bit each (see [`stretch_bit`]).
    pub(crate) stretched: u8,
    /// `aspect-ratio` : largeur rapportée à la hauteur ; `None` : `auto`.
    pub aspect_ratio: Option<f32>,
    /// True for `aspect-ratio: auto <ratio>`: an image keeps its own ratio.
    pub own_ratio_first: bool,
    /// `transform` ; `None` : `none`.
    pub transform: Option<Arc<[TransformFunction<Size>]>>,
    /// `translate` ; `None` : `none`.
    pub translate: Option<TransformFunction<Size>>,
    /// `rotate` ; `None` : `none`.
    pub rotate: Option<TransformFunction<Size>>,
    /// `scale` ; `None` : `none`.
    pub scale: Option<TransformFunction<Size>>,
    /// `transform-origin`, rapporté à la boîte de bordure.
    pub transform_origin: (Size, Size),
    /// Propriétés `animation-*` ; `None` : aucune n'est déclarée.
    pub animation: Option<Arc<AnimationStyle>>,
    /// Propriétés `transition-*` ; `None` : aucune n'est déclarée.
    pub transition: Option<Arc<TransitionStyle>>,
    /// `transform-box`
    pub transform_box: crate::svg::TransformBox,
    /// `content` d'un pseudo-élément ; `None` : `none` ou `normal`.
    pub content: Option<Arc<[ContentItem]>>,
    /// Propriétés personnalisées (`--nom`), héritées.
    pub custom: crate::custom::CustomProperties,
    /// Propriétés `background-*` autres que la couleur ; `None` : aucune
    /// n'est déclarée.
    pub background: Option<Arc<BackgroundStyle>>,
    /// Propriétés `mask-*`, rangées comme celles d'un fond ; `None` : aucun
    /// masque.
    pub mask: Option<Arc<BackgroundStyle>>,
    /// `box-shadow` ; `None` : `none`.
    pub box_shadow: Option<Arc<[BoxShadow<Size>]>>,
    /// `filter`; `None` for `none`. Lengths are in pixels.
    pub filter: Option<Arc<[crate::filter::Filter<f32>]>>,
    /// Propriétés de peinture SVG (`fill`, `stroke`…), toutes héritées.
    pub svg: Arc<SvgStyle>,
}

/// Matrice d'une fonction de transformation ; les pourcentages se
/// rapportent à une boîte de bordure `width` × `height`.
fn function_matrix(function: TransformFunction<Size>, width: f32, height: f32) -> Solid {
    let length = |size: Size, base: f32| size.resolve(base).unwrap_or(0.0);
    let plane = match function {
        TransformFunction::Translate(x, y) => {
            Affine::translate(length(x, width), length(y, height))
        }
        TransformFunction::Scale(x, y) => Affine::scale(x, y),
        TransformFunction::Rotate(angle) => Affine::rotate(angle),
        TransformFunction::Skew(x, y) => Affine::skew(x, y),
        TransformFunction::Matrix(m) => Affine(m),
        TransformFunction::Translate3(x, y, z) => {
            return Solid::translate(length(x, width), length(y, height), length(z, 0.0));
        }
        TransformFunction::Scale3([x, y, z]) => return Solid::scale(x, y, z),
        TransformFunction::Turn(axis, angle) => return Solid::turn(axis, angle),
        TransformFunction::Perspective(distance) => {
            return Solid::perspective(length(distance, 0.0));
        }
        TransformFunction::Solid(m) => return Solid(m),
    };
    plane.into()
}

impl ComputedStyle {
    /// Valeurs initiales de toutes les propriétés.
    #[must_use]
    pub fn initial() -> Self {
        static SERIF: LazyLock<Arc<[String]>> = LazyLock::new(|| Arc::from(["serif".to_owned()]));
        // Valeurs vides partagées : la plupart des éléments n'ont pas de grille.
        static NO_TRACKS: LazyLock<Arc<TrackList<Size>>> =
            LazyLock::new(|| Arc::new(TrackList::default()));
        static NO_SIZES: LazyLock<Arc<[TrackSize<Size>]>> = LazyLock::new(|| Arc::from([]));
        static NO_AREAS: LazyLock<Arc<GridAreas>> =
            LazyLock::new(|| Arc::new(GridAreas::default()));
        static NO_SVG: LazyLock<Arc<SvgStyle>> = LazyLock::new(|| Arc::new(SvgStyle::default()));
        Self {
            display: Display::Inline,
            color: Color::BLACK,
            background_color: Color::TRANSPARENT,
            stop_color: Color::BLACK,
            stop_opacity: 1.0,
            font_size: 16.0,
            font_weight: 400.0,
            italic: false,
            font_family: Arc::clone(&SERIF),
            line_height: LineHeight::Normal,
            text_align: TextAlign::Start,
            aligned_by_parent: None,
            white_space: WhiteSpace::Normal,
            text_transform: TextTransform::None,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            text_indent: Size::Px(0.0),
            text_indent_each_line: false,
            word_break: WordBreak::Normal,
            overflow_wrap: OverflowWrap::Normal,
            underline: false,
            line_through: false,
            margin: Edges::all(Size::Px(0.0)),
            padding: Edges::all(Size::Px(0.0)),
            border_width: Edges::all(3.0),
            border_style: Edges::all(BorderStyle::None),
            border_color: Edges::all(None),
            border_radius: [(Size::Px(0.0), Size::Px(0.0)); 4],
            width: Size::Auto,
            height: Size::Auto,
            min_width: Size::Auto,
            min_height: Size::Auto,
            max_width: Size::Auto,
            max_height: Size::Auto,
            border_box: false,
            list_style: ListStyle::Disc,
            list_text: None,
            list_inside: false,
            position: Position::Static,
            inset: Edges::all(Size::Auto),
            float: Float::None,
            clear: Clear::None,
            z_index: None,
            is_item: false,
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            overscroll_x: Overscroll::Auto,
            overscroll_y: Overscroll::Auto,
            object_fit: ObjectFit::Fill,
            preserves_depth: false,
            hides_back: false,
            perspective: None,
            perspective_origin: (Size::Percent(50.0), Size::Percent(50.0)),
            object_position: (BgPosition::percent(50.0), BgPosition::percent(50.0)),
            container_type: ContainerType::Normal,
            container_name: None,
            visibility: Visibility::Visible,
            pointer_events: true,
            opacity: 1.0,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Some(Size::Auto),
            justify_content: Alignment::Normal,
            align_items: Alignment::Normal,
            align_self: Alignment::Normal,
            align_content: Alignment::Normal,
            order: 0,
            row_gap: Size::Auto,
            column_gap: Size::Auto,
            ellipsis: false,
            line_clamp: None,
            box_vertical: false,
            legacy_box: false,
            flex_container: false,
            grid_container: false,
            flow_root: false,
            replaced_inline: false,
            grid_template_columns: Arc::clone(&NO_TRACKS),
            grid_template_rows: Arc::clone(&NO_TRACKS),
            grid_auto_columns: Arc::clone(&NO_SIZES),
            grid_auto_rows: Arc::clone(&NO_SIZES),
            grid_auto_flow_column: false,
            grid_auto_flow_dense: false,
            grid_row_start: GridLine::Auto,
            grid_row_end: GridLine::Auto,
            grid_column_start: GridLine::Auto,
            grid_column_end: GridLine::Auto,
            grid_template_areas: Arc::clone(&NO_AREAS),
            justify_items: Alignment::Normal,
            justify_self: Alignment::Normal,
            border_spacing: (0.0, 0.0),
            border_collapse: false,
            table_layout_fixed: false,
            caption_bottom: false,
            vertical_align: VerticalAlign::Baseline,
            width_keyword: SizeKeyword::None,
            stretched: 0,
            aspect_ratio: None,
            own_ratio_first: false,
            transform: None,
            translate: None,
            rotate: None,
            scale: None,
            transform_origin: (Size::Percent(50.0), Size::Percent(50.0)),
            animation: None,
            transition: None,
            transform_box: crate::svg::TransformBox::ViewBox,
            content: None,
            custom: crate::custom::CustomProperties::default(),
            background: None,
            mask: None,
            box_shadow: None,
            filter: None,
            svg: Arc::clone(&NO_SVG),
        }
    }

    /// Vrai si la boîte est positionnée (`position` autre que `static`).
    #[must_use]
    pub fn is_positioned(&self) -> bool {
        self.position != Position::Static
    }

    /// True if the pointer can reach the box: it is visible, and
    /// `pointer-events` does not let the pointer through.
    #[must_use]
    pub fn takes_pointer(&self) -> bool {
        self.pointer_events && self.visibility == Visibility::Visible
    }

    /// Whether the box takes its place among the positioned boxes of its
    /// stacking context without being one: a flex or grid item with a
    /// `z-index` (Flexbox §5.4, Grid §17).
    #[must_use]
    pub fn is_stacked_item(&self) -> bool {
        self.is_item && self.z_index.is_some()
    }

    /// Vrai si une couche de `mask-image` peut être dessinée. Une référence à
    /// un élément `<mask>` de SVG (`url(#…)`) n'est pas gérée : elle ne masque
    /// rien, plutôt que de tout cacher.
    #[must_use]
    pub fn is_masked(&self) -> bool {
        self.mask.as_deref().is_some_and(|mask| {
            mask.images.iter().any(|image| match image {
                BgImage::None => false,
                BgImage::Gradient(_) => true,
                BgImage::Url(url) => !url.starts_with('#'),
            })
        })
    }

    /// Produit des fonctions de `transform`, sans égard pour
    /// `transform-origin` : la valeur calculée de la propriété. Les
    /// pourcentages se rapportent à une boîte de bordure `width` × `height`.
    #[must_use]
    pub fn transform_functions_matrix(&self, width: f32, height: f32) -> Option<Solid> {
        let list = self.transform.as_ref()?;
        let mut matrix = Solid::IDENTITY;
        for function in list.iter() {
            matrix = matrix.then_inner(function_matrix(*function, width, height));
        }
        Some(matrix)
    }

    /// Produit de `translate`, `rotate` et `scale`, dans cet ordre, sans
    /// égard pour `transform-origin` ; l'identité si aucune n'est donnée.
    #[must_use]
    pub fn individual_matrix(&self, width: f32, height: f32) -> Solid {
        let mut matrix = Solid::IDENTITY;
        for function in [self.translate, self.rotate, self.scale]
            .into_iter()
            .flatten()
        {
            matrix = matrix.then_inner(function_matrix(function, width, height));
        }
        matrix
    }

    /// Vrai si la boîte porte une transformation, même sans effet :
    /// `transform`, `translate`, `rotate` ou `scale` autre que `none`.
    #[must_use]
    pub fn is_transformed(&self) -> bool {
        self.transform.is_some()
            || self.translate.is_some()
            || self.rotate.is_some()
            || self.scale.is_some()
    }

    /// True if absolute and fixed descendants are placed in this box even if
    /// it is not positioned: it has a transform or a filter, or gives depth
    /// to its children.
    #[must_use]
    pub fn holds_out_of_flow(&self) -> bool {
        self.is_transformed()
            || self.filter.is_some()
            || self.preserves_depth
            || self.perspective.is_some()
    }

    /// Transformation de la boîte, dans le repère dont l'origine est le coin
    /// supérieur gauche de sa boîte de bordure de taille `width` × `height` ;
    /// `None` sans transformation. `translate`, `rotate` et `scale`
    /// s'appliquent dans cet ordre, avant `transform` (CSS Transforms 2).
    #[must_use]
    pub fn transform_matrix(&self, width: f32, height: f32) -> Option<Affine> {
        self.transform_solid(width, height)
            .map(|m| m.plane_over(0.0, 0.0, width, height))
    }

    /// The same, before the box is flattened onto the page.
    #[must_use]
    pub fn transform_solid(&self, width: f32, height: f32) -> Option<Solid> {
        if !self.is_transformed() {
            return None;
        }
        let mut matrix = self.individual_matrix(width, height);
        if let Some(list) = self.transform_functions_matrix(width, height) {
            matrix = matrix.then_inner(list);
        }
        let origin_x = self.transform_origin.0.resolve(width).unwrap_or(0.0);
        let origin_y = self.transform_origin.1.resolve(height).unwrap_or(0.0);
        Some(matrix.around(origin_x, origin_y))
    }

    /// `perspective`: how the children of the box of `width` × `height` are
    /// seen, from the corner of its border box.
    #[must_use]
    pub fn perspective_solid(&self, width: f32, height: f32) -> Option<Solid> {
        let distance = self.perspective?;
        let x = self.perspective_origin.0.resolve(width).unwrap_or(0.0);
        let y = self.perspective_origin.1.resolve(height).unwrap_or(0.0);
        Some(Solid::perspective(distance).around(x, y))
    }

    /// True if the children of the box turn in space with it
    /// (`transform-style: preserve-3d`), and are not flattened first.
    #[must_use]
    pub fn keeps_depth(&self) -> bool {
        self.preserves_depth
            && self.opacity >= 1.0
            && self.filter.is_none()
            && !self.is_masked()
            && self.overflow_x == Overflow::Visible
            && self.overflow_y == Overflow::Visible
    }

    /// Vrai si la boîte sort du flux (`position: absolute` ou `fixed`).
    #[must_use]
    pub fn is_out_of_flow(&self) -> bool {
        matches!(self.position, Position::Absolute | Position::Fixed)
    }

    /// Number of lines that the box shows, if `-webkit-line-clamp` applies:
    /// only to a vertical `-webkit-box`.
    #[must_use]
    pub fn clamped_lines(&self) -> Option<usize> {
        self.line_clamp
            .filter(|_| self.legacy_box && self.box_vertical)
            .and_then(|lines| usize::try_from(lines).ok())
    }

    /// A `-webkit-box` is a block if it clamps its lines, else it is laid
    /// out as a flex container.
    fn resolve_legacy_box(&mut self) {
        if !self.legacy_box {
            return;
        }
        let clamps = self.clamped_lines().is_some();
        self.flex_container = !clamps;
        if self.display != Display::InlineBlock {
            self.display = if clamps {
                Display::Block
            } else {
                Display::Flex
            };
        }
        // The properties of the flex containers of today are not for it.
        self.flex_direction = if self.box_vertical {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        };
        self.flex_wrap = FlexWrap::NoWrap;
        self.align_items = Alignment::Normal;
        self.justify_content = Alignment::Normal;
    }

    /// True if the width of the box does not hang on what it holds
    /// (`container-type` other than `normal`).
    #[must_use]
    pub fn contains_width(&self) -> bool {
        self.container_type != ContainerType::Normal
            && !matches!(
                self.display,
                Display::Inline
                    | Display::Table
                    | Display::TableRowGroup
                    | Display::TableRow
                    | Display::TableCell
                    | Display::Contents
            )
    }

    /// The same for its height (`container-type: size`).
    #[must_use]
    pub fn contains_height(&self) -> bool {
        self.container_type == ContainerType::Size && self.contains_width()
    }

    /// Nom CSS de la valeur de `position`.
    #[must_use]
    pub fn position_name(&self) -> &'static str {
        match self.position {
            Position::Static => "static",
            Position::Relative => "relative",
            Position::Absolute => "absolute",
            Position::Fixed => "fixed",
            Position::Sticky => "sticky",
        }
    }

    /// Style d'un enfant avant application de ses propres déclarations :
    /// propriétés héritées copiées, les autres à leur valeur initiale.
    #[must_use]
    pub fn inherit_from(parent: &Self) -> Self {
        Self {
            is_item: if parent.display == Display::Contents {
                parent.is_item
            } else {
                parent.flex_container || parent.grid_container
            },
            color: parent.color,
            font_size: parent.font_size,
            font_weight: parent.font_weight,
            italic: parent.italic,
            font_family: Arc::clone(&parent.font_family),
            line_height: parent.line_height,
            text_align: parent.text_align,
            aligned_by_parent: match parent.text_align {
                TextAlign::WebkitLeft | TextAlign::WebkitRight | TextAlign::WebkitCenter
                    if !parent.flex_container && !parent.grid_container =>
                {
                    Some(parent.text_align)
                }
                _ => None,
            },
            white_space: parent.white_space,
            text_transform: parent.text_transform,
            letter_spacing: parent.letter_spacing,
            word_spacing: parent.word_spacing,
            text_indent: parent.text_indent,
            text_indent_each_line: parent.text_indent_each_line,
            word_break: parent.word_break,
            overflow_wrap: parent.overflow_wrap,
            // `text-decoration` n'est pas hérité mais se propage aux boîtes
            // descendantes ; on modélise cette propagation par un héritage.
            underline: parent.underline,
            line_through: parent.line_through,
            list_style: parent.list_style,
            list_text: parent.list_text.clone(),
            list_inside: parent.list_inside,
            visibility: parent.visibility,
            pointer_events: parent.pointer_events,
            border_spacing: parent.border_spacing,
            border_collapse: parent.border_collapse,
            caption_bottom: parent.caption_bottom,
            svg: Arc::clone(&parent.svg),
            custom: parent.custom.clone(),
            ..Self::initial()
        }
    }

    /// Notes whether the size `property` is declared as `stretch`.
    fn set_stretch(&mut self, property: Longhand, ident: &str) {
        let bit = stretch_bit(property);
        if matches!(ident, "stretch" | "-webkit-fill-available") {
            self.stretched |= bit;
        } else {
            self.stretched &= !bit;
        }
    }

    fn copy_stretch(&mut self, from: &Self, property: Longhand) {
        let bit = stretch_bit(property);
        self.stretched = (self.stretched & !bit) | (from.stretched & bit);
    }

    /// Gives the sizes declared as `stretch` their length: that of the
    /// containing block less what the box itself adds around its size. As a
    /// percentage, it counts as `auto` where the containing block depends on
    /// its content.
    pub(crate) fn resolve_stretch(&mut self) {
        // A table cell has its size from the table: there the keyword counts as
        // `auto`, which the size already is.
        if self.stretched == 0 || self.display == Display::TableCell {
            return;
        }
        let widths = self.border_widths();
        let out_of_flow = matches!(self.position, Position::Absolute | Position::Fixed);
        // What is left of the containing block, along one axis. The
        // percentages of the vertical margins are relative to its width:
        // they cannot be told here.
        let room = |sides: [Side; 2], horizontal: bool| {
            let (mut px, mut percent) = (0.0, 100.0);
            let mut take = |size: Size| match size {
                Size::Px(v) => px -= v,
                Size::Percent(p) if horizontal => percent -= p,
                Size::Calc { px: v, percent: p } => {
                    px -= v;
                    if horizontal {
                        percent -= p;
                    }
                }
                _ => {}
            };
            for side in sides {
                take(self.margin.get(side));
                if out_of_flow {
                    take(self.inset.get(side));
                }
                if !self.border_box {
                    take(self.padding.get(side));
                    take(Size::Px(widths.get(side)));
                }
            }
            if px == 0.0 {
                Size::Percent(percent)
            } else {
                Size::Calc { px, percent }
            }
        };
        let width = room([Side::Left, Side::Right], true);
        let height = room([Side::Top, Side::Bottom], false);
        for (property, size, room) in [
            (Longhand::Width, &mut self.width, width),
            (Longhand::MinWidth, &mut self.min_width, width),
            (Longhand::MaxWidth, &mut self.max_width, width),
            (Longhand::Height, &mut self.height, height),
            (Longhand::MinHeight, &mut self.min_height, height),
            (Longhand::MaxHeight, &mut self.max_height, height),
        ] {
            if self.stretched & stretch_bit(property) != 0 {
                *size = room;
            }
        }
    }

    /// Largeurs de bordure utilisées (nulles si le style est `none`).
    #[must_use]
    pub fn border_widths(&self) -> Edges<f32> {
        let used = |side: Side| {
            if self.border_style.get(side) == BorderStyle::None {
                0.0
            } else {
                self.border_width.get(side)
            }
        };
        Edges {
            top: used(Side::Top),
            right: used(Side::Right),
            bottom: used(Side::Bottom),
            left: used(Side::Left),
        }
    }

    /// Couleur de bordure utilisée pour `side` (`currentcolor` résolu).
    #[must_use]
    pub fn border_color_of(&self, side: Side) -> Color {
        self.border_color.get(side).unwrap_or(self.color)
    }

    /// Hauteur de ligne utilisée, en pixels.
    #[must_use]
    pub fn line_height_px(&self) -> f32 {
        match self.line_height {
            LineHeight::Normal => self.font_size * 1.2,
            LineHeight::Number(n) => self.font_size * n,
            LineHeight::Px(v) => v,
        }
    }
}

pub(crate) struct Context<'a> {
    pub(crate) parent: &'a ComputedStyle,
    pub(crate) root_font_size: f32,
    pub(crate) viewport: Viewport,
    pub(crate) questions: &'a Questions<'a>,
}

/// Propriétés `background-*` de `style`, créées au besoin.
fn background_mut(style: &mut ComputedStyle) -> &mut BackgroundStyle {
    Arc::make_mut(style.background.get_or_insert_with(Default::default))
}

/// Propriétés `mask-*` de `style`, créées au besoin. Un masque se place dans
/// la boîte de bordure.
fn mask_mut(style: &mut ComputedStyle) -> &mut BackgroundStyle {
    Arc::make_mut(style.mask.get_or_insert_with(|| {
        Arc::new(BackgroundStyle {
            origins: vec![crate::background::BgBox::Border],
            ..BackgroundStyle::default()
        })
    }))
}

/// Les couches que vise `property` : celles du masque ou celles du fond.
fn layers_mut(style: &mut ComputedStyle, property: Longhand) -> &mut BackgroundStyle {
    if is_mask(property) {
        mask_mut(style)
    } else {
        background_mut(style)
    }
}

fn is_mask(property: Longhand) -> bool {
    matches!(
        property,
        Longhand::MaskImage | Longhand::MaskPosition | Longhand::MaskSize | Longhand::MaskRepeat
    )
}

/// Propriétés `animation-*` de `style`, créées au besoin.
fn animation_mut(style: &mut ComputedStyle) -> &mut AnimationStyle {
    Arc::make_mut(style.animation.get_or_insert_with(Arc::default))
}

/// Propriétés `transition-*` de `style`, créées au besoin.
fn transition_mut(style: &mut ComputedStyle) -> &mut TransitionStyle {
    Arc::make_mut(style.transition.get_or_insert_with(Arc::default))
}

fn length_px(length: Length, font_size: f32, cx: &Context<'_>) -> Size {
    match length {
        Length::Px(v) => Size::Px(v),
        Length::Em(v) => Size::Px(v * font_size),
        Length::Rem(v) => Size::Px(v * cx.root_font_size),
        Length::Vw(v) => Size::Px(v * cx.viewport.width / 100.0),
        Length::Vh(v) => Size::Px(v * cx.viewport.height / 100.0),
        Length::Cqw(v) => Size::Px(v * cx.questions.unit_base().0 / 100.0),
        Length::Cqh(v) => Size::Px(v * cx.questions.unit_base().1 / 100.0),
        Length::Percent(v) => Size::Percent(v),
        Length::Math(id) => id.compute(
            font_size,
            cx.root_font_size,
            (cx.viewport.width, cx.viewport.height),
            &|| cx.questions.unit_base(),
        ),
        Length::Calc(l) => {
            let px = l.absolute(
                font_size,
                cx.root_font_size,
                (cx.viewport.width, cx.viewport.height),
                &|| cx.questions.unit_base(),
            );
            if !l.has_percent {
                Size::Px(px)
            } else {
                Size::Calc {
                    px,
                    percent: l.percent,
                }
            }
        }
    }
}

fn is_inherited(property: Longhand) -> bool {
    matches!(
        property,
        Longhand::Color
            | Longhand::FontSize
            | Longhand::FontWeight
            | Longhand::FontStyle
            | Longhand::FontFamily
            | Longhand::LineHeight
            | Longhand::TextAlign
            | Longhand::WhiteSpace
            | Longhand::TextTransform
            | Longhand::LetterSpacing
            | Longhand::WordSpacing
            | Longhand::TextIndent
            | Longhand::TextIndentEachLine
            | Longhand::WordBreak
            | Longhand::OverflowWrap
            | Longhand::ListStyleType
            | Longhand::ListStylePosition
            | Longhand::Visibility
            | Longhand::PointerEvents
            | Longhand::BorderSpacingH
            | Longhand::BorderSpacingV
            | Longhand::BorderCollapse
            | Longhand::CaptionSide
            | Longhand::Fill
            | Longhand::Stroke
            | Longhand::StrokeWidth
            | Longhand::FillOpacity
            | Longhand::StrokeOpacity
            | Longhand::FillRule
            | Longhand::StrokeLinecap
            | Longhand::StrokeLinejoin
            | Longhand::StrokeMiterlimit
            | Longhand::StrokeDasharray
            | Longhand::StrokeDashoffset
    )
}

/// Copie la propriété `property` de `from` vers `style`.
pub(crate) fn copy_property(style: &mut ComputedStyle, from: &ComputedStyle, property: Longhand) {
    let animation = || from.animation.as_deref().cloned().unwrap_or_default();
    let transition = || from.transition.as_deref().cloned().unwrap_or_default();
    match property {
        Longhand::AnimationName => animation_mut(style).names = animation().names,
        Longhand::AnimationDuration => animation_mut(style).durations = animation().durations,
        Longhand::AnimationDelay => animation_mut(style).delays = animation().delays,
        Longhand::AnimationTimingFunction => animation_mut(style).easings = animation().easings,
        Longhand::AnimationIterationCount => {
            animation_mut(style).iterations = animation().iterations;
        }
        Longhand::AnimationDirection => animation_mut(style).directions = animation().directions,
        Longhand::AnimationFillMode => animation_mut(style).fill_modes = animation().fill_modes,
        Longhand::AnimationPlayState => animation_mut(style).paused = animation().paused,
        Longhand::TransitionProperty => transition_mut(style).properties = transition().properties,
        Longhand::TransitionDuration => transition_mut(style).durations = transition().durations,
        Longhand::TransitionDelay => transition_mut(style).delays = transition().delays,
        Longhand::TransitionTimingFunction => {
            transition_mut(style).easings = transition().easings;
        }
        Longhand::TransitionBehavior => transition_mut(style).discrete = transition().discrete,
        Longhand::Display => {
            style.display = from.display;
            style.legacy_box = from.legacy_box;
            style.flex_container = from.flex_container;
            style.grid_container = from.grid_container;
            style.flow_root = from.flow_root;
            style.replaced_inline = from.replaced_inline;
        }
        Longhand::Color => style.color = from.color,
        Longhand::BackgroundColor => style.background_color = from.background_color,
        Longhand::StopColor => style.stop_color = from.stop_color,
        Longhand::StopOpacity => style.stop_opacity = from.stop_opacity,
        Longhand::FontSize => style.font_size = from.font_size,
        Longhand::FontWeight => style.font_weight = from.font_weight,
        Longhand::FontStyle => style.italic = from.italic,
        Longhand::FontFamily => style.font_family = Arc::clone(&from.font_family),
        Longhand::LineHeight => style.line_height = from.line_height,
        Longhand::TextAlign => style.text_align = from.text_align,
        Longhand::WhiteSpace => style.white_space = from.white_space,
        Longhand::TextTransform => style.text_transform = from.text_transform,
        Longhand::LetterSpacing => style.letter_spacing = from.letter_spacing,
        Longhand::WordSpacing => style.word_spacing = from.word_spacing,
        Longhand::TextIndent => style.text_indent = from.text_indent,
        Longhand::TextIndentEachLine => {
            style.text_indent_each_line = from.text_indent_each_line;
        }
        Longhand::WordBreak => style.word_break = from.word_break,
        Longhand::OverflowWrap => style.overflow_wrap = from.overflow_wrap,
        Longhand::TextDecorationLine => {
            style.underline = from.underline;
            style.line_through = from.line_through;
        }
        Longhand::Margin(s) => style.margin.set(s, from.margin.get(s)),
        Longhand::Padding(s) => style.padding.set(s, from.padding.get(s)),
        Longhand::BorderWidth(s) => style.border_width.set(s, from.border_width.get(s)),
        Longhand::BorderColor(s) => style.border_color.set(s, from.border_color.get(s)),
        Longhand::BorderStyle(s) => style.border_style.set(s, from.border_style.get(s)),
        Longhand::BorderRadius(corner) => {
            style.border_radius[corner as usize] = from.border_radius[corner as usize];
        }
        Longhand::Width => {
            style.width = from.width;
            style.copy_stretch(from, property);
            style.width_keyword = from.width_keyword;
        }
        Longhand::AspectRatio => {
            style.aspect_ratio = from.aspect_ratio;
            style.own_ratio_first = from.own_ratio_first;
        }
        Longhand::Transform => style.transform = from.transform.clone(),
        Longhand::Filter => style.filter.clone_from(&from.filter),
        Longhand::Translate => style.translate = from.translate,
        Longhand::TransformBox => style.transform_box = from.transform_box,
        // Résolues par la cascade, avant toute autre propriété.
        Longhand::All | Longhand::Custom | Longhand::Pending => {}
        Longhand::BackgroundImage
        | Longhand::BackgroundPosition
        | Longhand::BackgroundSize
        | Longhand::BackgroundRepeat
        | Longhand::BackgroundOrigin
        | Longhand::BackgroundClip => {
            // Rien à copier ni à effacer : les deux styles sont sans fond.
            if from.background.is_none() && style.background.is_none() {
                return;
            }
            let source = from.background.as_deref().cloned().unwrap_or_default();
            let target = background_mut(style);
            match property {
                Longhand::BackgroundImage => target.images = source.images,
                Longhand::BackgroundPosition => target.positions = source.positions,
                Longhand::BackgroundSize => target.sizes = source.sizes,
                Longhand::BackgroundRepeat => target.repeats = source.repeats,
                Longhand::BackgroundOrigin => target.origins = source.origins,
                _ => target.clips = source.clips,
            }
        }
        Longhand::MaskImage
        | Longhand::MaskPosition
        | Longhand::MaskSize
        | Longhand::MaskRepeat => {
            if from.mask.is_none() && style.mask.is_none() {
                return;
            }
            let source = from.mask.as_deref().cloned().unwrap_or_default();
            let target = mask_mut(style);
            match property {
                Longhand::MaskImage => target.images = source.images,
                Longhand::MaskPosition => target.positions = source.positions,
                Longhand::MaskSize => target.sizes = source.sizes,
                _ => target.repeats = source.repeats,
            }
        }
        Longhand::BoxShadow => style.box_shadow.clone_from(&from.box_shadow),
        Longhand::Content => style.content.clone_from(&from.content),
        Longhand::Fill => Arc::make_mut(&mut style.svg).fill = from.svg.fill.clone(),
        Longhand::Stroke => Arc::make_mut(&mut style.svg).stroke = from.svg.stroke.clone(),
        Longhand::StrokeWidth => {
            Arc::make_mut(&mut style.svg).stroke_width = from.svg.stroke_width;
        }
        Longhand::FillOpacity => {
            Arc::make_mut(&mut style.svg).fill_opacity = from.svg.fill_opacity;
        }
        Longhand::StrokeOpacity => {
            Arc::make_mut(&mut style.svg).stroke_opacity = from.svg.stroke_opacity;
        }
        Longhand::FillRule => Arc::make_mut(&mut style.svg).even_odd = from.svg.even_odd,
        Longhand::StrokeLinecap => Arc::make_mut(&mut style.svg).line_cap = from.svg.line_cap,
        Longhand::StrokeLinejoin => {
            Arc::make_mut(&mut style.svg).line_join = from.svg.line_join;
        }
        Longhand::StrokeMiterlimit => {
            Arc::make_mut(&mut style.svg).miter_limit = from.svg.miter_limit;
        }
        Longhand::StrokeDasharray => {
            Arc::make_mut(&mut style.svg).dash_array = Arc::clone(&from.svg.dash_array);
        }
        Longhand::StrokeDashoffset => {
            Arc::make_mut(&mut style.svg).dash_offset = from.svg.dash_offset;
        }
        Longhand::Rotate => style.rotate = from.rotate,
        Longhand::Scale => style.scale = from.scale,
        Longhand::TransformOriginX => style.transform_origin.0 = from.transform_origin.0,
        Longhand::TransformOriginY => style.transform_origin.1 = from.transform_origin.1,
        Longhand::Height => {
            style.height = from.height;
            style.copy_stretch(from, property);
        }
        Longhand::MinWidth => {
            style.min_width = from.min_width;
            style.copy_stretch(from, property);
        }
        Longhand::MaxWidth => {
            style.max_width = from.max_width;
            style.copy_stretch(from, property);
        }
        Longhand::MinHeight => {
            style.min_height = from.min_height;
            style.copy_stretch(from, property);
        }
        Longhand::MaxHeight => {
            style.max_height = from.max_height;
            style.copy_stretch(from, property);
        }
        Longhand::BoxSizing => style.border_box = from.border_box,
        Longhand::ListStyleType => {
            style.list_style = from.list_style;
            style.list_text.clone_from(&from.list_text);
        }
        Longhand::ListStylePosition => style.list_inside = from.list_inside,
        Longhand::Position => style.position = from.position,
        Longhand::Inset(s) => style.inset.set(s, from.inset.get(s)),
        Longhand::Float => style.float = from.float,
        Longhand::Clear => style.clear = from.clear,
        Longhand::TextOverflow => style.ellipsis = from.ellipsis,
        Longhand::LineClamp => style.line_clamp = from.line_clamp,
        Longhand::BoxOrient => style.box_vertical = from.box_vertical,
        Longhand::ZIndex => style.z_index = from.z_index,
        Longhand::OverflowX => style.overflow_x = from.overflow_x,
        Longhand::OverflowY => style.overflow_y = from.overflow_y,
        Longhand::OverscrollX => style.overscroll_x = from.overscroll_x,
        Longhand::OverscrollY => style.overscroll_y = from.overscroll_y,
        Longhand::ObjectFit => style.object_fit = from.object_fit,
        Longhand::TransformStyle => style.preserves_depth = from.preserves_depth,
        Longhand::BackfaceVisibility => style.hides_back = from.hides_back,
        Longhand::Perspective => style.perspective = from.perspective,
        Longhand::PerspectiveOriginX => style.perspective_origin.0 = from.perspective_origin.0,
        Longhand::PerspectiveOriginY => style.perspective_origin.1 = from.perspective_origin.1,
        Longhand::ObjectPosition => style.object_position = from.object_position,
        Longhand::ContainerType => style.container_type = from.container_type,
        Longhand::ContainerName => style.container_name.clone_from(&from.container_name),
        Longhand::Visibility => style.visibility = from.visibility,
        Longhand::PointerEvents => style.pointer_events = from.pointer_events,
        Longhand::Opacity => style.opacity = from.opacity,
        Longhand::FlexDirection => style.flex_direction = from.flex_direction,
        Longhand::FlexWrap => style.flex_wrap = from.flex_wrap,
        Longhand::FlexGrow => style.flex_grow = from.flex_grow,
        Longhand::FlexShrink => style.flex_shrink = from.flex_shrink,
        Longhand::FlexBasis => style.flex_basis = from.flex_basis,
        Longhand::JustifyContent => style.justify_content = from.justify_content,
        Longhand::AlignItems => style.align_items = from.align_items,
        Longhand::AlignSelf => style.align_self = from.align_self,
        Longhand::AlignContent => style.align_content = from.align_content,
        Longhand::Order => style.order = from.order,
        Longhand::RowGap => style.row_gap = from.row_gap,
        Longhand::ColumnGap => style.column_gap = from.column_gap,
        Longhand::GridTemplateColumns => {
            style.grid_template_columns = Arc::clone(&from.grid_template_columns);
        }
        Longhand::GridTemplateRows => {
            style.grid_template_rows = Arc::clone(&from.grid_template_rows);
        }
        Longhand::GridAutoColumns => style.grid_auto_columns = Arc::clone(&from.grid_auto_columns),
        Longhand::GridAutoRows => style.grid_auto_rows = Arc::clone(&from.grid_auto_rows),
        Longhand::GridAutoFlow => {
            style.grid_auto_flow_column = from.grid_auto_flow_column;
            style.grid_auto_flow_dense = from.grid_auto_flow_dense;
        }
        Longhand::GridRowStart => style.grid_row_start = from.grid_row_start.clone(),
        Longhand::GridRowEnd => style.grid_row_end = from.grid_row_end.clone(),
        Longhand::GridColumnStart => style.grid_column_start = from.grid_column_start.clone(),
        Longhand::GridColumnEnd => style.grid_column_end = from.grid_column_end.clone(),
        Longhand::GridTemplateAreas => {
            style.grid_template_areas = Arc::clone(&from.grid_template_areas);
        }
        Longhand::JustifyItems => style.justify_items = from.justify_items,
        Longhand::JustifySelf => style.justify_self = from.justify_self,
        Longhand::BorderSpacingH => style.border_spacing.0 = from.border_spacing.0,
        Longhand::BorderSpacingV => style.border_spacing.1 = from.border_spacing.1,
        Longhand::BorderCollapse => style.border_collapse = from.border_collapse,
        Longhand::TableLayout => style.table_layout_fixed = from.table_layout_fixed,
        Longhand::CaptionSide => style.caption_bottom = from.caption_bottom,
        Longhand::VerticalAlign => style.vertical_align = from.vertical_align,
    }
}

fn font_size_px(value: &Value, cx: &Context<'_>) -> Option<f32> {
    let parent = cx.parent.font_size;
    Some(match value {
        Value::Length(Length::Percent(p)) => parent * p / 100.0,
        Value::Length(Length::Em(v)) => parent * v,
        // Un pourcentage se rapporte à la taille de police du parent.
        Value::Length(l) => length_px(*l, parent, cx).resolve(parent)?,
        Value::Ident(word) => match word.as_str() {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 13.0,
            "medium" => 16.0,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            "xxx-large" => 48.0,
            "smaller" => parent / 1.2,
            "larger" => parent * 1.2,
            _ => return None,
        },
        _ => return None,
    })
}

/// Bit of a size in [`ComputedStyle::stretched`].
fn stretch_bit(property: Longhand) -> u8 {
    match property {
        Longhand::Width => 1,
        Longhand::MinWidth => 2,
        Longhand::MaxWidth => 4,
        Longhand::Height => 8,
        Longhand::MinHeight => 16,
        Longhand::MaxHeight => 32,
        _ => 0,
    }
}

fn size_of(value: &Value, font_size: f32, cx: &Context<'_>) -> Size {
    match value {
        Value::Length(l) => length_px(*l, font_size, cx),
        _ => Size::Auto,
    }
}

/// Value of `min-width` or `max-width`, which may be that of the content.
fn limit_of(value: &Value, font_size: f32, cx: &Context<'_>) -> Size {
    let keyword = match value {
        Value::Ident(ident) => SizeKeyword::parse(ident),
        _ => SizeKeyword::None,
    };
    if keyword == SizeKeyword::None {
        size_of(value, font_size, cx)
    } else {
        Size::Content(keyword)
    }
}

pub(crate) fn apply(style: &mut ComputedStyle, decl: &Declaration, cx: &Context<'_>) {
    let property = decl.property;
    match &decl.value {
        Value::Inherit => return copy_property(style, cx.parent, property),
        Value::Initial => return copy_property(style, &ComputedStyle::initial(), property),
        // The cascade knows `revert`: this one is in a key frame.
        Value::Unset | Value::Revert => {
            let from = if is_inherited(property) {
                cx.parent.clone()
            } else {
                ComputedStyle::initial()
            };
            return copy_property(style, &from, property);
        }
        Value::RevertLayer => return,
        _ => {}
    }
    let fs = style.font_size;
    let ident = match &decl.value {
        Value::Ident(s) => s.as_str(),
        _ => "",
    };
    match property {
        Longhand::Display => {
            // Without a clamp, the legacy box is close to a flex container:
            // `finish_legacy_box` settles it once all is known.
            style.legacy_box = matches!(ident, "-webkit-box" | "-webkit-inline-box");
            style.flex_container = style.legacy_box || matches!(ident, "flex" | "inline-flex");
            style.grid_container = matches!(ident, "grid" | "inline-grid");
            style.flow_root = ident == "flow-root";
            style.replaced_inline = ident == "-rutilium-replaced";
            style.display = match ident {
                "none" => Display::None,
                "block" | "flow-root" => Display::Block,
                "inline" => Display::Inline,
                "inline-block" | "inline-flex" | "inline-grid" | "inline-table"
                | "-rutilium-replaced" | "-webkit-inline-box" => Display::InlineBlock,
                "list-item" => Display::ListItem,
                "flex" | "-webkit-box" => Display::Flex,
                "grid" => Display::Grid,
                "table" => Display::Table,
                "table-row-group" | "table-header-group" | "table-footer-group" => {
                    Display::TableRowGroup
                }
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                "table-caption" => Display::TableCaption,
                "table-column" | "table-column-group" => Display::None,
                "contents" => Display::Contents,
                _ => return,
            };
        }
        Longhand::Color => match &decl.value {
            Value::Color(c) => style.color = *c,
            // `color: currentcolor` équivaut à `inherit`.
            Value::CurrentColor => style.color = cx.parent.color,
            _ => {}
        },
        Longhand::BackgroundColor => match &decl.value {
            Value::Color(c) => style.background_color = *c,
            Value::CurrentColor => style.background_color = style.color,
            _ => {}
        },
        Longhand::StopColor => match &decl.value {
            Value::Color(c) => style.stop_color = *c,
            Value::CurrentColor => style.stop_color = style.color,
            _ => {}
        },
        Longhand::StopOpacity => {
            if let Value::Number(n) = &decl.value {
                style.stop_opacity = *n;
            }
        }
        Longhand::FontSize => {
            if let Some(px) = font_size_px(&decl.value, cx) {
                style.font_size = px.max(0.0);
            }
        }
        Longhand::FontWeight => match &decl.value {
            Value::Number(n) => style.font_weight = *n,
            Value::Ident(_) => {
                let w = cx.parent.font_weight;
                style.font_weight = if ident == "bolder" {
                    if w < 350.0 {
                        400.0
                    } else if w < 550.0 {
                        700.0
                    } else {
                        900.0
                    }
                } else if w < 550.0 {
                    100.0
                } else if w < 750.0 {
                    400.0
                } else {
                    700.0
                };
            }
            _ => {}
        },
        Longhand::FontStyle => style.italic = ident != "normal",
        Longhand::FontFamily => {
            if let Value::FontFamily(list) = &decl.value {
                style.font_family = Arc::from(list.as_slice());
            }
        }
        Longhand::LineHeight => {
            style.line_height = match &decl.value {
                Value::Number(n) => LineHeight::Number(*n),
                Value::Length(Length::Percent(p)) => LineHeight::Px(fs * p / 100.0),
                Value::Length(l) => match length_px(*l, fs, cx) {
                    Size::Px(v) => LineHeight::Px(v),
                    _ => return,
                },
                _ => LineHeight::Normal,
            };
        }
        Longhand::TextAlign => {
            style.text_align = match ident {
                "left" => TextAlign::Left,
                "right" => TextAlign::Right,
                "center" => TextAlign::Center,
                "-webkit-left" => TextAlign::WebkitLeft,
                "-webkit-right" => TextAlign::WebkitRight,
                "-webkit-center" => TextAlign::WebkitCenter,
                "justify" => TextAlign::Justify,
                "end" => TextAlign::End,
                _ => TextAlign::Start,
            };
        }
        Longhand::TextTransform => {
            style.text_transform = match ident {
                "uppercase" => TextTransform::Uppercase,
                "lowercase" => TextTransform::Lowercase,
                "capitalize" => TextTransform::Capitalize,
                _ => TextTransform::None,
            };
        }
        Longhand::LetterSpacing | Longhand::WordSpacing => {
            if let Value::Length(l) = &decl.value {
                let px = length_px(*l, fs, cx).resolve(0.0).unwrap_or(0.0);
                if property == Longhand::LetterSpacing {
                    style.letter_spacing = px;
                } else {
                    style.word_spacing = px;
                }
            }
        }
        Longhand::TextIndentEachLine => style.text_indent_each_line = ident == "each-line",
        Longhand::TextIndent => {
            if let Value::Length(l) = &decl.value {
                style.text_indent = length_px(*l, fs, cx);
            }
        }
        Longhand::WordBreak => {
            style.word_break = match ident {
                "break-all" => WordBreak::BreakAll,
                "keep-all" => WordBreak::KeepAll,
                _ => WordBreak::Normal,
            };
        }
        Longhand::OverflowWrap => {
            style.overflow_wrap = match ident {
                "anywhere" => OverflowWrap::Anywhere,
                "break-word" => OverflowWrap::BreakWord,
                _ => OverflowWrap::Normal,
            };
        }
        Longhand::WhiteSpace => {
            style.white_space = match ident {
                "nowrap" => WhiteSpace::Nowrap,
                "pre" => WhiteSpace::Pre,
                "pre-wrap" | "break-spaces" => WhiteSpace::PreWrap,
                "pre-line" => WhiteSpace::PreLine,
                _ => WhiteSpace::Normal,
            };
        }
        Longhand::TextDecorationLine => {
            style.underline = ident.split(' ').any(|w| w == "underline");
            style.line_through = ident.split(' ').any(|w| w == "line-through");
        }
        Longhand::Margin(side) => style.margin.set(side, size_of(&decl.value, fs, cx)),
        Longhand::Padding(side) => style.padding.set(side, size_of(&decl.value, fs, cx)),
        Longhand::BorderWidth(side) => {
            let px = match &decl.value {
                Value::Ident(_) => match ident {
                    "thin" => 1.0,
                    "thick" => 5.0,
                    _ => 3.0,
                },
                Value::Length(l) => match length_px(*l, fs, cx) {
                    Size::Px(v) => v,
                    _ => return,
                },
                _ => return,
            };
            // As many whole pixels as it holds, but it stays visible (CSS
            // Values 4, snapping as a border width).
            let px = if px > 0.0 && px < 1.0 {
                1.0
            } else {
                px.floor()
            };
            style.border_width.set(side, px);
        }
        Longhand::BorderStyle(side) => style.border_style.set(
            side,
            match ident {
                "none" | "hidden" => BorderStyle::None,
                "dashed" => BorderStyle::Dashed,
                "dotted" => BorderStyle::Dotted,
                "double" => BorderStyle::Double,
                "groove" => BorderStyle::Groove,
                "ridge" => BorderStyle::Ridge,
                "inset" => BorderStyle::Inset,
                "outset" => BorderStyle::Outset,
                _ => BorderStyle::Solid,
            },
        ),
        Longhand::BorderColor(side) => match &decl.value {
            Value::Color(c) => style.border_color.set(side, Some(*c)),
            Value::CurrentColor => style.border_color.set(side, None),
            _ => {}
        },
        Longhand::BorderRadius(corner) => {
            if let Value::LengthPair(x, y) = &decl.value {
                style.border_radius[corner as usize] =
                    (length_px(*x, fs, cx), length_px(*y, fs, cx));
            }
        }
        Longhand::Width => {
            style.width = size_of(&decl.value, fs, cx);
            style.width_keyword = SizeKeyword::parse(ident);
            style.set_stretch(property, ident);
        }
        Longhand::AnimationName => {
            if let Value::Names(names) = &decl.value {
                animation_mut(style).names.clone_from(names);
            }
        }
        Longhand::AnimationDuration => {
            if let Value::Times(times) = &decl.value {
                animation_mut(style).durations.clone_from(times);
            }
        }
        Longhand::AnimationDelay => {
            if let Value::Times(times) = &decl.value {
                animation_mut(style).delays.clone_from(times);
            }
        }
        Longhand::AnimationTimingFunction => {
            if let Value::Easings(easings) = &decl.value {
                animation_mut(style).easings.clone_from(easings);
            }
        }
        Longhand::AnimationIterationCount => {
            if let Value::Numbers(counts) = &decl.value {
                animation_mut(style).iterations.clone_from(counts);
            }
        }
        Longhand::AnimationDirection => {
            if let Value::Names(names) = &decl.value {
                animation_mut(style).directions = names
                    .iter()
                    .map(|name| match name.as_str() {
                        "reverse" => Direction::Reverse,
                        "alternate" => Direction::Alternate,
                        "alternate-reverse" => Direction::AlternateReverse,
                        _ => Direction::Normal,
                    })
                    .collect();
            }
        }
        Longhand::AnimationFillMode => {
            if let Value::Names(names) = &decl.value {
                animation_mut(style).fill_modes = names
                    .iter()
                    .map(|name| match name.as_str() {
                        "forwards" => FillMode::Forwards,
                        "backwards" => FillMode::Backwards,
                        "both" => FillMode::Both,
                        _ => FillMode::None,
                    })
                    .collect();
            }
        }
        Longhand::AnimationPlayState => {
            if let Value::Names(names) = &decl.value {
                animation_mut(style).paused = names.iter().map(|name| name == "paused").collect();
            }
        }
        Longhand::TransitionProperty => {
            if let Value::Names(names) = &decl.value {
                transition_mut(style).properties.clone_from(names);
            }
        }
        Longhand::TransitionDuration => {
            if let Value::Times(times) = &decl.value {
                transition_mut(style).durations.clone_from(times);
            }
        }
        Longhand::TransitionDelay => {
            if let Value::Times(times) = &decl.value {
                transition_mut(style).delays.clone_from(times);
            }
        }
        Longhand::TransitionBehavior => {
            if let Value::Names(names) = &decl.value {
                transition_mut(style).discrete =
                    names.iter().map(|name| name == "allow-discrete").collect();
            }
        }
        Longhand::TransitionTimingFunction => {
            if let Value::Easings(easings) = &decl.value {
                transition_mut(style).easings.clone_from(easings);
            }
        }
        Longhand::Filter => {
            if let Value::Filter(list) = &decl.value {
                let px = |length| match length_px(length, fs, cx) {
                    Size::Px(px) => px,
                    _ => 0.0,
                };
                style.filter =
                    (!list.is_empty()).then(|| list.iter().cloned().map(|f| f.map(px)).collect());
            }
        }
        Longhand::Transform => {
            if let Value::Transform(list) = &decl.value {
                style.transform = if list.is_empty() {
                    None
                } else {
                    Some(
                        list.iter()
                            .map(|function| function.map(|length| length_px(length, fs, cx)))
                            .collect(),
                    )
                };
            }
        }
        Longhand::TransformBox => {
            style.transform_box = match ident {
                "fill-box" | "content-box" => crate::svg::TransformBox::FillBox,
                "stroke-box" | "border-box" => crate::svg::TransformBox::StrokeBox,
                _ => crate::svg::TransformBox::ViewBox,
            };
        }
        // Résolues par la cascade, avant toute autre propriété.
        Longhand::All | Longhand::Custom | Longhand::Pending => {}
        Longhand::BackgroundImage | Longhand::MaskImage => {
            if let Value::Images(list) = &decl.value {
                let drawn = list
                    .iter()
                    .any(|image| !matches!(image, crate::background::BgImage::None));
                let present = if is_mask(property) {
                    style.mask.is_some()
                } else {
                    style.background.is_some()
                };
                // `none` sur un élément sans fond ni masque : rien à retenir.
                if drawn || present {
                    let images = list
                        .iter()
                        .map(|image| image.map(|length| length_px(length, fs, cx)))
                        .collect();
                    layers_mut(style, property).images = images;
                }
            }
        }
        Longhand::BackgroundPosition | Longhand::MaskPosition => {
            if let Value::Positions(list) = &decl.value {
                let positions = list
                    .iter()
                    .map(|(x, y)| {
                        (
                            x.map(|length| length_px(length, fs, cx)),
                            y.map(|length| length_px(length, fs, cx)),
                        )
                    })
                    .collect();
                layers_mut(style, property).positions = positions;
            }
        }
        Longhand::BackgroundSize | Longhand::MaskSize => {
            if let Value::BgSizes(list) = &decl.value {
                let sizes = list
                    .iter()
                    .map(|size| size.map(|length| length_px(length, fs, cx)))
                    .collect();
                layers_mut(style, property).sizes = sizes;
            }
        }
        Longhand::BackgroundRepeat | Longhand::MaskRepeat => {
            if let Value::Repeats(list) = &decl.value {
                layers_mut(style, property).repeats.clone_from(list);
            }
        }
        Longhand::BackgroundOrigin | Longhand::BackgroundClip => {
            if let Value::Boxes(list) = &decl.value {
                let target = background_mut(style);
                if property == Longhand::BackgroundOrigin {
                    target.origins.clone_from(list);
                } else {
                    target.clips.clone_from(list);
                }
            }
        }
        Longhand::Content => {
            if let Value::Content(items) = &decl.value {
                style.content = items.as_deref().map(Arc::from);
            }
        }
        Longhand::BoxShadow => {
            if let Value::Shadows(list) = &decl.value {
                style.box_shadow = if list.is_empty() {
                    None
                } else {
                    Some(
                        list.iter()
                            .map(|shadow| shadow.map(|length| length_px(length, fs, cx)))
                            .collect(),
                    )
                };
            }
        }
        Longhand::Fill | Longhand::Stroke => {
            if let Value::Paint(paint) = &decl.value {
                let svg = Arc::make_mut(&mut style.svg);
                if property == Longhand::Fill {
                    svg.fill = paint.clone();
                } else {
                    svg.stroke = paint.clone();
                }
            }
        }
        Longhand::StrokeWidth | Longhand::StrokeDashoffset => {
            if let Value::Length(l) = &decl.value {
                let px = length_px(*l, fs, cx).resolve(0.0).unwrap_or(0.0);
                let svg = Arc::make_mut(&mut style.svg);
                if property == Longhand::StrokeWidth {
                    svg.stroke_width = px.max(0.0);
                } else {
                    svg.dash_offset = px;
                }
            }
        }
        Longhand::FillOpacity | Longhand::StrokeOpacity | Longhand::StrokeMiterlimit => {
            if let Value::Number(n) = &decl.value {
                let svg = Arc::make_mut(&mut style.svg);
                match property {
                    Longhand::FillOpacity => svg.fill_opacity = *n,
                    Longhand::StrokeOpacity => svg.stroke_opacity = *n,
                    _ => svg.miter_limit = *n,
                }
            }
        }
        Longhand::FillRule => Arc::make_mut(&mut style.svg).even_odd = ident == "evenodd",
        Longhand::StrokeLinecap => {
            Arc::make_mut(&mut style.svg).line_cap = match ident {
                "round" => SvgLineCap::Round,
                "square" => SvgLineCap::Square,
                _ => SvgLineCap::Butt,
            };
        }
        Longhand::StrokeLinejoin => {
            Arc::make_mut(&mut style.svg).line_join = match ident {
                "round" => SvgLineJoin::Round,
                "bevel" => SvgLineJoin::Bevel,
                _ => SvgLineJoin::Miter,
            };
        }
        Longhand::StrokeDasharray => {
            if let Value::Numbers(list) = &decl.value {
                Arc::make_mut(&mut style.svg).dash_array = list.as_slice().into();
            }
        }
        Longhand::Translate | Longhand::Rotate | Longhand::Scale => {
            if let Value::Transform(list) = &decl.value {
                let value = list
                    .first()
                    .map(|function| function.map(|length| length_px(length, fs, cx)));
                match property {
                    Longhand::Translate => style.translate = value,
                    Longhand::Rotate => style.rotate = value,
                    _ => style.scale = value,
                }
            }
        }
        Longhand::TransformOriginX | Longhand::TransformOriginY => {
            if let Value::Length(l) = &decl.value {
                let size = length_px(*l, fs, cx);
                if property == Longhand::TransformOriginX {
                    style.transform_origin.0 = size;
                } else {
                    style.transform_origin.1 = size;
                }
            }
        }
        Longhand::Perspective => {
            style.perspective = match &decl.value {
                Value::Length(l) => length_px(*l, fs, cx).resolve(0.0),
                _ => None,
            };
        }
        Longhand::PerspectiveOriginX | Longhand::PerspectiveOriginY => {
            if let Value::Length(l) = &decl.value {
                let size = length_px(*l, fs, cx);
                if property == Longhand::PerspectiveOriginX {
                    style.perspective_origin.0 = size;
                } else {
                    style.perspective_origin.1 = size;
                }
            }
        }
        Longhand::AspectRatio => {
            style.aspect_ratio = match &decl.value {
                Value::Number(ratio) if *ratio > 0.0 => Some(*ratio),
                // `auto <ratio>`.
                Value::Numbers(ratio) => ratio.first().copied(),
                _ => None,
            };
            style.own_ratio_first = matches!(decl.value, Value::Numbers(_));
        }
        Longhand::Height => {
            style.height = size_of(&decl.value, fs, cx);
            style.set_stretch(property, ident);
        }
        Longhand::MinWidth => {
            style.min_width = limit_of(&decl.value, fs, cx);
            style.set_stretch(property, ident);
        }
        Longhand::MaxWidth => {
            style.max_width = limit_of(&decl.value, fs, cx);
            style.set_stretch(property, ident);
        }
        Longhand::MinHeight => {
            style.min_height = size_of(&decl.value, fs, cx);
            style.set_stretch(property, ident);
        }
        Longhand::MaxHeight => {
            style.max_height = size_of(&decl.value, fs, cx);
            style.set_stretch(property, ident);
        }
        Longhand::BoxSizing => style.border_box = ident == "border-box",
        Longhand::Position => {
            style.position = match ident {
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
                "fixed" => Position::Fixed,
                "sticky" => Position::Sticky,
                _ => Position::Static,
            };
        }
        Longhand::Inset(side) => style.inset.set(side, size_of(&decl.value, fs, cx)),
        Longhand::Float => {
            style.float = match ident {
                "left" | "inline-start" => Float::Left,
                "right" | "inline-end" => Float::Right,
                _ => Float::None,
            };
        }
        Longhand::Clear => {
            style.clear = match ident {
                "left" | "inline-start" => Clear::Left,
                "right" | "inline-end" => Clear::Right,
                "both" => Clear::Both,
                _ => Clear::None,
            };
        }
        Longhand::TextOverflow => style.ellipsis = ident == "ellipsis",
        Longhand::LineClamp => {
            style.line_clamp = match &decl.value {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a positive integer, checked when parsed"
                )]
                Value::Number(n) => Some(*n as u32),
                _ => None,
            };
        }
        Longhand::BoxOrient => {
            style.box_vertical = matches!(ident, "vertical" | "block-axis");
        }
        Longhand::ZIndex => {
            style.z_index = match &decl.value {
                #[expect(clippy::cast_possible_truncation, reason = "entier validé à l'analyse")]
                Value::Number(n) => Some(*n as i32),
                _ => None,
            };
        }
        Longhand::Order => {
            if let Value::Number(n) = &decl.value {
                #[expect(clippy::cast_possible_truncation, reason = "entier validé à l'analyse")]
                {
                    style.order = *n as i32;
                }
            }
        }
        Longhand::TransformStyle => style.preserves_depth = ident == "preserve-3d",
        Longhand::BackfaceVisibility => style.hides_back = ident == "hidden",
        Longhand::ObjectFit => {
            style.object_fit = match ident {
                "contain" => ObjectFit::Contain,
                "cover" => ObjectFit::Cover,
                "none" => ObjectFit::None,
                "scale-down" => ObjectFit::ScaleDown,
                _ => ObjectFit::Fill,
            };
        }
        Longhand::ObjectPosition => {
            if let Value::Positions(list) = &decl.value
                && let [(x, y)] = list.as_slice()
            {
                style.object_position = (
                    x.map(|length| length_px(length, fs, cx)),
                    y.map(|length| length_px(length, fs, cx)),
                );
            }
        }
        Longhand::ContainerType => {
            style.container_type = match ident {
                "inline-size" => ContainerType::InlineSize,
                "size" => ContainerType::Size,
                _ => ContainerType::Normal,
            };
        }
        Longhand::ContainerName => {
            if let Value::Names(names) = &decl.value {
                style.container_name = (!names.is_empty()).then(|| Arc::from(names.as_slice()));
            }
        }
        Longhand::OverscrollX | Longhand::OverscrollY => {
            let overscroll = match ident {
                "contain" => Overscroll::Contain,
                "none" => Overscroll::None,
                _ => Overscroll::Auto,
            };
            if property == Longhand::OverscrollX {
                style.overscroll_x = overscroll;
            } else {
                style.overscroll_y = overscroll;
            }
        }
        Longhand::OverflowX | Longhand::OverflowY => {
            let overflow = match ident {
                "hidden" => Overflow::Hidden,
                "clip" => Overflow::Clip,
                "scroll" => Overflow::Scroll,
                "auto" => Overflow::Auto,
                _ => Overflow::Visible,
            };
            if property == Longhand::OverflowX {
                style.overflow_x = overflow;
            } else {
                style.overflow_y = overflow;
            }
        }
        Longhand::PointerEvents => style.pointer_events = ident != "none",
        Longhand::Visibility => {
            style.visibility = match ident {
                "hidden" => Visibility::Hidden,
                "collapse" => Visibility::Collapse,
                _ => Visibility::Visible,
            };
        }
        Longhand::Opacity => {
            if let Value::Number(n) = &decl.value {
                style.opacity = *n;
            }
        }
        Longhand::FlexDirection => {
            style.flex_direction = match ident {
                "row-reverse" => FlexDirection::RowReverse,
                "column" => FlexDirection::Column,
                "column-reverse" => FlexDirection::ColumnReverse,
                _ => FlexDirection::Row,
            };
        }
        Longhand::FlexWrap => {
            style.flex_wrap = match ident {
                "wrap" => FlexWrap::Wrap,
                "wrap-reverse" => FlexWrap::WrapReverse,
                _ => FlexWrap::NoWrap,
            };
        }
        Longhand::FlexGrow => {
            if let Value::Number(n) = &decl.value {
                style.flex_grow = *n;
            }
        }
        Longhand::FlexShrink => {
            if let Value::Number(n) = &decl.value {
                style.flex_shrink = *n;
            }
        }
        Longhand::FlexBasis => {
            style.flex_basis = match ident {
                "content" => None,
                _ => Some(size_of(&decl.value, fs, cx)),
            };
        }
        Longhand::JustifyContent => style.justify_content = Alignment::parse(ident),
        Longhand::AlignItems => style.align_items = Alignment::parse(ident),
        Longhand::AlignSelf => style.align_self = Alignment::parse_self(ident),
        Longhand::AlignContent => {
            // As in Chromium, whole lines or rows do not go to the end.
            style.align_content = match ident {
                "last baseline" => Alignment::Baseline,
                ident => Alignment::parse(ident),
            };
        }
        Longhand::RowGap => style.row_gap = size_of(&decl.value, fs, cx),
        Longhand::ColumnGap => style.column_gap = size_of(&decl.value, fs, cx),
        Longhand::GridTemplateColumns | Longhand::GridTemplateRows => {
            if let Value::Tracks(list) = &decl.value {
                let computed = Arc::new(list.map(|l| length_px(l, fs, cx)));
                if property == Longhand::GridTemplateColumns {
                    style.grid_template_columns = computed;
                } else {
                    style.grid_template_rows = computed;
                }
            }
        }
        Longhand::GridAutoColumns | Longhand::GridAutoRows => {
            if let Value::TrackSizes(sizes) = &decl.value {
                let list = TrackList {
                    entries: sizes
                        .iter()
                        .map(|t| crate::grid::TrackEntry::Track(*t))
                        .collect(),
                }
                .map(|l| length_px(l, fs, cx));
                let computed: Arc<[TrackSize<Size>]> = list
                    .entries
                    .into_iter()
                    .filter_map(|entry| match entry {
                        crate::grid::TrackEntry::Track(track) => Some(track),
                        _ => None,
                    })
                    .collect();
                if property == Longhand::GridAutoColumns {
                    style.grid_auto_columns = computed;
                } else {
                    style.grid_auto_rows = computed;
                }
            }
        }
        Longhand::GridAutoFlow => {
            style.grid_auto_flow_column = ident.starts_with("column");
            style.grid_auto_flow_dense = ident.ends_with("dense");
        }
        Longhand::GridRowStart
        | Longhand::GridRowEnd
        | Longhand::GridColumnStart
        | Longhand::GridColumnEnd => {
            if let Value::Line(line) = &decl.value {
                let target = match property {
                    Longhand::GridRowStart => &mut style.grid_row_start,
                    Longhand::GridRowEnd => &mut style.grid_row_end,
                    Longhand::GridColumnStart => &mut style.grid_column_start,
                    _ => &mut style.grid_column_end,
                };
                *target = line.clone();
            }
        }
        Longhand::GridTemplateAreas => {
            if let Value::Areas(areas) = &decl.value {
                style.grid_template_areas = Arc::new(areas.clone());
            }
        }
        Longhand::JustifyItems => style.justify_items = Alignment::parse(ident),
        Longhand::JustifySelf => style.justify_self = Alignment::parse(ident),
        Longhand::BorderSpacingH | Longhand::BorderSpacingV => {
            if let Value::Length(l) = &decl.value
                && let Size::Px(v) = length_px(*l, fs, cx)
            {
                if property == Longhand::BorderSpacingH {
                    style.border_spacing.0 = v;
                } else {
                    style.border_spacing.1 = v;
                }
            }
        }
        Longhand::BorderCollapse => style.border_collapse = ident == "collapse",
        Longhand::TableLayout => style.table_layout_fixed = ident == "fixed",
        Longhand::CaptionSide => style.caption_bottom = ident == "bottom",
        Longhand::VerticalAlign => {
            style.vertical_align = match (ident, &decl.value) {
                ("top", _) => VerticalAlign::Top,
                ("text-top", _) => VerticalAlign::TextTop,
                ("middle", _) => VerticalAlign::Middle,
                ("bottom", _) => VerticalAlign::Bottom,
                ("text-bottom", _) => VerticalAlign::TextBottom,
                ("sub", _) => VerticalAlign::Sub,
                ("super", _) => VerticalAlign::Super,
                (_, Value::Length(l)) => match length_px(*l, fs, cx) {
                    Size::Px(v) => VerticalAlign::Offset(v),
                    // Un pourcentage se rapporte à la hauteur de ligne.
                    other => {
                        VerticalAlign::Offset(other.resolve(style.line_height_px()).unwrap_or(0.0))
                    }
                },
                _ => VerticalAlign::Baseline,
            };
        }
        Longhand::ListStyleType => {
            style.list_text = match &decl.value {
                Value::Content(items) => items.as_deref().map(Arc::from),
                _ => None,
            };
            style.list_style = match ident {
                "none" => ListStyle::None,
                "circle" => ListStyle::Circle,
                "square" => ListStyle::Square,
                "decimal" => ListStyle::Decimal,
                "disclosure-open" => ListStyle::DisclosureOpen,
                "disclosure-closed" => ListStyle::DisclosureClosed,
                _ => ListStyle::Disc,
            };
        }
        Longhand::ListStylePosition => style.list_inside = ident == "inside",
    }
}

static UA_SHEET: LazyLock<Stylesheet> = LazyLock::new(|| parse_stylesheet(include_str!("ua.css")));

/// The attributes the browser's own style sheet reads (see
/// [`Stylesheet::attributes`]).
#[must_use]
pub fn ua_attributes() -> &'static [String] {
    &UA_SHEET.attributes
}

/// Attributs de présentation SVG repris tels quels comme déclarations.
const SVG_PRESENTATION: [&str; 20] = [
    "font-family",
    "font-weight",
    "font-style",
    "fill",
    "stroke",
    "stroke-width",
    "fill-opacity",
    "stroke-opacity",
    "stop-color",
    "stop-opacity",
    "fill-rule",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "opacity",
    "color",
    "display",
    "visibility",
];

/// Indications de présentation issues des attributs HTML (`bgcolor`, `align`…).
///
/// `table` : le tableau auquel appartient une cellule, dont dépend sa marge
/// intérieure (`cellpadding`).
fn presentational_hints(
    el: &ElementData,
    table: Option<&ElementData>,
    quirks: bool,
) -> Vec<Declaration> {
    let mut css = String::new();
    let mut push = |property: &str, value: &str| {
        // Les valeurs passent par l'analyseur CSS : rien d'invalide n'est accepté.
        if !value.contains([';', '{', '}']) {
            css.push_str(property);
            css.push(':');
            css.push_str(value);
            css.push(';');
        }
    };
    let dimension = |v: &str| {
        let v = v.trim();
        if v.ends_with('%') {
            v.to_owned()
        } else {
            format!("{}px", v.trim_end_matches("px"))
        }
    };
    if el.ns == rutilium_dom::Namespace::Svg {
        // Attributs de présentation SVG : chacun vaut la propriété de même nom.
        for name in SVG_PRESENTATION {
            if let Some(v) = el.attr(name) {
                push(name, v.trim());
            }
        }
        // Un corps sans unité compte en pixels.
        if let Some(v) = el.attr("font-size") {
            let v = v.trim();
            if v.parse::<f32>().is_ok() {
                push("font-size", &format!("{v}px"));
            } else {
                push("font-size", v);
            }
        }
        // L'origine des transformations d'un élément SVG est celle de son
        // repère, pas son centre.
        if el.name != "svg" {
            push("transform-origin", "0 0");
        }
        if let Some(v) = el.attr("transform-origin") {
            // Un nombre sans unité compte en unités de l'utilisateur.
            let value: Vec<String> = v
                .split_whitespace()
                .map(|part| {
                    if part.parse::<f32>().is_ok() {
                        format!("{part}px")
                    } else {
                        part.to_owned()
                    }
                })
                .collect();
            push("transform-origin", &value.join(" "));
        }
        // Un `<svg>` sans largeur ni hauteur n'a pas de taille propre,
        // mais son `viewBox` lui donne des proportions.
        if el.name == "svg"
            && !(el.attr("width").is_some() && el.attr("height").is_some())
            && let Some(v) = el.attr("viewBox")
        {
            let numbers: Vec<f32> = v
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse().ok())
                .collect();
            if let [_, _, w, h] = numbers[..]
                && w > 0.0
                && h > 0.0
            {
                push("aspect-ratio", &format!("auto {w} / {h}"));
            }
        }
        if el.name == "svg" {
            for name in ["width", "height"] {
                if let Some(v) = el.attr(name) {
                    let v = v.trim();
                    // Un nombre sans unité compte en pixels.
                    if v.parse::<f32>().is_ok() {
                        push(name, &format!("{v}px"));
                    } else {
                        push(name, v);
                    }
                }
            }
        }
    }
    if let Some(color) = el.attr("bgcolor").and_then(legacy_color) {
        push("background-color", &color);
    }
    match el.name.as_str() {
        "font" => {
            if let Some(color) = el.attr("color").and_then(legacy_color) {
                push("color", &color);
            }
        }
        "body" => {
            if let Some(color) = el.attr("text").and_then(legacy_color) {
                push("color", &color);
            }
        }
        "img" | "table" | "td" | "th" | "video" | "iframe" | "hr" | "col" | "colgroup" => {
            if let Some(v) = el.attr("width") {
                push("width", &dimension(v));
            }
            if let Some(v) = el.attr("height") {
                push("height", &dimension(v));
            }
            // Together, they give the ratio of a picture that is not there
            // yet (HTML §15.4.3).
            let number = |name: &str| {
                let value = el.attr(name)?.trim().parse::<f32>().ok()?;
                (value > 0.0).then_some(value)
            };
            if matches!(el.name.as_str(), "img" | "video")
                && let (Some(w), Some(h)) = (number("width"), number("height"))
            {
                push("aspect-ratio", &format!("auto {w} / {h}"));
            }
        }
        _ => {}
    }
    if el.name == "table" && quirks {
        // Quirks mode: a table takes none of this from around it (HTML §15.3.8).
        for property in [
            "font-weight",
            "font-style",
            "font-size",
            "line-height",
            "white-space",
            "text-align",
        ] {
            push(property, "initial");
        }
    }
    if el.name == "table" {
        if let Some(v) = el.attr("cellspacing") {
            push("border-spacing", &dimension(v));
        }
        if let Some(v) = el.attr("border") {
            // `border` without a number counts for 1.
            let width = leading_integer(v).unwrap_or(1);
            push("border-width", &format!("{width}px"));
            push("border-style", "outset");
        }
        if let Some(color) = el.attr("bordercolor").and_then(legacy_color) {
            push("border-color", &color);
            if has_border(el) {
                push("border-style", "solid");
            }
        }
        if el
            .attr("align")
            .is_some_and(|v| v.eq_ignore_ascii_case("center"))
        {
            push("margin-left", "auto");
            push("margin-right", "auto");
        }
    }
    if matches!(el.name.as_str(), "td" | "th") {
        if let Some(v) = table.and_then(|t| t.attr("cellpadding")) {
            push("padding", &dimension(v));
        }
        if let Some(table) = table
            && let Some(color) = table.attr("bordercolor").and_then(legacy_color)
        {
            push("border-color", &color);
            if has_border(table) {
                push("border-style", "solid");
            }
        }
        if el.attr("nowrap").is_some() {
            push("white-space", "nowrap");
        }
    }
    if el.name == "hr" {
        let color = el.attr("color").and_then(legacy_color);
        if color.is_some() || el.attr("noshade").is_some() {
            let color = color.as_deref().unwrap_or("gray");
            push("border-style", "solid");
            push("border-color", color);
            push("background-color", color);
        }
        // The border counts in the size.
        match el.attr("size").and_then(leading_integer) {
            Some(size @ 2..) => push("height", &format!("{}px", size - 2)),
            Some(_) => push("border-bottom-width", "0"),
            None => {}
        }
    }
    if el.name == "img"
        && let Some(width @ 1..) = el.attr("border").and_then(leading_integer)
    {
        push("border-width", &format!("{width}px"));
        push("border-style", "solid");
    }
    if el.name == "iframe" && el.attr("frameborder").is_some_and(|v| !starts_over_zero(v)) {
        push("border-width", "0");
    }
    if el.name == "tr"
        && let Some(v) = el.attr("height")
    {
        push("height", &dimension(v));
    }
    if matches!(
        el.name.as_str(),
        "td" | "th" | "tr" | "tbody" | "thead" | "tfoot"
    ) && let Some(v) = el.attr("valign")
    {
        push("vertical-align", &v.to_ascii_lowercase());
    }
    if matches!(
        el.name.as_str(),
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "td" | "th"
    ) && let Some(v) = el.attr("align")
    {
        let v = v.trim().to_ascii_lowercase();
        // On these, `align` also places the blocks they hold (HTML §15.3.3).
        let blocks = matches!(el.name.as_str(), "div" | "td" | "th");
        match v.as_str() {
            "left" | "right" | "center" if blocks => push("text-align", &format!("-webkit-{v}")),
            "middle" if blocks => push("text-align", "-webkit-center"),
            _ => push("text-align", &v),
        }
    }
    if css.is_empty() {
        Vec::new()
    } else {
        parse_declarations(&tokenize(&css))
    }
}

/// True if the number that starts `value` is not zero; `no` has none.
fn starts_over_zero(value: &str) -> bool {
    let digits = value.trim_start().trim_start_matches(['+', '-']);
    let digits = digits.split(|c: char| !c.is_ascii_digit()).next();
    digits.is_some_and(|digits| digits.contains(|c| c != '0'))
}

/// Whole number that starts `value`, whatever follows it: `5px` is 5
/// (HTML §2.3.4.2). `None` without one.
fn leading_integer(value: &str) -> Option<u32> {
    let digits = value.trim_ascii_start();
    let digits = digits.strip_prefix('+').unwrap_or(digits);
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse().ok()
}

/// Whether the `border` attribute of a table gives one to its cells.
fn has_border(table: &ElementData) -> bool {
    table
        .attr("border")
        .is_some_and(|v| leading_integer(v) != Some(0))
}

/// Colour of an attribute such as `bgcolor`, written for CSS: old pages write
/// `ff6600`, and any text is a colour (HTML §2.3.6, legacy colour values).
fn legacy_color(value: &str) -> Option<String> {
    let value = value.trim_matches(|c: char| c.is_ascii_whitespace());
    if value.is_empty() || value.eq_ignore_ascii_case("transparent") {
        return None;
    }
    let plain = value.bytes().all(|b| b.is_ascii_alphabetic());
    if plain && crate::values::named_color(&value.to_ascii_lowercase()).is_some() {
        return Some(value.to_owned());
    }
    let digits = value.strip_prefix('#').unwrap_or(value);
    let hexadecimal = digits.bytes().all(|b| b.is_ascii_hexdigit());
    if value.starts_with('#') && digits.len() == 3 && hexadecimal {
        return Some(value.to_owned());
    }
    // A character beyond the basic plane counts for two.
    let mut digits: Vec<char> = value
        .chars()
        .flat_map(|c| std::iter::repeat_n(if c.len_utf16() == 2 { '0' } else { c }, c.len_utf16()))
        .take(128)
        .collect();
    if digits[0] == '#' {
        digits.remove(0);
    }
    for digit in &mut digits {
        if !digit.is_ascii_hexdigit() {
            *digit = '0';
        }
    }
    while digits.is_empty() || !digits.len().is_multiple_of(3) {
        digits.push('0');
    }
    let length = digits.len() / 3;
    let mut parts: Vec<&[char]> = digits
        .chunks(length)
        .map(|part| &part[length.saturating_sub(8)..])
        .collect();
    while parts[0].len() > 2 && parts.iter().all(|part| part[0] == '0') {
        for part in &mut parts {
            *part = &part[1..];
        }
    }
    let mut color = String::from("#");
    for part in parts {
        if part.len() == 1 {
            color.push('0');
        }
        color.extend(part.iter().take(2));
    }
    Some(color)
}

/// A declaration in the cascade.
struct Matched<'a> {
    /// Rang d'origine.
    rank: u8,
    /// Number of its cascade layer ([`LayerNumbers`]), [`UNLAYERED`] or
    /// [`STYLE_ATTRIBUTE`].
    layer: u32,
    specificity: u32,
    order: u32,
    declaration: &'a Declaration,
}

/// Layer of the presentational hints (`width="44"`), under all the others.
const HINTS: u32 = 0;
/// Lowest number of the layers of the sheets.
const FIRST_LAYER: u32 = HINTS + 1;
/// Layer of the rules that stand in none.
const UNLAYERED: u32 = u32::MAX - 1;
/// Layer of the `style` attribute, over all those of the rules.
const STYLE_ATTRIBUTE: u32 = u32::MAX;

/// Sorts `matched` from the weakest declaration to the strongest. A later
/// layer wins over an earlier one, and the rules without a layer over all;
/// between `!important` declarations, the other way round.
fn sort_cascade(matched: &mut [Matched<'_>]) {
    matched.sort_by_key(|m| {
        let layer = if m.declaration.important && m.layer != STYLE_ATTRIBUTE {
            UNLAYERED - m.layer
        } else {
            m.layer
        };
        (m.rank, layer, m.specificity, m.order)
    });
}

/// Where a declaration stands in the cascade: rank of its origin, number of its
/// layer.
pub(crate) type Rung = (u8, u32);

/// Whether a `revert-layer` that wins at `from` discards the declarations of
/// its property at `rung`: those of its layer and above. An `!important` one
/// goes back under the normal declarations of its layer, and so discards all
/// that stand between; that of the `style` attribute only leaves it.
///
/// A `revert` discards those of the page, whatever their layer.
pub(crate) fn discards(from: Rung, rung: Rung, whole_origin: bool) -> bool {
    if whole_origin {
        return rung.0 != RANK_AGENT && rung.0 != RANK_AGENT_IMPORTANT;
    }
    let (rank, layer) = from;
    if layer == STYLE_ATTRIBUTE {
        rung.1 == STYLE_ATTRIBUTE
    } else {
        rung >= (rank.min(RANK_AGENT_IMPORTANT - rank), layer)
    }
}

/// Whether the declaration takes the value of a weaker one.
fn reverts(declaration: &Declaration) -> bool {
    matches!(declaration.value, Value::RevertLayer | Value::Revert)
}

/// Removes from `list`, sorted in the order of the cascade, what each
/// winning `revert-layer` or `revert` [`discards`].
fn revert_layers(list: &mut Vec<(u8, u32, &Declaration)>) {
    let mut properties: Vec<Longhand> = Vec::new();
    for (.., d) in list.iter() {
        if reverts(d) && !properties.contains(&d.property) {
            properties.push(d.property);
        }
    }
    for property in properties {
        while let Some((rank, layer, d)) = list
            .iter()
            .rfind(|(.., d)| d.property == property)
            .filter(|(.., d)| reverts(d))
        {
            let from = (*rank, *layer);
            let whole_origin = matches!(d.value, Value::Revert);
            list.retain(|(rank, layer, d)| {
                d.property != property || !discards(from, (*rank, *layer), whole_origin)
            });
        }
    }
}

/// The declaration that wins for each property, in a `list` sorted in the
/// order of the cascade that holds some `all`.
fn winners(list: &[(u8, u32, &Declaration)]) -> Vec<(u8, Declaration)> {
    let every = crate::properties::all_longhands();
    // Nothing goes back beyond the last `all` that gives a value, unless
    // something after it reverts.
    let last = list
        .iter()
        .rposition(|(.., d)| d.property == Longhand::All && !reverts(d));
    let list = last
        .filter(|last| !list[*last..].iter().any(|(.., d)| reverts(d)))
        .map_or(list, |last| {
            let kept = list[..last]
                .iter()
                .any(|(.., d)| !every.contains(&d.property) && d.property != Longhand::All);
            if kept { list } else { &list[last..] }
        });
    // For a property that only `all` names, `own` is `None`.
    let winner = |own: Option<Longhand>| {
        let spelled = own.is_none_or(|own| every.contains(&own));
        let mut left: Vec<&(u8, u32, &Declaration)> = list
            .iter()
            .filter(|(.., d)| Some(d.property) == own || spelled && d.property == Longhand::All)
            .collect();
        while let Some((rank, layer, d)) = left.last() {
            if !reverts(d) {
                return Some((*rank, *d));
            }
            let (from, whole_origin) = ((*rank, *layer), matches!(d.value, Value::Revert));
            left.retain(|(rank, layer, _)| !discards(from, (*rank, *layer), whole_origin));
        }
        None
    };
    let mut named: Vec<Longhand> = Vec::new();
    for (.., d) in list {
        if d.property != Longhand::All && !named.contains(&d.property) {
            named.push(d.property);
        }
    }
    let mut out = Vec::with_capacity(every.len());
    let mut add = |property: Longhand, rank: u8, d: &Declaration| {
        let (value, important) = (d.value.clone(), d.important);
        out.push((
            rank,
            Declaration {
                property,
                value,
                important,
            },
        ));
    };
    for property in &named {
        if let Some((rank, d)) = winner(Some(*property)) {
            add(*property, rank, d);
        }
    }
    if let Some((rank, d)) = winner(None) {
        for property in every.iter().filter(|property| !named.contains(property)) {
            add(*property, rank, d);
        }
    }
    out
}

/// A selector of a sheet: rank of its rule, and its own rank in the list of
/// that rule.
type Ranks = (u32, u32);

/// A selector in a bucket of a [`RuleIndex`], with the names it asks for. They
/// stand here so that a selector is put aside without reading it: on a large
/// page an element meets some 200 of them, in as many places of the memory,
/// of which 7 match.
#[derive(Clone, Copy, Debug)]
struct Line {
    ranks: Ranks,
    wanted: Wanted,
}

/// The selectors of the active rules of a sheet, by what their subject must
/// be: an element only tries those filed under its identifier, its classes,
/// its attributes and its name, and those that ask for none of these.
#[derive(Clone, Debug, Default)]
struct RuleIndex {
    ids: Table<Box<str>, Vec<Line>>,
    classes: Table<Box<str>, Vec<Line>>,
    tags: Table<Box<str>, Vec<Line>>,
    /// Selectors whose subject asks for an attribute, by its lower-case name.
    attrs: Table<Box<str>, Vec<Line>>,
    /// Selectors whose subject is `:root`.
    root: Vec<Line>,
    any: Vec<Line>,
    /// Selectors of the host of the tree of the sheet (`:host`), and of what
    /// its slots receive (`::slotted()`): the rest never matches these.
    hosts: Vec<Ranks>,
    slotted: Vec<Ranks>,
    /// Ranks of all the rules here.
    all: Vec<usize>,
}

/// What a sheet says of the elements, and of their generated content.
type Indexes = (RuleIndex, RuleIndex);

/// Files `line` under `name`.
fn file_under(map: &mut Table<Box<str>, Vec<Line>>, name: &str, line: Line) {
    if let Some(bucket) = map.get_mut(name) {
        bucket.push(line);
    } else {
        map.insert(name.into(), vec![line]);
    }
}

impl RuleIndex {
    /// Files the selectors of the rules `active` of `rules` that `keeps`
    /// takes.
    fn new(
        rules: &[crate::stylesheet::Rule],
        active: Vec<usize>,
        keeps: impl Fn(&Selector) -> bool,
    ) -> Self {
        use crate::selector::SubjectKey;
        let mut index = Self::default();
        for &at in &active {
            let (Some(rule), Ok(rank)) = (rules.get(at), u32::try_from(at)) else {
                continue;
            };
            for (selector, place) in rule.selectors.iter().zip(0_u32..) {
                if !keeps(selector) {
                    continue;
                }
                let ranks = (rank, place);
                let (of_host, of_slotted) = (selector.is_of_host(), selector.is_of_slotted());
                if of_host {
                    index.hosts.push(ranks);
                }
                if of_slotted {
                    index.slotted.push(ranks);
                }
                if of_host || of_slotted {
                    continue;
                }
                let wanted = selector.wanted();
                let line = Line { ranks, wanted };
                selector.each_subject_key(&mut |key| match key {
                    SubjectKey::Id(id) => file_under(&mut index.ids, id, line),
                    SubjectKey::Class(class) => file_under(&mut index.classes, class, line),
                    SubjectKey::Tag(tag) => file_under(&mut index.tags, tag, line),
                    SubjectKey::Attr(name) => file_under(&mut index.attrs, name, line),
                    SubjectKey::Root => index.root.push(line),
                    SubjectKey::Any => index.any.push(line),
                });
            }
        }
        index.all = active;
        index
    }

    /// The selectors that can match the element at `place`, in the order of
    /// the sheet.
    fn candidates(&self, place: &Place<'_>, out: &mut Vec<Ranks>) {
        let element = place.element;
        out.clear();
        let mut take = |lines: &[Line]| {
            out.extend(
                lines
                    .iter()
                    .filter(|line| line.wanted.can_be(&place.around))
                    .map(|line| line.ranks),
            );
        };
        take(&self.any);
        if place.top {
            take(&self.root);
        }
        if !self.attrs.is_empty() {
            for attr in &element.attrs {
                // A selector names an attribute by its whole name
                // (`[xlink\:href]`) or, with `*|`, by its local name.
                let local = attr.local();
                let whole = (local.len() != attr.name.len()).then_some(attr.name.as_str());
                for name in std::iter::once(local).chain(whole) {
                    let lines = if name.bytes().any(|b| b.is_ascii_uppercase()) {
                        self.attrs.get(name.to_ascii_lowercase().as_str())
                    } else {
                        self.attrs.get(name)
                    };
                    take(lines.map_or(&[], Vec::as_slice));
                }
            }
        }
        if !self.ids.is_empty()
            && let Some(lines) = element.id().and_then(|id| self.ids.get(id))
        {
            take(lines);
        }
        if !self.classes.is_empty() {
            for class in element.classes() {
                take(self.classes.get(class).map_or(&[], Vec::as_slice));
            }
        }
        if !self.tags.is_empty() {
            // The names of the selectors are in lower case.
            let lines = if element.name.bytes().any(|b| b.is_ascii_uppercase()) {
                self.tags.get(element.name.to_ascii_lowercase().as_str())
            } else {
                self.tags.get(element.name.as_str())
            };
            take(lines.map_or(&[], Vec::as_slice));
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// The selectors of `ranks` that are of one rule, for each rule.
fn by_rule<'a, 'r>(
    rules: &'a [crate::stylesheet::Rule],
    ranks: &'r [Ranks],
) -> impl Iterator<
    Item = (
        &'a crate::stylesheet::Rule,
        impl Iterator<Item = &'a Selector> + 'r,
    ),
>
where
    'a: 'r,
{
    ranks.chunk_by(|a, b| a.0 == b.0).filter_map(|group| {
        let rule = rules.get(usize::try_from(group.first()?.0).ok()?)?;
        let selectors = group
            .iter()
            .filter_map(|(_, place)| rule.selectors.get(usize::try_from(*place).ok()?));
        Some((rule, selectors))
    })
}

/// Ce qu'un élément est pour la feuille dont on essaie les règles.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Feuille du navigateur.
    Agent,
    /// Élément de l'arbre de la feuille.
    Member,
    /// Hôte de l'arbre fantôme de la feuille : seul `:host` le désigne.
    Host,
    /// Nœud distribué dans cet emplacement de l'arbre fantôme de la
    /// feuille : seul `::slotted()` le désigne.
    Slotted(NodeId),
}

/// Rang d'une déclaration dans la cascade, du plus faible au plus fort :
/// navigateur, arbre fantôme vu de l'extérieur (`:host`, `::slotted()`),
/// auteur, puis les mêmes en `!important` dans l'ordre inverse.
const RANK_AGENT: u8 = 0;
const RANK_INNER: u8 = 1;
const RANK_AUTHOR: u8 = 2;
const RANK_AUTHOR_IMPORTANT: u8 = 3;
const RANK_INNER_IMPORTANT: u8 = 4;
const RANK_AGENT_IMPORTANT: u8 = 5;

#[expect(clippy::too_many_arguments, reason = "the state of one cascade")]
fn collect_matching<'a>(
    doc: &Document,
    place: &Place<'_>,
    (rules, layers): (&'a [crate::stylesheet::Rule], &[u32]),
    candidates: &[Ranks],
    (role, pseudo): (Role, Option<PseudoElement>),
    questions: &Questions<'_>,
    order: &mut u32,
    out: &mut Vec<Matched<'a>>,
) {
    let node = place.node;
    for (rule, selectors) in by_rule(rules, candidates) {
        let Some(spec) = selectors
            .filter(|s| match (role, pseudo) {
                (Role::Agent | Role::Member, None) => s.matches(doc, node),
                (Role::Agent | Role::Member, Some(which)) => s.matches_pseudo(doc, node, which),
                (Role::Host, None) => s.matches_host(doc, node),
                (Role::Slotted(slot), None) => s.matches_slotted(doc, node, slot),
                // Le contenu généré ne se règle pas de l'extérieur d'un arbre fantôme.
                (Role::Host | Role::Slotted(_), Some(_)) => false,
            })
            .map(Selector::specificity)
            .max()
        else {
            continue;
        };
        if !questions.hold(&rule.containers) {
            continue;
        }
        let layer = rule
            .layer
            .and_then(|at| layers.get(at).copied())
            .unwrap_or(UNLAYERED);
        for d in &rule.declarations {
            *order = order.saturating_add(1);
            let rank = match (role, d.important) {
                (Role::Agent, false) => RANK_AGENT,
                (Role::Host | Role::Slotted(_), false) => RANK_INNER,
                (Role::Member, false) => RANK_AUTHOR,
                (Role::Member, true) => RANK_AUTHOR_IMPORTANT,
                (Role::Host | Role::Slotted(_), true) => RANK_INNER_IMPORTANT,
                (Role::Agent, true) => RANK_AGENT_IMPORTANT,
            };
            out.push(Matched {
                rank,
                layer,
                specificity: spec,
                order: *order,
                declaration: d,
            });
        }
    }
}

/// Styles calculés de tous les éléments d'un document.
#[derive(Clone, Debug, Default)]
pub struct StyleMap {
    /// By node index. Shared with the map that a cache keeps, as the other.
    styles: Arc<Vec<Option<Arc<ComputedStyle>>>>,
    /// Style des pseudo-éléments qui ont un contenu, par index de nœud de
    /// leur élément.
    pseudo: Arc<Table<(usize, PseudoElement), Arc<ComputedStyle>>>,
}

impl StyleMap {
    /// Style de l'élément `id` (`None` pour un nœud qui n'est pas un élément).
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&Arc<ComputedStyle>> {
        self.styles.get(id.index()).and_then(Option::as_ref)
    }

    /// Style du pseudo-élément `which` de l'élément `id`, s'il a un contenu.
    #[must_use]
    pub fn pseudo(&self, id: NodeId, which: PseudoElement) -> Option<&Arc<ComputedStyle>> {
        self.pseudo.get(&(id.index(), which))
    }

    /// True if `other` is this very map, or a clone of it.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.styles, &other.styles) && Arc::ptr_eq(&self.pseudo, &other.pseudo)
    }

    /// Gives the element `id`, which has a style already, the style `style`.
    pub fn replace(&mut self, id: NodeId, style: ComputedStyle) {
        if let Some(known) = Arc::make_mut(&mut self.styles).get_mut(id.index()) {
            *known = Some(Arc::new(style));
        }
    }

    /// Vrai si au moins un pseudo-élément a un contenu : `::before` ou
    /// `::after`.
    #[must_use]
    pub fn has_pseudo(&self) -> bool {
        self.pseudo
            .keys()
            .any(|(_, which)| *which != PseudoElement::Placeholder)
    }

    /// Calls `f` with the index of each node whose style is not the one it
    /// has in `before`, and with the pseudo-element if it is the style of
    /// one.
    pub fn each_difference(&self, before: &Self, mut f: impl FnMut(usize, Option<PseudoElement>)) {
        let differ = |a: Option<&Arc<ComputedStyle>>, b: Option<&Arc<ComputedStyle>>| match (a, b) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
            (None, None) => false,
            _ => true,
        };
        for index in 0..self.styles.len().max(before.styles.len()) {
            let new = self.styles.get(index).and_then(Option::as_ref);
            if differ(new, before.styles.get(index).and_then(Option::as_ref)) {
                f(index, None);
            }
        }
        if Arc::ptr_eq(&self.pseudo, &before.pseudo) {
            return;
        }
        for (key, style) in self.pseudo.iter() {
            if differ(Some(style), before.pseudo.get(key)) {
                f(key.0, Some(key.1));
            }
        }
        for key in before.pseudo.keys() {
            if !self.pseudo.contains_key(key) {
                f(key.0, Some(key.1));
            }
        }
    }

    /// Ces styles, pour un document de `len` nœuds auquel on a ajouté les
    /// éléments `added` : chacun reçoit le style donné. Sert à mettre en
    /// page une copie du document où le contenu généré est matérialisé.
    #[must_use]
    pub fn with_nodes(&self, len: usize, added: &[(NodeId, Arc<ComputedStyle>)]) -> Self {
        let mut styles = Vec::clone(&self.styles);
        styles.resize(len.max(styles.len()), None);
        for (node, style) in added {
            if let Some(slot) = styles.get_mut(node.index()) {
                *slot = Some(Arc::clone(style));
            }
        }
        let placeholders = self
            .pseudo
            .iter()
            .filter(|((_, which), _)| {
                matches!(which, PseudoElement::Placeholder | PseudoElement::Marker)
            })
            .map(|(key, style)| (*key, Arc::clone(style)));
        Self {
            styles: Arc::new(styles),
            pseudo: Arc::new(placeholders.collect()),
        }
    }
}

/// Vrai pour un élément `<style>`, HTML ou SVG.
#[must_use]
pub fn is_style_element(el: &ElementData) -> bool {
    el.name == "style" && (el.is_html("style") || el.ns == rutilium_dom::Namespace::Svg)
}

/// Feuilles d'auteur contenues dans les éléments `<style>` du document.
#[must_use]
pub fn collect_style_elements(doc: &Document) -> Vec<Stylesheet> {
    let styles_in = |root: NodeId, scope: Option<NodeId>| {
        doc.descendants(root)
            .filter_map(|n| {
                doc.element(n)
                    .filter(|e| is_style_element(e))
                    .map(|e| (n, e))
            })
            .map(move |(n, element)| Stylesheet {
                scope,
                media: crate::stylesheet::media_attribute(element),
                ..parse_stylesheet(&doc.sheet_text(n))
            })
    };
    let mut sheets: Vec<Stylesheet> = styles_in(doc.root(), None).collect();
    // Les feuilles d'un arbre fantôme ne valent que pour lui.
    for root in doc.shadow_root_list() {
        sheets.extend(styles_in(root, Some(root)));
    }
    sheets
}

/// The active rules of a set of style sheets, filed so that an element
/// only tries those that can match it.
#[derive(Debug)]
struct Prepared {
    viewport: Viewport,
    /// Browser rules, then those of each author sheet.
    agent: RuleIndex,
    author: Vec<RuleIndex>,
    /// Generated content is looked up for every element: only the rules
    /// with a `::before` or `::after` selector are filed here, a small
    /// share of a large sheet.
    agent_generated: RuleIndex,
    author_generated: Vec<RuleIndex>,
    /// False if no rule has a `::before` or `::after` selector.
    generates: bool,
    layers: LayerNumbers,
    /// The `@property` rules of the document.
    registry: Option<Arc<crate::custom::Registry>>,
}

/// Cascade layers of the author sheets, in the order of the cascade.
#[derive(Debug, Default, PartialEq)]
struct LayerNumbers {
    /// For each sheet, number of each of its layers: the higher, the
    /// stronger.
    of_sheet: Vec<Vec<u32>>,
    /// The layers of each tree, from the weakest to the strongest.
    sorted: Vec<(Option<NodeId>, Vec<Arc<str>>)>,
}

impl LayerNumbers {
    fn new(sheets: &[Stylesheet], viewport: Viewport) -> Self {
        /// A layer and those it holds, in the order of their first mention.
        #[derive(Default)]
        struct Node {
            inner: Vec<(Arc<str>, Node)>,
            ranks: HashMap<Arc<str>, usize>,
        }
        /// Lists the layers, each after those it holds: what it declares
        /// itself wins over them.
        fn list(node: Node, path: &mut Vec<Arc<str>>, out: &mut Vec<Vec<Arc<str>>>) {
            for (name, inner) in node.inner {
                path.push(name);
                list(inner, path, out);
                out.push(path.clone());
                path.pop();
            }
        }
        if sheets.iter().all(|sheet| sheet.layers.is_empty()) {
            return Self::default();
        }
        // A sheet can apply twice (adopted twice): each time, its layers
        // without a name are other ones.
        let mut copies: HashMap<_, usize> = HashMap::new();
        let paths: Vec<Vec<Vec<Arc<str>>>> = sheets
            .iter()
            .map(|sheet| {
                let copy = copies.entry(Arc::as_ptr(&sheet.layers)).or_default();
                *copy += 1;
                let path = |layer: &Layer| {
                    let mut path = layer.path.clone();
                    for name in path.iter_mut().filter(|n| *copy > 1 && n.starts_with(' ')) {
                        *name = Arc::from(format!("{name} {copy}"));
                    }
                    path
                };
                sheet.layers.iter().map(path).collect()
            })
            .collect();
        let mut trees: Vec<(Option<NodeId>, Node)> = Vec::new();
        for (sheet, paths) in sheets.iter().zip(&paths) {
            if sheet.layers.is_empty() || !sheet.media.matches(viewport) {
                continue;
            }
            let at = trees
                .iter()
                .position(|(scope, _)| *scope == sheet.scope)
                .unwrap_or_else(|| {
                    trees.push((sheet.scope, Node::default()));
                    trees.len() - 1
                });
            for (layer, path) in sheet.layers.iter().zip(paths) {
                if !layer.media.iter().all(|media| media.matches(viewport)) {
                    continue;
                }
                let mut node = &mut trees[at].1;
                for name in path {
                    let next = node.inner.len();
                    let at = *node.ranks.entry(Arc::clone(name)).or_insert(next);
                    if at == next {
                        node.inner.push((Arc::clone(name), Node::default()));
                    }
                    node = &mut node.inner[at].1;
                }
            }
        }
        let mut numbers: HashMap<(Option<NodeId>, Vec<Arc<str>>), u32> = HashMap::new();
        let mut sorted = Vec::new();
        for (scope, root) in trees {
            let mut layers = Vec::new();
            list(root, &mut Vec::new(), &mut layers);
            for (layer, number) in layers.into_iter().zip(FIRST_LAYER..) {
                sorted.push((scope, layer.clone()));
                numbers.insert((scope, layer), number);
            }
        }
        let of_sheet = sheets
            .iter()
            .zip(&paths)
            .map(|(sheet, paths)| {
                let number = |path: &Vec<Arc<str>>| {
                    numbers
                        .get(&(sheet.scope, path.clone()))
                        .copied()
                        .unwrap_or(FIRST_LAYER)
                };
                paths.iter().map(number).collect()
            })
            .collect();
        Self { of_sheet, sorted }
    }

    /// Numbers of the layers of the sheet of rank `sheet`.
    fn of(&self, sheet: usize) -> &[u32] {
        self.of_sheet.get(sheet).map_or(&[], Vec::as_slice)
    }

    /// Whether the layers found in both follow each other in the same order.
    fn agrees_with(&self, other: &Self) -> bool {
        let common = |a: &Self, b: &Self| {
            let known: std::collections::HashSet<_> = b.sorted.iter().collect();
            a.sorted
                .iter()
                .filter(|layer| known.contains(layer))
                .cloned()
                .collect::<Vec<_>>()
        };
        common(self, other) == common(other, self)
    }
}

/// Ranks of the rules of `sheet` that apply in `viewport`.
fn active_rules(sheet: &Stylesheet, viewport: Viewport) -> Vec<usize> {
    if !sheet.media.matches(viewport) {
        return Vec::new();
    }
    sheet
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.media.iter().all(|m| m.matches(viewport)))
        .map(|(i, _)| i)
        .collect()
}

/// What the active rules of the browser and of `sheets` look at.
fn dependencies_of(sheets: &[Stylesheet], viewport: Viewport) -> Dependencies {
    let mut dependencies = Dependencies::default();
    for sheet in std::iter::once(&*UA_SHEET).chain(sheets) {
        add_dependencies(&mut dependencies, sheet, &active_rules(sheet, viewport));
    }
    dependencies
}

/// Adds what the rules of `sheet` of ranks `active` look at.
fn add_dependencies(dependencies: &mut Dependencies, sheet: &Stylesheet, active: &[usize]) {
    for rule in active.iter().filter_map(|at| sheet.rules.get(*at)) {
        for selector in &rule.selectors {
            dependencies.add(selector);
        }
    }
}

/// Files the active rules of `sheet`, and apart those of generated content.
fn index_sheet(sheet: &Stylesheet, viewport: Viewport) -> Indexes {
    let active = active_rules(sheet, viewport);
    let generated: Vec<usize> = active
        .iter()
        .copied()
        .filter(|at| {
            sheet.rules[*at]
                .selectors
                .iter()
                .any(|selector| selector.pseudo_element().is_some())
        })
        .collect();
    (
        RuleIndex::new(&sheet.rules, active, |s| s.pseudo_element().is_none()),
        RuleIndex::new(&sheet.rules, generated, |s| s.pseudo_element().is_some()),
    )
}

/// The `@property` rules of `sheets`; those of a shadow tree do not count.
fn registry_of(sheets: &[Stylesheet], viewport: Viewport) -> Option<Arc<crate::custom::Registry>> {
    crate::custom::Registry::new(
        sheets
            .iter()
            .filter(|sheet| sheet.scope.is_none() && !sheet.registered.is_empty())
            .filter(|sheet| sheet.media.matches(viewport))
            .flat_map(|sheet| sheet.registered.iter()),
        viewport,
    )
}

impl Prepared {
    fn new(sheets: &[Stylesheet], viewport: Viewport) -> Self {
        let indexes = sheets.iter().map(|sheet| index_sheet(sheet, viewport));
        let layers = LayerNumbers::new(sheets, viewport);
        Self::with_indexes(
            indexes.unzip(),
            layers,
            registry_of(sheets, viewport),
            viewport,
        )
    }

    fn with_indexes(
        (author, author_generated): (Vec<RuleIndex>, Vec<RuleIndex>),
        layers: LayerNumbers,
        registry: Option<Arc<crate::custom::Registry>>,
        viewport: Viewport,
    ) -> Self {
        let (agent, agent_generated) = index_sheet(&UA_SHEET, viewport);
        // Sans règle de pseudo-élément, rien à chercher pour chaque élément.
        let generates = !agent_generated.all.is_empty()
            || author_generated.iter().any(|index| !index.all.is_empty());
        Self {
            viewport,
            agent,
            author,
            agent_generated,
            author_generated,
            generates,
            layers,
            registry,
        }
    }
}

/// Styles kept from one computation to the next (see
/// [`compute_styles_cached`]): one for each document whose styles are
/// computed again and again.
#[derive(Debug, Default)]
pub struct StyleCache {
    kept: Option<Kept>,
    /// Sizes of the containers in the last layout.
    sizes: ContainerSizes,
    /// State of the animations before the last computation, kept while its
    /// answers about the containers are not known to hold.
    before: Option<Animator>,
}

impl StyleCache {
    /// True if a style of the last computation hangs on the size of a
    /// container, or on its properties.
    #[must_use]
    pub fn asks_containers(&self) -> bool {
        self.kept.as_ref().is_some_and(|kept| kept.asks)
    }

    /// Whether the changes of `doc` since the last computation can give
    /// another style to one of the elements that had one then.
    pub fn is_outdated(&mut self, doc: &Document) -> bool {
        let Some(kept) = (self.kept.as_mut()).filter(|kept| kept.document == doc.identity()) else {
            return true;
        };
        kept.stale(doc).is_none_or(|stale| {
            stale
                .nodes(doc)
                .any(|node| matches!(kept.entries.get(node.index()), Some(Some(_))))
        })
    }

    /// Puts `animator` back to what it was before the last computation, if the
    /// answers of that one are not known to hold.
    pub fn rewind(&mut self, animator: &mut Animator) {
        if let Some(before) = self.before.take() {
            *animator = before;
            animator.distrust();
            // The styles kept are no longer those the animations come from.
            if let Some(kept) = &mut self.kept {
                kept.last = None;
            }
        }
    }

    /// Takes the `sizes` that the containers have once `doc` is laid out with
    /// the last computed `styles`. True if a style would not be the same with
    /// them: the styles are then to compute again, and the page to lay out
    /// again. `animator` is back to what it was before the last computation,
    /// so that no transition starts from styles that never were.
    pub fn containers_changed(
        &mut self,
        doc: &Document,
        styles: &StyleMap,
        sizes: ContainerSizes,
        animator: Option<&mut Animator>,
    ) -> bool {
        if self.sizes == sizes {
            self.before = None;
            return false;
        }
        self.sizes = sizes;
        let Some(kept) = self.kept.as_ref().filter(|kept| kept.asks) else {
            return false;
        };
        let changed = kept.entries.iter().enumerate().any(|(index, entry)| {
            let (Some(entry), Some(node)) = (entry, doc.id_from_index(index)) else {
                return false;
            };
            let holds = |asked: &Asked, generated: bool| {
                asked.is_empty()
                    || asked.still_holds(&Asker {
                        doc,
                        styles,
                        sizes: &self.sizes,
                        viewport: kept.prepared.viewport,
                        root_font_size: entry.root_font_size,
                        node,
                        generated,
                    })
            };
            !holds(&entry.asked, false) || !holds(&entry.asked_generated, true)
        });
        if let Some(animator) = animator.filter(|_| changed) {
            self.rewind(animator);
        }
        self.before = None;
        changed
    }
}

#[derive(Debug)]
struct Kept {
    /// The document and its version ([`Document::identity`]).
    document: u64,
    version: u64,
    sheets: Vec<Stylesheet>,
    prepared: Prepared,
    /// What the active rules look at; read when these sheets are used a
    /// second time, which sheets that a script keeps changing never are.
    dependencies: Option<Dependencies>,
    /// One of `entries` has asked something about its containers.
    asks: bool,
    /// By node index; only the elements in the tree have one. Boxed: a
    /// page that lives long has many more indexes than elements, and each
    /// computation goes through all of them.
    entries: Vec<Option<Box<Entry>>>,
    /// The styles computed last, and whether animations were in them.
    last: Option<(StyleMap, bool)>,
}

/// The sheets that one computation has and the other has not, by the tree
/// they stand in.
#[derive(Default)]
struct ChangedSheets {
    by_scope: HashMap<Option<NodeId>, Vec<(Stylesheet, Indexes)>>,
}

impl ChangedSheets {
    fn push(&mut self, sheet: &Stylesheet, index: Indexes) {
        if !index.0.all.is_empty() {
            self.by_scope
                .entry(sheet.scope)
                .or_default()
                .push((sheet.clone(), index));
        }
    }

    /// True if a rule of one of these sheets concerns the element at
    /// `place`, or its generated content.
    fn reach(&self, doc: &Document, place: &Place<'_>, candidates: &mut Vec<Ranks>) -> bool {
        let node = place.node;
        let any = |sheet: &Stylesheet, ranks: &[Ranks], test: &dyn Fn(&Selector) -> bool| {
            by_rule(&sheet.rules, ranks).any(|(_, mut selectors)| selectors.any(test))
        };
        let of = |scope: Option<NodeId>| self.by_scope.get(&scope).into_iter().flatten();
        for (sheet, (index, generated)) in of(place.tree) {
            index.candidates(place, candidates);
            if any(sheet, candidates, &|s| s.matches(doc, node)) {
                return true;
            }
            generated.candidates(place, candidates);
            if any(sheet, candidates, &|s| {
                GENERATED
                    .into_iter()
                    .any(|which| s.matches_pseudo(doc, node, which))
            }) {
                return true;
            }
        }
        if place.own_shadow.is_some() {
            for (sheet, (index, _)) in of(place.own_shadow) {
                if any(sheet, &index.hosts, &|s| s.matches_host(doc, node)) {
                    return true;
                }
            }
        }
        if let (Some(slot), Some(_)) = (place.slot, place.slot_tree) {
            for (sheet, (index, _)) in of(place.slot_tree) {
                if any(sheet, &index.slotted, &|s| {
                    s.matches_slotted(doc, node, slot)
                }) {
                    return true;
                }
            }
        }
        false
    }
}

impl Kept {
    /// What the changes of `doc`, which is the document of this computation,
    /// touch since then.
    fn stale(&mut self, doc: &Document) -> Option<Stale> {
        let (sheets, viewport) = (&self.sheets, self.prepared.viewport);
        let dependencies = self
            .dependencies
            .get_or_insert_with(|| dependencies_of(sheets, viewport));
        let entries = &self.entries;
        let known = |node: NodeId| entries.get(node.index()).is_some_and(Option::is_some);
        stale_elements(doc, self.version, dependencies, entries.len(), known)
    }

    /// Nothing computed yet with `sheets`.
    fn new(sheets: &[Stylesheet], viewport: Viewport) -> Self {
        Self {
            document: 0,
            version: 0,
            sheets: sheets.to_vec(),
            prepared: Prepared::new(sheets, viewport),
            dependencies: None,
            asks: false,
            entries: Vec::new(),
            last: None,
        }
    }

    /// Rank in `self.sheets` of the copy of each of `sheets`, if it has one;
    /// the ranks only go up, so that the sheets which stay keep their order.
    /// `None` if no sheet stays.
    fn copies(&self, sheets: &[Stylesheet]) -> Option<Vec<Option<usize>>> {
        let mut ranks: HashMap<_, Vec<usize>> = HashMap::new();
        for (at, sheet) in self.sheets.iter().enumerate() {
            ranks
                .entry((Arc::as_ptr(&sheet.rules), sheet.scope))
                .or_default()
                .push(at);
        }
        let mut next = 0;
        let copies: Vec<Option<usize>> = sheets
            .iter()
            .map(|sheet| {
                let ranks = ranks.get(&(Arc::as_ptr(&sheet.rules), sheet.scope))?;
                let at = *ranks.get(ranks.partition_point(|at| *at < next))?;
                self.sheets.get(at).filter(|old| old.is_copy_of(sheet))?;
                next = at + 1;
                Some(at)
            })
            .collect();
        // A sheet that comes or goes can change the order of the layers that
        // the others share, and with it that of their rules.
        let layers = LayerNumbers::new(sheets, self.prepared.viewport);
        // Nor can it change the initial value of a custom property, which
        // every element has.
        let registry = registry_of(sheets, self.prepared.viewport);
        (copies.iter().any(Option::is_some)
            && layers.agrees_with(&self.prepared.layers)
            && registry == self.prepared.registry)
            .then_some(copies)
    }

    /// Takes `sheets` in the place of those it has, `copies` being what
    /// [`Self::copies`] says of them, and gives those that come and go. The
    /// order of the rules that stay does not change: an element that none of
    /// the others reaches has the same rules as before.
    fn change_sheets(&mut self, sheets: &[Stylesheet], copies: &[Option<usize>]) -> ChangedSheets {
        let viewport = self.prepared.viewport;
        let mut changed = ChangedSheets::default();
        let mut old: Vec<Option<Indexes>> = std::mem::take(&mut self.prepared.author)
            .into_iter()
            .zip(std::mem::take(&mut self.prepared.author_generated))
            .map(Some)
            .collect();
        let mut indexes = (Vec::new(), Vec::new());
        for (sheet, copy) in sheets.iter().zip(copies) {
            let kept = copy.and_then(|at| old.get_mut(at)?.take());
            let (index, generated) = kept.unwrap_or_else(|| {
                let both = index_sheet(sheet, viewport);
                changed.push(sheet, both.clone());
                if let Some(dependencies) = &mut self.dependencies {
                    add_dependencies(dependencies, sheet, &both.0.all);
                }
                both
            });
            indexes.0.push(index);
            indexes.1.push(generated);
        }
        for (sheet, index) in self.sheets.iter().zip(old) {
            if let Some(index) = index {
                changed.push(sheet, index);
                self.dependencies = None;
            }
        }
        let layers = LayerNumbers::new(sheets, viewport);
        let registry = self.prepared.registry.take();
        self.prepared = Prepared::with_indexes(indexes, layers, registry, viewport);
        self.sheets = sheets.to_vec();
        changed
    }
}

/// The style of an element, and what it was computed from.
#[derive(Clone, Debug)]
struct Entry {
    /// Style given by the cascade, before animations.
    base: Arc<ComputedStyle>,
    important: Arc<[Longhand]>,
    /// Style of the element, animations included.
    output: Arc<ComputedStyle>,
    /// `::before` and `::after`, when they have a content.
    generated: [Option<Arc<ComputedStyle>>; 4],
    /// False if no rule reaches `::before` nor `::after`.
    has_generated_rules: bool,
    /// A declaration names a value of the parent (`inherit`): the style
    /// hangs on more of the parent than its inherited properties.
    reads_parent: bool,
    /// Parent it inherits from, `None` for a root element.
    parent: Option<NodeId>,
    /// Shadow tree it carried and slot it was in: they decide which sheets
    /// concern it.
    own_shadow: Option<NodeId>,
    slot: Option<NodeId>,
    /// Font size of the root element that `rem` stood for.
    root_font_size: f32,
    /// What its rules asked about its containers, and those of its generated
    /// content.
    asked: Asked,
    asked_generated: Asked,
}

impl Entry {
    /// True if this style hangs on a container.
    fn asks(&self) -> bool {
        !self.asked.is_empty() || !self.asked_generated.is_empty()
    }
}

/// How the style of a parent differs from the last computation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Difference {
    None,
    /// None of the properties its children inherit.
    NotInherited,
    /// Some of them, or not known.
    Inherited,
}

/// Calcule le style de chaque élément de `doc`.
///
/// `author_sheets` : feuilles d'auteur dans l'ordre du document.
#[must_use]
pub fn compute_styles(
    doc: &Document,
    author_sheets: &[Stylesheet],
    viewport: Viewport,
) -> StyleMap {
    let prepared = Prepared::new(author_sheets, viewport);
    cascade(
        doc,
        author_sheets,
        &prepared,
        &ContainerSizes::new(),
        None,
        None,
    )
}

/// Comme [`compute_styles`], animations et transitions comprises : le style
/// rendu est celui de l'instant `now` (en millisecondes), et `animator`
/// garde l'état des effets d'un calcul à l'autre.
#[must_use]
pub fn compute_styles_at(
    doc: &Document,
    author_sheets: &[Stylesheet],
    viewport: Viewport,
    animator: &mut Animator,
    now: f64,
) -> StyleMap {
    let prepared = Prepared::new(author_sheets, viewport);
    animator.begin(doc.len());
    let map = cascade(
        doc,
        author_sheets,
        &prepared,
        &ContainerSizes::new(),
        Some((animator, now)),
        None,
    );
    animator.end(now);
    map
}

/// Like [`compute_styles`], or [`compute_styles_at`] with an `animation`,
/// but computes again only the styles that the changes of `doc` since the
/// last call with `cache` can alter. The result is the same.
#[must_use]
pub fn compute_styles_cached(
    doc: &Document,
    author_sheets: &[Stylesheet],
    viewport: Viewport,
    animation: Option<(&mut Animator, f64)>,
    cache: &mut StyleCache,
) -> StyleMap {
    let kept = cache
        .kept
        .take()
        .filter(|kept| kept.prepared.viewport == viewport);
    let same = kept.as_ref().is_some_and(|kept| {
        kept.sheets.len() == author_sheets.len()
            && kept
                .sheets
                .iter()
                .zip(author_sheets)
                .all(|(a, b)| a.is_copy_of(b))
    });
    // `None`: the same sheets. Otherwise, where each one was.
    let (mut kept, copies) = match kept {
        Some(kept) if same => (kept, None),
        Some(kept) => match kept.copies(author_sheets) {
            Some(copies) => (kept, Some(copies)),
            None => (Kept::new(author_sheets, viewport), None),
        },
        None => (Kept::new(author_sheets, viewport), None),
    };
    // What the document changed is read with the sheets of the last
    // computation: an element that a sheet since removed no longer reaches
    // is then told by that change.
    let mut stale = (kept.document == doc.identity())
        .then(|| kept.stale(doc))
        .flatten();
    if let Some(copies) = copies {
        let changed = kept.change_sheets(author_sheets, &copies);
        if let Some(stale) = &mut stale {
            let mut candidates = Vec::new();
            let mut trees = Trees::default();
            for node in styled_nodes(doc) {
                if !stale.contains(node)
                    && let Some(place) = Place::of(doc, node, &mut trees)
                    && changed.reach(doc, &place, &mut candidates)
                {
                    stale.insert(node);
                }
            }
        }
    }
    let last = kept.last.take();
    let animated = animation
        .as_ref()
        .map(|(animator, now)| (&**animator, *now));
    let few = last
        .filter(|(_, with)| same && *with == animated.is_some())
        .and_then(|(map, _)| Some((map, Few::of(doc, &kept, stale.as_ref()?, animated)?)));
    let (start, few) = few.unzip();
    let partial = few.is_some();
    if partial {
        kept.entries.resize(doc.len(), None);
        #[cfg(test)]
        PARTIAL.with(|count| count.set(count.get() + 1));
    }
    let unseen = if partial {
        Difference::None
    } else {
        Difference::Inherited
    };
    let mut reuse = Reuse {
        old: std::mem::take(&mut kept.entries),
        stale,
        asks: false,
        new: (!partial).then(|| vec![None; doc.len()]),
        differences: vec![unseen; doc.len()],
        start,
        few,
    };
    cache.before = None;
    let with = animation.is_some();
    let map = match animation {
        Some((animator, now)) => {
            cache.before = author_sheets
                .iter()
                .any(|sheet| sheet.has_containers)
                .then(|| animator.clone());
            if partial {
                animator.begin_again(doc.len(), now);
            } else {
                animator.begin(doc.len());
            }
            let map = cascade(
                doc,
                author_sheets,
                &kept.prepared,
                &cache.sizes,
                Some((&mut *animator, now)),
                Some(&mut reuse),
            );
            animator.end(now);
            map
        }
        None => cascade(
            doc,
            author_sheets,
            &kept.prepared,
            &cache.sizes,
            None,
            Some(&mut reuse),
        ),
    };
    kept.entries = reuse.new.unwrap_or(reuse.old);
    kept.last = Some((map.clone(), with));
    kept.asks = reuse.asks;
    kept.document = doc.identity();
    kept.version = doc.version();
    cache.kept = Some(kept);
    map
}

/// What a computation of the styles takes from the last one, and leaves to
/// the next.
struct Reuse {
    old: Vec<Option<Box<Entry>>>,
    /// Elements whose rules are to look up again; `None`: all of them.
    stale: Option<Stale>,
    /// A style asked something about its containers.
    asks: bool,
    /// `None` if only a few elements are computed: each entry goes where the
    /// one it replaces was.
    new: Option<Vec<Option<Box<Entry>>>>,
    /// By node index, for the elements already seen.
    differences: Vec<Difference>,
    /// Styles to start from, and the elements to compute again in them.
    start: Option<StyleMap>,
    few: Option<Few>,
}

#[cfg(test)]
thread_local! {
    /// Computations that only looked at a few elements.
    pub(crate) static PARTIAL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The few elements whose style may not be what it was, when no node came nor
/// went: the others are not even looked at.
struct Few {
    /// By depth, so that each comes after the one it inherits from.
    queue: BTreeSet<(usize, usize)>,
    /// The one given last, with its depth: its children may follow.
    last: Option<(usize, NodeId)>,
}

impl Few {
    /// Elements beyond which going through all of them is not slower.
    const MAX: usize = 512;

    /// `None` if all the elements are to be looked at.
    fn of(
        doc: &Document,
        kept: &Kept,
        stale: &Stale,
        animation: Option<(&Animator, f64)>,
    ) -> Option<Self> {
        for change in doc.changes_since(kept.version)? {
            match change {
                // They can change what a slot shows.
                Change::Attribute { name, .. } if name == "slot" || name == "name" => {
                    if doc.has_shadow_roots() {
                        return None;
                    }
                }
                Change::Attribute { .. }
                | Change::Text(_)
                | Change::State(_)
                | Change::StyleState(..) => {}
                // Nothing there has a style, nor gets one from this. With
                // shadow trees, a slot that leaves lets another one show.
                Change::Children { parent, .. }
                    if !doc.has_shadow_roots()
                        && doc.element(*parent).is_some()
                        && !matches!(kept.entries.get(parent.index()), Some(Some(_))) => {}
                Change::Children { .. } | Change::Shadow(_) => return None,
            }
        }
        let moving = animation
            .into_iter()
            .flat_map(|(animator, now)| animator.followed(now));
        // Those whose style hangs on a container, which may have changed.
        let asking = kept
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| kept.asks && entry.as_ref().is_some_and(|entry| entry.asks()))
            .filter_map(|(index, _)| doc.id_from_index(index));
        let mut few = Self {
            queue: BTreeSet::new(),
            last: None,
        };
        for node in stale.nodes(doc).chain(moving).chain(asking) {
            let Some(Some(entry)) = kept.entries.get(node.index()) else {
                continue;
            };
            // All the sizes in `rem` hang on a root element.
            if entry.parent.is_none() || few.queue.len() >= Self::MAX {
                return None;
            }
            let depth = std::iter::successors(Some(node), |node| {
                kept.entries.get(node.index())?.as_ref()?.parent
            })
            .count();
            few.queue.insert((depth, node.index()));
        }
        Some(few)
    }

    fn next(
        &mut self,
        doc: &Document,
        stale: Option<&Stale>,
        differences: &[Difference],
    ) -> Option<NodeId> {
        if let Some((depth, node)) = self.last.take() {
            let differs = differences
                .get(node.index())
                .is_some_and(|difference| *difference != Difference::None);
            // What a slot shows also follows the rules of the slot.
            let slot = || {
                stale.is_some_and(|stale| stale.contains(node))
                    && doc.element(node).is_some_and(|e| e.is_html("slot"))
            };
            if differs || slot() {
                let children = doc.flat_children(node);
                self.queue
                    .extend(children.into_iter().map(|child| (depth + 1, child.index())));
            }
        }
        let (depth, index) = self.queue.pop_first()?;
        let node = doc.id_from_index(index)?;
        self.last = Some((depth, node));
        Some(node)
    }
}

impl Reuse {
    /// Font size of the root element that the last computation ended with.
    fn root_font_size(&self, doc: &Document) -> Option<f32> {
        let root = doc
            .children(doc.root())
            .filter_map(|node| self.old.get(node.index())?.as_ref());
        root.last().map(|entry| entry.base.font_size)
    }

    /// Last entry of `node`, if its rules and those of its generated
    /// content are the same as then.
    fn same_rules(&mut self, node: NodeId) -> Option<Box<Entry>> {
        if self.stale.as_ref()?.contains(node) {
            return None;
        }
        self.old.get_mut(node.index())?.take()
    }

    /// `style`, or the equal style that `old` holds: what is computed from
    /// it is then known to hold still.
    fn settle(old: Option<&Arc<ComputedStyle>>, style: Arc<ComputedStyle>) -> Arc<ComputedStyle> {
        match old {
            Some(old) if Arc::ptr_eq(old, &style) || **old == *style => Arc::clone(old),
            _ => style,
        }
    }

    /// Leaves to the next computation the `entry` of `node`, the same as in
    /// the last one.
    fn keep(&mut self, node: NodeId, entry: Box<Entry>) {
        if let Some(slot) = self.differences.get_mut(node.index()) {
            *slot = Difference::None;
        }
        self.asks |= entry.asks();
        if let Some(slot) = self
            .new
            .as_mut()
            .unwrap_or(&mut self.old)
            .get_mut(node.index())
        {
            *slot = Some(entry);
        }
    }

    fn store(&mut self, node: NodeId, old: Option<&Arc<ComputedStyle>>, entry: Entry) {
        let difference = match old {
            Some(old) if Arc::ptr_eq(old, &entry.output) => Difference::None,
            Some(old)
                if ComputedStyle::inherit_from(old)
                    == ComputedStyle::inherit_from(&entry.output) =>
            {
                Difference::NotInherited
            }
            _ => Difference::Inherited,
        };
        if let Some(slot) = self.differences.get_mut(node.index()) {
            *slot = difference;
        }
        self.asks |= entry.asks();
        if let Some(slot) = self
            .new
            .as_mut()
            .unwrap_or(&mut self.old)
            .get_mut(node.index())
        {
            *slot = Some(Box::new(entry));
        }
    }
}

/// An element, and what decides which sheets concern it.
#[derive(Clone, Copy)]
struct Place<'a> {
    node: NodeId,
    element: &'a ElementData,
    /// Has no parent element.
    top: bool,
    /// Tree of the element, shadow tree it carries, slot where it is
    /// distributed and the tree of that slot.
    tree: Option<NodeId>,
    own_shadow: Option<NodeId>,
    slot: Option<NodeId>,
    slot_tree: Option<NodeId>,
    /// Names of the element, its parent and its ancestors in its tree; any
    /// of them as long as they were not looked up.
    around: Around,
}

/// The names of the elements and of their ancestors (see [`Names`]), found
/// as they are asked for.
#[derive(Default)]
struct Above {
    /// Names of a node, and those of the node and its ancestors, by node.
    known: Table<NodeId, (Names, Names)>,
}

impl Above {
    /// Names around the element `node`, in its tree.
    fn of(&mut self, doc: &Document, node: NodeId) -> Around {
        let (own, _) = self.of_node(doc, node);
        let (parent, above) = doc
            .node(node)
            .parent
            .map_or((Names::NONE, Names::NONE), |parent| {
                self.of_node(doc, parent)
            });
        Around { own, parent, above }
    }

    fn of_node(&mut self, doc: &Document, node: NodeId) -> (Names, Names) {
        let mut found = (Names::NONE, Names::NONE);
        let mut path = Vec::new();
        let mut next = Some(node);
        while let Some(at) = next {
            if let Some(known) = self.known.get(&at) {
                found = *known;
                break;
            }
            path.push(at);
            next = doc.node(at).parent;
        }
        for at in path.into_iter().rev() {
            let mut own = Names::NONE;
            if let Some(el) = doc.element(at) {
                own.add(el);
            }
            found = (own, found.1.with(&own));
            self.known.insert(at, found);
        }
        found
    }
}

/// The nodes that can have a style, each after the one it inherits from.
fn styled_nodes(doc: &Document) -> Vec<NodeId> {
    // Avec des arbres fantômes, c'est l'arbre aplati qui hérite et qui
    // s'affiche ; sans eux, c'est l'arbre du document.
    if doc.has_shadow_roots() {
        doc.flat_descendants(doc.root())
    } else {
        doc.descendants(doc.root()).collect()
    }
}

/// The shadow tree each element stands in, known from its parent: looked up
/// for every element, it would go up the whole tree each time.
#[derive(Default)]
struct Trees {
    /// By node index, root of the shadow tree if it is in one.
    known: Vec<Option<Option<NodeId>>>,
}

impl Trees {
    /// Same as [`Document::containing_shadow_root`]. Quick when the parent of
    /// `node` was asked for before.
    fn of(&mut self, doc: &Document, node: NodeId) -> Option<NodeId> {
        if let Some(Some(tree)) = self.known.get(node.index()) {
            return *tree;
        }
        let tree = match doc.node(node).parent {
            Some(parent) if doc.shadow_host(parent).is_some() => Some(parent),
            Some(parent) => match self.known.get(parent.index()) {
                Some(Some(tree)) => *tree,
                _ => doc.containing_shadow_root(node),
            },
            None => doc.containing_shadow_root(node),
        };
        if self.known.is_empty() {
            self.known.resize(doc.len(), None);
        }
        if let Some(slot) = self.known.get_mut(node.index()) {
            *slot = Some(tree);
        }
        tree
    }
}

impl<'a> Place<'a> {
    /// Place of the element `node`; `None` if the node is not one.
    fn of(doc: &'a Document, node: NodeId, trees: &mut Trees) -> Option<Self> {
        let element = doc.element(node)?;
        // Arbre de l'élément, arbre fantôme qu'il porte, emplacement où il
        // est distribué : chacun dit quelles feuilles le concernent.
        let (tree, own_shadow, slot) = if doc.has_shadow_roots() {
            (
                trees.of(doc, node),
                doc.shadow_root(node),
                doc.assigned_slot(node),
            )
        } else {
            (None, None, None)
        };
        Some(Self {
            node,
            element,
            top: doc
                .node(node)
                .parent
                .is_none_or(|p| doc.element(p).is_none()),
            tree,
            own_shadow,
            slot,
            slot_tree: slot.and_then(|slot| trees.of(doc, slot)),
            around: Around::UNKNOWN,
        })
    }
}

fn cascade(
    doc: &Document,
    author_sheets: &[Stylesheet],
    prepared: &Prepared,
    sizes: &ContainerSizes,
    mut animation: Option<(&mut Animator, f64)>,
    mut reuse: Option<&mut Reuse>,
) -> StyleMap {
    let viewport = prepared.viewport;
    // The root element inherits the initial values of custom properties.
    let initial = ComputedStyle {
        custom: crate::custom::CustomProperties::registered(prepared.registry.clone()),
        ..ComputedStyle::initial()
    };
    let start = reuse.as_mut().and_then(|reuse| reuse.start.take());
    let mut root_font_size = match &start {
        // The root elements are not among the few to compute again.
        Some(_) => reuse.as_ref().and_then(|reuse| reuse.root_font_size(doc)),
        None => None,
    }
    .unwrap_or(initial.font_size);
    let start = start.map(|mut map| {
        if map.styles.len() < doc.len() {
            Arc::make_mut(&mut map.styles).resize(doc.len(), None);
        }
        map
    });
    let mut map = start.unwrap_or_else(|| StyleMap {
        styles: Arc::new(vec![None; doc.len()]),
        pseudo: Arc::default(),
    });
    let mut candidates = Vec::new();
    let mut above = Above::default();
    let mut trees = Trees::default();

    let flat = doc.has_shadow_roots();
    let mut all = match &reuse {
        Some(Reuse { few: Some(_), .. }) => Vec::new(),
        _ => styled_nodes(doc),
    }
    .into_iter();
    loop {
        let next = match reuse.as_deref_mut() {
            Some(Reuse {
                few: Some(few),
                stale,
                differences,
                ..
            }) => few.next(doc, stale.as_ref(), differences),
            _ => all.next(),
        };
        let Some(node) = next else {
            break;
        };
        let Some(mut place) = Place::of(doc, node, &mut trees) else {
            continue;
        };
        let Place {
            own_shadow, slot, ..
        } = place;
        let parent_node = if flat {
            doc.flat_parent(node)
        } else {
            doc.node(node).parent
        };
        let parent_style = parent_node.and_then(|p| map.get(p)).cloned();
        let is_root = parent_style.is_none();
        let parent = parent_style.as_deref().unwrap_or(&initial);

        let asker = Asker {
            doc,
            styles: &map,
            sizes,
            viewport,
            root_font_size,
            node,
            generated: false,
        };

        // What the last computation found for this element: `old` even if
        // its rules may differ, `same_rules` if they do not.
        let old_output = reuse
            .as_ref()
            .and_then(|r| r.old.get(node.index())?.as_ref())
            .map(|entry| (Arc::clone(&entry.base), Arc::clone(&entry.output)));
        let same_rules = reuse
            .as_mut()
            // What moves a slot, or what it is in, also counts for what it
            // shows (`.a ::slotted(*)`).
            .filter(|r| slot.is_none_or(|slot| r.stale.as_ref().is_some_and(|s| !s.contains(slot))))
            .and_then(|r| r.same_rules(node))
            .filter(|entry| entry.own_shadow == own_shadow && entry.slot == slot)
            .filter(|entry| entry.asked.is_empty() || entry.asked.still_holds(&asker));
        let difference = match (&reuse, parent_node) {
            (Some(reuse), Some(parent)) if !is_root => reuse
                .differences
                .get(parent.index())
                .copied()
                .unwrap_or(Difference::Inherited),
            _ => Difference::None,
        };
        // Nothing is inherited from a parent without a style.
        let parent_node = parent_node.filter(|_| !is_root);
        let same_base = same_rules.as_ref().filter(|entry| {
            entry.parent == parent_node
                && (is_root || entry.root_font_size.to_bits() == root_font_size.to_bits())
                && match difference {
                    Difference::None => true,
                    Difference::NotInherited => !entry.reads_parent,
                    Difference::Inherited => false,
                }
        });
        let questions = Questions::new(asker);
        let (base, important, reads_parent) = if let Some(entry) = same_base {
            if is_root {
                root_font_size = entry.base.font_size;
            }
            (
                Arc::clone(&entry.base),
                Arc::clone(&entry.important),
                entry.reads_parent,
            )
        } else {
            place.around = above.of(doc, node);
            let cascaded = element_style(
                doc,
                author_sheets,
                prepared,
                &place,
                parent,
                is_root,
                &mut root_font_size,
                &questions,
                &mut candidates,
            );
            let base = Arc::new(cascaded.style);
            let base = match &old_output {
                Some((old, _)) => Reuse::settle(Some(old), base),
                None => base,
            };
            (base, Arc::from(cascaded.important), cascaded.reads_parent)
        };
        let cx = Context {
            parent,
            root_font_size,
            viewport,
            questions: &questions,
        };
        // Le style d'un élément sans `animation` ni `transition` n'a pas
        // d'entrée dans ces listes : les mots-clés seuls n'en créent pas.
        let style = match animation.as_mut() {
            Some((animator, now)) => animator.animate(
                node,
                Arc::clone(&base),
                author_sheets,
                &cx,
                &important,
                *now,
            ),
            None => Arc::clone(&base),
        };
        let style = match &old_output {
            Some((_, old)) => Reuse::settle(Some(old), style),
            None => style,
        };
        let mut asked = questions.finish();
        if let Some(slot) = Arc::make_mut(&mut map.styles).get_mut(node.index()) {
            *slot = Some(Arc::clone(&style));
        }
        let asker = Asker {
            doc,
            styles: &map,
            sizes,
            viewport,
            root_font_size,
            node,
            generated: true,
        };
        // Contenu généré : le style de `::before` et de `::after`, s'ils ont
        // un contenu. Ils héritent de l'élément.
        let kept_generated = same_rules.as_ref().filter(|entry| {
            !entry.has_generated_rules
                || (Arc::ptr_eq(&entry.output, &style)
                    && entry.root_font_size.to_bits() == root_font_size.to_bits()
                    && (entry.asked_generated.is_empty()
                        || entry.asked_generated.still_holds(&asker)))
        });
        let mut asked_generated = Asked::default();
        let (generated, has_generated_rules) = if let Some(entry) = kept_generated {
            asked_generated.clone_from(&entry.asked_generated);
            (entry.generated.clone(), entry.has_generated_rules)
        } else if prepared.generates || style.has_inner_marker() {
            place.around = above.of(doc, node);
            let questions = Questions::new(asker);
            let (generated, reached) = generated_styles(
                doc,
                author_sheets,
                prepared,
                &place,
                &style,
                root_font_size,
                &questions,
                &mut candidates,
            );
            asked_generated = questions.finish();
            // The marker of a list item depends on its own style.
            let marked = style.display == Display::ListItem;
            (generated, reached || marked || !asked_generated.is_empty())
        } else {
            ([None, None, None, None], false)
        };
        for (which, generated) in GENERATED.into_iter().zip(&generated) {
            let key = (node.index(), which);
            match (generated, map.pseudo.get(&key)) {
                (Some(new), Some(old)) if Arc::ptr_eq(new, old) => {}
                (Some(new), _) => {
                    Arc::make_mut(&mut map.pseudo).insert(key, Arc::clone(new));
                }
                (None, Some(_)) => {
                    Arc::make_mut(&mut map.pseudo).remove(&key);
                }
                (None, None) => {}
            }
        }
        // Nothing new: the entry serves again as it is.
        let kept_base = same_base.is_some();
        let untouched = kept_base
            && asked.is_empty()
            && kept_generated.is_some_and(|entry| Arc::ptr_eq(&entry.output, &style));
        if let Some(reuse) = reuse.as_mut() {
            if untouched && let Some(entry) = same_rules {
                reuse.keep(node, entry);
                continue;
            }
            // The style kept is still that of the last answers.
            if let Some(entry) = same_rules.as_ref().filter(|_| kept_base) {
                asked.join(&entry.asked);
            }
            let entry = Entry {
                base,
                important,
                output: Arc::clone(&style),
                generated,
                has_generated_rules,
                reads_parent,
                parent: parent_node,
                own_shadow,
                slot,
                root_font_size,
                asked,
                asked_generated,
            };
            reuse.store(node, old_output.as_ref().map(|(_, output)| output), entry);
        }
    }
    map
}

/// Pseudo-elements that can have a style.
const GENERATED: [PseudoElement; 4] = [
    PseudoElement::Before,
    PseudoElement::After,
    PseudoElement::Placeholder,
    PseudoElement::Marker,
];

/// Colour of the hint of a field, unless the page gives it another.
pub const PLACEHOLDER_COLOR: Color = Color::rgb(0x75, 0x75, 0x75);

/// What the user agent says of `::placeholder`.
static PLACEHOLDER: LazyLock<Vec<Declaration>> =
    LazyLock::new(|| parse_declarations(&tokenize("color: #757575")));

/// Style of the element at `place`, child of an element of style `parent`,
/// animations left out.
#[expect(clippy::too_many_arguments, reason = "the state of one cascade")]
fn element_style(
    doc: &Document,
    author_sheets: &[Stylesheet],
    prepared: &Prepared,
    place: &Place<'_>,
    parent: &ComputedStyle,
    is_root: bool,
    root_font_size: &mut f32,
    questions: &Questions<'_>,
    candidates: &mut Vec<Ranks>,
) -> Cascaded {
    let Place {
        node, element: el, ..
    } = *place;
    // (rang, spécificité, ordre, déclaration)
    let mut matched: Vec<Matched<'_>> = Vec::new();
    let mut order = 0u32;
    prepared.agent.candidates(place, candidates);
    collect_matching(
        doc,
        place,
        (&UA_SHEET.rules, &[]),
        candidates,
        (Role::Agent, None),
        questions,
        &mut order,
        &mut matched,
    );
    // Tableau d'une cellule : au plus trois niveaux au-dessus d'elle.
    let table = matches!(el.name.as_str(), "td" | "th")
        .then(|| {
            doc.ancestors(node)
                .take(3)
                .filter_map(|a| doc.element(a))
                .find(|a| a.name == "table")
        })
        .flatten();
    let quirks = doc.quirks_mode == rutilium_dom::QuirksMode::Quirks;
    let mut hints = presentational_hints(el, table, quirks);
    // A table takes no `-webkit-*` alignment from around it.
    if el.name == "table"
        && matches!(
            parent.text_align,
            TextAlign::WebkitLeft | TextAlign::WebkitRight | TextAlign::WebkitCenter
        )
    {
        hints.extend(parse_declarations(&tokenize("text-align:initial")));
    }
    let hint_base = order;
    for (rank, (sheet, index)) in author_sheets.iter().zip(&prepared.author).enumerate() {
        // Une feuille ne vaut que dans son arbre ; celle d'un arbre
        // fantôme atteint aussi son hôte et ce qu'il y distribue.
        let role = if sheet.scope == place.tree {
            Role::Member
        } else if sheet.scope.is_some() && sheet.scope == place.own_shadow {
            Role::Host
        } else if let (true, Some(slot)) = (
            sheet.scope.is_some() && sheet.scope == place.slot_tree,
            place.slot,
        ) {
            Role::Slotted(slot)
        } else {
            continue;
        };
        match role {
            Role::Agent | Role::Member => index.candidates(place, candidates),
            Role::Host => candidates.clone_from(&index.hosts),
            Role::Slotted(_) => candidates.clone_from(&index.slotted),
        }
        collect_matching(
            doc,
            place,
            (&sheet.rules, prepared.layers.of(rank)),
            candidates,
            (role, None),
            questions,
            &mut order,
            &mut matched,
        );
    }
    // Indications de présentation : origine auteur, spécificité nulle, avant toute règle.
    for d in &hints {
        matched.push(Matched {
            rank: RANK_AUTHOR,
            layer: HINTS,
            specificity: 0,
            order: hint_base,
            declaration: d,
        });
    }
    let inline = el
        .attr("style")
        .map(|s| parse_declarations(&tokenize(s)))
        .unwrap_or_default();
    for d in &inline {
        order = order.saturating_add(1);
        let rank = if d.important {
            RANK_AUTHOR_IMPORTANT
        } else {
            RANK_AUTHOR
        };
        matched.push(Matched {
            rank,
            layer: STYLE_ATTRIBUTE,
            specificity: 0,
            order,
            declaration: d,
        });
    }
    sort_cascade(&mut matched);
    style_from(
        &matched,
        parent,
        root_font_size,
        is_root,
        prepared.viewport,
        questions,
    )
}

/// Styles of the `::before` and `::after` of the element at `place`, of
/// style `style`, when they have a content, and of its `::placeholder` when
/// it is a field that a rule reaches; and whether any rule reaches them.
#[expect(clippy::too_many_arguments, reason = "the state of one cascade")]
fn generated_styles(
    doc: &Document,
    author_sheets: &[Stylesheet],
    prepared: &Prepared,
    place: &Place<'_>,
    style: &ComputedStyle,
    root_font_size: f32,
    questions: &Questions<'_>,
    candidates: &mut Vec<Ranks>,
) -> ([Option<Arc<ComputedStyle>>; 4], bool) {
    let Place {
        element: el, tree, ..
    } = *place;
    let mut out = [None, None, None, None];
    let mut reached = false;
    for (which, slot) in GENERATED.into_iter().zip(&mut out) {
        let hint = which == PseudoElement::Placeholder;
        if hint && !el.is_html("input") && !el.is_html("textarea") {
            continue;
        }
        let marker = which == PseudoElement::Marker;
        if marker && style.display != Display::ListItem {
            continue;
        }
        let mut matched: Vec<Matched<'_>> = Vec::new();
        let mut order = 0u32;
        prepared.agent_generated.candidates(place, candidates);
        collect_matching(
            doc,
            place,
            (&UA_SHEET.rules, &[]),
            candidates,
            (Role::Agent, Some(which)),
            questions,
            &mut order,
            &mut matched,
        );
        let sheets = author_sheets.iter().zip(&prepared.author_generated);
        for (rank, (sheet, index)) in sheets.enumerate() {
            if sheet.scope != tree || index.all.is_empty() {
                continue;
            }
            index.candidates(place, candidates);
            collect_matching(
                doc,
                place,
                (&sheet.rules, prepared.layers.of(rank)),
                candidates,
                (Role::Member, Some(which)),
                questions,
                &mut order,
                &mut matched,
            );
        }
        if matched.is_empty() && !(marker && style.has_inner_marker()) {
            continue;
        }
        reached = true;
        if hint {
            matched.extend(PLACEHOLDER.iter().map(|declaration| Matched {
                rank: 0,
                layer: UNLAYERED,
                specificity: 0,
                order: 0,
                declaration,
            }));
        }
        sort_cascade(&mut matched);
        let mut size = root_font_size;
        let generated = style_from(
            &matched,
            style,
            &mut size,
            false,
            prepared.viewport,
            questions,
        )
        .style;
        if marker {
            let plain =
                style_from(&[], style, &mut size, false, prepared.viewport, questions).style;
            let last = matched
                .iter()
                .rfind(|m| m.declaration.property == Longhand::Content);
            let hidden = last.is_some_and(|m| m.declaration.value == Value::Content(None));
            *slot = Some(Arc::new(crate::marker::marker_style(
                style, &generated, plain, hidden,
            )));
            continue;
        }
        if hint || generated.content.is_some() {
            *slot = Some(Arc::new(generated));
        }
    }
    (out, reached)
}

/// What the cascade gives an element.
struct Cascaded {
    style: ComputedStyle,
    /// Properties declared `!important`.
    important: Vec<Longhand>,
    /// A declaration names a value of the parent.
    reads_parent: bool,
}

/// Style que les déclarations `matched`, triées dans l'ordre de la cascade,
/// donnent à un élément (ou à un pseudo-élément) dont le parent a le style
/// `parent`, et les propriétés qu'elles déclarent `!important`. La taille
/// de police de l'élément racine devient celle de référence des `rem`.
fn style_from(
    matched: &[Matched<'_>],
    parent: &ComputedStyle,
    root_font_size: &mut f32,
    is_root: bool,
    viewport: Viewport,
    questions: &Questions<'_>,
) -> Cascaded {
    // Propriétés personnalisées d'abord : les `var()` des autres
    // déclarations en dépendent.
    let own_custom: Vec<(&Arc<str>, &crate::custom::Tokens, Rung)> = matched
        .iter()
        .filter_map(|m| match &m.declaration.value {
            Value::Custom { name, tokens } => Some((name, tokens, (m.rank, m.layer))),
            _ => None,
        })
        .collect();
    let custom = crate::custom::resolve(&own_custom, &parent.custom);
    // Les déclarations en attente sont substituées, puis analysées à la
    // place qu'elles occupent dans la cascade.
    let expanded: Vec<(u8, u32, Declaration)>;
    let mut list: Vec<(u8, u32, &Declaration)> = if matched
        .iter()
        .any(|m| m.declaration.property == Longhand::Pending)
    {
        let mut out = Vec::with_capacity(matched.len());
        for m in matched {
            let (rank, layer, declaration) = (m.rank, m.layer, m.declaration);
            match &declaration.value {
                Value::Custom { .. } => {}
                Value::Pending { name, tokens } => {
                    let mut value = Vec::new();
                    let valid = crate::custom::substitute(
                        tokens,
                        &mut |wanted| custom.get(wanted).cloned(),
                        0,
                        &mut value,
                    );
                    let mut parsed = Vec::new();
                    let mut parse = |value: &[Token]| {
                        let important = declaration.important;
                        crate::properties::parse_value(name, value, important, &mut parsed);
                        !parsed.is_empty()
                    };
                    // Invalid once its variables are known, the declaration
                    // still wins over those before it: it counts as `unset`.
                    if !valid || !parse(crate::syntax::trim(&value)) {
                        parse(&[Token::Ident("unset".into())]);
                    }
                    out.extend(parsed.into_iter().map(|d| (rank, layer, d)));
                }
                _ => out.push((rank, layer, declaration.clone())),
            }
        }
        expanded = out;
        expanded
            .iter()
            .map(|(rank, layer, declaration)| (*rank, *layer, declaration))
            .collect()
    } else {
        matched
            .iter()
            .filter(|m| m.declaration.property != Longhand::Custom)
            .map(|m| (m.rank, m.layer, m.declaration))
            .collect()
    };
    let spelled: Vec<(u8, Declaration)>;
    let list: Vec<(u8, &Declaration)> = if list.iter().any(|(.., d)| d.property == Longhand::All) {
        spelled = winners(&list);
        spelled.iter().map(|(rank, d)| (*rank, d)).collect()
    } else {
        revert_layers(&mut list);
        list.into_iter()
            .map(|(rank, _, declaration)| (rank, declaration))
            .collect()
    };

    let mut style = ComputedStyle::inherit_from(parent);
    style.custom = custom;
    let cx = Context {
        parent,
        root_font_size: *root_font_size,
        viewport,
        questions,
    };
    // La taille de police d'abord : les unités `em` des autres propriétés en dépendent.
    for (_, d) in list.iter().filter(|m| m.1.property == Longhand::FontSize) {
        apply(&mut style, d, &cx);
    }
    if is_root {
        *root_font_size = style.font_size;
    }
    let cx = Context {
        parent,
        root_font_size: *root_font_size,
        viewport,
        questions,
    };
    // La couleur ensuite : `currentcolor` des autres propriétés en dépend.
    for (_, d) in list.iter().filter(|m| m.1.property == Longhand::Color) {
        apply(&mut style, d, &cx);
    }
    for (_, d) in list
        .iter()
        .filter(|m| !matches!(m.1.property, Longhand::FontSize | Longhand::Color))
    {
        apply(&mut style, d, &cx);
    }
    style.resolve_stretch();
    style.resolve_legacy_box();
    // The root element is always a block.
    if is_root && matches!(style.display, Display::Inline | Display::Contents) {
        style.display = Display::Block;
    }
    let important = list
        .iter()
        .filter(|(rank, _)| *rank >= RANK_AUTHOR_IMPORTANT)
        .map(|(_, declaration)| declaration.property)
        .collect();
    // `unset` only takes from the parent what is inherited anyway.
    let reads_parent = list
        .iter()
        .any(|(_, declaration)| matches!(declaration.value, Value::Inherit));
    Cascaded {
        style,
        important,
        reads_parent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::{BgBox, BgImage, BgRepeat, BgSize};

    const VIEWPORT: Viewport = Viewport {
        width: 1000.0,
        height: 800.0,
    };

    fn styled(html: &str) -> (Document, StyleMap) {
        let doc = rutilium_html::parse_document(html);
        let sheets = collect_style_elements(&doc);
        let map = compute_styles(&doc, &sheets, VIEWPORT);
        (doc, map)
    }

    fn style_of(doc: &Document, map: &StyleMap, tag: &str) -> Arc<ComputedStyle> {
        let node = doc
            .find_html_element(doc.root(), tag)
            .expect("élément présent");
        Arc::clone(map.get(node).expect("style calculé"))
    }

    #[test]
    fn mask_properties_are_kept_like_background_layers() {
        let (doc, map) = styled(
            "<style>
               div { -webkit-mask: url(a.svg) no-repeat center / contain; background: red }
               span { mask-image: url(b.png), none; mask-size: 10px 20px }
               em { mask-image: none }
             </style><div><span></span><em></em></div>",
        );
        let div = style_of(&doc, &map, "div");
        let mask = div.mask.as_deref().expect("masque du div");
        let layers = mask.layers();
        assert_eq!(layers.len(), 1);
        assert!(matches!(layers[0].image, BgImage::Url(url) if &**url == "a.svg"));
        assert_eq!(layers[0].repeat, (BgRepeat::NoRepeat, BgRepeat::NoRepeat));
        assert_eq!(layers[0].size, BgSize::Contain);
        assert_eq!(layers[0].origin, BgBox::Border);
        // Le raccourci `mask` ne touche pas au fond.
        assert_eq!(div.background_color, Color::rgb(255, 0, 0));
        // Non hérité.
        let span = style_of(&doc, &map, "span");
        let mask = span.mask.as_deref().expect("masque du span");
        assert_eq!(mask.images.len(), 2);
        assert_eq!(
            mask.layers()[0].size,
            BgSize::Explicit(Some(Size::Px(10.0)), Some(Size::Px(20.0)))
        );
        assert!(style_of(&doc, &map, "em").mask.is_none());
    }

    #[test]
    fn comparison_functions_compute() {
        let (doc, map) = styled(
            "<style>
               html { font-size: 20px }
               p { width: min(100%, 600px); font-size: clamp(1rem, 2.5vw, 2rem);
                   margin-left: max(1em, 5vw); padding-left: min(10%, 2em);
                   height: calc(100% - min(50%, 2rem)) }
             </style><p>t</p>",
        );
        let p = style_of(&doc, &map, "p");
        // 2,5 % de 1000 px, entre 20 px et 40 px.
        assert_eq!(p.font_size, 25.0);
        // Sans pourcentage, la valeur calculée est en pixels.
        assert_eq!(p.margin.left, Size::Px(50.0));
        // Avec un pourcentage, elle attend le bloc conteneur.
        assert_eq!(p.width.resolve(1000.0), Some(600.0));
        assert_eq!(p.width.resolve(300.0), Some(300.0));
        assert_eq!(p.padding.left.resolve(1000.0), Some(50.0));
        assert_eq!(p.padding.left.resolve(200.0), Some(20.0));
        assert_eq!(p.height.resolve(1000.0), Some(960.0));
        assert_eq!(p.height.resolve(40.0), Some(20.0));
    }

    #[test]
    fn invalid_var_fallbacks_drop_the_declaration() {
        for bad in [
            "var(--a,;)",
            "var(--a,!)",
            "var(--a, \"\n",
            "var(--a, url(\"\n",
        ] {
            let (doc, map) = styled(&format!(
                "<style>p {{ --a: red; color: green; color: {bad} }}</style><p>t</p>"
            ));
            assert_eq!(
                style_of(&doc, &map, "p").color,
                Color::rgb(0, 128, 0),
                "{bad}"
            );
        }
        let (doc, map) =
            styled("<style>p {\n color: red;\n --a: green;\n color: var(--a , </style><p>t</p>");
        assert_eq!(style_of(&doc, &map, "p").color, Color::rgb(0, 128, 0));
        // Dans un bloc imbriqué, « ; » et « ! » restent permis.
        let (doc, map) = styled(
            "<style>p { --a: red; --b: { x; y! }; color: green; color: var(--a, [;]) }</style><p>t</p>",
        );
        assert_eq!(style_of(&doc, &map, "p").color, Color::rgb(255, 0, 0));
    }

    #[test]
    fn ua_defaults() {
        let (doc, map) = styled("<h1>t</h1><p>a <b>b</b> <a href=x>l</a></p><script>x</script>");
        let h1 = style_of(&doc, &map, "h1");
        assert_eq!(h1.display, Display::Block);
        assert_eq!(h1.font_size, 32.0);
        assert_eq!(h1.font_weight, 700.0);
        assert_eq!(h1.margin.top, Size::Px(32.0 * 0.67));
        assert_eq!(style_of(&doc, &map, "body").margin.left, Size::Px(8.0));
        assert_eq!(style_of(&doc, &map, "b").font_weight, 700.0);
        let a = style_of(&doc, &map, "a");
        assert_eq!(a.color, Color::rgb(0, 0, 238));
        assert!(a.underline);
        assert_eq!(style_of(&doc, &map, "script").display, Display::None);
    }

    #[test]
    fn rules_keyed_by_attribute_or_root_reach_their_elements() {
        let (doc, map) = styled(
            "<style>
               :root { color: rgb(1, 1, 1) }
               [data-mode=dark] { color: rgb(2, 2, 2) }
               [DATA-Kind] > * { color: rgb(3, 3, 3) }
               [lang]:not(.shown) { color: rgb(6, 6, 6) }
               :root::before { content: 'x'; color: rgb(4, 4, 4) }
               [data-mode]::after { content: 'y'; color: rgb(5, 5, 5) }
             </style>
             <p>a</p><h1 data-mode=dark>b</h1>
             <div data-kind=x><span>c</span></div>
             <h2 lang=fr>d</h2><h3 lang=fr class=shown>e</h3>",
        );
        let color = |tag: &str| style_of(&doc, &map, tag).color;
        assert_eq!(color("p"), Color::rgb(1, 1, 1));
        assert_eq!(color("h1"), Color::rgb(2, 2, 2));
        assert_eq!(color("span"), Color::rgb(3, 3, 3));
        assert_eq!(color("h2"), Color::rgb(6, 6, 6));
        assert_eq!(color("h3"), Color::rgb(1, 1, 1));
        let node = |tag: &str| doc.find_html_element(doc.root(), tag).expect("element");
        let before = map
            .pseudo(node("html"), PseudoElement::Before)
            .expect("::before");
        assert_eq!(before.color, Color::rgb(4, 4, 4));
        let after = map
            .pseudo(node("h1"), PseudoElement::After)
            .expect("::after");
        assert_eq!(after.color, Color::rgb(5, 5, 5));
        assert!(map.pseudo(node("p"), PseudoElement::After).is_none());
        assert!(map.pseudo(node("body"), PseudoElement::Before).is_none());
    }

    #[test]
    fn rules_keyed_by_a_prefixed_attribute_reach_their_elements() {
        // An attribute in a namespace is named whole (`xlink:href`) by a
        // plain selector and by its local name with `*|`.
        let (doc, map) = styled(
            "<style>
               [xlink\\:href] { color: rgb(7, 7, 7) }
               [*|href] { opacity: 0.5 }
             </style>
             <svg><use xlink:href='#a'></use><g></g></svg>",
        );
        let style = |name: &str| {
            let node = doc
                .descendants(doc.root())
                .find(|n| doc.element(*n).is_some_and(|e| e.name == name))
                .expect("element");
            Arc::clone(map.get(node).expect("style"))
        };
        assert_eq!(style("use").color, Color::rgb(7, 7, 7));
        assert!((style("use").opacity - 0.5).abs() < 1e-6);
        assert_ne!(style("g").color, Color::rgb(7, 7, 7));
    }

    #[test]
    fn a_sheet_applies_while_its_media_attribute_matches() {
        let (doc, map) = styled(
            "<style>p { color: rgb(1, 1, 1) }</style>
             <style media=print>* { color: rgb(9, 9, 9) !important }</style>
             <style media='(max-width: 1px)'>p { color: rgb(8, 8, 8) }</style>
             <style media='screen and (min-width: 1px)'>h1 { color: rgb(2, 2, 2) }</style>
             <style media=''>h2 { color: rgb(3, 3, 3) }</style>
             <p>a</p><h1>b</h1><h2>c</h2>",
        );
        let color = |tag: &str| style_of(&doc, &map, tag).color;
        assert_eq!(color("p"), Color::rgb(1, 1, 1));
        assert_eq!(color("h1"), Color::rgb(2, 2, 2));
        assert_eq!(color("h2"), Color::rgb(3, 3, 3));
    }

    #[test]
    fn cascade_order() {
        let (doc, map) = styled(
            "<style>
               p { color: red; margin: 10px }
               #x { color: green }
               .c { color: blue !important }
               p { margin-left: 2em; font-size: 20px }
             </style>
             <p id=x class=c style='color: black; padding: 1em'>t</p>",
        );
        let p = style_of(&doc, &map, "p");
        assert_eq!(
            p.color,
            Color::rgb(0, 0, 255),
            "!important l'emporte sur le style en ligne"
        );
        assert_eq!(p.margin.top, Size::Px(10.0));
        assert_eq!(
            p.margin.left,
            Size::Px(40.0),
            "em relatif à la taille de police de l'élément"
        );
        assert_eq!(p.padding.top, Size::Px(20.0));
    }

    #[test]
    fn custom_properties_feed_var_through_the_cascade() {
        let (doc, map) = styled(
            "<style>
               :root { --main: #102030; --Pad: 4px; --size: calc(2 * var(--Pad)); --border: 2px solid var(--main) }
               div { color: var(--main); padding: var(--Pad) var(--size); font-size: var(--absent, 20px);
                     border: var(--border); width: calc(var(--size) * 10) }
               span { --main: red; background: var(--main); color: var(--pad); margin-left: var(--nope) }
               em { color: blue; color: var(--nope) }
               p { margin: 1px; margin: var(--Pad) !important; margin-top: 7px }
             </style>
             <div><span>a</span><em>b</em><p style='--Pad: 3px; height: var(--Pad)'>c</p></div>",
        );
        let div = style_of(&doc, &map, "div");
        let dark = Color::rgb(0x10, 0x20, 0x30);
        assert_eq!(div.color, dark);
        assert_eq!(div.font_size, 20.0, "repli d'une propriété absente");
        assert_eq!(
            (div.padding.top, div.padding.right),
            (Size::Px(4.0), Size::Px(8.0))
        );
        assert_eq!(div.border_width.get(Side::Top), 2.0);
        assert_eq!(div.border_color_of(Side::Top), dark);
        assert_eq!(div.width, Size::Px(80.0));
        // Redéfinie plus bas, la propriété vaut pour le sous-arbre ; son nom
        // est sensible à la casse ; une déclaration dont une
        // référence est sans valeur vaut `unset`.
        let span = style_of(&doc, &map, "span");
        assert_eq!(span.background_color, Color::rgb(255, 0, 0));
        assert_eq!(
            span.color, dark,
            "`--pad` n'est pas `--Pad` : la couleur est héritée"
        );
        assert_eq!(span.margin.left, Size::Px(0.0));
        let em = style_of(&doc, &map, "em");
        assert_eq!(em.color, dark);
        // L'ordre et `!important` valent pour une déclaration substituée ;
        // l'attribut `style` déclare et lit des propriétés.
        let p = style_of(&doc, &map, "p");
        assert_eq!(
            (p.margin.top, p.margin.left),
            (Size::Px(3.0), Size::Px(3.0))
        );
        assert_eq!(p.height, Size::Px(3.0));
        assert_eq!(
            p.custom.get("--Pad").map(|t| crate::custom::serialize(t)),
            Some("3px".to_owned())
        );
        assert_eq!(
            div.custom
                .get("--size")
                .map(|t| crate::custom::serialize(t)),
            Some("calc(2 * 4px)".to_owned())
        );
    }

    #[test]
    fn the_hint_of_a_field_has_its_own_style() {
        let (doc, map) = styled(
            "<style>.a::placeholder { opacity: 0 } .b::-webkit-input-placeholder { color: inherit }
               ::placeholder { font-size: 20px }</style>
             <input class=a style='color:red'><textarea class=b style='color:red'></textarea><p>",
        );
        let hint = |tag: &str| {
            let node = doc
                .descendants(doc.root())
                .find(|n| doc.element(*n).is_some_and(|e| e.name == tag))
                .expect(tag);
            map.pseudo(node, PseudoElement::Placeholder).cloned()
        };
        let a = hint("input").expect("a field");
        assert_eq!((a.color, a.opacity), (PLACEHOLDER_COLOR, 0.0));
        assert_eq!(a.font_size, 20.0);
        let b = hint("textarea").expect("a field");
        assert_eq!(b.color, Color::rgb(255, 0, 0));
        assert!(hint("p").is_none());
        assert!(!map.has_pseudo(), "nothing to generate");
    }

    #[test]
    fn generated_content_has_its_own_style() {
        let (doc, map) = styled(
            "<style>
               p { font-size: 10px; color: blue; --mot: 'z' }
               p::before { content: 'a' attr(title) open-quote var(--mot); color: red; font-size: 2em }
               p:after { content: '' }
               em::before { color: red }
               b::after { content: none }
               i::after { content: url(x.png) }
             </style>
             <p title=T>x</p><em>e</em><b>b</b><i>i</i>",
        );
        let node = |tag: &str| doc.find_html_element(doc.root(), tag).expect("élément");
        let before = map
            .pseudo(node("p"), PseudoElement::Before)
            .expect("::before");
        // Le pseudo-élément hérite de son élément, puis ses règles valent.
        assert_eq!(before.color, Color::rgb(255, 0, 0));
        assert_eq!(before.font_size, 20.0);
        assert_eq!(before.display, Display::Inline);
        assert_eq!(
            before.content.as_deref(),
            Some(
                &[
                    ContentItem::Text("a".to_owned()),
                    ContentItem::Attr("title".to_owned()),
                    ContentItem::Text("\u{201c}".to_owned()),
                    ContentItem::Text("z".to_owned()),
                ][..]
            )
        );
        // Un contenu vide donne une boîte ; pas de contenu, pas de boîte.
        let after = map
            .pseudo(node("p"), PseudoElement::After)
            .expect("::after");
        assert_eq!(
            after.content.as_deref(),
            Some(&[ContentItem::Text(String::new())][..])
        );
        assert_eq!(after.color, Color::rgb(0, 0, 255));
        assert!(map.pseudo(node("em"), PseudoElement::Before).is_none());
        assert!(map.pseudo(node("b"), PseudoElement::After).is_none());
        assert!(map.pseudo(node("i"), PseudoElement::After).is_none());
        // Le style de l'élément lui-même n'en est pas touché, et un
        // sélecteur de pseudo-élément ne désigne aucun élément.
        assert_eq!(style_of(&doc, &map, "p").color, Color::rgb(0, 0, 255));
        let selectors =
            crate::selector::parse_selector_list(&tokenize("p::before")).expect("sélecteur");
        assert!(!selectors[0].matches(&doc, node("p")));
        assert!(selectors[0].matches_pseudo(&doc, node("p"), PseudoElement::Before));
        assert!(map.has_pseudo());
    }

    #[test]
    fn text_properties_are_inherited() {
        let (doc, map) = styled(
            "<style>
               div { text-transform: uppercase; letter-spacing: 0.5em; word-spacing: 3px;
                     word-break: break-word; font-size: 10px }
               em { letter-spacing: normal; word-wrap: break-word; text-transform: full-width }
             </style><div><span>a</span><em>b</em></div>",
        );
        let span = style_of(&doc, &map, "span");
        assert_eq!(span.text_transform, TextTransform::Uppercase);
        assert_eq!((span.letter_spacing, span.word_spacing), (5.0, 3.0));
        // `word-break: break-word` est l'ancienne écriture d'`overflow-wrap: anywhere`.
        assert_eq!(
            (span.word_break, span.overflow_wrap),
            (WordBreak::Normal, OverflowWrap::Anywhere)
        );
        let em = style_of(&doc, &map, "em");
        assert_eq!(em.letter_spacing, 0.0);
        assert_eq!(em.overflow_wrap, OverflowWrap::BreakWord);
        assert_eq!(em.text_transform, TextTransform::None);
        assert_eq!(
            TextTransform::Capitalize.apply("été d'or", false),
            "Été D'or"
        );
        assert_eq!(TextTransform::Capitalize.apply("tit", true), "tit");
        assert_eq!(TextTransform::Uppercase.apply("straße", false), "STRASSE");
    }

    #[test]
    fn inheritance_and_keywords() {
        let (doc, map) = styled(
            "<style>
               div { color: #123456; font-size: 10px; border: 1px solid; background: red }
               span { font-size: 150%; border-top: inherit; background: inherit }
               em { color: initial; font-size: 2rem }
             </style>
             <div><span>a<em>b</em></span></div>",
        );
        let div = style_of(&doc, &map, "div");
        let span = style_of(&doc, &map, "span");
        let em = style_of(&doc, &map, "em");
        assert_eq!(span.color, div.color);
        assert_eq!(span.font_size, 15.0);
        assert_eq!(span.background_color, Color::rgb(255, 0, 0));
        assert_eq!(span.border_widths().top, 1.0);
        assert_eq!(span.border_widths().left, 0.0);
        assert_eq!(span.border_color_of(Side::Top), div.color);
        assert_eq!(em.color, Color::BLACK);
        assert_eq!(em.font_size, 32.0);
        assert!(em.italic);
    }

    #[test]
    fn calc_and_new_properties() {
        let (doc, map) = styled(
            "<style>
               p { width: calc(100% - 20px); margin-left: calc(2 * 5px + 1em);
                   padding-top: calc((10px + 6px) / 4); height: calc(1px + ); }
               div { position: absolute; inset: 1px 2px; float: right; flex: 2 1 0;
                     z-index: 3; overflow: hidden auto; gap: 4px 8px; }
             </style><p>a</p><div>b</div>",
        );
        let p = style_of(&doc, &map, "p");
        assert_eq!(
            p.width,
            Size::Calc {
                px: -20.0,
                percent: 100.0
            }
        );
        assert_eq!(p.width.resolve(300.0), Some(280.0));
        assert_eq!(p.margin.left, Size::Px(26.0));
        assert_eq!(p.padding.top, Size::Px(4.0));
        // Une expression invalide écarte la déclaration.
        assert_eq!(p.height, Size::Auto);
        let div = style_of(&doc, &map, "div");
        assert_eq!(div.position, Position::Absolute);
        assert_eq!(div.inset.top, Size::Px(1.0));
        assert_eq!(div.inset.left, Size::Px(2.0));
        assert_eq!(div.float, Float::Right);
        assert_eq!((div.flex_grow, div.flex_shrink), (2.0, 1.0));
        assert_eq!(div.flex_basis, Some(Size::Px(0.0)));
        assert_eq!(div.z_index, Some(3));
        assert_eq!(
            (div.overflow_x, div.overflow_y),
            (Overflow::Hidden, Overflow::Auto)
        );
        assert_eq!(
            (div.row_gap, div.column_gap),
            (Size::Px(4.0), Size::Px(8.0))
        );
    }

    #[test]
    fn media_and_hints() {
        let (doc, map) = styled(
            "<style>
               @media (max-width: 500px) { p { color: red } }
               @media (min-width: 500px) { p { color: green } }
             </style>
             <p align=CENTER>t</p><table bgcolor='#ff0000' width=50%></table>",
        );
        let p = style_of(&doc, &map, "p");
        assert_eq!(p.color, Color::rgb(0, 128, 0));
        assert_eq!(p.text_align, TextAlign::Center);
        let table = style_of(&doc, &map, "table");
        assert_eq!(table.background_color, Color::rgb(255, 0, 0));
        assert_eq!(table.width, Size::Percent(50.0));
    }

    /// `width` of the `<p>` of a page with these rules.
    fn width_with(css: &str, attributes: &str) -> Size {
        let (doc, map) = styled(&format!("<style>{css}</style><p {attributes}>x</p>"));
        style_of(&doc, &map, "p").width
    }

    #[test]
    fn revert_goes_back_to_the_styles_of_the_browser() {
        let heading = |css: &str| {
            let (doc, map) = styled(&format!(
                "<style>h1 {{ display: inline; font-weight: 400 }} {css}</style><h1 class=c>x</h1>"
            ));
            let style = style_of(&doc, &map, "h1");
            (style.display, style.font_weight)
        };
        assert_eq!(heading(""), (Display::Inline, 400.0));
        assert_eq!(heading(".c { all: revert }"), (Display::Block, 700.0));
        assert_eq!(heading(".c { all: unset }"), (Display::Inline, 400.0));
        assert_eq!(
            heading("h1 { display: flex !important } .c { display: revert !important }"),
            (Display::Block, 400.0)
        );
        assert_eq!(
            heading("@layer a { .c { all: revert } }"),
            (Display::Inline, 400.0)
        );
        assert_eq!(heading(".c { all: 3px }"), (Display::Inline, 400.0));
    }

    #[test]
    fn old_pages_write_any_text_for_a_color() {
        let color = |value: &str| legacy_color(value).unwrap_or_default();
        for (value, expected) in [
            ("red", "red"),
            (" #f60 ", "#f60"),
            ("ff6600", "#ff6600"),
            ("#ff6600", "#ff6600"),
            ("f60", "#0f0600"),
            ("chucknorris", "#c00000"),
            ("#", "#000000"),
            ("\u{1f600}", "#000000"),
            ("zzé", "#000000"),
            ("000000012000000034000000056", "#123456"),
            ("transparent", ""),
            ("", ""),
        ] {
            assert_eq!(color(value), expected, "{value}");
        }
    }

    #[test]
    fn all_mixes_with_what_names_a_property() {
        let of = |css: &str| {
            let (doc, map) = styled(&format!("<style>{css}</style><p class=c>x</p>"));
            let style = style_of(&doc, &map, "p");
            (style.width, style.height, style.font_weight)
        };
        let (px, auto) = (Size::Px, Size::Auto);
        let before = "p { width: 1px; height: 2px; font-weight: 700 }";
        for (css, expected) in [
            (".c { all: unset; width: 3px }", (px(3.0), auto, 400.0)),
            (".c { width: 3px; all: unset }", (auto, auto, 400.0)),
            (
                ".c { width: 3px !important; all: unset }",
                (px(3.0), auto, 400.0),
            ),
            // `width` goes back under the page, and `all` with it.
            (
                ".c { all: unset; width: revert; height: 4px }",
                (auto, px(4.0), 400.0),
            ),
            (
                "@layer a { .c { all: unset } } .c { all: revert-layer; height: 4px }",
                (auto, px(4.0), 400.0),
            ),
            (".c { --v: unset; all: var(--v) }", (auto, auto, 400.0)),
            (
                ".c { --v: 3px; all: unset; width: var(--v) }",
                (px(3.0), auto, 400.0),
            ),
        ] {
            assert_eq!(of(&format!("{before} {css}")), expected, "{css}");
        }
    }

    #[test]
    fn attributes_set_the_borders_of_old_pages() {
        let of = |html: &str, name: &str| {
            let (doc, map) = styled(html);
            let style = style_of(&doc, &map, name);
            (
                style.border_widths().bottom,
                style.border_style.top,
                style.border_color.top,
            )
        };
        let red = crate::values::named_color("red");
        assert_eq!(
            of("<iframe></iframe>", "iframe"),
            (2.0, BorderStyle::Inset, None)
        );
        assert_eq!(of("<iframe frameborder=0></iframe>", "iframe").0, 0.0);
        assert_eq!(of("<iframe frameborder=no></iframe>", "iframe").0, 0.0);
        assert_eq!(of("<iframe frameborder=1></iframe>", "iframe").0, 2.0);
        assert_eq!(of("<hr>", "hr"), (1.0, BorderStyle::Inset, None));
        assert_eq!(of("<hr color=red>", "hr"), (1.0, BorderStyle::Solid, red));
        assert_eq!(of("<hr size=1>", "hr").0, 0.0);
        assert_eq!(of("<hr size=5px>", "hr").0, 1.0);
        assert_eq!(
            of("<img border=3px>", "img"),
            (3.0, BorderStyle::Solid, None)
        );
        assert_eq!(of("<img border=0>", "img").0, 0.0);
        let table = "<table border=1 bordercolor=red><tr><td>x</table>";
        assert_eq!(of(table, "td"), (1.0, BorderStyle::Solid, red));
        // The color alone asks for no border.
        for attributes in ["", "border=0", "style='border:0'"] {
            let table = format!("<table bordercolor=red {attributes}><tr><td>x</table>");
            assert_eq!(of(&table, "table").0, 0.0, "{attributes}");
            assert_eq!(of(&table, "td").0, 0.0, "{attributes}");
        }
    }

    #[test]
    fn the_root_element_is_a_block() {
        for css in ["all: initial", "display: inline", "display: contents"] {
            let (doc, map) = styled(&format!("<style>:root {{ {css} }}</style>"));
            assert_eq!(style_of(&doc, &map, "html").display, Display::Block);
        }
    }

    #[test]
    fn layers_come_before_specificity() {
        let width = |css: &str| width_with(css, "id=i class=c");
        let px = Size::Px;
        // No layer wins over any layer, a later layer over an earlier one.
        assert_eq!(
            width("p { width: 1px } @layer a { #i { width: 2px } }"),
            px(1.0)
        );
        let two = "@layer a { #i { width: 1px } } @layer b { p { width: 2px } }";
        assert_eq!(width(two), px(2.0));
        assert_eq!(width(&format!("@layer b, a; {two}")), px(1.0));
        // A statement counts only where its condition holds.
        assert_eq!(
            width(&format!("@media print {{ @layer b, a; }} {two}")),
            px(2.0)
        );
        // What a layer declares itself wins over the layers it holds.
        let nested = "@layer a { p { width: 1px } @layer z { #i { width: 2px } } }
                      @layer a.y { #i { width: 3px } }";
        assert_eq!(width(nested), px(1.0));
        let inner = "@layer a { @layer z { #i { width: 2px } } } @layer a.y { p { width: 3px } }";
        assert_eq!(width(inner), px(3.0));
        // Inside a rule, and without a name.
        assert_eq!(width("p { width: 1px; @layer a { width: 2px } }"), px(1.0));
        assert_eq!(
            width("@layer { #i { width: 1px } } @layer { p { width: 2px } }"),
            px(2.0)
        );
        // `!important` turns the order round.
        let important = "@layer a { p { width: 1px !important } }
                         @layer b { #i { width: 2px !important } } #i { width: 3px !important }";
        assert_eq!(width(important), px(1.0));
        assert_eq!(width("@layer a b { p { width: 1px } }"), Size::Auto);
    }

    #[test]
    fn a_sheet_applied_twice_has_other_unnamed_layers_each_time() {
        let (doc, _) = styled("<p>x</p>");
        let sheet = |width| parse_stylesheet(&format!("@layer {{ p {{ width: {width}px }} }}"));
        let (a, b) = (sheet(1), sheet(2));
        let styles = compute_styles(&doc, &[a.clone(), b, a], VIEWPORT);
        assert_eq!(style_of(&doc, &styles, "p").width, Size::Px(1.0));
    }

    #[test]
    fn the_style_attribute_wins_over_layers() {
        let css = "@layer a { p { width: 1px !important } } p { width: 2px }";
        assert_eq!(width_with(css, "style='width: 3px'"), Size::Px(1.0));
        assert_eq!(
            width_with(css, "style='width: 3px !important'"),
            Size::Px(3.0)
        );
        assert_eq!(
            width_with("p { width: 2px }", "style='width: revert-layer'"),
            Size::Px(2.0)
        );
    }

    #[test]
    fn revert_layer_leaves_the_whole_layer() {
        let width = |css: &str| width_with(css, "id=i class=c");
        let base = "@layer a { p { width: 1px } } @layer b { p { width: 2px }";
        assert_eq!(
            width(&format!("{base} .c {{ width: revert-layer }} }}")),
            Size::Px(1.0)
        );
        // A stronger declaration of the same layer still wins.
        assert_eq!(
            width(&format!(
                "{base} .c {{ width: revert-layer }} #i {{ width: 3px }} }}"
            )),
            Size::Px(3.0)
        );
        assert_eq!(
            width("p { width: 1px } .c { width: revert-layer }"),
            Size::Auto
        );
        // Under the weakest layer stand the attributes of the element.
        let (doc, map) = styled(
            "<style>@layer { td { width: revert-layer } }</style>
             <table><tr><td width=44>x</table>",
        );
        assert_eq!(style_of(&doc, &map, "td").width, Size::Px(44.0));
        // The same for a custom property, and through one.
        assert_eq!(
            width(
                "@layer a { p { --w: 1px } } p { --w: 2px; width: var(--w) }
                 .c { --w: revert-layer }"
            ),
            Size::Px(1.0)
        );
        assert_eq!(
            width(&format!(
                "{base} .c {{ width: var(--none, revert-layer) }} }}"
            )),
            Size::Px(1.0)
        );
    }

    #[test]
    fn an_important_revert_layer_leaves_what_stands_between() {
        let width = |css: &str, attributes| width_with(css, attributes);
        // Back under the layer `a`: the rule without a layer goes too.
        let css = "@layer z { p { width: 1px } }
                   @layer a { p { width: 2px; width: revert-layer !important } } p { width: 3px }";
        assert_eq!(width(css, "style='width: 4px'"), Size::Px(1.0));
        // That of the attribute only leaves the attribute.
        let inline = "style='width: 4px; width: revert-layer !important'";
        assert_eq!(width("p { width: 3px }", inline), Size::Px(3.0));
        let important = "@layer a { p { width: 2px !important } } p { width: 3px }";
        assert_eq!(width(important, inline), Size::Px(2.0));
        // The same for a custom property.
        let custom = "@layer z { p { --w: 1px } } p { --w: 3px; width: var(--w) }
                      @layer a { p { --w: revert-layer !important } }";
        assert_eq!(width(custom, "style='--w: 4px'"), Size::Px(1.0));
    }

    #[test]
    fn a_layer_of_countless_names_is_an_error() {
        let css = format!("@layer a{} {{ p {{ width: 1px }} }}", ".a".repeat(300_000));
        assert_eq!(width_with(&css, ""), Size::Auto);
    }

    #[test]
    fn stretched_sizes_fill_the_containing_block() {
        let (doc, map) = styled(
            "<style>
               p { width: stretch; margin: 1px 2px 3px 10%; padding: 4px; border: 1px solid }
               i { box-sizing: border-box; max-width: -webkit-fill-available; padding: 4px;
                   min-height: stretch; margin-top: 10%; margin-bottom: 5px }
               b { position: absolute; left: 7px; width: stretch; width: 50px; height: stretch }
               u { width: -webkit-fill-available; width: 20px }
             </style><p>x</p><i>x</i><b>x</b><u>x</u>",
        );
        let style = |tag| style_of(&doc, &map, tag);
        // The box itself takes its margins, padding and borders.
        assert_eq!(
            style("p").width,
            Size::Calc {
                px: -12.0,
                percent: 90.0
            }
        );
        assert_eq!(style("i").width, Size::Auto);
        assert_eq!(style("i").max_width, Size::Percent(100.0));
        // A vertical margin in percentage is relative to the width.
        assert_eq!(
            style("i").min_height,
            Size::Calc {
                px: -5.0,
                percent: 100.0
            }
        );
        assert_eq!(style("b").width, Size::Px(50.0));
        assert_eq!(style("b").height, Size::Percent(100.0));
        // The last declaration wins.
        assert_eq!(style("u").width, Size::Px(20.0));
    }

    #[test]
    fn shadow_trees_scope_their_styles() {
        use rutilium_dom::Namespace;
        let mut doc = rutilium_html::parse_document(
            "<style>p { color: rgb(5, 5, 5) } span { color: rgb(7, 7, 7) }
                    #hote { font-size: 20px }</style>
             <p id=dehors>dehors</p>\
             <div id=hote class=on><span slot=a id=distribue>A</span><i id=oublie slot=nulle>x</i>texte</div>",
        );
        let by_id = |doc: &Document, id: &str| {
            doc.descendants(doc.root())
                .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some(id)))
                .expect("élément")
        };
        let host = by_id(&doc, "hote");
        let root = doc.attach_shadow(host, true).expect("racine fantôme");
        assert_eq!(
            doc.attach_shadow(host, true),
            None,
            "un seul arbre par hôte"
        );
        let add = |doc: &mut Document, parent: NodeId, name: &str, text: &str| {
            let element = doc.create_element(name, Namespace::Html, Vec::new());
            if !text.is_empty() {
                let content = doc.create_text(text);
                doc.append_child(element, content);
            }
            doc.append_child(parent, element);
            element
        };
        add(
            &mut doc,
            root,
            "style",
            ":host { color: rgb(1, 2, 3); font-size: 30px }
             :host(.on) p { font-weight: 700 }
             :host(.off) p { opacity: 0.5 }
             p { color: rgb(9, 9, 9) }
             ::slotted(span) { text-decoration: underline; color: rgb(4, 4, 4) }
             div ::slotted(span) { opacity: 0.5 }",
        );
        let inner = add(&mut doc, root, "p", "dedans");
        let named = add(&mut doc, root, "slot", "");
        doc.set_attr(named, "name", "a");
        let default = add(&mut doc, root, "slot", "repli");
        let (outside, slotted, forgotten) = (
            by_id(&doc, "dehors"),
            by_id(&doc, "distribue"),
            by_id(&doc, "oublie"),
        );

        // L'arbre aplati : l'hôte montre son arbre fantôme, les emplacements
        // ce qui y est distribué.
        assert_eq!(doc.flat_children(host).len(), 4);
        assert_eq!(doc.flat_children(named), [slotted]);
        assert_eq!(doc.assigned_slot(slotted), Some(named));
        assert_eq!(doc.flat_parent(slotted), Some(named));
        assert_eq!(doc.flat_parent(inner), Some(host));
        // Le texte de l'hôte va dans l'emplacement sans nom, à la place du repli.
        let text = doc.flat_children(default);
        assert_eq!(text.len(), 1);
        assert_eq!(doc.text(text[0]), Some("texte"));
        // Un enfant qui demande un emplacement absent n'est pas affiché.
        assert_eq!(doc.flat_parent(forgotten), None);
        assert!(doc.is_connected(inner) && doc.containing_shadow_root(inner) == Some(root));

        let sheets = collect_style_elements(&doc);
        assert_eq!(sheets.len(), 2);
        let map = compute_styles(&doc, &sheets, VIEWPORT);
        let style = |node: NodeId| Arc::clone(map.get(node).expect("style calculé"));
        // Les règles du document n'entrent pas dans l'arbre fantôme, et les
        // siennes n'en sortent pas.
        assert_eq!(style(inner).color, Color::rgb(9, 9, 9));
        assert_eq!(style(outside).color, Color::rgb(5, 5, 5));
        // `:host` désigne l'hôte, mais le document l'emporte sur lui.
        assert_eq!(style(host).color, Color::rgb(1, 2, 3));
        assert_eq!(style(host).font_size, 20.0);
        // `:host(.on) p` : depuis l'arbre fantôme, à travers sa racine.
        assert_eq!(style(inner).font_weight, 700.0);
        assert_eq!(style(inner).opacity, 1.0);
        // Le paragraphe hérite de l'hôte, son parent dans l'arbre aplati.
        assert_eq!(style(inner).font_size, 20.0);
        // `::slotted(span)` atteint le nœud distribué ; la règle du document
        // l'emporte ; `div ::slotted()` ne correspond à rien.
        assert!(style(slotted).underline);
        assert_eq!(style(slotted).color, Color::rgb(7, 7, 7));
        assert_eq!(style(slotted).opacity, 1.0);
        // Un emplacement ne crée pas de boîte ; un enfant non distribué n'a
        // pas de style.
        assert_eq!(style(named).display, Display::Contents);
        assert!(map.get(forgotten).is_none());
    }

    #[test]
    fn a_table_resets_its_text_in_quirks_mode_only() {
        let page = "<style>center { font-size: 30px; font-weight: bold }</style>\
            <center><table><tr><td>t</td></tr></table></center>";
        for (doctype, align, size, bold) in [
            ("", TextAlign::Start, 16.0, false),
            ("<!doctype html>", TextAlign::Start, 30.0, true),
        ] {
            let (doc, map) = styled(&format!("{doctype}{page}"));
            let cell = style_of(&doc, &map, "td");
            assert_eq!(cell.text_align, align);
            assert!((cell.font_size - size).abs() < 0.01);
            assert_eq!(cell.font_weight > 500.0, bold);
            assert_eq!(
                style_of(&doc, &map, "table").aligned_by_parent,
                Some(TextAlign::WebkitCenter)
            );
        }
    }

    /// What an element tries, sorted by the names around it, holds all the
    /// selectors that match it, and little else.
    #[test]
    fn candidates_are_all_that_match() {
        const MORE: &str = ":root { top: 0 } * { top: 0 } .a, #x, p > .c, * > * { top: 0 }
            :host { top: 0 } :host(.a) > p { top: 0 } ::slotted(.b) { top: 0 } .b::before, .b { top: 0 }
            LI.a { top: 0 } svg > [VIEWBOX] { top: 0 } [xlink\\:href] { top: 0 } [*|href] { top: 0 }
            foreignObject > .a { top: 0 } section > :is(p, .a > .b, #y, [title]) { top: 0 }";
        const PAGE: &str = "<div class='a b' id=x data-x=1 lang=fr><p class=c title=t><b class='c  a'>x</b></p>
            <ul class=b><li class=a>1<li class='a c'><span></span><i class=b title>z</i></ul>
            <svg viewBox=1 class=b><g viewBox=2 xlink:href=u class=a></g><foreignObject><p class='a b'>v</p>
            </foreignObject></svg><section class=a id=y><p class=b>s<p class=c><input class=a disabled required>
            <b class=a><slot></slot></b></section><p class='a c'>t</p></div>";
        let mut doc = rutilium_html::parse_document(PAGE);
        let host = doc
            .descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|el| el.name == "section"))
            .expect("a section");
        let inner: Vec<NodeId> = doc.children(host).skip(1).collect();
        let shadow = doc.attach_shadow(host, true).expect("no shadow tree yet");
        for node in inner {
            doc.append_child(shadow, node);
        }
        let sheet = parse_stylesheet(&format!("{}{MORE}", crate::style_cache_tests::SHEET));
        let (index, generated) = index_sheet(&sheet, VIEWPORT);
        let (mut trees, mut above) = (Trees::default(), Above::default());
        let (mut tried, mut matched, mut all) = (0, 0, 0);
        let mut candidates = Vec::new();
        for node in styled_nodes(&doc) {
            let Some(mut place) = Place::of(&doc, node, &mut trees) else {
                continue;
            };
            place.around = above.of(&doc, node);
            let slot = place.slot;
            let mut hosts = index.hosts.iter();
            let mut slotted = index.slotted.iter();
            index.candidates(&place, &mut candidates);
            let mut plain = candidates.iter();
            tried += candidates.len();
            let mut other = Vec::new();
            generated.candidates(&place, &mut other);
            let mut other = other.iter();
            for &rank in &index.all {
                for (at, selector) in sheet.rules[rank].selectors.iter().enumerate() {
                    all += 1;
                    let this = |ranks: &Ranks| (ranks.0 as usize, ranks.1 as usize) == (rank, at);
                    let before = selector.matches_pseudo(&doc, node, PseudoElement::Before)
                        || selector.matches_pseudo(&doc, node, PseudoElement::After);
                    let checks: [(bool, &mut std::slice::Iter<'_, Ranks>); 4] = [
                        (selector.matches(&doc, node), &mut plain),
                        (before, &mut other),
                        (selector.matches_host(&doc, node), &mut hosts),
                        (
                            slot.is_some_and(|slot| selector.matches_slotted(&doc, node, slot)),
                            &mut slotted,
                        ),
                    ];
                    for (matches, ranks) in checks {
                        // In the order of the sheet: each search goes on
                        // from where the last one stopped.
                        if matches {
                            matched += 1;
                            assert!(ranks.any(this), "rule {rank}, selector {at}, {node:?}");
                        }
                    }
                }
            }
        }
        assert!(matched > 200, "{matched}");
        assert!(tried * 3 < all, "{tried} of {all}");
    }
}
