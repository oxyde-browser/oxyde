//! Propriétés personnalisées (`--nom`) et `var()` (CSS Custom Properties
//! for Cascading Variables 1).
//!
//! Une propriété personnalisée garde la suite de jetons de sa valeur. Elle
//! est résolue (ses propres `var()` remplacés) sur l'élément qui la
//! déclare, puis héritée telle quelle. Une déclaration ordinaire qui
//! contient `var()` attend la cascade : ses jetons sont substitués, puis
//! analysés comme si la valeur avait été écrite ainsi.
//!
//! `@property` gives a custom property a syntax, an initial value, and says
//! whether it is inherited (CSS Properties and Values API 1).
//!
//! LIMITES CONNUES : pas de `var()` dans les `@keyframes` ni dans les
//! requêtes `@media` ; `env()` n'est pas lu. The value of a registered
//! property is checked but kept as written: its `em` are those of the element
//! that uses it, and it jumps in a transition or an animation.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::style::{Rung, discards};
use crate::stylesheet::{MediaList, Viewport};
use crate::syntax::{Token, matching_close, split_top_level, trim};

/// Valeur d'une propriété personnalisée : ses jetons, `var()` résolus.
pub type Tokens = Arc<[Token]>;

/// Profondeur maximale des replis (`var(--a, var(--b, …))`) et des
/// références entre propriétés.
const MAX_DEPTH: usize = 32;
/// Nombre maximal de jetons d'une valeur après substitution : des
/// références en cascade peuvent la faire grossir sans fin.
const MAX_TOKENS: usize = 65_536;

/// Hashing of the names: fast on short texts, with a seed drawn at random at
/// each run, out of the reach of an attack by collisions.
pub(crate) type Table<K, V> = HashMap<K, V, foldhash::fast::RandomState>;

/// Custom properties that an element has and passes on.
///
/// A design system declares them by the thousand on the root, then a few on
/// many elements. An element therefore only keeps what it changes, above the
/// properties of its parent, which it shares.
#[derive(Clone, Default)]
struct Layers(Option<Arc<Layer>>);

struct Layer {
    /// Properties set here; `None`: not defined from here on, whatever the
    /// layers below say.
    own: Table<Arc<str>, Option<Tokens>>,
    below: Layers,
    /// Number of properties defined, those of the layers below included.
    defined: usize,
}

impl std::fmt::Debug for Layers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = self.layers().flat_map(|layer| layer.own.keys());
        let defined: std::collections::BTreeMap<&str, &Tokens> = names
            .filter_map(|name| Some((&**name, self.get(name)?)))
            .collect();
        f.debug_map().entries(defined).finish()
    }
}

/// True if both values have the same tokens.
fn same_value(a: Option<&Tokens>, b: Option<&Tokens>) -> bool {
    match (a, b) {
        // Most often the value of the same declaration.
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
        (None, None) => true,
        _ => false,
    }
}

impl PartialEq for Layers {
    fn eq(&self, other: &Self) -> bool {
        // Variables added to the root tell its old style from the new one,
        // and the question comes back for each element that inherits them.
        if self.len() != other.len() {
            return false;
        }
        // A style computed again most often has the very same layers, one by
        // one: a single look at each name then tells.
        let (mut a, mut b) = (self, other);
        loop {
            if a.is(b) {
                return true;
            }
            let (Some(one), Some(two)) = (a.0.as_deref(), b.0.as_deref()) else {
                break;
            };
            let same = one.own.len() == two.own.len()
                && one.own.iter().all(|(name, value)| {
                    two.own
                        .get(name)
                        .is_some_and(|known| same_value(value.as_ref(), known.as_ref()))
                });
            if !same {
                break;
            }
            (a, b) = (&one.below, &two.below);
        }
        // Otherwise, only the layers that the two do not share can make a
        // difference.
        let apart = |from: &Self, to: &Self| {
            from.layers()
                .take_while(|layer| !to.layers().any(|known| std::ptr::eq(known, *layer)))
                .flat_map(|layer| layer.own.keys())
                .all(|name| same_value(from.get(name), to.get(name)))
        };
        apart(self, other) && apart(other, self)
    }
}

impl Layers {
    /// Value of the property `name` (with its two dashes).
    fn get(&self, name: &str) -> Option<&Tokens> {
        self.layers()
            .find_map(|layer| layer.own.get(name))?
            .as_ref()
    }

    /// True if no property is defined.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of properties defined.
    fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |layer| layer.defined)
    }

    /// True if both are the same shared table.
    fn is(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    /// From what the element declares down to what the root does.
    fn layers(&self) -> impl Iterator<Item = &Layer> {
        std::iter::successors(self.0.as_deref(), |layer| layer.below.0.as_deref())
    }

    /// These properties with the `changes` of an element above them.
    ///
    /// Each layer is kept more than twice as large as the one above it, by
    /// merging them when needed: a lookup goes through few layers however
    /// deep the element is.
    fn with(&self, mut changes: Table<Arc<str>, Option<Tokens>>) -> Self {
        let mut below = self;
        while let Some(layer) = below.0.as_deref() {
            if changes.is_empty() || layer.own.len() > 2 * changes.len() {
                break;
            }
            for (name, value) in &layer.own {
                changes
                    .entry(Arc::clone(name))
                    .or_insert_with(|| value.clone());
            }
            below = &layer.below;
        }
        if below.0.is_none() {
            changes.retain(|_, value| value.is_some());
        }
        if changes.is_empty() {
            return below.clone();
        }
        let mut defined = below.len();
        for (name, value) in &changes {
            match (below.get(name), value) {
                (None, Some(_)) => defined += 1,
                (Some(_), None) => defined -= 1,
                _ => {}
            }
        }
        Self(Some(Arc::new(Layer {
            own: changes,
            defined,
            below: below.clone(),
        })))
    }
}

