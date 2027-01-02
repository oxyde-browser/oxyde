//! Tokens and preprocessor (GLSL ES 3.00 §3.4).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Result, error};

/// Longest token list that macros may expand to.
const MAX_TOKENS: usize = 1 << 20;
/// Deepest nesting of `#if`, and of parentheses in its expression.
const MAX_NESTING: usize = 64;
/// Longest name (GLSL ES 3.00 §3.8).
const MAX_NAME: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Ident(Arc<str>),
    Int(i32),
    Uint(u32),
    Float(f32),
    Punct(&'static str),
    Eof,
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub(crate) tok: Tok,
    pub(crate) line: u32,
}

/// Longest first.
const PUNCTUATION: [&str; 46] = [
    "<<=", ">>=", "++", "--", "<=", ">=", "==", "!=", "&&", "||", "^^", "<<", ">>", "+=", "-=",
    "*=", "/=", "%=", "&=", "|=", "^=", "(", ")", "[", "]", "{", "}", ".", ",", ";", ":", "?", "+",
    "-", "*", "/", "%", "<", ">", "=", "!", "&", "|", "^", "~", "#",
];

/// Replaces comments by spaces and keeps line numbers.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                out.push(' ');
                let mut star = false;
                for c in chars.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                    if c == '\n' {
                        out.push('\n');
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Number at the start of `text`, and its length.
fn lex_number(text: &str, line: u32) -> Result<(Tok, usize)> {
    let bytes = text.as_bytes();
    let hexadecimal = bytes.len() > 1 && bytes[0] == b'0' && matches!(bytes[1], b'x' | b'X');
    let digits = |from: usize, ok: fn(&u8) -> bool| {
        from + bytes[from..].iter().take_while(|b| ok(b)).count()
    };
    let suffix = |at: usize| matches!(bytes.get(at), Some(b'u' | b'U'));
    let integer = |value: Option<u32>, end: usize| match value {
        Some(value) if suffix(end) => Ok((Tok::Uint(value), end + 1)),
        Some(value) => Ok((Tok::Int(value.cast_signed()), end)),
        None => error(line, "integer constant overflow"),
    };
    if hexadecimal {
        let end = digits(2, u8::is_ascii_hexdigit);
        return integer(u32::from_str_radix(&text[2..end], 16).ok(), end);
    }
    let mut end = digits(0, u8::is_ascii_digit);
    let mut float = false;
    if bytes.get(end) == Some(&b'.') {
        float = true;
        end = digits(end + 1, u8::is_ascii_digit);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let after = digits(end + 1 + sign, u8::is_ascii_digit);
        if after > end + 1 + sign {
            float = true;
            end = after;
        }
    }
    if float {
        let value = text[..end].parse::<f32>().unwrap_or(0.0);
        let suffix = usize::from(matches!(bytes.get(end), Some(b'f' | b'F')));
        return Ok((Tok::Float(value), end + suffix));
    }
    if matches!(bytes.get(end), Some(b'f' | b'F')) {
        return error(line, "invalid number");
    }
    let octal = end > 1 && bytes[0] == b'0';
    integer(
        u32::from_str_radix(&text[..end], if octal { 8 } else { 10 }).ok(),
        end,
    )
}

fn lex_line(text: &str, line: u32, out: &mut Vec<Token>) -> Result<()> {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else {
            return Ok(());
        };
        let second_digit = rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        let (tok, length) = if first.is_ascii_alphabetic() || first == '_' {
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            if end > MAX_NAME {
                return error(line, "identifier too long");
            }
            (Tok::Ident(rest[..end].into()), end)
        } else if first.is_ascii_digit() || (first == '.' && second_digit) {
            lex_number(rest, line)?
        } else if let Some(p) = PUNCTUATION.iter().find(|p| rest.starts_with(**p)) {
            (Tok::Punct(p), p.len())
        } else {
            return error(line, format!("unexpected character '{first}'"));
        };
        if out.len() >= MAX_TOKENS {
            return error(line, "shader too long");
        }
        out.push(Token { tok, line });
        rest = &rest[length..];
    }
}

struct Macro {
    /// Parameters of a macro that takes some.
    params: Option<Vec<Arc<str>>>,
    body: Vec<Tok>,
}

struct Preprocessor {
    macros: HashMap<Arc<str>, Macro>,
    produced: usize,
}

