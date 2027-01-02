//! Moteur de style de Rutilium.
//!
//! - [`syntax`] : tokenizer CSS ;
//! - [`selector`] : sélecteurs, spécificité, correspondance ;
//! - [`values`] / [`properties`] / [`grid`] : valeurs et déclarations ;
//! - [`transform`] : fonctions de transformation et matrices affines ;
//! - [`animation`] : animations et transitions ;
//! - [`stylesheet`] : règles et requêtes média ;
//! - [`style`] : cascade et [`style::ComputedStyle`].
//!
//! ```
//! use brookite::{collect_style_elements, compute_styles, Viewport};
//!
//! let doc = rutilium_html::parse_document("<style>p { color: #4CC9A8 }</style><p>Rutilium");
//! let sheets = collect_style_elements(&doc);
//! let styles = compute_styles(&doc, &sheets, Viewport { width: 1280.0, height: 720.0 });
//! let p = doc.find_html_element(doc.root(), "p").expect("p");
//! assert_eq!(styles.get(p).expect("style").color.g, 0xC9);
//! ```

pub mod animation;
pub mod background;
mod color;
mod container;
pub mod custom;
pub mod filter;
pub mod grid;
mod invalidation;
mod marker;
pub mod math;
pub mod properties;
pub mod selector;
pub mod style;
#[cfg(test)]
mod style_cache_tests;
pub mod stylesheet;
pub mod svg;
pub mod syntax;
pub mod transform;
pub mod values;

pub use animation::{
    AnimationEvent, AnimationStyle, Animator, Easing, ScriptAnimation, TransitionStyle,
};
pub use background::{
    BackgroundStyle, BgBox, BgImage, BgLayer, BgPosition, BgRepeat, BgSize, BoxShadow, ColorStop,
    Gradient, GradientShape, LineDirection, RadialExtent,
};
pub use container::{ContainerSizes, ContainerType};
pub use custom::CustomProperties;
pub use filter::{ColorMatrix, Filter, FilterKind};
pub use grid::{Breadth, GridAreas, GridLine, Repeat, TrackEntry, TrackList, TrackSize};
pub use properties::{ContentItem, Corner, Side};
pub use selector::PseudoElement;
pub use style::{
    Alignment, BorderStyle, Clear, ComputedStyle, Corners, Display, Edges, FlexDirection, FlexWrap,
    Float, LineHeight, ListStyle, ObjectFit, Overflow, OverflowWrap, Overscroll, PLACEHOLDER_COLOR,
    Position, Size, SizeKeyword, StyleCache, StyleMap, TextAlign, TextTransform, VerticalAlign,
    Visibility, WhiteSpace, WordBreak, collect_style_elements, compute_styles, compute_styles_at,
    compute_styles_cached, is_style_element, ua_attributes,
};
pub use stylesheet::{
    FontFace, Import, Layer, MediaList, Stylesheet, Viewport, media_attribute, parse_imported,
    parse_stylesheet,
};
pub use svg::{SvgLineCap, SvgLineJoin, SvgPaint, SvgStyle, TransformBox};
pub use transform::{Affine, Solid, TransformFunction};

/// Vrai si le moteur de style accepte la déclaration `property: value`
/// (`CSS.supports`).
#[must_use]
pub fn supports(property: &str, value: &str) -> bool {
    let source = format!("{property}:{value}");
    !properties::parse_declarations(&syntax::tokenize(&source)).is_empty()
}
pub use values::Color;