/// `None` for a property that has no value, not even its initial one.
type Own = Arc<Table<Arc<str>, Option<Tokens>>>;

/// Propriétés personnalisées d'un élément, héritage compris. Partagé entre
/// un élément et ses descendants tant qu'aucun n'en déclare.
#[derive(Clone, Debug, Default)]
pub struct CustomProperties {
    inherited: Layers,
    /// Values of the element itself for the properties that are not
    /// inherited.
    own: Option<Own>,
    /// Inherited properties that have no value although their rule gives an
    /// initial one: those of syntax `*` with a reference to nothing.
    void: Option<Arc<BTreeSet<Arc<str>>>>,
    /// The `@property` rules of the document.
    registry: Option<Arc<Registry>>,
}

/// True if both are the same, which shared pointers tell at once.
fn same_shared<T: PartialEq>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
        (None, None) => true,
        _ => false,
    }
}

impl PartialEq for CustomProperties {
    fn eq(&self, other: &Self) -> bool {
        same_shared(self.own.as_ref(), other.own.as_ref())
            && same_shared(self.void.as_ref(), other.void.as_ref())
            && same_shared(self.registry.as_ref(), other.registry.as_ref())
            && self.inherited == other.inherited
    }
}

impl CustomProperties {
    /// No value yet, in a document that has the rules of `registry`.
    pub(crate) fn registered(registry: Option<Arc<Registry>>) -> Self {
        Self {
            registry,
            ..Self::default()
        }
    }

    /// Valeur de la propriété `name` (avec ses deux tirets).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Tokens> {
        if let Some(value) = self.own.as_ref().and_then(|own| own.get(name)) {
            return value.as_ref();
        }
        self.inherited.get(name).or_else(|| self.initial(name))
    }

    /// The initial value of `name`, unless it was given none at all.
    fn initial(&self, name: &str) -> Option<&Tokens> {
        if self.void.as_ref().is_some_and(|void| void.contains(name)) {
            return None;
        }
        self.rule(name)?.initial.as_ref()
    }

    fn rule(&self, name: &str) -> Option<&Registration> {
        self.registry.as_ref()?.0.get(name)
    }

    /// The value of `name` in a child that says nothing of it.
    fn passed_on(&self, name: &str) -> Option<&Tokens> {
        match self.rule(name) {
            Some(rule) if !rule.inherits => rule.initial.as_ref(),
            Some(_) => self.inherited.get(name).or_else(|| self.initial(name)),
            None => self.inherited.get(name),
        }
    }

    /// Vrai si aucune propriété n'est définie.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inherited.is_empty() && self.own.is_none()
    }
}

