//! Container queries: `@container` conditions, and the units of length that
//! hang on a container (`cqw`, `cqh`…).
//!
//! A condition asks about an ancestor of the element: its size, which only
//! the layout knows, or its custom properties. The cascade answers with the
//! sizes of the last layout ([`ContainerSizes`]) and notes, for each element,
//! what its rules asked and what the answer was ([`Asked`]). Once the page is
//! laid out, [`crate::StyleCache::containers_changed`] tells whether one of
//! these answers is another one now: the styles are then computed again, from
//! the same cache, and only the elements whose answers changed are looked up.
//!
//! KNOWN LIMITS: `scroll-state()`, and style queries on anything else than
//! the value of a custom property, are unknown, thus never met; names are not
//! scoped to their shadow tree.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use rutilium_dom::{Document, NodeId};

use crate::style::{ComputedStyle, StyleMap};
use crate::stylesheet::Viewport;
use crate::syntax::{Token, matching_close, split_top_level, trim};
use crate::values::{Length, fold_calc, parse_length};

/// Width and height of the content box of each container, by element, as the
/// last layout found them. An element without a box has none.
pub type ContainerSizes = HashMap<NodeId, (f32, f32)>;

/// Computed value of `container-type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContainerType {
    /// `normal`: only style queries can ask about the element.
    #[default]
    Normal,
    /// `inline-size`
    InlineSize,
    /// `size`
    Size,
}

/// Deepest nesting of parentheses in a condition.
const MAX_DEPTH: usize = 16;

/// What a size query looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dimension {
    Width,
    Height,
    /// Width over height.
    Ratio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}

impl Comparison {
    fn holds(self, a: f32, b: f32) -> bool {
        match self {
            Self::Less => a < b,
            Self::LessOrEqual => a <= b,
            #[expect(clippy::float_cmp, reason = "the two sides of a CSS equality")]
            Self::Equal => a == b,
            Self::GreaterOrEqual => a >= b,
            Self::Greater => a > b,
        }
    }

    /// The same comparison, its sides exchanged.
    fn reversed(self) -> Self {
        match self {
            Self::Less => Self::Greater,
            Self::LessOrEqual => Self::GreaterOrEqual,
            Self::Equal => Self::Equal,
            Self::GreaterOrEqual => Self::LessOrEqual,
            Self::Greater => Self::Less,
        }
    }
}

/// What a dimension is compared with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bound {
    Length(Length),
    Number(f32),
}

#[derive(Clone, Debug, PartialEq)]
enum Query {
    Not(Box<Query>),
    All(Vec<Query>),
    Any(Vec<Query>),
    /// `(width >= 600px)`: each comparison has to hold.
    Compare(Dimension, Vec<(Comparison, Bound)>),
    /// `(width)`: not zero.
    NotZero(Dimension),
    Orientation {
        portrait: bool,
    },
    /// `style(--name: value)`, or `style(--name)` without a value.
    Custom(Arc<str>, Option<Vec<Token>>),
    /// Not understood: neither true nor false.
    Unknown,
}

impl Query {
    /// True if a part of the query is not understood. No container can then
    /// answer, even if another part would be enough.
    fn has_unknown(&self) -> bool {
        match self {
            Self::Not(inner) => inner.has_unknown(),
            Self::All(list) | Self::Any(list) => list.iter().any(Self::has_unknown),
            Self::Unknown => true,
            _ => false,
        }
    }

