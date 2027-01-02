//! Feuilles de style : règles, `@media`, analyse d'une feuille complète.
//!
//! Les règles imbriquées (CSS Nesting) sont aplaties à l'analyse : chaque
//! règle garde un sélecteur complet, où `&` vaut `:is(sélecteur parent)`.
//!
//! LIMITES CONNUES : une déclaration placée après une
//! règle imbriquée est rangée avant elle ; `&` hors de toute règle ne désigne
//! rien.

use std::collections::HashMap;
use std::sync::Arc;

use crate::container::{ContainerRule, parse_container_rule};
use crate::properties::{Declaration, parse_declarations};
use crate::selector::{Selector, parse_selector_list};
use crate::syntax::{Token, matching_close, split_top_level, tokenize, trim};
use crate::values::{Length, parse_length};

/// Dimensions de la fenêtre d'affichage, en pixels CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Largeur.
    pub width: f32,
    /// Hauteur.
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Feature {
    MinWidth(f32),
    MaxWidth(f32),
    MinHeight(f32),
    MaxHeight(f32),
    Orientation {
        portrait: bool,
    },
    /// Caractéristique constante (vraie ou fausse quel que soit l'affichage).
    Const(bool),
}

/// Une requête média (`screen and (min-width: 600px)`).
#[derive(Clone, Debug, PartialEq)]
pub struct MediaQuery {
    negated: bool,
    type_matches: bool,
    features: Vec<Feature>,
}

/// Liste de requêtes média séparées par des virgules (au moins une doit correspondre).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MediaList(Vec<MediaQuery>);

impl MediaList {
    /// A list that matches no window: that of a sheet turned off.
    #[must_use]
    pub fn never() -> Self {
        Self(vec![MediaQuery {
            negated: false,
            type_matches: false,
            features: Vec::new(),
        }])
    }

    /// Vrai si la liste s'applique à `viewport`.
    #[must_use]
    pub fn matches(&self, viewport: Viewport) -> bool {
        self.0.is_empty()
            || self.0.iter().any(|q| {
                let features = q.features.iter().all(|f| match f {
                    Feature::MinWidth(v) => viewport.width >= *v,
                    Feature::MaxWidth(v) => viewport.width <= *v,
                    Feature::MinHeight(v) => viewport.height >= *v,
                    Feature::MaxHeight(v) => viewport.height <= *v,
                    Feature::Orientation { portrait } => {
                        (viewport.height >= viewport.width) == *portrait
                    }
                    Feature::Const(v) => *v,
                });
                (q.type_matches && features) != q.negated
            })
    }
}

fn media_length(tokens: &[Token]) -> Option<f32> {
    let [token] = tokens else { return None };
    match parse_length(token)? {
        Length::Px(v) => Some(v),
        // Dans une requête média, em et rem valent la taille de police initiale.
        Length::Em(v) | Length::Rem(v) => Some(v * 16.0),
        _ => None,
    }
}

fn parse_feature(tokens: &[Token]) -> Feature {
    let tokens = trim(tokens);
    let Some(Token::Ident(name)) = tokens.first() else {
        return Feature::Const(false);
    };
    let name = name.to_ascii_lowercase();
    let rest = trim(&tokens[1..]);
    // Forme `nom: valeur`.
    if let [Token::Colon, value @ ..] = rest {
        let value = trim(value);
        let ident = match value {
            [Token::Ident(v)] => Some(v.to_ascii_lowercase()),
            _ => None,
        };
        let length = media_length(value);
        return match (name.as_str(), length, ident.as_deref()) {
            ("min-width", Some(v), _) => Feature::MinWidth(v),
            ("max-width", Some(v), _) => Feature::MaxWidth(v),
            ("min-height", Some(v), _) => Feature::MinHeight(v),
            ("max-height", Some(v), _) => Feature::MaxHeight(v),
            ("orientation", _, Some("portrait")) => Feature::Orientation { portrait: true },
            ("orientation", _, Some("landscape")) => Feature::Orientation { portrait: false },
            ("prefers-color-scheme", _, Some(v)) => Feature::Const(v == "light"),
            ("prefers-reduced-motion", _, Some(v)) => Feature::Const(v == "no-preference"),
            ("prefers-contrast", _, Some(v)) => Feature::Const(v == "no-preference"),
            ("hover" | "any-hover", _, Some(v)) => Feature::Const(v == "hover"),
            ("pointer" | "any-pointer", _, Some(v)) => Feature::Const(v == "fine"),
            _ => Feature::Const(false),
        };
    }
    // Forme d'intervalle `width >= 600px`.
    if matches!(name.as_str(), "width" | "height") {
        let (op_len, greater, _strict) = match rest {
            [Token::Delim('>'), Token::Delim('='), ..] => (2, true, false),
            [Token::Delim('<'), Token::Delim('='), ..] => (2, false, false),
            [Token::Delim('>'), ..] => (1, true, true),
            [Token::Delim('<'), ..] => (1, false, true),
            _ => return Feature::Const(false),
        };
        let Some(v) = media_length(trim(&rest[op_len..])) else {
            return Feature::Const(false);
        };
        return match (name.as_str(), greater) {
            ("width", true) => Feature::MinWidth(v),
            ("width", false) => Feature::MaxWidth(v),
            (_, true) => Feature::MinHeight(v),
            (_, false) => Feature::MaxHeight(v),
        };
    }
    // Forme booléenne `(color)`.
    Feature::Const(rest.is_empty() && matches!(name.as_str(), "color" | "hover" | "pointer"))
}