/// Vrai si `tokens` peut être la valeur d'une propriété personnalisée ou
/// d'une déclaration à `var()` : pas de chaîne ni d'`url()` non terminée,
/// et ni « ; » ni « ! » au premier niveau de la valeur ou du repli d'un
/// `var()`.
pub(crate) fn is_valid_value(tokens: &[Token]) -> bool {
    // Pour chaque bloc ouvert : vrai s'il est un `var()`, dont le repli suit
    // la même règle que la valeur entière.
    let mut blocks: Vec<bool> = Vec::new();
    // Une valeur coupée par la fin de la feuille se termine par le « ; »
    // qu'ajoute le découpage en déclarations : il n'en fait pas partie.
    let tokens = match tokens {
        [head @ .., Token::Semicolon] => head,
        all => all,
    };
    for (i, token) in tokens.iter().enumerate() {
        match token {
            // `<!--` n'a pas de jeton propre : « < », « ! », puis un
            // identifiant qui commence par « -- ».
            Token::Delim('!')
                if i > 0
                    && tokens[i - 1] == Token::Delim('<')
                    && matches!(tokens.get(i + 1), Some(Token::Ident(word)) if word.starts_with("--")) =>
                {}
            // Jeton laissé par une chaîne non terminée.
            Token::Delim('\u{fffd}') => return false,
            Token::Function(name) => blocks.push(name.eq_ignore_ascii_case("var")),
            Token::OpenParen | Token::OpenBracket | Token::OpenBrace => blocks.push(false),
            Token::CloseParen | Token::CloseBracket | Token::CloseBrace => {
                blocks.pop();
            }
            Token::Semicolon | Token::Delim('!') if blocks.last().copied().unwrap_or(true) => {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// Vrai si `tokens` contient un appel à `var()`.
#[must_use]
pub fn has_var(tokens: &[Token]) -> bool {
    tokens
        .iter()
        .any(|token| matches!(token, Token::Function(name) if name == "var"))
}

/// Recopie `tokens` dans `out`, chaque `var()` remplacé par la valeur que
/// `lookup` donne à son nom, à défaut par son repli. Renvoie `false` si une
/// référence n'a ni valeur ni repli, ou si le résultat est démesuré.
pub(crate) fn substitute(
    tokens: &[Token],
    lookup: &mut dyn FnMut(&str) -> Option<Tokens>,
    depth: usize,
    out: &mut Vec<Token>,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let mut at = 0;
    while at < tokens.len() {
        let is_var = matches!(&tokens[at], Token::Function(name) if name == "var");
        if !is_var {
            out.push(tokens[at].clone());
            at += 1;
            continue;
        }
        let close = matching_close(tokens, at);
        let Some(inner) = tokens.get(at + 1..close) else {
            return false;
        };
        // Le nom, puis tout ce qui suit la première virgule : le repli.
        let parts = split_top_level(inner, &Token::Comma);
        let [Token::Ident(name)] = trim(parts.first().copied().unwrap_or(&[])) else {
            return false;
        };
        if !name.starts_with("--") {
            return false;
        }
        match lookup(name) {
            Some(value) => out.extend(value.iter().cloned()),
            None => {
                if parts.len() < 2 {
                    return false;
                }
                // Le repli garde ses propres virgules.
                let skipped = parts[0].len() + 1;
                let fallback = trim(inner.get(skipped..).unwrap_or(&[]));
                if !substitute(fallback, lookup, depth + 1, out) {
                    return false;
                }
            }
        }
        if out.len() > MAX_TOKENS {
            return false;
        }
        at = close + 1;
    }
    true
}

/// Mot-clé global (`initial`, `inherit`…) qu'une valeur désigne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wide {
    /// `initial` : la propriété n'a pas de valeur.
    Initial,
    /// `inherit` : la valeur du parent.
    Inherit,
    /// `unset` et `revert` : the value that an element without declaration
    /// has. Seules les feuilles de l'auteur en déclarent : les deux
    /// mots-clés reviennent au même.
    Unset,
    /// `revert-layer` : la déclaration qui précède dans la cascade, made in
    /// another layer.
    RevertLayer,
}

/// Le mot-clé global que `tokens` est à lui seul, blancs mis à part. Il
/// vaut aussi quand il n'apparaît qu'après la substitution des `var()`.
fn wide_keyword(tokens: &[Token]) -> Option<Wide> {
    let [Token::Ident(word)] = trim(tokens) else {
        return None;
    };
    match word.to_ascii_lowercase().as_str() {
        "initial" => Some(Wide::Initial),
        "inherit" => Some(Wide::Inherit),
        "unset" | "revert" => Some(Wide::Unset),
        "revert-layer" => Some(Wide::RevertLayer),
        _ => None,
    }
}

/// Résout les propriétés personnalisées qu'un élément déclare.
struct Resolver<'a> {
    /// Declarations of the element in the order of the cascade, each with
    /// its place in it: the last of a name wins, those before it serve
    /// `revert-layer`.
    own: &'a [(&'a Arc<str>, &'a Tokens, Rung)],
    /// Rank in `own` of the last declaration of each name.
    last: Table<&'a str, usize>,
    /// For each declaration of `own`, the one of the same name before it.
    before: Vec<Option<usize>>,
    inherited: &'a CustomProperties,
    /// Valeurs déjà résolues ; `None` : invalide (cycle, référence vide).
    done: Table<&'a str, Option<Tokens>>,
    /// Noms en cours de résolution, pour reconnaître un cycle.
    stack: Vec<&'a str>,
    /// Noms pris dans un cycle : invalides, même avec un repli.
    cyclic: std::collections::HashSet<&'a str>,
}

impl Resolver<'_> {
    fn value(&mut self, name: &str) -> Option<Tokens> {
        if let Some(done) = self.done.get(name) {
            return done.clone();
        }
        let Some((&name, &last)) = self.last.get_key_value(name) else {
            return self.inherited.passed_on(name).cloned();
        };
        if let Some(start) = self.stack.iter().position(|open| *open == name) {
            // Tout ce qui est ouvert depuis ce nom fait partie du cycle.
            self.cyclic.extend(&self.stack[start..]);
            return None;
        }
        if self.stack.len() > MAX_DEPTH {
            return None;
        }
        self.stack.push(name);
        let rule = self.inherited.rule(name);
        let unset = self.inherited.passed_on(name).cloned();
        // Invalid, a registered property counts as `unset`, save for the
        // syntax `*`, which has no value then, like one without a rule.
        let invalid = unset
            .clone()
            .filter(|_| rule.is_some_and(|rule| rule.syntax != Syntax::Any));
        let mut result = unset.clone();
        // De la dernière déclaration vers la première, tant que
        // `revert-layer` renvoie à la précédente.
        let mut left: Option<Rung> = None;
        let mut next = Some(last);
        while let Some(index) = next {
            let Some(&(_, raw, place)) = self.own.get(index) else {
                break;
            };
            next = self.before.get(index).copied().flatten();
            if left.is_some_and(|from| discards(from, place, false)) {
                continue;
            }
            let substituted = if has_var(raw) {
                let mut out = Vec::new();
                substitute(raw, &mut |other| self.value(other), 0, &mut out)
                    .then(|| Tokens::from(out))
            } else {
                Some(Arc::clone(raw))
            };
            match substituted.as_deref().map(wide_keyword) {
                Some(Some(Wide::RevertLayer)) => left = Some(place),
                Some(Some(Wide::Unset)) => break,
                Some(Some(Wide::Inherit)) => {
                    result = self.inherited.get(name).cloned();
                    break;
                }
                Some(Some(Wide::Initial)) => {
                    result = rule.and_then(|rule| rule.initial.clone());
                    break;
                }
                None => {
                    result = invalid.clone();
                    break;
                }
                Some(None) => {
                    let fits = substituted
                        .as_deref()
                        .is_some_and(|value| rule.is_none_or(|rule| rule.syntax.accepts(value)));
                    result = if fits { substituted } else { invalid.clone() };
                    break;
                }
            }
        }
        self.stack.pop();
        if self.cyclic.contains(name) {
            result = invalid;
        }
        self.done.insert(name, result.clone());
        result
    }
}

/// Propriétés personnalisées d'un élément : celles dont il hérite
/// (`inherited`), plus celles qu'il déclare (`own`, dans l'ordre de la
/// cascade), leurs `var()` résolus. Une propriété invalide (cycle,
/// référence sans valeur ni repli) n'est pas définie.
#[must_use]
pub(crate) fn resolve(
    own: &[(&Arc<str>, &Tokens, Rung)],
    inherited: &CustomProperties,
) -> CustomProperties {
    let mut resolved = CustomProperties {
        own: None,
        ..inherited.clone()
    };
    if own.is_empty() {
        return resolved;
    }
    let mut last: Table<&str, usize> = Table::default();
    let before = own
        .iter()
        .enumerate()
        .map(|(at, (name, ..))| last.insert(&***name, at))
        .collect();
    let mut resolver = Resolver {
        own,
        last,
        before,
        inherited,
        done: Table::default(),
        stack: Vec::new(),
        cyclic: std::collections::HashSet::new(),
    };
    let mut changes: Table<Arc<str>, Option<Tokens>> = Table::default();
    for (name, ..) in own {
        let value = resolver.value(name);
        let rule = inherited.rule(name);
        if rule.is_some_and(|rule| !rule.inherits) {
            Arc::make_mut(resolved.own.get_or_insert_default()).insert(Arc::clone(name), value);
            continue;
        }
        let void = value.is_none() && rule.is_some_and(|rule| rule.initial.is_some());
        let known = resolved
            .void
            .as_ref()
            .is_some_and(|all| all.contains(&***name));
        if void != known {
            let all = Arc::make_mut(resolved.void.get_or_insert_default());
            if void {
                all.insert(Arc::clone(name));
            } else {
                all.remove(&***name);
            }
            if all.is_empty() {
                resolved.void = None;
            }
        }
        // A theme often declares again what the element inherits.
        if !same_value(value.as_ref(), inherited.inherited.get(name)) {
            changes.insert(Arc::clone(name), value);
        }
    }
    if !changes.is_empty() {
        resolved.inherited = inherited.inherited.with(changes);
    }
    resolved
}

/// What an `@property` rule says of a custom property.
#[derive(Clone, Debug, PartialEq)]
pub struct Registration {
    /// Name of the property, with its two dashes.
    pub(crate) name: Arc<str>,
    syntax: Syntax,
    inherits: bool,
    initial: Option<Tokens>,
    /// The `@media` rules around it.
    media: Vec<MediaList>,
}

/// The `@property` rules of a document, by name.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Registry(Table<Arc<str>, Registration>);

impl Registry {
    /// `None` without any rule. The last rule of a name wins.
    pub(crate) fn new<'a>(
        rules: impl Iterator<Item = &'a Registration>,
        viewport: Viewport,
    ) -> Option<Arc<Self>> {
        let table: Table<_, _> = rules
            .filter(|rule| rule.media.iter().all(|media| media.matches(viewport)))
            .map(|rule| (Arc::clone(&rule.name), rule.clone()))
            .collect();
        (!table.is_empty()).then(|| Arc::new(Self(table)))
    }
}