    /// Axes that the container has to answer for.
    fn axes(&self) -> (bool, bool) {
        match self {
            Self::Not(inner) => inner.axes(),
            Self::All(list) | Self::Any(list) => list
                .iter()
                .map(Self::axes)
                .fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1)),
            Self::Compare(dimension, _) | Self::NotZero(dimension) => match dimension {
                Dimension::Width => (true, false),
                Dimension::Height => (false, true),
                Dimension::Ratio => (true, true),
            },
            Self::Orientation { .. } => (true, true),
            Self::Custom(..) | Self::Unknown => (false, false),
        }
    }

    /// Answer about a container; `None`: unknown.
    fn answer(&self, about: &Container<'_>) -> Option<bool> {
        match self {
            Self::Not(inner) => inner.answer(about).map(|held| !held),
            Self::All(list) => {
                let answers: Vec<_> = list.iter().map(|query| query.answer(about)).collect();
                if answers.contains(&Some(false)) {
                    return Some(false);
                }
                (!answers.contains(&None)).then_some(true)
            }
            Self::Any(list) => {
                let answers: Vec<_> = list.iter().map(|query| query.answer(about)).collect();
                if answers.contains(&Some(true)) {
                    return Some(true);
                }
                (!answers.contains(&None)).then_some(false)
            }
            Self::Compare(dimension, comparisons) => {
                let value = about.measure(*dimension)?;
                let mut held = true;
                for (comparison, bound) in comparisons {
                    held &= comparison.holds(value, about.resolve(*bound)?);
                }
                Some(held)
            }
            Self::NotZero(dimension) => Some(about.measure(*dimension)? != 0.0),
            Self::Orientation { portrait } => {
                let (width, height) = about.size?;
                Some((height >= width) == *portrait)
            }
            Self::Custom(name, wanted) => {
                let custom = &about.style.custom;
                let value = custom.get(name);
                let Some(wanted) = wanted else {
                    return Some(value.is_some());
                };
                let mut expected = Vec::new();
                let valid = crate::custom::substitute(
                    wanted,
                    &mut |other| custom.get(other).cloned(),
                    0,
                    &mut expected,
                );
                Some(match (value, trim(&expected)) {
                    (value, [Token::Ident(word)]) if word.eq_ignore_ascii_case("initial") => {
                        value.is_none()
                    }
                    (Some(value), expected) => valid && trim(value) == expected,
                    (None, _) => false,
                })
            }
            Self::Unknown => None,
        }
    }
}

/// A container, as a condition sees it.
struct Container<'a> {
    style: &'a ComputedStyle,
    size: Option<(f32, f32)>,
    viewport: Viewport,
    root_font_size: f32,
    /// See [`Asker::unit_base`], for the container itself.
    unit_base: &'a dyn Fn() -> (f32, f32),
}

impl Container<'_> {
    fn measure(&self, dimension: Dimension) -> Option<f32> {
        let (width, height) = self.size?;
        match dimension {
            Dimension::Width => Some(width),
            Dimension::Height => Some(height),
            Dimension::Ratio => Some(width / height).filter(|ratio| ratio.is_finite()),
        }
    }

    fn resolve(&self, bound: Bound) -> Option<f32> {
        match bound {
            Bound::Number(value) => Some(value),
            Bound::Length(length) => length.absolute(
                self.style.font_size,
                self.root_font_size,
                (self.viewport.width, self.viewport.height),
                self.unit_base,
            ),
        }
    }
}

/// One condition of a `@container` rule: the name of the container it asks
/// about, if it gives one, and the question.
#[derive(Clone, Debug, PartialEq)]
struct Condition {
    name: Option<String>,
    query: Option<Query>,
}

/// The conditions of a `@container` rule, of which one has to hold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ContainerRule(Vec<Condition>);

/// Reads the prelude of a `@container` rule. What is not understood never
/// holds.
pub(crate) fn parse_container_rule(prelude: &[Token]) -> ContainerRule {
    let conditions = split_top_level(prelude, &Token::Comma)
        .into_iter()
        .map(|part| {
            let part = trim(part);
            let (name, query) = match part {
                [Token::Ident(word), rest @ ..]
                    if !["not", "and", "or", "none"]
                        .iter()
                        .any(|reserved| word.eq_ignore_ascii_case(reserved)) =>
                {
                    (Some(word.clone()), trim(rest))
                }
                _ => (None, part),
            };
            let query = (name.is_none() || !query.is_empty())
                .then(|| parse_query(query, 0, &parse_term))
                .map(|query| {
                    if query.has_unknown() {
                        Query::Unknown
                    } else {
                        query
                    }
                });
            Condition { name, query }
        })
        .collect();
    ContainerRule(conditions)
}