/// The `media` attribute of an element that brings a style sheet; empty, thus
/// always matching, without the attribute.
#[must_use]
pub fn media_attribute(element: &rutilium_dom::ElementData) -> MediaList {
    element
        .attr("media")
        .map_or_else(MediaList::default, |value| {
            parse_media_list(&crate::syntax::tokenize(value))
        })
}

/// Analyse le prélude d'une règle `@media` (ou un attribut `media`).
#[must_use]
pub fn parse_media_list(tokens: &[Token]) -> MediaList {
    let tokens = trim(tokens);
    if tokens.is_empty() {
        return MediaList::default();
    }
    let mut queries = Vec::new();
    for part in split_top_level(tokens, &Token::Comma) {
        let part = trim(part);
        let mut query = MediaQuery {
            negated: false,
            type_matches: true,
            features: Vec::new(),
        };
        let mut i = 0;
        while i < part.len() {
            match &part[i] {
                Token::Ident(word) => match word.to_ascii_lowercase().as_str() {
                    "not" => query.negated = true,
                    "only" | "and" => {}
                    "all" | "screen" => query.type_matches = true,
                    _ => query.type_matches = false,
                },
                Token::OpenParen => {
                    let close = matching_close(part, i);
                    query
                        .features
                        .push(parse_feature(part.get(i + 1..close).unwrap_or(&[])));
                    i = close;
                }
                Token::Whitespace => {}
                _ => query.features.push(Feature::Const(false)),
            }
            i += 1;
        }
        queries.push(query);
    }
    MediaList(queries)
}

/// Règle de style.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// Sélecteurs (liste séparée par des virgules).
    pub selectors: Vec<Selector>,
    /// Déclarations, propriétés raccourcies développées.
    pub declarations: Vec<Declaration>,
    /// Conditions `@media` englobantes (toutes doivent correspondre).
    pub media: Vec<MediaList>,
    /// The `@container` rules around it: each has to hold.
    pub(crate) containers: Vec<Arc<ContainerRule>>,
    /// Cascade layer the rule stands in: a rank in [`Stylesheet::layers`].
    pub(crate) layer: Option<usize>,
}

/// A cascade layer that a sheet names (`@layer a.b;`, `@layer a.b { … }`).
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Names of the layers around it, then its own. That of a layer without
    /// a name belongs to it alone.
    pub(crate) path: Vec<Arc<str>>,
    /// `@media` conditions around it: a layer counts once they match.
    pub(crate) media: Vec<MediaList>,
}

/// An `@import` rule: the address of a sheet, and what it is under.
///
/// The sheet it names has to be parsed by [`parse_imported`], and stands
/// before the one that imports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    /// Address, as the sheet writes it.
    pub url: String,
    /// `@media` conditions: those of the rule, after those of the rules that
    /// led to the sheet it stands in.
    media: Vec<MediaList>,
    /// The layer the sheet goes into: a rank in `layers`.
    layer: Option<usize>,
    /// Layers named before the rule, of which the first `known` only.
    layers: Arc<Vec<Layer>>,
    known: usize,
}

/// Feuille de style analysée.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stylesheet {
    /// Règles dans l'ordre du source.
    ///
    /// Shared: a copy of the sheet does not copy them.
    pub rules: Arc<Vec<Rule>>,
    /// Cascade layers, in the order in which the sheet names them.
    pub layers: Arc<Vec<Layer>>,
    /// Polices déclarées par `@font-face`, dans l'ordre du source.
    pub font_faces: Vec<FontFace>,
    /// Règles `@keyframes`, dans l'ordre du source.
    pub keyframes: Arc<Vec<crate::animation::Keyframes>>,
    /// `@property` rules, in the order of the source.
    pub registered: Arc<Vec<crate::custom::Registration>>,
    /// Racine fantôme dont la feuille est issue : ses règles ne valent que
    /// dans cet arbre (et, par `:host` et `::slotted()`, pour son hôte et
    /// les nœuds qu'il y distribue). `None` : feuille du document.
    pub scope: Option<rutilium_dom::NodeId>,
    /// `media` attribute of the `<style>` or `<link>` element the sheet comes
    /// from: its rules only apply while it matches.
    pub media: MediaList,
    /// Lower-case names of the attributes the sheet may read: every name
    /// that opens a `[…]` block or an `attr()` function, wherever it stands.
    /// An attribute absent from every sheet cannot change a style.
    pub attributes: Vec<String>,
    /// What the sheet imports (`@import`), in the order of the source.
    pub imports: Vec<Import>,
    /// The sheet may declare a container (`container-type`).
    pub has_containers: bool,
}