impl Preprocessor {
    /// Expands the macros of `tokens`; `hidden` are those being expanded.
    fn expand(
        &mut self,
        tokens: &[Token],
        hidden: &mut HashSet<Arc<str>>,
        out: &mut Vec<Token>,
    ) -> Result<()> {
        let mut i = 0;
        while let Some(token) = tokens.get(i) {
            i += 1;
            self.produced += 1;
            if self.produced > MAX_TOKENS {
                return error(token.line, "macro expansion too long");
            }
            let Tok::Ident(name) = &token.tok else {
                out.push(token.clone());
                continue;
            };
            if &**name == "__LINE__" {
                out.push(Token {
                    tok: Tok::Int(token.line.cast_signed()),
                    line: token.line,
                });
                continue;
            }
            let Some(definition) = self.macros.get(name).filter(|_| !hidden.contains(name)) else {
                out.push(token.clone());
                continue;
            };
            let at_line = |tok: &Tok| Token {
                tok: tok.clone(),
                line: token.line,
            };
            let body: Vec<Token> = match &definition.params {
                None => definition.body.iter().map(at_line).collect(),
                Some(params) => {
                    if tokens.get(i).map(|t| &t.tok) != Some(&Tok::Punct("(")) {
                        out.push(token.clone());
                        continue;
                    }
                    i += 1;
                    let mut arguments: Vec<Vec<Token>> = vec![Vec::new()];
                    let mut depth = 0;
                    loop {
                        let Some(t) = tokens.get(i) else {
                            return error(token.line, format!("unterminated call of '{name}'"));
                        };
                        i += 1;
                        match t.tok {
                            Tok::Punct(")") if depth == 0 => break,
                            Tok::Punct(",") if depth == 0 => {
                                arguments.push(Vec::new());
                                continue;
                            }
                            Tok::Punct("(") => depth += 1,
                            Tok::Punct(")") => depth -= 1,
                            _ => {}
                        }
                        if let Some(last) = arguments.last_mut() {
                            last.push(t.clone());
                        }
                    }
                    if params.is_empty() && arguments.len() == 1 && arguments[0].is_empty() {
                        arguments.clear();
                    }
                    if arguments.len() != params.len() {
                        return error(token.line, format!("wrong arguments of macro '{name}'"));
                    }
                    let params = params.clone();
                    let body = definition.body.clone();
                    let mut expanded = Vec::with_capacity(arguments.len());
                    for argument in &arguments {
                        let mut tokens = Vec::new();
                        self.expand(argument, hidden, &mut tokens)?;
                        expanded.push(tokens);
                    }
                    let mut replaced = Vec::new();
                    for tok in &body {
                        let position = match tok {
                            Tok::Ident(n) => params.iter().position(|p| p == n),
                            _ => None,
                        };
                        match position {
                            Some(p) => replaced.extend(expanded[p].iter().cloned()),
                            None => replaced.push(at_line(tok)),
                        }
                        if replaced.len() > MAX_TOKENS {
                            return error(token.line, "macro expansion too long");
                        }
                    }
                    replaced
                }
            };
            if hidden.len() > MAX_NESTING {
                return error(token.line, "macros nested too deeply");
            }
            hidden.insert(name.clone());
            self.expand(&body, hidden, out)?;
            hidden.remove(name);
        }
        Ok(())
    }

    /// Value of the expression of a `#if`.
    fn condition(&mut self, tokens: &[Token], line: u32) -> Result<bool> {
        let mut replaced = Vec::new();
        let mut i = 0;
        // `defined` is read before macros are expanded.
        while let Some(token) = tokens.get(i) {
            i += 1;
            if !matches!(&token.tok, Tok::Ident(n) if &**n == "defined") {
                replaced.push(token.clone());
                continue;
            }
            let name = match (
                tokens.get(i).map(|t| &t.tok),
                tokens.get(i + 1).map(|t| &t.tok),
                tokens.get(i + 2).map(|t| &t.tok),
            ) {
                (Some(Tok::Ident(name)), ..) => {
                    i += 1;
                    name
                }
                (Some(Tok::Punct("(")), Some(Tok::Ident(name)), Some(Tok::Punct(")"))) => {
                    i += 3;
                    name
                }
                _ => return error(line, "'defined' expects a name"),
            };
            replaced.push(Token {
                tok: Tok::Int(i32::from(self.macros.contains_key(name))),
                line,
            });
        }
        let mut expanded = Vec::new();
        self.expand(&replaced, &mut HashSet::new(), &mut expanded)?;
        let mut reader = Condition {
            tokens: &expanded,
            at: 0,
            line,
        };
        let value = reader.binary(0, 0)?;
        if reader.at != expanded.len() {
            return error(line, "unexpected token in #if");
        }
        Ok(value != 0)
    }
}

struct Condition<'a> {
    tokens: &'a [Token],
    at: usize,
    line: u32,
}