/// Reads an `@property` rule; `None` if it is not valid: without `syntax` or
/// `inherits`, or without an initial value that fits the syntax.
pub(crate) fn parse_registration(
    prelude: &[Token],
    body: &[Token],
    media: Vec<MediaList>,
) -> Option<Registration> {
    let [Token::Ident(name)] = trim(prelude) else {
        return None;
    };
    if !name.starts_with("--") || name.len() < 3 {
        return None;
    }
    let (mut syntax, mut inherits, mut initial) = (None, None, None);
    for part in split_top_level(body, &Token::Semicolon) {
        let [Token::Ident(descriptor), rest @ ..] = trim(part) else {
            continue;
        };
        let [Token::Colon, value @ ..] = trim(rest) else {
            continue;
        };
        let value = trim(value);
        match (descriptor.to_ascii_lowercase().as_str(), value) {
            ("syntax", [Token::Str(text)]) => syntax = Some(Syntax::parse(text)?),
            ("inherits", [Token::Ident(word)]) if word.eq_ignore_ascii_case("true") => {
                inherits = Some(true);
            }
            ("inherits", [Token::Ident(word)]) if word.eq_ignore_ascii_case("false") => {
                inherits = Some(false);
            }
            ("initial-value", value) => initial = Some(Tokens::from(value)),
            _ => {}
        }
    }
    let syntax = syntax?;
    let fits = match &initial {
        Some(value) if syntax == Syntax::Any => !has_var(value),
        Some(value) => {
            !has_var(value)
                && !value.iter().any(is_relative)
                && wide_keyword(value).is_none()
                && syntax.accepts(value)
        }
        None => syntax == Syntax::Any,
    };
    fits.then_some(Registration {
        name: Arc::from(name.as_str()),
        syntax,
        inherits: inherits?,
        initial,
        media,
    })
}