impl Stylesheet {
    /// True if this sheet and `other` are copies of one another, under the same
    /// `media` attribute: the same
    /// rules, in the same tree. Two sheets parsed from the same text apart
    /// are not.
    #[must_use]
    pub fn is_copy_of(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.rules, &other.rules)
            && Arc::ptr_eq(&self.keyframes, &other.keyframes)
            && self.scope == other.scope
            && self.media == other.media
    }

    /// Whether copies of this sheet are in use elsewhere.
    #[must_use]
    pub fn is_shared(&self) -> bool {
        Arc::strong_count(&self.rules) > 1
    }

    /// Récrit l'adresse de chaque image de fond (`url(…)`) des règles :
    /// `rewrite` rend la nouvelle adresse, ou `None` pour garder l'ancienne.
    /// Sert à rapporter les adresses relatives à l'adresse de la feuille.
    pub fn rewrite_image_urls(&mut self, rewrite: impl Fn(&str) -> Option<String>) {
        use crate::background::BgImage;
        use crate::properties::Value;
        for rule in Arc::make_mut(&mut self.rules) {
            for declaration in &mut rule.declarations {
                let Value::Images(images) = &mut declaration.value else {
                    continue;
                };
                for image in images {
                    if let BgImage::Url(url) = image
                        && let Some(absolute) = rewrite(url)
                    {
                        *url = Arc::from(absolute);
                    }
                }
            }
        }
    }
}

/// Police déclarée par une règle `@font-face`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFace {
    /// Nom de famille sous lequel la page désigne la police.
    pub family: String,
    /// Adresses des fichiers de police (`src: url(…)`), par ordre de
    /// préférence, telles qu'écrites dans la feuille.
    pub sources: Vec<String>,
}

/// Relève les règles `@keyframes` de `tokens`, y compris dans `@media`,
/// `@layer` et `@supports`.
fn collect_keyframes(tokens: &[Token], out: &mut Vec<crate::animation::Keyframes>, depth: usize) {
    let mut i = 0;
    while i < tokens.len() {
        let Token::AtKeyword(name) = &tokens[i] else {
            i += 1;
            continue;
        };
        let end = prelude_end(tokens, i + 1);
        if tokens.get(end) != Some(&Token::OpenBrace) {
            i = end + 1;
            continue;
        }
        let close = matching_close(tokens, end);
        let body = tokens.get(end + 1..close).unwrap_or(&[]);
        match name.to_ascii_lowercase().as_str() {
            "keyframes" | "-webkit-keyframes" => {
                let prelude = tokens.get(i + 1..end).unwrap_or(&[]);
                out.extend(crate::animation::parse_keyframes(prelude, body));
            }
            "media" | "layer" | "supports" | "container" if depth < MAX_NESTING => {
                collect_keyframes(body, out, depth + 1);
            }
            _ => {}
        }
        i = close + 1;
    }
}

/// Relève les règles `@font-face` de `tokens`, y compris dans `@media` et
/// `@layer`.
fn collect_font_faces(tokens: &[Token], out: &mut Vec<FontFace>, depth: usize) {
    let mut i = 0;
    while i < tokens.len() {
        let Token::AtKeyword(name) = &tokens[i] else {
            i += 1;
            continue;
        };
        let end = prelude_end(tokens, i + 1);
        if tokens.get(end) != Some(&Token::OpenBrace) {
            i = end + 1;
            continue;
        }
        let close = matching_close(tokens, end);
        let body = tokens.get(end + 1..close).unwrap_or(&[]);
        match name.as_str() {
            "font-face" => out.extend(parse_font_face(body)),
            "media" | "layer" | "supports" | "container" if depth < MAX_NESTING => {
                collect_font_faces(body, out, depth + 1);
            }
            _ => {}
        }
        i = close + 1;
    }
}

