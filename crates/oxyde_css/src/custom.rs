//! Propriétés personnalisées (`--nom`) et `var()` (CSS Custom Properties
//! for Cascading Variables 1).
//!
//! Une propriété personnalisée garde la suite de jetons de sa valeur. Elle
//! est résolue (ses propres `var()` remplacés) sur l'élément qui la
//! déclare, puis héritée telle quelle. Une déclaration ordinaire qui
//! contient `var()` attend la cascade : ses jetons sont substitués, puis
//! analysés comme si la valeur avait été écrite ainsi.
//!
//! LIMITES CONNUES : pas de `@property` (ni type, ni valeur initiale, ni
//! héritage désactivé) ; une déclaration invalide après substitution est
//! ignorée, au lieu de valoir `unset` ; pas de `var()` dans les
//! `@keyframes` ni dans les requêtes `@media` ; `env()` n'est pas lu.

use std::collections::HashMap;
use std::sync::Arc;

use crate::syntax::{Token, matching_close, split_top_level, trim};

/// Valeur d'une propriété personnalisée : ses jetons, `var()` résolus.
pub type Tokens = Arc<[Token]>;

/// Profondeur maximale des replis (`var(--a, var(--b, …))`) et des
/// références entre propriétés.
const MAX_DEPTH: usize = 32;
/// Nombre maximal de jetons d'une valeur après substitution : des
/// références en cascade peuvent la faire grossir sans fin.
const MAX_TOKENS: usize = 65_536;

/// Propriétés personnalisées d'un élément, héritage compris. Partagé entre
/// un élément et ses descendants tant qu'aucun n'en déclare.
#[derive(Clone, Debug, Default)]
pub struct CustomProperties(Arc<HashMap<Arc<str>, Tokens>>);

impl PartialEq for CustomProperties {
    fn eq(&self, other: &Self) -> bool {
        // Le plus souvent, la même table partagée : pas besoin de la lire.
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl CustomProperties {
    /// Valeur de la propriété `name` (avec ses deux tirets).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Tokens> {
        self.0.get(name)
    }

    /// Vrai si aucune propriété n'est définie.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Noms des propriétés définies, sans ordre.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(|name| &**name)
    }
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

/// Résout les propriétés personnalisées qu'un élément déclare.
struct Resolver<'a> {
    /// Déclarations de l'élément : la dernière de chaque nom l'emporte.
    own: HashMap<&'a str, &'a Tokens>,
    inherited: &'a CustomProperties,
    /// Valeurs déjà résolues ; `None` : invalide (cycle, référence vide).
    done: HashMap<Arc<str>, Option<Tokens>>,
    /// Noms en cours de résolution, pour reconnaître un cycle.
    stack: Vec<Arc<str>>,
    /// Noms pris dans un cycle : invalides, même avec un repli.
    cyclic: std::collections::HashSet<Arc<str>>,
}

impl Resolver<'_> {
    fn value(&mut self, name: &str) -> Option<Tokens> {
        if let Some(done) = self.done.get(name) {
            return done.clone();
        }
        let Some(raw) = self.own.get(name).map(|tokens| Arc::clone(tokens)) else {
            return self.inherited.get(name).cloned();
        };
        if let Some(start) = self.stack.iter().position(|open| &**open == name) {
            // Tout ce qui est ouvert depuis ce nom fait partie du cycle.
            self.cyclic.extend(self.stack[start..].iter().cloned());
            return None;
        }
        if self.stack.len() > MAX_DEPTH {
            return None;
        }
        let result = if has_var(&raw) {
            self.stack.push(Arc::from(name));
            let mut out = Vec::new();
            let valid = substitute(&raw, &mut |other| self.value(other), 0, &mut out);
            self.stack.pop();
            (valid && !self.cyclic.contains(name)).then(|| Tokens::from(out))
        } else {
            Some(raw)
        };
        self.done.insert(Arc::from(name), result.clone());
        result
    }
}

/// Propriétés personnalisées d'un élément : celles dont il hérite
/// (`inherited`), plus celles qu'il déclare (`own`, dans l'ordre de la
/// cascade), leurs `var()` résolus. Une propriété invalide (cycle,
/// référence sans valeur ni repli) n'est pas définie.
#[must_use]
pub(crate) fn resolve(
    own: &[(&Arc<str>, &Tokens)],
    inherited: &CustomProperties,
) -> CustomProperties {
    if own.is_empty() {
        return inherited.clone();
    }
    let mut resolver = Resolver {
        own: own
            .iter()
            .map(|(name, tokens)| (&***name, *tokens))
            .collect(),
        inherited,
        done: HashMap::new(),
        stack: Vec::new(),
        cyclic: std::collections::HashSet::new(),
    };
    let mut map = HashMap::clone(&inherited.0);
    for (name, _) in own {
        match resolver.value(name) {
            Some(value) => {
                map.insert(Arc::clone(name), value);
            }
            None => {
                map.remove(&***name);
            }
        }
    }
    CustomProperties(Arc::new(map))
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
            Token::Delim(c) => write!(out, "{c}"),
            // Un `calc()` déjà évalué n'a plus son texte : rien à écrire.
            Token::Calc(_) => Ok(()),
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
        let refs: Vec<(&Arc<str>, &Tokens)> = owned.iter().map(|(n, t)| (n, t)).collect();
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