/// True for a length that hangs on a font, the window or a container.
fn is_relative(token: &Token) -> bool {
    const FIXED: [&str; 16] = [
        "px", "cm", "mm", "q", "in", "pt", "pc", "deg", "grad", "rad", "turn", "s", "ms", "dpi",
        "dpcm", "dppx",
    ];
    matches!(token, Token::Dimension(_, unit)
        if !FIXED.iter().any(|fixed| unit.eq_ignore_ascii_case(fixed)))
}

/// Syntax of a registered property.
#[derive(Clone, Debug, PartialEq)]
enum Syntax {
    /// `*`.
    Any,
    /// The value is one of these.
    OneOf(Vec<Component>),
}

#[derive(Clone, Debug, PartialEq)]
struct Component {
    kind: Kind,
    /// What separates the items of a list: spaces (`+`) or commas (`#`).
    list: Option<Separator>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Separator {
    Space,
    Comma,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// This very word.
    Word(String),
    Length,
    Number,
    Integer,
    Percentage,
    LengthPercentage,
    Angle,
    Time,
    Resolution,
    Color,
    Image,
    Url,
    Text,
    CustomIdent,
    Transform,
    TransformList,
}

impl Syntax {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text == "*" {
            return Some(Self::Any);
        }
        let parse = |part: &str| {
            let part = part.trim();
            let (name, list) = match part.as_bytes().last()? {
                b'+' => (&part[..part.len() - 1], Some(Separator::Space)),
                b'#' => (&part[..part.len() - 1], Some(Separator::Comma)),
                _ => (part, None),
            };
            let Some(data) = name.strip_prefix('<') else {
                let word = name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'));
                let known = word && !name.is_empty();
                return known.then(|| Component {
                    kind: Kind::Word(name.to_owned()),
                    list,
                });
            };
            let kind = match data.strip_suffix('>')? {
                "length" => Kind::Length,
                "number" => Kind::Number,
                "integer" => Kind::Integer,
                "percentage" => Kind::Percentage,
                "length-percentage" => Kind::LengthPercentage,
                "angle" => Kind::Angle,
                "time" => Kind::Time,
                "resolution" => Kind::Resolution,
                "color" => Kind::Color,
                "image" => Kind::Image,
                "url" => Kind::Url,
                "string" => Kind::Text,
                "custom-ident" => Kind::CustomIdent,
                "transform-function" => Kind::Transform,
                "transform-list" if list.is_none() => Kind::TransformList,
                _ => return None,
            };
            Some(Component { kind, list })
        };
        text.split('|')
            .map(parse)
            .collect::<Option<Vec<_>>>()
            .map(Self::OneOf)
    }

    /// True if `value` can be a value of this syntax.
    fn accepts(&self, value: &[Token]) -> bool {
        let Self::OneOf(components) = self else {
            return true;
        };
        let value = trim(value);
        components.iter().any(|component| {
            let one = |item: &[Token]| component.kind.accepts(trim(item));
            match component.list {
                None if component.kind == Kind::TransformList => words(value)
                    .into_iter()
                    .all(|item| Kind::Transform.accepts(item)),
                None => one(value),
                Some(Separator::Space) => words(value).into_iter().all(one),
                Some(Separator::Comma) => {
                    split_top_level(value, &Token::Comma).into_iter().all(one)
                }
            }
        })
    }
}

/// The parts of `value` that spaces separate; one empty part if it is empty.
fn words(value: &[Token]) -> Vec<&[Token]> {
    let parts = split_top_level(value, &Token::Whitespace);
    if value.is_empty() {
        return vec![value];
    }
    parts.into_iter().filter(|part| !part.is_empty()).collect()
}

/// Math functions, whose type is not looked at.
const MATH: [&str; 19] = [
    "calc", "min", "max", "clamp", "round", "mod", "rem", "abs", "sign", "sin", "cos", "tan",
    "asin", "acos", "atan", "atan2", "pow", "sqrt", "hypot",
];