/// Analyse le corps d'une règle `@font-face` ; `None` s'il manque la
/// famille ou une adresse.
fn parse_font_face(body: &[Token]) -> Option<FontFace> {
    let (mut family, mut sources) = (None, Vec::new());
    for part in crate::syntax::split_top_level(body, &Token::Semicolon) {
        let [Token::Ident(name), rest @ ..] = trim(part) else {
            continue;
        };
        let [Token::Colon, value @ ..] = trim(rest) else {
            continue;
        };
        let value = trim(value);
        match name.to_ascii_lowercase().as_str() {
            "font-family" => {
                family = Some(match value {
                    [Token::Str(quoted)] => quoted.clone(),
                    words => words
                        .iter()
                        .filter_map(|t| match t {
                            Token::Ident(word) => Some(word.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                });
            }
            "src" => {
                // Une seconde déclaration `src` remplace la première.
                sources.clear();
                for entry in crate::syntax::split_top_level(value, &Token::Comma) {
                    let mut url = None;
                    let mut readable = true;
                    let mut tokens = entry.iter().peekable();
                    while let Some(token) = tokens.next() {
                        match token {
                            Token::Url(found) => url = Some(found.clone()),
                            Token::Function(function) if function.eq_ignore_ascii_case("url") => {
                                if let Some(Token::Str(found)) = tokens.peek() {
                                    url = Some(found.clone());
                                }
                            }
                            // Indication de format : les formats que le
                            // texte ne lit pas sont écartés d'emblée.
                            Token::Function(function)
                                if function.eq_ignore_ascii_case("format") =>
                            {
                                if let Some(Token::Str(format) | Token::Ident(format)) =
                                    tokens.peek()
                                {
                                    readable = !matches!(
                                        format.to_ascii_lowercase().as_str(),
                                        "embedded-opentype" | "svg"
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(url) = url.filter(|_| readable) {
                        sources.push(url);
                    }
                }
            }
            _ => {}
        }
    }
    let family = family.filter(|f| !f.is_empty())?;
    (!sources.is_empty()).then_some(FontFace { family, sources })
}

/// Profondeur maximale d'imbrication des règles `@` (borne la récursion).
const MAX_NESTING: usize = 16;

/// Deepest layer: names after the first ones in `@layer a.b.c…` are an error.
const MAX_LAYER_DEPTH: usize = 64;

/// Analyse une feuille de style. Ne peut pas échouer : le CSS invalide est
/// écarté règle par règle, comme le prescrit le standard.
#[must_use]
pub fn parse_stylesheet(source: &str) -> Stylesheet {
    parse_sheet(source, &Around::default(), Parsed::default())
}

/// Parses the sheet that `import` brings: all it holds is under the
/// conditions and in the layer of the rule.
#[must_use]
pub fn parse_imported(source: &str, import: &Import) -> Stylesheet {
    let mut parsed = Parsed::default();
    for layer in import.layers.iter().take(import.known) {
        let rank = parsed.layers.len();
        let ranks = parsed.ranks.entry(layer.path.clone()).or_default();
        ranks.push(rank);
        parsed.layers.push(layer.clone());
    }
    let around = Around {
        media: import.media.clone(),
        containers: Vec::new(),
        layer: import.layer,
    };
    parse_sheet(source, &around, parsed)
}

fn parse_sheet(source: &str, around: &Around, mut parsed: Parsed) -> Stylesheet {
    // What is left of the byte order mark of a file.
    let tokens = tokenize(source.strip_prefix('\u{feff}').unwrap_or(source));
    let mut sheet = Stylesheet::default();
    parse_rules(&tokens, around, &mut parsed, 0);
    parsed.rules.shrink_to_fit();
    sheet.rules = Arc::new(parsed.rules);
    sheet.layers = Arc::new(parsed.layers);
    sheet.registered = Arc::new(parsed.registered);
    sheet.imports = parsed.imports;
    for import in &mut sheet.imports {
        import.layers = Arc::clone(&sheet.layers);
    }
    collect_font_faces(&tokens, &mut sheet.font_faces, 0);
    let mut keyframes = Vec::new();
    collect_keyframes(&tokens, &mut keyframes, 0);
    sheet.keyframes = Arc::new(keyframes);
    sheet.has_containers = tokens.iter().any(|token| {
        matches!(token, Token::Ident(name)
            if name.eq_ignore_ascii_case("container")
                || name.eq_ignore_ascii_case("container-type"))
    });
    for (at, token) in tokens.iter().enumerate() {
        if !matches!(token, Token::OpenBracket)
            && !matches!(token, Token::Function(name) if name.eq_ignore_ascii_case("attr"))
        {
            continue;
        }
        // `[ns|name]` and `attr(ns|name)`: every word up to the operator.
        for next in &tokens[at + 1..] {
            match next {
                Token::Ident(name) => {
                    let name = name.to_ascii_lowercase();
                    if !sheet.attributes.contains(&name) {
                        sheet.attributes.push(name);
                    }
                }
                Token::Whitespace => {}
                Token::Delim(c) if *c == '|' || *c == '*' => {}
                _ => break,
            }
        }
    }
    sheet
}

/// Index du premier `{` ou `;` de niveau zéro à partir de `start`.
fn prelude_end(tokens: &[Token], start: usize) -> usize {
    let mut i = start;
    while i < tokens.len() {
        match &tokens[i] {
            Token::OpenBrace | Token::Semicolon => return i,
            Token::OpenParen | Token::OpenBracket | Token::Function(_) => {
                i = matching_close(tokens, i);
            }
            _ => {}
        }
        i += 1;
    }
    tokens.len()
}

/// Nombre maximal de jetons d'un sélecteur issu de règles imbriquées :
/// chaque niveau recopie celui de son parent.
const MAX_SELECTOR_TOKENS: usize = 4096;

/// Vrai si la condition d'une règle `@supports` est remplie : une
/// déclaration entre parenthèses que le moteur de style comprend,
/// `selector(…)`, combinées par `not`, `and` et `or`.
fn supports_condition(tokens: &[Token], depth: usize) -> bool {
    let tokens = trim(tokens);
    if depth > MAX_NESTING || tokens.is_empty() {
        return false;
    }
    if let [Token::Ident(word), rest @ ..] = tokens
        && word.eq_ignore_ascii_case("not")
    {
        return !supports_condition(rest, depth + 1);
    }
    // Termes de niveau zéro, séparés par `and` ou `or`.
    let mut terms: Vec<&[Token]> = Vec::new();
    let mut any = false;
    let mut all = false;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Whitespace => i += 1,
            Token::Ident(word) if word.eq_ignore_ascii_case("and") => {
                all = true;
                i += 1;
            }
            Token::Ident(word) if word.eq_ignore_ascii_case("or") => {
                any = true;
                i += 1;
            }
            Token::OpenParen | Token::Function(_) => {
                let close = matching_close(tokens, i);
                terms.push(tokens.get(i..=close).unwrap_or(&[]));
                i = close + 1;
            }
            _ => return false,
        }
    }
    let term = |term: &&[Token]| match term {
        [Token::OpenParen, inner @ .., Token::CloseParen] => {
            let inner = trim(inner);
            match inner.first() {
                Some(Token::OpenParen | Token::Function(_)) => supports_condition(inner, depth + 1),
                Some(Token::Ident(word))
                    if word.eq_ignore_ascii_case("not")
                        && !matches!(trim(&inner[1..]).first(), Some(Token::Colon)) =>
                {
                    supports_condition(inner, depth + 1)
                }
                _ => !parse_declarations(inner).is_empty(),
            }
        }
        [Token::Function(name), inner @ .., Token::CloseParen] => {
            name == "selector" && parse_selector_list(trim(inner)).is_some()
        }
        _ => false,
    };
    match (terms.len(), all, any) {
        (0, ..) | (_, true, true) => false,
        (_, _, true) => terms.iter().any(term),
        _ => terms.iter().all(term),
    }
}

/// What a sheet is made of, as it is read.
#[derive(Default)]
struct Parsed {
    registered: Vec<crate::custom::Registration>,
    rules: Vec<Rule>,
    layers: Vec<Layer>,
    /// Ranks in `layers` of those with the same path.
    ranks: HashMap<Vec<Arc<str>>, Vec<usize>>,
    imports: Vec<Import>,
    /// Something came after which `@import` is an error.
    started: bool,
}

/// What stands around a rule.
#[derive(Clone, Default)]
struct Around {
    media: Vec<MediaList>,
    containers: Vec<Arc<ContainerRule>>,
    layer: Option<usize>,
}

impl Around {
    /// The same, inside a `@container` rule of that condition.
    fn within_container(&self, condition: &[Token]) -> Self {
        let mut inner = self.clone();
        inner
            .containers
            .push(Arc::new(parse_container_rule(condition)));
        inner
    }

    /// The same, inside a `@media` rule of that condition.
    fn within(&self, condition: &[Token]) -> Self {
        let mut inner = self.clone();
        inner.media.push(parse_media_list(condition));
        inner
    }
}

impl Parsed {
    /// Notes the layer that `name` gives inside `around`, and its rank;
    /// `None` if that is not the name of a layer. Without a name, the layer
    /// is a new one.
    fn layer(&mut self, name: &[Token], around: &Around) -> Option<usize> {
        /// Numbers the layers without a name, across all sheets.
        static UNNAMED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut path = around
            .layer
            .and_then(|at| self.layers.get(at))
            .map(|layer| layer.path.clone())
            .unwrap_or_default();
        let name = trim(name);
        if name.is_empty() {
            let number = UNNAMED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // No identifier holds a space that is not escaped, and the sheet
            // cannot tell this number.
            path.push(Arc::from(format!(" {number}")));
        } else {
            for part in name.split(|token| *token == Token::Delim('.')) {
                // The layers are walked by recursion.
                if path.len() >= MAX_LAYER_DEPTH {
                    return None;
                }
                let [Token::Ident(word)] = part else {
                    return None;
                };
                path.push(Arc::from(word.as_str()));
            }
        }
        let layer = Layer {
            path,
            media: around.media.clone(),
        };
        let ranks = self.ranks.entry(layer.path.clone()).or_default();
        let known = ranks.iter().find(|at| self.layers[**at] == layer);
        Some(known.copied().unwrap_or_else(|| {
            ranks.push(self.layers.len());
            self.layers.push(layer);
            self.layers.len() - 1
        }))
    }
}

/// Rules with a block after which `@import` is an error.
const KNOWN_RULES: [&str; 13] = [
    "media",
    "supports",
    "layer",
    "container",
    "font-face",
    "font-feature-values",
    "keyframes",
    "-webkit-keyframes",
    "counter-style",
    "property",
    "page",
    "scope",
    "starting-style",
];

/// Reads what follows `@import`; `None` if it is not valid, or under
/// `supports()` with something the engine does not know.
fn parse_import(prelude: &[Token], around: &Around, out: &mut Parsed) -> Option<Import> {
    let (url, rest) = match trim(prelude) {
        [Token::Str(url) | Token::Url(url), rest @ ..] => (url, rest),
        [Token::Function(name), inner @ ..] if name == "url" => match trim(inner) {
            [Token::Str(url), rest @ ..] => (url, trim(rest).strip_prefix(&[Token::CloseParen])?),
            _ => return None,
        },
        _ => return None,
    };
    let mut rest = trim(rest);
    let mut layer = None;
    match rest {
        [Token::Ident(word), after @ ..] if word.eq_ignore_ascii_case("layer") => {
            layer = Some(&[][..]);
            rest = trim(after);
        }
        [Token::Function(name), ..] if name == "layer" => {
            let close = matching_close(rest, 0);
            let name = rest.get(1..close).unwrap_or(&[]);
            if trim(name).is_empty() {
                return None;
            }
            layer = Some(name);
            rest = trim(rest.get(close + 1..).unwrap_or(&[]));
        }
        _ => {}
    }
    if matches!(rest, [Token::Function(name), ..] if name == "supports") {
        let close = matching_close(rest, 0);
        let mut condition = vec![Token::OpenParen];
        condition.extend_from_slice(rest.get(1..close).unwrap_or(&[]));
        condition.push(Token::CloseParen);
        if !supports_condition(&condition, 0) {
            return None;
        }
        rest = trim(rest.get(close + 1..).unwrap_or(&[]));
    }
    let around = if rest.is_empty() {
        around.clone()
    } else {
        around.within(rest)
    };
    let layer = match layer {
        Some(name) => Some(out.layer(name, &around)?),
        None => around.layer,
    };
    Some(Import {
        url: url.clone(),
        media: around.media,
        layer,
        // Shared by all the rules of the sheet once it is read.
        layers: Arc::default(),
        known: out.layers.len(),
    })
}

fn parse_rules(tokens: &[Token], around: &Around, out: &mut Parsed, depth: usize) {
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Whitespace => i += 1,
            Token::Cdo | Token::Cdc if depth == 0 => i += 1,
            Token::AtKeyword(name) => {
                let end = prelude_end(tokens, i + 1);
                let prelude = tokens.get(i + 1..end).unwrap_or(&[]);
                if tokens.get(end) != Some(&Token::OpenBrace) {
                    // `@layer a, b;` only sets the order of the layers.
                    if name == "layer" && !trim(prelude).is_empty() {
                        for layer in split_top_level(prelude, &Token::Comma) {
                            if !trim(layer).is_empty() {
                                out.layer(layer, around);
                            }
                        }
                    } else if depth == 0 && !out.started && name.eq_ignore_ascii_case("import") {
                        let import = parse_import(prelude, around, out);
                        out.imports.extend(import);
                    }
                    // `@layer` may stand before the imports, not between.
                    out.started |= name.eq_ignore_ascii_case("namespace")
                        || name == "layer" && !out.imports.is_empty();
                    i = end + 1;
                    continue;
                }
                // A rule that is not known is as if it were not there.
                out.started |= KNOWN_RULES.contains(&name.to_ascii_lowercase().as_str());
                let close = matching_close(tokens, end);
                let body = tokens.get(end + 1..close).unwrap_or(&[]);
                if depth < MAX_NESTING {
                    match name.as_str() {
                        "media" => parse_rules(body, &around.within(prelude), out, depth + 1),
                        "property" => {
                            let media = around.media.clone();
                            let rule = crate::custom::parse_registration(prelude, body, media);
                            out.registered.extend(rule);
                        }
                        "container" => {
                            parse_rules(body, &around.within_container(prelude), out, depth + 1);
                        }
                        "layer" => {
                            if let Some(layer) = out.layer(prelude, around) {
                                let mut inner = around.clone();
                                inner.layer = Some(layer);
                                parse_rules(body, &inner, out, depth + 1);
                            }
                        }
                        "supports" if supports_condition(prelude, 0) => {
                            parse_rules(body, around, out, depth + 1);
                        }
                        _ => {}
                    }
                }
                i = close + 1;
            }
            _ => {
                let mut end = prelude_end(tokens, i);
                // Between rules, a `;` does not end a selector: it makes it
                // invalid, with the block that follows.
                while tokens.get(end) == Some(&Token::Semicolon) {
                    end = prelude_end(tokens, end + 1);
                }
                if tokens.get(end) != Some(&Token::OpenBrace) {
                    i = end + 1;
                    continue;
                }
                let close = matching_close(tokens, end);
                let body = tokens.get(end + 1..close).unwrap_or(&[]);
                parse_style_rule(trim(&tokens[i..end]), body, around, out, depth);
                i = close + 1;
            }
        }
    }
}

/// Analyse une règle de style : ses déclarations, puis les règles
/// imbriquées dans son corps (CSS Nesting), rapportées à `selector`.
fn parse_style_rule(
    selector: &[Token],
    body: &[Token],
    around: &Around,
    out: &mut Parsed,
    depth: usize,
) {
    let Some(selectors) = parse_selector_list(selector) else {
        return;
    };
    out.started = true;
    // Le corps mêle déclarations (jusqu'au `;`) et règles (jusqu'à leur
    // bloc) : les premières sont rassemblées, les secondes relevées.
    let mut own: Vec<Token> = Vec::new();
    let mut nested: Vec<(&[Token], &[Token])> = Vec::new();
    let mut i = 0;
    while i < body.len() {
        if matches!(body[i], Token::Whitespace | Token::Semicolon) {
            i += 1;
            continue;
        }
        let end = prelude_end(body, i);
        // Une propriété personnalisée peut contenir un bloc : c'est une
        // déclaration, pas une règle.
        let custom = matches!(&body[i], Token::Ident(name) if name.starts_with("--"));
        if body.get(end) != Some(&Token::OpenBrace) || custom {
            let mut stop = end;
            while custom && body.get(stop) == Some(&Token::OpenBrace) {
                stop = prelude_end(body, matching_close(body, stop) + 1);
            }
            own.extend_from_slice(body.get(i..stop).unwrap_or(&[]));
            own.push(Token::Semicolon);
            i = stop + 1;
            continue;
        }
        let close = matching_close(body, end);
        nested.push((trim(&body[i..end]), body.get(end + 1..close).unwrap_or(&[])));
        i = close + 1;
    }
    let declarations = parse_declarations(&own);
    if !declarations.is_empty() {
        out.rules.push(Rule {
            selectors,
            declarations,
            media: around.media.clone(),
            containers: around.containers.clone(),
            layer: around.layer,
        });
    }
    if depth >= MAX_NESTING {
        return;
    }
    for (prelude, inner) in nested {
        match prelude.first() {
            // `@media` dans une règle : ses déclarations valent pour le
            // même sélecteur, sous sa condition.
            Some(Token::AtKeyword(name)) => {
                let condition = &prelude[1..];
                match name.as_str() {
                    "media" => {
                        let narrowed = around.within(condition);
                        parse_style_rule(selector, inner, &narrowed, out, depth + 1);
                    }
                    "container" => {
                        let narrowed = around.within_container(condition);
                        parse_style_rule(selector, inner, &narrowed, out, depth + 1);
                    }
                    "layer" => {
                        if let Some(layer) = out.layer(condition, around) {
                            let mut within = around.clone();
                            within.layer = Some(layer);
                            parse_style_rule(selector, inner, &within, out, depth + 1);
                        }
                    }
                    "supports" if supports_condition(condition, 0) => {
                        parse_style_rule(selector, inner, around, out, depth + 1);
                    }
                    _ => {}
                }
            }
            Some(_) => {
                if let Some(resolved) = nest_selector(selector, prelude) {
                    parse_style_rule(&resolved, inner, around, out, depth + 1);
                }
            }
            None => {}
        }
    }
}

/// Sélecteur d'une règle imbriquée, rapporté à celui de sa règle parente :
/// chaque `&` devient `:is(parent)` ; un sélecteur sans `&` est un
/// descendant du parent (ou lui est relié par le combinateur qui l'ouvre).
fn nest_selector(parent: &[Token], nested: &[Token]) -> Option<Vec<Token>> {
    let mut wrapped = Vec::with_capacity(parent.len() + 3);
    wrapped.push(Token::Colon);
    wrapped.push(Token::Function("is".to_owned()));
    wrapped.extend_from_slice(parent);
    wrapped.push(Token::CloseParen);
    let mut out = Vec::new();
    for (index, part) in split_top_level(nested, &Token::Comma)
        .into_iter()
        .enumerate()
    {
        let part = trim(part);
        if part.is_empty() {
            return None;
        }
        if index > 0 {
            out.push(Token::Comma);
        }
        if !part.contains(&Token::Delim('&')) {
            out.extend_from_slice(&wrapped);
            out.push(Token::Whitespace);
        }
        for token in part {
            if *token == Token::Delim('&') {
                out.extend_from_slice(&wrapped);
            } else {
                out.push(token.clone());
            }
        }
        if out.len() > MAX_SELECTOR_TOKENS {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod attribute_tests {
    use super::parse_stylesheet;

    #[test]
    fn imports_stand_before_every_valid_rule() {
        let urls = |css: &str| -> Vec<String> {
            let sheet = parse_stylesheet(css);
            sheet.imports.into_iter().map(|import| import.url).collect()
        };
        assert_eq!(
            urls(
                "@charset 'utf-8'; @layer a; # { } :nope { } @nope { } @media;
                 @import 'a'; @IMPORT url(b) print; @import url( 'c' ) layer(x.y) screen;
                 @import 'd' layer(1); @import 'e' { } @import 'f' supports(not (top: 0));
                 @import url('g') layer supports((top: 0) and (left: 0)); @layer b; @import 'h';"
            ),
            ["a", "b", "c", "g"]
        );
        assert!(urls("p { } @import 'a';").is_empty());
        assert!(urls("@namespace x 'y'; @import 'a';").is_empty());
        assert!(urls("@font-face { } @import 'a';").is_empty());
    }

    #[test]
    fn a_sheet_lists_the_attributes_it_reads() {
        let sheet = parse_stylesheet(
            "a[HREF^='x'], :not([data-a]) > b:has([aria-busy=true]) { color: red }
             @media screen { c { & [data-nested] { color: red } } }
             d::after { content: 'x' attr( data-label ) }
             e[*|lang] { width: attr(data-w px, 3px) }",
        );
        let mut names = sheet.attributes.clone();
        names.sort();
        assert_eq!(
            names,
            [
                "aria-busy",
                "data-a",
                "data-label",
                "data-nested",
                "data-w",
                "href",
                "lang",
                // More than needed is harmless: the unit of `attr()` is listed.
                "px",
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Viewport = Viewport {
        width: 1440.0,
        height: 900.0,
    };
    const NARROW: Viewport = Viewport {
        width: 390.0,
        height: 844.0,
    };

    #[test]
    fn rules_and_recovery() {
        let sheet = parse_stylesheet(
            "@charset 'utf-8'; @import url(x.css);
             a, b > c { color: red }
             d::marker { color: blue }
             e { }
             f { bogus }
             @font-face { font-family: X }
             g { margin: 0",
        );
        assert_eq!(sheet.rules.len(), 2);
        assert_eq!(sheet.rules[0].selectors.len(), 2);
        assert_eq!(sheet.rules[1].declarations.len(), 4);
    }

    #[test]
    fn font_face_sources_skip_unreadable_formats() {
        let sheet = parse_stylesheet(
            "@font-face { font-family: \"Icônes\";
               src: url(i.eot);
               src: url('i.eot?#iefix') format('embedded-opentype'),
                    local(Icones),
                    url(i.woff2) format(\"woff2\"),
                    url(\"i.woff\") format(woff),
                    url(i.ttf),
                    url(i.svg#i) format('svg') }
             @media screen { @font-face { font-family: Deux mots; src: url(d.otf) } }
             @font-face { font-family: Seule; src: url(s.eot) format('embedded-opentype') }",
        );
        let faces: Vec<(&str, Vec<&str>)> = sheet
            .font_faces
            .iter()
            .map(|face| {
                (
                    face.family.as_str(),
                    face.sources.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            faces,
            [
                ("Icônes", vec!["i.woff2", "i.woff", "i.ttf"]),
                ("Deux mots", vec!["d.otf"]),
            ]
        );
    }

    /// Feuille d'un `<style>`, appliquée à `html` : couleur de `id` (un
    /// composant rouge par règle, pour reconnaître laquelle l'emporte).
    fn reds(css: &str, html: &str, ids: &[&str]) -> Vec<u8> {
        let doc = rutilium_html::parse_document(&format!("<style>{css}</style>{html}"));
        let styles = crate::compute_styles(&doc, &crate::collect_style_elements(&doc), WIDE);
        ids.iter()
            .map(|id| {
                let node = doc
                    .descendants(doc.root())
                    .find(|n| doc.element(*n).is_some_and(|e| e.attr("id") == Some(id)))
                    .expect("élément");
                styles.get(node).expect("style").color.r
            })
            .collect()
    }

    #[test]
    fn nested_rules_are_flattened() {
        let css = "
            .carte { color: #010000;
              .titre { color: #020000 }
              & > p { color: #030000 }
              &.vive, &:hover { color: #040000 }
              + .carte { color: #050000 }
              .page & em { color: #060000 }
              --bloc: { a: b };
              @media (min-width: 100px) { color: #070000; b { color: #080000 } }
              @media (max-width: 100px) { i { color: #090000 } }
              u { s { color: #0a0000 } }
              ::bogus(( { color: #0b0000 }
              background: none;
            }";
        let html = "<div class=page>
            <div class=carte id=a><h2 class=titre id=t>x</h2><p id=p>y<em id=e>z</em></p>
              <b id=b>b</b><i id=i>i</i><u><s id=s>s</s></u></div>
            <div class='carte vive' id=v></div></div>";
        assert_eq!(
            reds(css, html, &["a", "t", "p", "e", "b", "i", "s", "v"]),
            // `a` : la déclaration du `@media` vaut pour la carte ; `i` : son
            // `@media` ne correspond pas, la couleur est héritée ; `v` : la
            // seconde carte suit la première (`+ .carte`).
            [7, 2, 3, 6, 8, 7, 10, 5]
        );
        // Un `&` répété, et un sélecteur imbriqué invalide qui n'emporte
        // que sa règle.
        let sheet =
            parse_stylesheet("a { b & & { color: red } c::nope { color: red } d { color: red } }");
        assert_eq!(sheet.rules.len(), 2);
    }

    #[test]
    fn a_stray_semicolon_drops_the_next_rule_and_comment_marks_do_not() {
        let count = |source: &str| parse_stylesheet(source).rules.len();
        for source in [
            ";a{top:0}",
            "x;a{top:0}",
            "b{};a{top:0}",
            "@media all{;a{top:0}}",
        ] {
            assert_eq!(count(&format!("{source} c{{top:0}}")), count(source) + 1);
            assert_eq!(count(source), 0, "{source}");
        }
        assert_eq!(count("<!-- a{top:0} --> b{top:0} <!--c{top:0}-->"), 3);
        assert_eq!(count("@nope;a{top:0}"), 1);
        assert_eq!(count("\u{feff}@charset 'utf-8'; a{top:0}"), 1);
        // A brace does not close a parenthesis.
        assert_eq!(count("@nope ( } ; a{top:0} ); a{top:0}"), 1);
    }

    #[test]
    fn supports_rules_follow_their_condition() {
        let count = |css: &str| parse_stylesheet(css).rules.len();
        assert_eq!(count("@supports (display: grid) { a { color: red } }"), 1);
        assert_eq!(count("@supports (display: bogus) { a { color: red } }"), 0);
        assert_eq!(
            count("@supports not (display: bogus) { a { color: red } }"),
            1
        );
        assert_eq!(
            count("@supports (display: grid) and (not (display: bogus)) { a { color: red } }"),
            1
        );
        assert_eq!(
            count("@supports (display: bogus) or (--x: 1) or selector(a > b) { a { color: red } }"),
            1
        );
        assert_eq!(count("@supports ((display: grid)) { a { color: red } }"), 1);
        assert_eq!(count("@supports selector(a::nope) { a { color: red } }"), 0);
        assert_eq!(
            count(
                "@supports (display: grid) and (color: red) or (color: blue) { a { color: red } }"
            ),
            0,
            "`and` et `or` ne se mêlent pas sans parenthèses"
        );
        assert_eq!(count("@supports bogus { a { color: red } }"), 0);
        // Dans une règle, la condition vaut pour ses déclarations.
        assert_eq!(count("a { @supports (display: grid) { color: red } }"), 1);
    }

    #[test]
    fn media_queries() {
        let sheet = parse_stylesheet(
            "@media screen and (min-width: 600px) { a { color: red } }
             @media (max-width: 599px), print { b { color: red } }
             @media not screen { c { color: red } }
             @media (width >= 40em) { @media (prefers-color-scheme: dark) { d { color: red } } }
             @layer base { e { color: red } }",
        );
        let active = |v: Viewport| -> Vec<bool> {
            sheet
                .rules
                .iter()
                .map(|r| r.media.iter().all(|m| m.matches(v)))
                .collect()
        };
        assert_eq!(active(WIDE), [true, false, false, false, true]);
        assert_eq!(active(NARROW), [false, true, false, false, true]);
    }

    #[test]
    fn never_panics_on_truncated_input() {
        let src = "@media (min-width:1px){a[b=\"c\"]:not(d)>e{f:g(h,i) !important;j:k}}@x y;l{m:n}";
        let chars: Vec<char> = src.chars().collect();
        for n in 0..=chars.len() {
            let prefix: String = chars[..n].iter().collect();
            let _ = parse_stylesheet(&prefix);
        }
        let _ = parse_stylesheet(&"@media x{".repeat(100));
    }
}