/// Reads `not (…)`, `(…) and (…)` or `(…) or (…)`; `leaf` reads what stands
/// between parentheses or is the call of a function.
fn parse_query(tokens: &[Token], depth: usize, leaf: &dyn Fn(&[Token], usize) -> Query) -> Query {
    let tokens = trim(tokens);
    if depth > MAX_DEPTH {
        return Query::Unknown;
    }
    if let [Token::Ident(word), rest @ ..] = tokens
        && word.eq_ignore_ascii_case("not")
    {
        let rest = trim(rest);
        // `not` takes a single term.
        return match rest.first() {
            Some(Token::OpenParen | Token::Function(_))
                if matching_close(rest, 0) + 1 == rest.len() =>
            {
                Query::Not(Box::new(leaf(rest, depth)))
            }
            _ => Query::Unknown,
        };
    }
    let mut terms = Vec::new();
    let mut joined: Option<bool> = None;
    let mut wants_term = true;
    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        match token {
            Token::Whitespace => i += 1,
            Token::Ident(word) if !wants_term => {
                let all = word.eq_ignore_ascii_case("and");
                if !(all || word.eq_ignore_ascii_case("or")) || joined.is_some_and(|j| j != all) {
                    return Query::Unknown;
                }
                joined = Some(all);
                wants_term = true;
                i += 1;
            }
            Token::OpenParen | Token::Function(_) if wants_term => {
                let close = matching_close(tokens, i);
                terms.push(leaf(tokens.get(i..=close).unwrap_or(&[]), depth));
                wants_term = false;
                i = close + 1;
            }
            _ => return Query::Unknown,
        }
    }
    if wants_term {
        return Query::Unknown;
    }
    match joined {
        Some(false) => Query::Any(terms),
        _ => Query::All(terms),
    }
}

/// True if `tokens`, the inside of parentheses, is a condition and not a
/// feature.
fn is_condition(tokens: &[Token]) -> bool {
    match tokens {
        [Token::OpenParen | Token::Function(_), ..] => {
            // `(calc(1px + 2px) < width)` starts with a value.
            !matches!(&tokens[0], Token::Function(name)
                if ["calc", "min", "max", "clamp"].iter().any(|f| name.eq_ignore_ascii_case(f)))
        }
        [Token::Ident(word), rest @ ..] => {
            word.eq_ignore_ascii_case("not") && !matches!(trim(rest).first(), Some(Token::Colon))
        }
        _ => false,
    }
}

/// A term of a container query: `(…)` or `style(…)`.
fn parse_term(tokens: &[Token], depth: usize) -> Query {
    match tokens {
        [Token::OpenParen, inner @ .., Token::CloseParen] => {
            let inner = trim(inner);
            if is_condition(inner) {
                parse_query(inner, depth + 1, &parse_term)
            } else {
                parse_size_feature(inner)
            }
        }
        [Token::Function(name), inner @ .., Token::CloseParen]
            if name.eq_ignore_ascii_case("style") =>
        {
            let inner = trim(inner);
            if is_condition(inner) {
                parse_query(inner, depth + 1, &parse_style_term)
            } else {
                parse_style_feature(inner)
            }
        }
        _ => Query::Unknown,
    }
}

/// A term of what `style()` holds.
fn parse_style_term(tokens: &[Token], depth: usize) -> Query {
    let [Token::OpenParen, inner @ .., Token::CloseParen] = tokens else {
        return Query::Unknown;
    };
    let inner = trim(inner);
    if is_condition(inner) {
        parse_query(inner, depth + 1, &parse_style_term)
    } else {
        parse_style_feature(inner)
    }
}

fn parse_style_feature(tokens: &[Token]) -> Query {
    let [Token::Ident(name), rest @ ..] = tokens else {
        return Query::Unknown;
    };
    if !name.starts_with("--") {
        return Query::Unknown;
    }
    match trim(rest) {
        [] => Query::Custom(Arc::from(name.as_str()), None),
        [Token::Colon, value @ ..] => {
            Query::Custom(Arc::from(name.as_str()), Some(trim(value).to_vec()))
        }
        _ => Query::Unknown,
    }
}