impl Kind {
    fn accepts(&self, value: &[Token]) -> bool {
        let function = |names: &dyn Fn(&str) -> bool| {
            matches!(value, [Token::Function(name), .., Token::CloseParen]
                if names(&name.to_ascii_lowercase())
                    && matching_close(value, 0) + 1 == value.len())
        };
        let math = || {
            matches!(value, [Token::Calc(_) | Token::Math(_)])
                || function(&|name| MATH.contains(&name))
        };
        let unit = |units: &[&str]| {
            matches!(value, [Token::Dimension(_, unit)]
                if units.iter().any(|known| unit.eq_ignore_ascii_case(known)))
        };
        let length = || {
            matches!(value, [Token::Number(n)] if *n == 0.0)
                || matches!(value, [Token::Dimension(..)])
                    && !unit(&[
                        "deg", "grad", "rad", "turn", "s", "ms", "dpi", "dpcm", "dppx", "x",
                    ])
        };
        let percentage = || matches!(value, [Token::Percentage(_)]);
        match self {
            Self::Word(word) => matches!(value, [Token::Ident(found)] if found == word),
            Self::Length => length() || math(),
            Self::Number => matches!(value, [Token::Number(_)]) || math(),
            Self::Integer => matches!(value, [Token::Number(n)] if n.fract() == 0.0) || math(),
            Self::Percentage => percentage() || math(),
            Self::LengthPercentage => length() || percentage() || math(),
            Self::Angle => unit(&["deg", "grad", "rad", "turn"]) || math(),
            Self::Time => unit(&["s", "ms"]) || math(),
            Self::Resolution => unit(&["dpi", "dpcm", "dppx", "x"]) || math(),
            Self::Color => {
                matches!(value, [Token::Ident(word)] if word.eq_ignore_ascii_case("currentcolor"))
                    || crate::values::parse_color(value)
                        .is_some_and(|(_, used)| used == value.len())
            }
            Self::Image => {
                matches!(value, [Token::Url(_)])
                    || function(&|name| {
                        name == "url" || name.ends_with("gradient") || name.ends_with("image-set")
                    })
            }
            Self::Url => matches!(value, [Token::Url(_)]) || function(&|name| name == "url"),
            Self::Text => matches!(value, [Token::Str(_)]),
            Self::CustomIdent => matches!(value, [Token::Ident(_)]),
            Self::Transform => function(&|name| {
                [
                    "matrix",
                    "translate",
                    "scale",
                    "rotate",
                    "skew",
                    "perspective",
                ]
                .iter()
                .any(|start| name.starts_with(start))
            }),
            Self::TransformList => false,
        }
    }
}

