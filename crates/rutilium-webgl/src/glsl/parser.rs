//! Syntax (GLSL ES 3.00 §9), as a recursive descent.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::ast::{
    Binary, Block, Case, Declaration, Expr, ExprKind, Function, Item, Name, Qualifiers, Stmt,
    Storage, StructDecl, TypeKind, TypeName, Unary, Unit,
};
use super::pp::{Tok, Token};
use super::types::Type;
use super::{Result, error};

/// Deepest tree, for expressions and for statements.
const MAX_DEPTH: u16 = 200;
const MAX_STATEMENT_DEPTH: u32 = 64;

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    version: u32,
    structs: HashSet<Name>,
    next_struct: usize,
    statement_depth: u32,
    expression_depth: u16,
    assigned: HashSet<Name>,
    /// Variables given to functions: callee, rank, variable.
    passed: Vec<(Name, usize, Name)>,
    /// Ranks of the output parameters of each function.
    outputs: HashMap<Name, HashSet<usize>>,
}

const QUALIFIERS: [&str; 16] = [
    "const",
    "attribute",
    "varying",
    "uniform",
    "in",
    "out",
    "inout",
    "flat",
    "smooth",
    "centroid",
    "invariant",
    "layout",
    "highp",
    "mediump",
    "lowp",
    "precision",
];

/// Variable at the root of `a.b[c]`.
fn root_name(expr: &Expr) -> Option<&Name> {
    match &expr.kind {
        ExprKind::Name(name) => Some(name),
        ExprKind::Index(of, _) | ExprKind::Field(of, _) => root_name(of),
        _ => None,
    }
}