fn dimension(name: &str) -> Option<Dimension> {
    Some(match name.to_ascii_lowercase().as_str() {
        "width" | "inline-size" => Dimension::Width,
        "height" | "block-size" => Dimension::Height,
        "aspect-ratio" => Dimension::Ratio,
        _ => return None,
    })
}

/// The value that `dimension` is compared with.
fn parse_bound(dimension: Dimension, tokens: &[Token]) -> Option<Bound> {
    if dimension == Dimension::Ratio {
        let parts: Vec<&Token> = tokens
            .iter()
            .filter(|token| **token != Token::Whitespace)
            .collect();
        return match parts.as_slice() {
            [Token::Number(ratio)] => Some(Bound::Number(*ratio)),
            [
                Token::Number(width),
                Token::Delim('/'),
                Token::Number(height),
            ] => Some(Bound::Number(width / height)),
            _ => None,
        };
    }
    let folded = fold_calc(tokens)?;
    let [token] = trim(&folded) else {
        return None;
    };
    match parse_length(token)? {
        Length::Percent(_) => None,
        length => Some(Bound::Length(length)),
    }
}

/// Reads what stands between the parentheses of a size query.
fn parse_size_feature(tokens: &[Token]) -> Query {
    read_size_feature(tokens).unwrap_or(Query::Unknown)
}

fn read_size_feature(tokens: &[Token]) -> Option<Query> {
    if let [Token::Ident(name), rest @ ..] = tokens {
        let rest = trim(rest);
        if rest.is_empty() {
            return Some(Query::NotZero(dimension(name)?));
        }
        if let [Token::Colon, value @ ..] = rest {
            let value = trim(value);
            let lower = name.to_ascii_lowercase();
            if lower == "orientation" {
                let [Token::Ident(word)] = value else {
                    return None;
                };
                let portrait = word.eq_ignore_ascii_case("portrait");
                return (portrait || word.eq_ignore_ascii_case("landscape"))
                    .then_some(Query::Orientation { portrait });
            }
            let (comparison, name) = if let Some(name) = lower.strip_prefix("min-") {
                (Comparison::GreaterOrEqual, name)
            } else if let Some(name) = lower.strip_prefix("max-") {
                (Comparison::LessOrEqual, name)
            } else {
                (Comparison::Equal, lower.as_str())
            };
            let dimension = dimension(name)?;
            let bound = parse_bound(dimension, value)?;
            return Some(Query::Compare(dimension, vec![(comparison, bound)]));
        }
    }
    // `width < 600px`, `600px > width` or `300px < width <= 600px`.
    let mut sides: Vec<&[Token]> = Vec::new();
    let mut signs: Vec<Comparison> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        let equal = tokens.get(i + 1) == Some(&Token::Delim('='));
        let sign = match token {
            Token::Function(_) | Token::OpenParen => {
                i = matching_close(tokens, i) + 1;
                continue;
            }
            Token::Delim('<') if equal => Comparison::LessOrEqual,
            Token::Delim('<') => Comparison::Less,
            Token::Delim('>') if equal => Comparison::GreaterOrEqual,
            Token::Delim('>') => Comparison::Greater,
            Token::Delim('=') => Comparison::Equal,
            _ => {
                i += 1;
                continue;
            }
        };
        sides.push(trim(tokens.get(start..i)?));
        signs.push(sign);
        i += 1 + usize::from(equal && sign != Comparison::Equal);
        start = i;
    }
    sides.push(trim(tokens.get(start..)?));
    let named = |side: &[Token]| match side {
        [Token::Ident(name)] => dimension(name),
        _ => None,
    };
    let (dimension, comparisons) = match (sides.as_slice(), signs.as_slice()) {
        ([left, right], [sign]) => {
            if let Some(dimension) = named(left) {
                (dimension, vec![(*sign, parse_bound(dimension, right)?)])
            } else {
                let dimension = named(right)?;
                let bound = parse_bound(dimension, left)?;
                (dimension, vec![(sign.reversed(), bound)])
            }
        }
        ([low, middle, high], [first, second]) => {
            let rising =
                |sign: &Comparison| matches!(sign, Comparison::Less | Comparison::LessOrEqual);
            if rising(first) != rising(second)
                || *first == Comparison::Equal
                || *second == Comparison::Equal
            {
                return None;
            }
            let dimension = named(middle)?;
            let bounds = vec![
                (first.reversed(), parse_bound(dimension, low)?),
                (*second, parse_bound(dimension, high)?),
            ];
            (dimension, bounds)
        }
        _ => return None,
    };
    Some(Query::Compare(dimension, comparisons))
}