/// Texte CSS d'une suite de jetons (pour `getPropertyValue`).
#[must_use]
pub fn serialize(tokens: &[Token]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for token in tokens {
        // Écrire dans une chaîne n'échoue pas.
        let _ = match token {
            Token::Ident(name) => write!(out, "{name}"),
            Token::Function(name) => write!(out, "{name}("),
            Token::AtKeyword(name) => write!(out, "@{name}"),
            Token::Hash(name) => write!(out, "#{name}"),
            Token::Str(text) => write!(
                out,
                "\"{}\"",
                text.replace('\\', "\\\\").replace('"', "\\\"")
            ),
            Token::Url(url) => write!(out, "url({url})"),
            Token::Number(value) => write!(out, "{value}"),
            Token::Percentage(value) => write!(out, "{value}%"),
            Token::Dimension(value, unit) => write!(out, "{value}{unit}"),
            Token::Whitespace => write!(out, " "),
            Token::Colon => write!(out, ":"),
            Token::Semicolon => write!(out, ";"),
            Token::Comma => write!(out, ","),
            Token::OpenBrace => write!(out, "{{"),
            Token::CloseBrace => write!(out, "}}"),
            Token::OpenParen => write!(out, "("),
            Token::CloseParen => write!(out, ")"),
            Token::OpenBracket => write!(out, "["),
            Token::CloseBracket => write!(out, "]"),
            Token::Cdo => write!(out, "<!--"),
            Token::Cdc => write!(out, "-->"),
            Token::Delim(c) => write!(out, "{c}"),
            // Un `calc()` déjà évalué n'a plus son texte : rien à écrire.
            Token::Calc(_) | Token::Math(_) => Ok(()),
        };
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    fn tokens(text: &str) -> Tokens {
        Tokens::from(tokenize(text))
    }

    fn resolved(declarations: &[(&str, &str)], inherited: &CustomProperties) -> CustomProperties {
        let owned: Vec<(Arc<str>, Tokens)> = declarations
            .iter()
            .map(|(name, value)| (Arc::from(*name), tokens(value)))
            .collect();
        let refs: Vec<(&Arc<str>, &Tokens, Rung)> = (0..)
            .zip(&owned)
            .map(|(at, (n, t))| (n, t, (2, at)))
            .collect();
        resolve(&refs, inherited)
    }

    fn text(map: &CustomProperties, name: &str) -> Option<String> {
        map.get(name).map(|value| serialize(value))
    }

    #[test]
    fn references_are_resolved_where_they_are_declared() {
        let root = resolved(
            &[
                ("--a", "var(--b) solid"),
                ("--b", "1px"),
                ("--c", "var(--absente, 2px, 3px)"),
                ("--d", "var(--absente)"),
                ("--b", "4px"),
            ],
            &CustomProperties::default(),
        );
        // La dernière déclaration d'un nom l'emporte.
        assert_eq!(text(&root, "--a").as_deref(), Some("4px solid"));
        assert_eq!(text(&root, "--c").as_deref(), Some("2px, 3px"));
        assert_eq!(text(&root, "--d"), None);
        // Un descendant hérite des valeurs résolues : redéfinir `--b` ne
        // change pas `--a`.
        let child = resolved(&[("--b", "9px")], &root);
        assert_eq!(text(&child, "--a").as_deref(), Some("4px solid"));
        assert_eq!(text(&child, "--b").as_deref(), Some("9px"));
        // Sans déclaration, la table est partagée.
        assert_eq!(resolved(&[], &root), root);
    }

    #[test]
    fn wide_keywords_are_not_values() {
        let parent = resolved(
            &[
                ("--a", "1px"),
                ("--b", "2px"),
                ("--c", "3px"),
                ("--vide", ""),
            ],
            &CustomProperties::default(),
        );
        let child = resolved(
            &[
                ("--a", "initial"),
                ("--b", "9px"),
                ("--b", "inherit"),
                ("--c", "8px"),
                ("--c", "revert-layer"),
                ("--d", "7px"),
                ("--d", "unset"),
                ("--e", "Revert"),
                // Le mot-clé vaut aussi quand il n'apparaît qu'une fois
                // les `var()` remplacés.
                ("--f", "6px"),
                ("--f", "var(--vide) initial"),
                ("--g", "5px"),
                ("--g", "var(--absente, revert-layer)"),
                ("--h", "initial initial"),
            ],
            &parent,
        );
        assert_eq!(text(&child, "--a"), None);
        assert_eq!(text(&child, "--b").as_deref(), Some("2px"));
        assert_eq!(text(&child, "--c").as_deref(), Some("8px"));
        assert_eq!(text(&child, "--d"), None);
        assert_eq!(text(&child, "--e"), None);
        assert_eq!(text(&child, "--f"), None);
        assert_eq!(text(&child, "--g").as_deref(), Some("5px"));
        assert_eq!(text(&child, "--h").as_deref(), Some("initial initial"));
    }

    #[test]
    fn cycles_and_bombs_are_invalid() {
        let map = resolved(
            &[
                ("--a", "var(--b)"),
                ("--b", "var(--a)"),
                ("--c", "var(--c, 1px)"),
            ],
            &CustomProperties::default(),
        );
        assert!(map.is_empty(), "{map:?}");
        // Chaque niveau double le précédent : la valeur finale est refusée.
        let names: Vec<String> = (0..24).map(|i| format!("--n{i}")).collect();
        let values: Vec<String> = (0..24)
            .map(|i| {
                if i == 0 {
                    "aaaaaaaa".to_owned()
                } else {
                    format!("var(--n{0}) var(--n{0})", i - 1)
                }
            })
            .collect();
        let declarations: Vec<(&str, &str)> = names
            .iter()
            .zip(&values)
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let map = resolved(&declarations, &CustomProperties::default());
        assert!(map.get("--n23").is_none());
        assert!(map.get("--n3").is_some());
    }

    /// Layers give what one table would, whatever is declared, declared
    /// again or removed along a branch of the tree, and compare alike.
    #[test]
    fn layers_hold_what_a_single_table_would() {
        let mut state = 11usize;
        let mut draw = |bound: usize| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (state >> 8) % bound
        };
        // In the second half, `--n0` to `--n4` are registered and not
        // inherited, `--n5` to `--n9` registered and inherited.
        let rules: Vec<Registration> = (0..10)
            .filter_map(|n| {
                let (inherits, initial) = if n < 5 { (false, "i") } else { (true, "j") };
                parse_registration(
                    &tokens(&format!("--n{n}")),
                    &tokens(&format!(
                        "syntax: '*'; inherits: {inherits}; initial-value: {initial}"
                    )),
                    Vec::new(),
                )
            })
            .collect();
        let window = Viewport {
            width: 800.0,
            height: 600.0,
        };
        for round in 0..120 {
            let registered = round >= 60;
            let registry = Registry::new(rules.iter().filter(|_| registered), window);
            let root = CustomProperties::registered(registry);
            let initial = |n: usize| match n {
                0..5 if registered => Some("i".to_owned()),
                5..10 if registered => Some("j".to_owned()),
                _ => None,
            };
            let mut branch = vec![(root, HashMap::new())];
            for _ in 0..25 {
                let (parent, model) = branch[draw(branch.len())].clone();
                let mut model: HashMap<String, String> = model;
                let count = [1, 2, 3, 12][draw(4)];
                let declared: Vec<(String, String)> = (0..count)
                    .map(|_| {
                        let value = match draw(5) {
                            0 => "initial".to_owned(),
                            1 => "inherit".to_owned(),
                            n => format!("{n}px"),
                        };
                        (format!("--n{}", draw(20)), value)
                    })
                    .collect();
                let list: Vec<(&str, &str)> = declared
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
                    .collect();
                let before = model.clone();
                if registered {
                    model.retain(|name, _| !(0..5).any(|n| *name == format!("--n{n}")));
                }
                for (name, value) in &declared {
                    match value.as_str() {
                        "initial" => {
                            model.remove(name);
                        }
                        "inherit" => {
                            match before.get(name) {
                                Some(value) => model.insert(name.clone(), value.clone()),
                                None => model.remove(name),
                            };
                        }
                        _ => {
                            model.insert(name.clone(), value.clone());
                        }
                    }
                }
                let child = resolved(&list, &parent);
                assert!(child.inherited.layers().count() <= 6);
                for n in 0..20 {
                    let name = format!("--n{n}");
                    assert_eq!(
                        text(&child, &name),
                        model.get(&name).cloned().or(initial(n))
                    );
                }
                if !registered {
                    assert_eq!(child.inherited.len(), model.len());
                }
                for (other, held) in &branch {
                    if registered {
                        // A value set to the initial one differs from none.
                        assert!(child != *other || model == *held);
                        continue;
                    }
                    assert_eq!(child == *other, model == *held);
                    assert_eq!(*other == child, model == *held);
                }
                branch.push((child, model));
            }
        }
    }

    #[test]
    fn registered_properties_have_a_type_and_an_initial_value() {
        let rule =
            |name: &str, body: &str| parse_registration(&tokens(name), &tokens(body), Vec::new());
        assert!(rule("--a", "syntax: '<length>'; inherits: true").is_none());
        assert!(
            rule(
                "--a",
                "syntax: '<length>'; inherits: true; initial-value: red"
            )
            .is_none()
        );
        assert!(rule("--a", "syntax: '*'; initial-value: red").is_none());
        assert!(
            rule(
                "--a",
                "syntax: '<length>'; inherits: true; initial-value: 1em"
            )
            .is_none()
        );
        assert!(rule("a", "syntax: '*'; inherits: true").is_none());
        let rules = [
            rule(
                "--own",
                "syntax: '<length>'; inherits: false; initial-value: 1px",
            ),
            rule(
                "--passed",
                "syntax: '<color># | none'; inherits: true; initial-value: none",
            ),
            rule("--any", "syntax: '*'; inherits: false"),
            rule("--all", "syntax: '*'; inherits: true; initial-value: a"),
        ];
        let window = Viewport {
            width: 800.0,
            height: 600.0,
        };
        let registry = Registry::new(rules.iter().flatten(), window);
        let none = CustomProperties::registered(registry);
        assert_eq!(text(&none, "--own").as_deref(), Some("1px"));
        assert_eq!(text(&none, "--any"), None);
        let parent = resolved(
            &[
                ("--own", "calc(2px * 2)"),
                ("--passed", "red, rgb(1 2 3)"),
                ("--any", "x"),
                ("--sum", "var(--own) var(--any)"),
            ],
            &none,
        );
        assert_eq!(
            text(&parent, "--passed").as_deref(),
            Some("red, rgb(1 2 3)")
        );
        assert_eq!(text(&parent, "--sum").as_deref(), Some("calc(2px * 2) x"));
        let child = resolved(&[("--passed", "12px"), ("--sum", "var(--own)")], &parent);
        assert_eq!(text(&child, "--passed"), text(&parent, "--passed"));
        assert_eq!(text(&child, "--sum").as_deref(), Some("1px"));
        assert_eq!(text(&child, "--any"), None);
        let asks = resolved(&[("--own", "inherit"), ("--passed", "initial")], &parent);
        assert_eq!(text(&asks, "--own"), text(&parent, "--own"));
        assert_eq!(text(&asks, "--passed").as_deref(), Some("none"));
        // A reference to nothing: no value for `*`, not even the initial one.
        let wrong = resolved(
            &[
                ("--own", "var(--no)"),
                ("--any", "var(--no)"),
                ("--all", "var(--no)"),
                ("--sum", "var(--any, x) var(--all, y) var(--own, z)"),
            ],
            &parent,
        );
        assert_eq!(text(&wrong, "--sum").as_deref(), Some("x y 1px"));
        assert_eq!(text(&parent, "--all").as_deref(), Some("a"));
        for lost in [&wrong, &resolved(&[("--x", "1")], &wrong)] {
            assert_eq!(text(lost, "--all"), None);
        }
        let back = resolved(&[("--all", "initial")], &wrong);
        assert_eq!(text(&back, "--all").as_deref(), Some("a"));
    }

    #[test]
    fn substitution_keeps_the_surrounding_tokens() {
        let map = resolved(&[("--c", "0, 128, 255")], &CustomProperties::default());
        let mut out = Vec::new();
        let source = tokenize("1px solid rgb(var(--c)) var(--x, var(--y, red))");
        assert!(substitute(
            &source,
            &mut |name| map.get(name).cloned(),
            0,
            &mut out
        ));
        assert_eq!(serialize(&out), "1px solid rgb(0, 128, 255) red");
        let mut out = Vec::new();
        assert!(!substitute(
            &tokenize("var(--x)"),
            &mut |name| map.get(name).cloned(),
            0,
            &mut out
        ));
        assert!(has_var(&source) && !has_var(&tokenize("red")));
    }
}