pub(crate) fn parse(tokens: Vec<Token>, version: u32) -> Result<Unit> {
    let mut p = Parser {
        tokens,
        at: 0,
        version,
        structs: HashSet::new(),
        next_struct: 0,
        statement_depth: 0,
        expression_depth: 0,
        assigned: HashSet::new(),
        passed: Vec::new(),
        outputs: HashMap::new(),
    };
    p.outputs.insert("modf".into(), HashSet::from([1]));
    let mut items = Vec::new();
    while p.peek() != &Tok::Eof {
        if p.eat(";") {
            continue;
        }
        items.push(p.item()?);
    }
    for (callee, rank, name) in std::mem::take(&mut p.passed) {
        if p.outputs.get(&callee).is_some_and(|o| o.contains(&rank)) {
            p.assigned.insert(name);
        }
    }
    Ok(Unit {
        items,
        assigned: p.assigned,
    })
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.peek_at(0)
    }

    fn peek_at(&self, ahead: usize) -> &Tok {
        // The list always ends with `Eof`.
        &self.tokens[(self.at + ahead).min(self.tokens.len() - 1)].tok
    }

    fn line(&self) -> u32 {
        self.tokens[self.at.min(self.tokens.len() - 1)].line
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Tok::Punct(q) if *q == p)
    }

    fn eat(&mut self, p: &str) -> bool {
        let found = self.is(p);
        self.at += usize::from(found);
        found
    }

    fn unexpected<T>(&self, expected: &str) -> Result<T> {
        let found = match self.peek() {
            Tok::Ident(n) => n.to_string(),
            Tok::Int(n) => n.to_string(),
            Tok::Uint(n) => format!("{n}u"),
            Tok::Float(n) => n.to_string(),
            Tok::Punct(p) => (*p).to_owned(),
            Tok::Eof => "end of shader".to_owned(),
        };
        error(
            self.line(),
            format!("'{found}' : syntax error, {expected} expected"),
        )
    }

    fn expect(&mut self, p: &str) -> Result<()> {
        if self.eat(p) {
            Ok(())
        } else {
            self.unexpected(&format!("'{p}'"))
        }
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(n) if &**n == word)
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        self.at += usize::from(found);
        found
    }

    fn name(&mut self) -> Result<Name> {
        match self.peek() {
            Tok::Ident(n)
                if !QUALIFIERS.contains(&&**n) && Type::from_keyword(n, self.version).is_none() =>
            {
                let n = n.clone();
                self.at += 1;
                Ok(n)
            }
            _ => self.unexpected("a name"),
        }
    }

    // ---- Declarations -------------------------------------------------------------

    fn layout(&mut self, out: &mut Qualifiers) -> Result<()> {
        self.expect("(")?;
        loop {
            let name = self.name()?;
            let value = if self.eat("=") {
                match self.peek().clone() {
                    Tok::Int(n) => {
                        self.at += 1;
                        u32::try_from(n).ok()
                    }
                    Tok::Uint(n) => {
                        self.at += 1;
                        Some(n)
                    }
                    _ => return self.unexpected("a number"),
                }
            } else {
                None
            };
            match &*name {
                "location" => out.location = value,
                "row_major" => out.row_major = Some(true),
                "column_major" => out.row_major = Some(false),
                "std140" | "shared" | "packed" => {}
                _ => return error(self.line(), format!("unknown layout '{name}'")),
            }
            if !self.eat(",") {
                return self.expect(")");
            }
        }
    }

    fn qualifiers(&mut self) -> Result<Qualifiers> {
        let mut out = Qualifiers::default();
        while let Tok::Ident(word) = self.peek().clone() {
            let storage = match &*word {
                "const" => {
                    out.constant = true;
                    self.at += 1;
                    continue;
                }
                "attribute" | "in" => Storage::In,
                "varying" => Storage::Varying,
                "uniform" => Storage::Uniform,
                "out" => Storage::Out,
                "inout" => Storage::InOut,
                "flat" => {
                    out.flat = true;
                    self.at += 1;
                    continue;
                }
                "smooth" | "centroid" | "invariant" | "highp" | "mediump" | "lowp" => {
                    self.at += 1;
                    continue;
                }
                "layout" => {
                    self.at += 1;
                    self.layout(&mut out)?;
                    continue;
                }
                _ => break,
            };
            if out.storage != Storage::None {
                return error(self.line(), "two storage qualifiers");
            }
            out.storage = storage;
            self.at += 1;
        }
        if out.constant && out.storage == Storage::None {
            out.storage = Storage::Const;
        }
        Ok(out)
    }

    fn arrays(&mut self) -> Result<Vec<Option<Arc<Expr>>>> {
        let mut out = Vec::new();
        while self.eat("[") {
            if self.eat("]") {
                out.push(None);
            } else {
                let size = self.ternary()?;
                self.expect("]")?;
                out.push(Some(Arc::new(size)));
            }
            if out.len() > 4 {
                return error(self.line(), "too many array dimensions");
            }
        }
        Ok(out)
    }

    fn type_name(&mut self) -> Result<TypeName> {
        let Tok::Ident(word) = self.peek().clone() else {
            return self.unexpected("a type");
        };
        let kind = if &*word == "struct" {
            self.at += 1;
            TypeKind::Struct(Arc::new(self.structure()?))
        } else if let Some(ty) = Type::from_keyword(&word, self.version) {
            self.at += 1;
            TypeKind::Known(ty)
        } else if self.structs.contains(&word) {
            self.at += 1;
            TypeKind::Named(word)
        } else {
            return self.unexpected("a type");
        };
        let arrays = self.arrays()?;
        Ok(TypeName { kind, arrays })
    }

    fn structure(&mut self) -> Result<StructDecl> {
        self.statement_depth += 1;
        if self.statement_depth > MAX_STATEMENT_DEPTH {
            return error(self.line(), "structures nested too deeply");
        }
        let name = if self.is("{") {
            None
        } else {
            Some(self.name()?)
        };
        self.expect("{")?;
        let fields = self.fields()?;
        if let Some(name) = &name {
            self.structs.insert(name.clone());
        }
        self.next_struct += 1;
        self.statement_depth -= 1;
        Ok(StructDecl {
            name,
            fields,
            id: self.next_struct,
        })
    }

    /// Members up to the closing brace.
    fn fields(&mut self) -> Result<Vec<Declaration>> {
        let mut fields = Vec::new();
        while !self.eat("}") {
            let qualifiers = self.qualifiers()?;
            let ty = self.type_name()?;
            loop {
                let line = self.line();
                let name = self.name()?;
                let ty = self.with_arrays(&ty)?;
                fields.push(Declaration {
                    qualifiers,
                    ty,
                    name,
                    init: None,
                    line,
                });
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(";")?;
        }
        if fields.is_empty() {
            return error(self.line(), "a structure needs a member");
        }
        Ok(fields)
    }

    /// `ty` completed by the sizes written after the name of the variable.
    fn with_arrays(&mut self, ty: &TypeName) -> Result<TypeName> {
        let mut arrays = self.arrays()?;
        arrays.extend(ty.arrays.iter().cloned());
        Ok(TypeName {
            kind: ty.kind.clone(),
            arrays,
        })
    }

    /// `precision highp float;`
    fn precision(&mut self) -> Result<bool> {
        if !self.eat_word("precision") {
            return Ok(false);
        }
        if !["highp", "mediump", "lowp"]
            .iter()
            .any(|p| self.eat_word(p))
        {
            return self.unexpected("a precision");
        }
        match self.type_name()?.kind {
            TypeKind::Known(super::types::FLOAT | super::types::INT | Type::Sampler(_)) => {}
            _ => return error(self.line(), "this type has no default precision"),
        }
        self.expect(";")?;
        Ok(true)
    }

    fn item(&mut self) -> Result<Item> {
        if self.precision()? {
            return Ok(Item::Nothing);
        }
        let line = self.line();
        let qualifiers = self.qualifiers()?;
        // `invariant gl_Position;` and `layout(std140) uniform;`
        if self.eat(";") {
            return Ok(Item::Nothing);
        }
        if let Tok::Ident(word) = self.peek().clone()
            && &*word != "struct"
            && !self.structs.contains(&word)
            && Type::from_keyword(&word, self.version).is_none()
        {
            if qualifiers.storage == Storage::Uniform
                && self.version >= 300
                && self.peek_at(1) == &Tok::Punct("{")
            {
                return self.block(word, qualifiers, line);
            }
            if qualifiers.storage == Storage::None && qualifiers.location.is_none() {
                self.at += 1;
                while self.eat(",") {
                    self.name()?;
                }
                if self.at > 1
                    && matches!(&self.tokens[self.at - 2].tok, Tok::Ident(n) if &**n == "invariant")
                    && self.eat(";")
                {
                    return Ok(Item::Nothing);
                }
                self.at -= 1;
            }
            return self.unexpected("a type");
        }
        let ty = self.type_name()?;
        if self.eat(";") {
            return Ok(Item::Struct(ty, line));
        }
        if matches!(self.peek(), Tok::Ident(_)) && self.peek_at(1) == &Tok::Punct("(") {
            return self.function(ty, line);
        }
        Ok(Item::Declare(self.declarators(qualifiers, &ty)?))
    }

    fn block(&mut self, name: Name, qualifiers: Qualifiers, line: u32) -> Result<Item> {
        self.at += 2;
        let fields = self.fields()?;
        let (mut instance, mut arrays) = (None, Vec::new());
        if !self.is(";") {
            instance = Some(self.name()?);
            arrays = self.arrays()?;
        }
        self.expect(";")?;
        Ok(Item::Block(Block {
            name,
            fields,
            instance,
            arrays,
            row_major: qualifiers.row_major.unwrap_or(false),
            line,
        }))
    }

    fn declarators(&mut self, qualifiers: Qualifiers, ty: &TypeName) -> Result<Vec<Declaration>> {
        let mut out = Vec::new();
        loop {
            let line = self.line();
            let name = self.name()?;
            let ty = self.with_arrays(ty)?;
            let init = if self.eat("=") {
                Some(self.assignment()?)
            } else {
                None
            };
            out.push(Declaration {
                qualifiers,
                ty,
                name,
                init,
                line,
            });
            if !self.eat(",") {
                break;
            }
        }
        self.expect(";")?;
        Ok(out)
    }

    fn function(&mut self, returns: TypeName, line: u32) -> Result<Item> {
        let name = self.name()?;
        self.expect("(")?;
        let mut params = Vec::new();
        if self.is_word("void") && self.peek_at(1) == &Tok::Punct(")") {
            self.at += 1;
        }
        while !self.eat(")") {
            if !params.is_empty() {
                self.expect(",")?;
            }
            let line = self.line();
            let qualifiers = self.qualifiers()?;
            let ty = self.type_name()?;
            let name = if matches!(self.peek(), Tok::Ident(_)) {
                self.name()?
            } else {
                "".into()
            };
            let ty = self.with_arrays(&ty)?;
            params.push(Declaration {
                qualifiers,
                ty,
                name,
                init: None,
                line,
            });
        }
        for (rank, param) in params.iter().enumerate() {
            if matches!(param.qualifiers.storage, Storage::Out | Storage::InOut) {
                self.outputs.entry(name.clone()).or_default().insert(rank);
                self.assigned.insert(param.name.clone());
            }
        }
        let body = if self.eat(";") {
            None
        } else {
            self.expect("{")?;
            Some(self.statements()?)
        };
        Ok(Item::Function(Arc::new(Function {
            name,
            returns,
            params,
            body,
            line,
        })))
    }

    // ---- Statements ---------------------------------------------------------------

    /// Statements up to the closing brace.
    fn statements(&mut self) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        while !self.eat("}") {
            if self.peek() == &Tok::Eof {
                return self.unexpected("'}'");
            }
            out.push(self.statement()?);
        }
        Ok(out)
    }

    fn statement(&mut self) -> Result<Stmt> {
        self.statement_depth += 1;
        if self.statement_depth > MAX_STATEMENT_DEPTH {
            return error(self.line(), "statements nested too deeply");
        }
        let out = self.statement_inner();
        self.statement_depth -= 1;
        out
    }

    fn starts_declaration(&self) -> bool {
        let Tok::Ident(word) = self.peek() else {
            return false;
        };
        if QUALIFIERS.contains(&&**word) || &**word == "struct" {
            return true;
        }
        let is_type =
            Type::from_keyword(word, self.version).is_some() || self.structs.contains(word);
        if !is_type {
            return false;
        }
        match self.peek_at(1) {
            Tok::Ident(_) => true,
            // `float[2] a` against `float[2](1., 2.)`.
            Tok::Punct("[") => {
                let mut i = 1;
                while self.peek_at(i) == &Tok::Punct("[") {
                    while !matches!(self.peek_at(i), Tok::Punct("]") | Tok::Eof) {
                        i += 1;
                    }
                    i += 1;
                }
                matches!(self.peek_at(i), Tok::Ident(_))
            }
            _ => false,
        }
    }

    /// A declaration or an expression, and its semicolon.
    fn simple(&mut self) -> Result<Stmt> {
        if self.eat(";") {
            return Ok(Stmt::Empty);
        }
        if self.starts_declaration() {
            if self.precision()? {
                return Ok(Stmt::Empty);
            }
            let line = self.line();
            let qualifiers = self.qualifiers()?;
            if !matches!(qualifiers.storage, Storage::None | Storage::Const) {
                return error(line, "this qualifier is for global variables");
            }
            let ty = self.type_name()?;
            if self.eat(";") {
                return Ok(Stmt::Struct(ty, line));
            }
            return Ok(Stmt::Declare(self.declarators(qualifiers, &ty)?));
        }
        let expr = self.expression()?;
        self.expect(";")?;
        Ok(Stmt::Expr(expr))
    }

    fn statement_inner(&mut self) -> Result<Stmt> {
        let line = self.line();
        if self.eat("{") {
            return Ok(Stmt::Block(self.statements()?));
        }
        let Tok::Ident(word) = self.peek().clone() else {
            return self.simple();
        };
        match &*word {
            "if" => {
                self.at += 1;
                self.expect("(")?;
                let condition = self.expression()?;
                self.expect(")")?;
                let then = Box::new(self.statement()?);
                let otherwise = if self.eat_word("else") {
                    Some(Box::new(self.statement()?))
                } else {
                    None
                };
                Ok(Stmt::If(condition, then, otherwise))
            }
            "for" => {
                self.at += 1;
                self.expect("(")?;
                let init = Box::new(self.simple()?);
                let condition = if self.eat(";") {
                    None
                } else {
                    Some(Box::new(self.simple()?))
                };
                let step = if self.is(")") {
                    None
                } else {
                    Some(self.expression()?)
                };
                self.expect(")")?;
                Ok(Stmt::For {
                    init,
                    condition,
                    step,
                    body: Box::new(self.statement()?),
                    body_first: false,
                    line,
                })
            }
            "while" => {
                self.at += 1;
                self.expect("(")?;
                let condition = if self.starts_declaration() {
                    let qualifiers = self.qualifiers()?;
                    let ty = self.type_name()?;
                    let line = self.line();
                    let name = self.name()?;
                    self.expect("=")?;
                    let init = Some(self.assignment()?);
                    Stmt::Declare(vec![Declaration {
                        qualifiers,
                        ty,
                        name,
                        init,
                        line,
                    }])
                } else {
                    Stmt::Expr(self.expression()?)
                };
                self.expect(")")?;
                Ok(Stmt::For {
                    init: Box::new(Stmt::Empty),
                    condition: Some(Box::new(condition)),
                    step: None,
                    body: Box::new(self.statement()?),
                    body_first: false,
                    line,
                })
            }
            "do" => {
                self.at += 1;
                let body = Box::new(self.statement()?);
                if !self.eat_word("while") {
                    return self.unexpected("'while'");
                }
                self.expect("(")?;
                let condition = self.expression()?;
                self.expect(")")?;
                self.expect(";")?;
                Ok(Stmt::For {
                    init: Box::new(Stmt::Empty),
                    condition: Some(Box::new(Stmt::Expr(condition))),
                    step: None,
                    body,
                    body_first: true,
                    line,
                })
            }
            "switch" if self.version >= 300 => {
                self.at += 1;
                self.expect("(")?;
                let value = self.expression()?;
                self.expect(")")?;
                self.expect("{")?;
                let mut cases: Vec<Case> = Vec::new();
                while !self.eat("}") {
                    let line = self.line();
                    let label = if self.eat_word("case") {
                        Some(Some(self.expression()?))
                    } else if self.eat_word("default") {
                        Some(None)
                    } else {
                        None
                    };
                    if let Some(label) = label {
                        self.expect(":")?;
                        cases.push(Case {
                            label,
                            body: Vec::new(),
                            line,
                        });
                        continue;
                    }
                    let statement = self.statement()?;
                    match cases.last_mut() {
                        Some(case) => case.body.push(statement),
                        None => return error(line, "statement before the first label"),
                    }
                }
                Ok(Stmt::Switch(value, cases))
            }
            "return" => {
                self.at += 1;
                let value = if self.is(";") {
                    None
                } else {
                    Some(self.expression()?)
                };
                self.expect(";")?;
                Ok(Stmt::Return(value, line))
            }
            "break" | "continue" | "discard" => {
                self.at += 1;
                self.expect(";")?;
                Ok(match &*word {
                    "break" => Stmt::Break(line),
                    "continue" => Stmt::Continue(line),
                    _ => Stmt::Discard(line),
                })
            }
            _ => self.simple(),
        }
    }

    // ---- Expressions --------------------------------------------------------------

    fn node(&self, kind: ExprKind, line: u32, children: &[&Expr]) -> Result<Expr> {
        let depth = children.iter().map(|e| e.depth).max().unwrap_or(0) + 1;
        if depth > MAX_DEPTH {
            return error(line, "expression too complex");
        }
        Ok(Expr { kind, line, depth })
    }

    fn expression(&mut self) -> Result<Expr> {
        let mut left = self.assignment()?;
        while self.is(",") {
            let line = self.line();
            self.at += 1;
            let right = self.assignment()?;
            let node = self.node(ExprKind::Int(0), line, &[&left, &right])?;
            left = Expr {
                kind: ExprKind::Comma(Box::new(left), Box::new(right)),
                ..node
            };
        }
        Ok(left)
    }

    fn mark_assigned(&mut self, target: &Expr) {
        if let Some(name) = root_name(target) {
            self.assigned.insert(name.clone());
        }
    }

    fn assignment(&mut self) -> Result<Expr> {
        self.expression_depth += 1;
        if self.expression_depth > MAX_DEPTH / 2 {
            return error(self.line(), "expression too complex");
        }
        let left = self.ternary()?;
        let line = self.line();
        let operator = match self.peek() {
            Tok::Punct("=") => None,
            Tok::Punct("+=") => Some(Binary::Add),
            Tok::Punct("-=") => Some(Binary::Sub),
            Tok::Punct("*=") => Some(Binary::Mul),
            Tok::Punct("/=") => Some(Binary::Div),
            Tok::Punct("%=") => Some(Binary::Rem),
            Tok::Punct("<<=") => Some(Binary::Shl),
            Tok::Punct(">>=") => Some(Binary::Shr),
            Tok::Punct("&=") => Some(Binary::And),
            Tok::Punct("|=") => Some(Binary::Or),
            Tok::Punct("^=") => Some(Binary::Xor),
            _ => {
                self.expression_depth -= 1;
                return Ok(left);
            }
        };
        self.at += 1;
        let right = self.assignment()?;
        self.mark_assigned(&left);
        self.expression_depth -= 1;
        let node = self.node(ExprKind::Int(0), line, &[&left, &right])?;
        Ok(Expr {
            kind: ExprKind::Assign(operator, Box::new(left), Box::new(right)),
            ..node
        })
    }

    fn ternary(&mut self) -> Result<Expr> {
        let condition = self.binary(0)?;
        let line = self.line();
        if !self.eat("?") {
            return Ok(condition);
        }
        self.expression_depth += 1;
        if self.expression_depth > MAX_DEPTH / 2 {
            return error(line, "expression too complex");
        }
        let yes = self.expression()?;
        self.expect(":")?;
        let no = self.assignment()?;
        self.expression_depth -= 1;
        let node = self.node(ExprKind::Int(0), line, &[&condition, &yes, &no])?;
        Ok(Expr {
            kind: ExprKind::Ternary(Box::new(condition), Box::new(yes), Box::new(no)),
            ..node
        })
    }

    fn binary(&mut self, level: u8) -> Result<Expr> {
        let mut left = self.unary()?;
        loop {
            let Tok::Punct(p) = self.peek() else {
                return Ok(left);
            };
            let (operator, priority) = match *p {
                "||" => (Binary::LogicalOr, 1),
                "^^" => (Binary::LogicalXor, 2),
                "&&" => (Binary::LogicalAnd, 3),
                "|" => (Binary::Or, 4),
                "^" => (Binary::Xor, 5),
                "&" => (Binary::And, 6),
                "==" => (Binary::Eq, 7),
                "!=" => (Binary::Ne, 7),
                "<" => (Binary::Lt, 8),
                ">" => (Binary::Gt, 8),
                "<=" => (Binary::Le, 8),
                ">=" => (Binary::Ge, 8),
                "<<" => (Binary::Shl, 9),
                ">>" => (Binary::Shr, 9),
                "+" => (Binary::Add, 10),
                "-" => (Binary::Sub, 10),
                "*" => (Binary::Mul, 11),
                "/" => (Binary::Div, 11),
                "%" => (Binary::Rem, 11),
                _ => return Ok(left),
            };
            if priority <= level {
                return Ok(left);
            }
            let line = self.line();
            self.at += 1;
            let right = self.binary(priority)?;
            let node = self.node(ExprKind::Int(0), line, &[&left, &right])?;
            left = Expr {
                kind: ExprKind::Binary(operator, Box::new(left), Box::new(right)),
                ..node
            };
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        let line = self.line();
        let Tok::Punct(p) = *self.peek() else {
            return self.postfix();
        };
        if !matches!(p, "+" | "-" | "!" | "~" | "++" | "--") {
            return self.postfix();
        }
        self.at += 1;
        self.expression_depth += 1;
        if self.expression_depth > MAX_DEPTH / 2 {
            return error(line, "expression too complex");
        }
        let operand = self.unary()?;
        self.expression_depth -= 1;
        let node = self.node(ExprKind::Int(0), line, &[&operand])?;
        let kind = match p {
            "++" | "--" => {
                self.mark_assigned(&operand);
                ExprKind::Step {
                    target: Box::new(operand),
                    delta: if p == "++" { 1 } else { -1 },
                    prefix: true,
                }
            }
            _ => {
                let operator = match p {
                    "+" => Unary::Plus,
                    "-" => Unary::Minus,
                    "!" => Unary::Not,
                    _ => Unary::BitNot,
                };
                ExprKind::Unary(operator, Box::new(operand))
            }
        };
        Ok(Expr { kind, ..node })
    }

    fn arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect("(")?;
        if self.is_word("void") && self.peek_at(1) == &Tok::Punct(")") {
            self.at += 1;
        }
        let mut out = Vec::new();
        while !self.eat(")") {
            if !out.is_empty() {
                self.expect(",")?;
            }
            out.push(self.assignment()?);
        }
        Ok(out)
    }

    fn postfix(&mut self) -> Result<Expr> {
        let line = self.line();
        let mut expr = match self.peek().clone() {
            Tok::Int(n) => self.literal(ExprKind::Int(n)),
            Tok::Uint(n) => self.literal(ExprKind::Uint(n)),
            Tok::Float(n) => self.literal(ExprKind::Float(n)),
            Tok::Punct("(") => {
                self.at += 1;
                let inner = self.expression()?;
                self.expect(")")?;
                inner
            }
            Tok::Ident(word) => match &*word {
                "true" => self.literal(ExprKind::Bool(true)),
                "false" => self.literal(ExprKind::Bool(false)),
                _ if Type::from_keyword(&word, self.version).is_some()
                    || self.structs.contains(&word) =>
                {
                    let ty = self.type_name()?;
                    let arguments = self.arguments()?;
                    let children: Vec<&Expr> = arguments.iter().collect();
                    let node = self.node(ExprKind::Int(0), line, &children)?;
                    Expr {
                        kind: ExprKind::Construct(ty, arguments),
                        ..node
                    }
                }
                _ => {
                    let name = self.name()?;
                    if self.is("(") {
                        let arguments = self.arguments()?;
                        for (rank, argument) in arguments.iter().enumerate() {
                            if let Some(root) = root_name(argument) {
                                self.passed.push((name.clone(), rank, root.clone()));
                            }
                        }
                        let children: Vec<&Expr> = arguments.iter().collect();
                        let node = self.node(ExprKind::Int(0), line, &children)?;
                        Expr {
                            kind: ExprKind::Call(name, arguments),
                            ..node
                        }
                    } else {
                        self.at -= 1;
                        self.literal(ExprKind::Name(name))
                    }
                }
            },
            _ => return self.unexpected("an expression"),
        };
        loop {
            let line = self.line();
            if self.eat("[") {
                let index = self.expression()?;
                self.expect("]")?;
                let node = self.node(ExprKind::Int(0), line, &[&expr, &index])?;
                expr = Expr {
                    kind: ExprKind::Index(Box::new(expr), Box::new(index)),
                    ..node
                };
            } else if self.eat(".") {
                let Tok::Ident(field) = self.peek().clone() else {
                    return self.unexpected("a member");
                };
                self.at += 1;
                let node = self.node(ExprKind::Int(0), line, &[&expr])?;
                let kind = if &*field == "length" && self.eat("(") {
                    self.expect(")")?;
                    ExprKind::Length(Box::new(expr))
                } else {
                    ExprKind::Field(Box::new(expr), field)
                };
                expr = Expr { kind, ..node };
            } else if self.is("++") || self.is("--") {
                let delta = if self.is("++") { 1 } else { -1 };
                self.at += 1;
                self.mark_assigned(&expr);
                let node = self.node(ExprKind::Int(0), line, &[&expr])?;
                expr = Expr {
                    kind: ExprKind::Step {
                        target: Box::new(expr),
                        delta,
                        prefix: false,
                    },
                    ..node
                };
            } else {
                return Ok(expr);
            }
        }
    }

    fn literal(&mut self, kind: ExprKind) -> Expr {
        let line = self.line();
        self.at += 1;
        Expr {
            kind,
            line,
            depth: 1,
        }
    }
}