/// Where the questions are asked from: an element, or its generated content.
#[derive(Clone, Copy)]
pub(crate) struct Asker<'a> {
    pub(crate) doc: &'a Document,
    /// Styles of the ancestors, and of the element itself for its generated
    /// content.
    pub(crate) styles: &'a StyleMap,
    pub(crate) sizes: &'a ContainerSizes,
    pub(crate) viewport: Viewport,
    pub(crate) root_font_size: f32,
    pub(crate) node: NodeId,
    /// The question comes from `::before` or `::after`, whose first possible
    /// container is the element.
    pub(crate) generated: bool,
}

impl<'a> Asker<'a> {
    /// The possible containers, from the nearest one.
    fn ancestors(&self) -> impl Iterator<Item = (NodeId, &'a ComputedStyle)> + use<'a> {
        let Self {
            doc,
            styles,
            node,
            generated,
            ..
        } = *self;
        let flat = doc.has_shadow_roots();
        let parent = move |node: NodeId| {
            if flat {
                doc.flat_parent(node)
            } else {
                doc.node(node).parent
            }
        };
        let first = if generated { Some(node) } else { parent(node) };
        std::iter::successors(first, move |node| parent(*node))
            .filter_map(move |node| Some((node, &**styles.get(node)?)))
    }

    /// True if `rule` holds.
    fn holds(&self, rule: &ContainerRule) -> bool {
        rule.0.iter().any(|condition| {
            let (inline, block) = condition.query.as_ref().map_or((false, false), Query::axes);
            let found = self.ancestors().find(|(_, style)| {
                let sized = match style.container_type {
                    ContainerType::Normal => !inline && !block,
                    ContainerType::InlineSize => !block,
                    ContainerType::Size => true,
                };
                sized
                    && condition.name.as_ref().is_none_or(|name| {
                        style
                            .container_name
                            .as_ref()
                            .is_some_and(|names| names.iter().any(|own| own == name))
                    })
            });
            let Some((node, style)) = found else {
                return false;
            };
            let Some(query) = &condition.query else {
                return true;
            };
            query.answer(&Container {
                style,
                size: self.sizes.get(&node).copied(),
                viewport: self.viewport,
                root_font_size: self.root_font_size,
                unit_base: &|| {
                    Asker {
                        node,
                        generated: false,
                        ..*self
                    }
                    .unit_base()
                },
            }) == Some(true)
        })
    }

    /// Size that `100cqw` and `100cqh` stand for: on each axis, that of the
    /// nearest container which has one, or of the window.
    fn unit_base(&self) -> (f32, f32) {
        let (mut width, mut height) = (None, None);
        for (node, style) in self.ancestors() {
            if !style.contains_width() {
                continue;
            }
            let Some((w, h)) = self.sizes.get(&node) else {
                continue;
            };
            width = width.or(Some(*w));
            if style.container_type == ContainerType::Size {
                height = Some(*h);
                break;
            }
        }
        (
            width.unwrap_or(self.viewport.width),
            height.unwrap_or(self.viewport.height),
        )
    }
}

/// What the rules of an element asked about its containers, and the answers
/// they got: its style holds as long as these do.
#[derive(Clone, Debug, Default)]
pub(crate) struct Asked {
    rules: Vec<(Arc<ContainerRule>, bool)>,
    unit_base: Option<(f32, f32)>,
}

impl Asked {
    pub(crate) fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.unit_base.is_none()
    }