impl Condition<'_> {
    fn unary(&mut self, depth: usize) -> Result<i64> {
        if depth > MAX_NESTING {
            return error(self.line, "#if nested too deeply");
        }
        let token = self.tokens.get(self.at).map(|t| t.tok.clone());
        self.at += 1;
        match token {
            Some(Tok::Int(n)) => Ok(i64::from(n)),
            Some(Tok::Uint(n)) => Ok(i64::from(n)),
            Some(Tok::Punct("!")) => Ok(i64::from(self.unary(depth + 1)? == 0)),
            Some(Tok::Punct("-")) => Ok(self.unary(depth + 1)?.wrapping_neg()),
            Some(Tok::Punct("+")) => self.unary(depth + 1),
            Some(Tok::Punct("~")) => Ok(!self.unary(depth + 1)?),
            Some(Tok::Punct("(")) => {
                let value = self.binary(0, depth + 1)?;
                self.at += 1;
                match self.tokens.get(self.at - 1).map(|t| &t.tok) {
                    Some(Tok::Punct(")")) => Ok(value),
                    _ => error(self.line, "')' expected in #if"),
                }
            }
            // An undefined name is an error in GLSL; drivers take it as 0.
            Some(Tok::Ident(_)) => Ok(0),
            _ => error(self.line, "expression expected in #if"),
        }
    }

    fn binary(&mut self, level: u8, depth: usize) -> Result<i64> {
        let mut left = self.unary(depth)?;
        loop {
            let Some(Tok::Punct(operator)) = self.tokens.get(self.at).map(|t| &t.tok) else {
                return Ok(left);
            };
            let priority = match *operator {
                "||" => 1,
                "&&" => 2,
                "|" => 3,
                "^" => 4,
                "&" => 5,
                "==" | "!=" => 6,
                "<" | ">" | "<=" | ">=" => 7,
                "<<" | ">>" => 8,
                "+" | "-" => 9,
                "*" | "/" | "%" => 10,
                _ => return Ok(left),
            };
            if priority <= level {
                return Ok(left);
            }
            self.at += 1;
            if depth > MAX_NESTING {
                return error(self.line, "#if nested too deeply");
            }
            let right = self.binary(priority, depth + 1)?;
            let shift = u32::try_from(right.clamp(0, 63)).unwrap_or(0);
            left = match *operator {
                "||" => i64::from(left != 0 || right != 0),
                "&&" => i64::from(left != 0 && right != 0),
                "|" => left | right,
                "^" => left ^ right,
                "&" => left & right,
                "==" => i64::from(left == right),
                "!=" => i64::from(left != right),
                "<" => i64::from(left < right),
                ">" => i64::from(left > right),
                "<=" => i64::from(left <= right),
                ">=" => i64::from(left >= right),
                "<<" => left.wrapping_shl(shift),
                ">>" => left.wrapping_shr(shift),
                "+" => left.wrapping_add(right),
                "-" => left.wrapping_sub(right),
                "*" => left.wrapping_mul(right),
                "/" | "%" if right == 0 => return error(self.line, "division by zero in #if"),
                "/" => left.wrapping_div(right),
                _ => left.wrapping_rem(right),
            };
        }
    }
}

/// State of a `#if` … `#endif`.
struct Branch {
    /// The lines of the current branch are kept.
    active: bool,
    /// A branch has already been kept, or the whole block is skipped.
    done: bool,
    seen_else: bool,
}

/// Extensions a shader may enable.
const EXTENSIONS: [&str; 5] = [
    "GL_OES_standard_derivatives",
    "GL_EXT_frag_depth",
    "GL_EXT_shader_texture_lod",
    "GL_EXT_draw_buffers",
    "GL_EXT_color_buffer_float",
];