    /// Adds what `other` holds.
    pub(crate) fn join(&mut self, other: &Self) {
        self.rules.extend(other.rules.iter().cloned());
        self.unit_base = self.unit_base.or(other.unit_base);
    }

    /// True if `asker` would get the same answers.
    pub(crate) fn still_holds(&self, asker: &Asker<'_>) -> bool {
        self.rules
            .iter()
            .all(|(rule, held)| asker.holds(rule) == *held)
            && self
                .unit_base
                .is_none_or(|base| same_size(base, asker.unit_base()))
    }
}

fn same_size(a: (f32, f32), b: (f32, f32)) -> bool {
    a.0.to_bits() == b.0.to_bits() && a.1.to_bits() == b.1.to_bits()
}

/// Asks for one element, and notes the answers.
pub(crate) struct Questions<'a> {
    asker: Asker<'a>,
    rules: RefCell<Vec<(Arc<ContainerRule>, bool)>>,
    unit_base: Cell<Option<(f32, f32)>>,
}

impl<'a> Questions<'a> {
    pub(crate) fn new(asker: Asker<'a>) -> Self {
        Self {
            asker,
            rules: RefCell::default(),
            unit_base: Cell::default(),
        }
    }

    /// True if each of `rules` holds.
    pub(crate) fn hold(&self, rules: &[Arc<ContainerRule>]) -> bool {
        rules.iter().all(|rule| {
            let mut asked = self.rules.borrow_mut();
            if let Some((_, held)) = asked.iter().find(|(known, _)| Arc::ptr_eq(known, rule)) {
                return *held;
            }
            let held = self.asker.holds(rule);
            asked.push((Arc::clone(rule), held));
            held
        })
    }

    /// See [`Asker::unit_base`].
    pub(crate) fn unit_base(&self) -> (f32, f32) {
        self.unit_base.get().unwrap_or_else(|| {
            let base = self.asker.unit_base();
            self.unit_base.set(Some(base));
            base
        })
    }

    pub(crate) fn finish(self) -> Asked {
        Asked {
            rules: self.rules.into_inner(),
            unit_base: self.unit_base.get(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Size, StyleCache, compute_styles_cached};
    use crate::stylesheet::parse_stylesheet;

    /// Width of `#in`, in a container of 300 by 200 pixels whose text is
    /// 20 pixels high, with `css`.
    fn width(css: &str) -> Size {
        let doc = rutilium_html::parse_document(
            "<!doctype html><body><div id=out style='--k: a  b; font-size: 20px'><p><i id=in></i></p></div>",
        );
        let find = |id: &str| {
            doc.descendants(doc.root())
                .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some(id)))
                .expect("in the test page")
        };
        let sheets = [
            parse_stylesheet("#out { container: box / size } #in { width: 1px }"),
            parse_stylesheet(css),
        ];
        let viewport = Viewport {
            width: 1000.0,
            height: 800.0,
        };
        let mut cache = StyleCache::default();
        let sizes = ContainerSizes::from([(find("out"), (300.0, 200.0))]);
        cache.containers_changed(&doc, &StyleMap::default(), sizes, None);
        let styles = compute_styles_cached(&doc, &sheets, viewport, None, &mut cache);
        styles.get(find("in")).expect("in the test page").width
    }

    #[test]
    fn conditions_ask_the_nearest_container_that_can_answer() {
        for (condition, held) in [
            ("(width: 300px)", true),
            ("(min-width: 300px) and (max-height: 200px)", true),
            ("(width > 300px)", false),
            ("(width >= 15em)", true),
            ("(width > 15em)", false),
            ("(width > 18rem)", true),
            ("(300px >= width)", true),
            ("(200px < width <= 300px)", true),
            ("(200px < width < 300px)", false),
            ("(400px > inline-size > 200px)", true),
            ("(200px < width > 100px)", false),
            ("(width = calc(100px + 200px))", true),
            ("(width > 10cqw)", true),
            ("(width)", true),
            ("(aspect-ratio > 1/1)", true),
            ("(aspect-ratio: 3 / 2)", true),
            ("(orientation: landscape)", true),
            ("(orientation: portrait)", false),
            ("not (width > 300px)", true),
            ("not (width > 300px) and (height)", false),
            ("(width > 300px) or (height > 100px)", true),
            ("(width) and (height) or (width)", false),
            ("((width > 300px) or (height > 100px)) and (width)", true),
            ("box (width)", true),
            ("box", true),
            ("other (width)", false),
            ("other", false),
            ("other (width), box (width)", true),
            // Not understood: false, whatever stands around it.
            ("(color)", false),
            ("not (color)", false),
            ("(width) or (color)", false),
            ("scroll-state(stuck: top)", false),
            ("", false),
            ("style(--k)", true),
            ("style(--k: a  b)", true),
            ("style(--k: a)", false),
            ("style(--z)", false),
            ("style(--z: initial)", true),
            ("style(not (--k: a))", true),
            ("style((--k: a) or (--k))", true),
            ("style(color: red)", false),
            ("(width) and style(--k)", true),
        ] {
            let css = format!("@container {condition} {{ #in {{ width: 2px }} }}");
            let expected = if held { 2.0 } else { 1.0 };
            assert_eq!(width(&css), Size::Px(expected), "{condition}");
        }
    }

    #[test]
    fn rules_nest_in_a_container_rule() {
        for css in [
            "@container (width) { @media (width > 1px) { @container box (height) { #in { width: 2px } } } }",
            "#in { @container (width) { width: 2px } }",
            "#in { @container (width) { @container (height) { width: 2px } } }",
            "@container (width) { p { #in& { width: 9px } #in { width: 2px } } }",
        ] {
            assert_eq!(width(css), Size::Px(2.0), "{css}");
        }
        let css = "@container (width) { @container (height: 1px) { #in { width: 2px } } }";
        assert_eq!(width(css), Size::Px(1.0));
    }

    #[test]
    fn units_measure_the_container() {
        for (value, expected) in [
            ("10cqw", 30.0),
            ("10cqi", 30.0),
            ("10cqh", 20.0),
            ("10cqb", 20.0),
            ("10cqmin", 20.0),
            ("10cqmax", 30.0),
            ("calc(10cqw - 5px)", 25.0),
            ("min(10cqw, 25px)", 25.0),
            ("calc(10cqw + 1vw)", 40.0),
        ] {
            assert_eq!(
                width(&format!("#in {{ width: {value} }}")),
                Size::Px(expected),
                "{value}"
            );
        }
        // Without a container, they measure the window.
        let css = "#out { container-type: normal } #in { width: 10cqw }";
        assert_eq!(width(css), Size::Px(100.0));
        // A container of its width only does not answer for the height.
        let css = "#out { container-type: inline-size } #in { width: calc(10cqw + 10cqh) }";
        assert_eq!(width(css), Size::Px(110.0));
    }

    #[test]
    fn container_properties_are_read() {
        let read = |declarations: &str| {
            let doc = rutilium_html::parse_document("<!doctype html><body>");
            let sheets = [parse_stylesheet(&format!("body {{ {declarations} }}"))];
            let viewport = Viewport {
                width: 10.0,
                height: 10.0,
            };
            let styles = crate::compute_styles(&doc, &sheets, viewport);
            let body = doc
                .find_html_element(doc.root(), "body")
                .expect("in the test page");
            let style = styles.get(body).expect("in the test page");
            let names = style
                .container_name
                .as_deref()
                .unwrap_or_default()
                .join(" ");
            (style.container_type, names)
        };
        use ContainerType::{InlineSize, Normal, Size};
        for (declarations, kind, names) in [
            ("container-type: inline-size", InlineSize, ""),
            ("container: a b / size", Size, "a b"),
            ("container: a b/size", Size, "a b"),
            ("container: none / inline-size", InlineSize, ""),
            ("container-type: size; container: a", Normal, "a"),
            ("container-type: size; container-type: block-size", Size, ""),
            ("container-name: a; container-name: not", Normal, "a"),
            ("container-type: size scroll-state", Size, ""),
        ] {
            assert_eq!(
                read(declarations),
                (kind, names.to_owned()),
                "{declarations}"
            );
        }
    }
}