/// Tokens of `source` after preprocessing, and the version of the language
/// (100 or 300).
pub(crate) fn preprocess(source: &str, version_2: bool) -> Result<(Vec<Token>, u32)> {
    let text = strip_comments(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let text = text.replace("\\\n", " ");
    let mut version = 100;
    if let Some(line) = text.trim_start().lines().next()
        && let Some(rest) = line.trim_start().strip_prefix('#')
        && let Some(rest) = rest.trim_start().strip_prefix("version")
    {
        version = match rest.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["100"] => 100,
            ["300", "es"] if version_2 => 300,
            _ => return error(1, "version not supported"),
        };
    }
    let mut pp = Preprocessor {
        macros: HashMap::new(),
        produced: 0,
    };
    let mut define = |name: &str, value: i32| {
        pp.macros.insert(
            name.into(),
            Macro {
                params: None,
                body: vec![Tok::Int(value)],
            },
        );
    };
    define("GL_ES", 1);
    define("__VERSION__", version);
    define("__FILE__", 0);
    define("GL_FRAGMENT_PRECISION_HIGH", 1);
    if version == 100 {
        for name in EXTENSIONS {
            define(name, 1);
        }
    }

    let mut out = Vec::new();
    // Lines waiting for the expansion of their macros: a call may span lines.
    let mut pending = Vec::new();
    let mut branches: Vec<Branch> = Vec::new();
    for (index, text) in text.lines().enumerate() {
        let line = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let active = branches.iter().all(|b| b.active);
        let Some(directive) = text.trim_start().strip_prefix('#') else {
            if active {
                lex_line(text, line, &mut pending)?;
            }
            continue;
        };
        pp.expand(&std::mem::take(&mut pending), &mut HashSet::new(), &mut out)?;
        let directive = directive.trim();
        let end = directive
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(directive.len());
        let (name, rest) = directive.split_at(end);
        let mut tokens = Vec::new();
        let single = |tokens: &[Token]| match tokens {
            [
                Token {
                    tok: Tok::Ident(n), ..
                },
                ..,
            ] => Ok(n.clone()),
            _ => error(line, format!("#{name} expects a name")),
        };
        match name {
            "ifdef" | "ifndef" | "if" => {
                if branches.len() >= MAX_NESTING {
                    return error(line, "#if nested too deeply");
                }
                let value = if !active {
                    false
                } else {
                    lex_line(rest, line, &mut tokens)?;
                    match name {
                        "if" => pp.condition(&tokens, line)?,
                        _ => pp.macros.contains_key(&single(&tokens)?) == (name == "ifdef"),
                    }
                };
                branches.push(Branch {
                    active: value,
                    done: value || !active,
                    seen_else: false,
                });
            }
            "elif" | "else" => {
                let Some(mut branch) = branches.pop() else {
                    return error(line, format!("#{name} without #if"));
                };
                if branch.seen_else {
                    return error(line, format!("#{name} after #else"));
                }
                branch.seen_else = name == "else";
                branch.active = !branch.done
                    && (name == "else" || {
                        lex_line(rest, line, &mut tokens)?;
                        pp.condition(&tokens, line)?
                    });
                branch.done |= branch.active;
                branches.push(branch);
            }
            "endif" => {
                if branches.pop().is_none() {
                    return error(line, "#endif without #if");
                }
            }
            _ if !active => {}
            "define" => {
                lex_line(rest, line, &mut tokens)?;
                let name = single(&tokens)?;
                if name.starts_with("GL_")
                    || name.starts_with("__") && pp.macros.contains_key(&name)
                {
                    return error(line, format!("'{name}' is reserved"));
                }
                // `NAME(` without a space takes parameters.
                let call = rest.trim_start()[name.len()..].starts_with('(');
                let (params, body) = if call {
                    let Some(close) = tokens.iter().position(|t| t.tok == Tok::Punct(")")) else {
                        return error(line, "')' expected in #define");
                    };
                    let mut params = Vec::new();
                    for (i, token) in tokens[2..close].iter().enumerate() {
                        match &token.tok {
                            Tok::Ident(p) if i % 2 == 0 => params.push(p.clone()),
                            Tok::Punct(",") if i % 2 == 1 => {}
                            _ => return error(line, "invalid parameters of #define"),
                        }
                    }
                    (Some(params), &tokens[close + 1..])
                } else {
                    (None, &tokens[1..])
                };
                let body = body.iter().map(|t| t.tok.clone()).collect();
                pp.macros.insert(name, Macro { params, body });
            }
            "undef" => {
                lex_line(rest, line, &mut tokens)?;
                let name = single(&tokens)?;
                pp.macros.remove(&name);
            }
            "error" => return error(line, format!("#error {}", rest.trim())),
            "extension" => {
                let mut parts = rest.split(':').map(str::trim);
                let (name, behavior) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                if behavior == "require" && !(version == 100 && EXTENSIONS.contains(&name)) {
                    return error(line, format!("extension '{name}' is not supported"));
                }
            }
            "version" | "pragma" | "line" | "" => {}
            _ => return error(line, format!("unknown directive #{name}")),
        }
    }
    if !branches.is_empty() {
        return error(
            u32::try_from(text.lines().count()).unwrap_or(0),
            "#endif expected",
        );
    }
    pp.expand(&pending, &mut HashSet::new(), &mut out)?;
    let line = out.last().map_or(1, |t| t.line);
    out.push(Token {
        tok: Tok::Eof,
        line,
    });
    Ok((out, version.cast_unsigned()))
}
