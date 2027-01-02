//! Syntax tree.

use std::sync::Arc;

use super::types::Type;

pub(crate) type Name = Arc<str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Shl,
    Shr,
    And,
    Or,
    Xor,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    LogicalAnd,
    LogicalOr,
    LogicalXor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unary {
    Plus,
    Minus,
    Not,
    BitNot,
}

#[derive(Debug)]
pub(crate) struct Expr {
    pub(crate) kind: ExprKind,
    pub(crate) line: u32,
    /// Height of the tree, bounded by the parser.
    pub(crate) depth: u16,
}

#[derive(Debug)]
pub(crate) enum ExprKind {
    Int(i32),
    Uint(u32),
    Float(f32),
    Bool(bool),
    Name(Name),
    Unary(Unary, Box<Expr>),
    /// `++` or `--` (`delta` is 1 or -1), before or after its operand.
    Step {
        target: Box<Expr>,
        delta: i8,
        prefix: bool,
    },
    Binary(Binary, Box<Expr>, Box<Expr>),
    Assign(Option<Binary>, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Name, Vec<Expr>),
    Construct(TypeName, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, Name),
    /// `.length()`.
    Length(Box<Expr>),
    Comma(Box<Expr>, Box<Expr>),
}

/// A type as written: its name, or the structure declared there.
#[derive(Clone, Debug)]
pub(crate) enum TypeKind {
    Known(Type),
    Named(Name),
    Struct(Arc<StructDecl>),
}

#[derive(Debug)]
pub(crate) struct StructDecl {
    pub(crate) name: Option<Name>,
    pub(crate) fields: Vec<Declaration>,
    pub(crate) id: usize,
}

/// A type and the array sizes written after it (`None`: `[]`).
#[derive(Clone, Debug)]
pub(crate) struct TypeName {
    pub(crate) kind: TypeKind,
    pub(crate) arrays: Vec<Option<Arc<Expr>>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Storage {
    #[default]
    None,
    Const,
    /// `attribute`, or `in` of a shader, or an input parameter.
    In,
    /// `out` of a shader, or an output parameter.
    Out,
    InOut,
    Varying,
    Uniform,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Qualifiers {
    pub(crate) storage: Storage,
    pub(crate) constant: bool,
    pub(crate) flat: bool,
    pub(crate) location: Option<u32>,
    pub(crate) row_major: Option<bool>,
}

#[derive(Debug)]
pub(crate) struct Declaration {
    pub(crate) qualifiers: Qualifiers,
    pub(crate) ty: TypeName,
    pub(crate) name: Name,
    pub(crate) init: Option<Expr>,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) enum Stmt {
    Empty,
    /// A structure declared without a variable.
    Struct(TypeName, u32),
    Declare(Vec<Declaration>),
    Expr(Expr),
    Block(Vec<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    For {
        init: Box<Stmt>,
        condition: Option<Box<Stmt>>,
        step: Option<Expr>,
        body: Box<Stmt>,
        /// The body runs before the first test (`do … while`).
        body_first: bool,
        line: u32,
    },
    Switch(Expr, Vec<Case>),
    Return(Option<Expr>, u32),
    Break(u32),
    Continue(u32),
    Discard(u32),
}

/// A label (`None`: `default`) and the statements up to the next one.
#[derive(Debug)]
pub(crate) struct Case {
    pub(crate) label: Option<Expr>,
    pub(crate) body: Vec<Stmt>,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) name: Name,
    pub(crate) returns: TypeName,
    pub(crate) params: Vec<Declaration>,
    pub(crate) body: Option<Vec<Stmt>>,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) struct Block {
    pub(crate) name: Name,
    pub(crate) fields: Vec<Declaration>,
    pub(crate) instance: Option<Name>,
    pub(crate) arrays: Vec<Option<Arc<Expr>>>,
    pub(crate) row_major: bool,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) enum Item {
    Declare(Vec<Declaration>),
    Struct(TypeName, u32),
    Function(Arc<Function>),
    Block(Block),
    /// `invariant name;`: nothing to do.
    Nothing,
}

#[derive(Debug)]
pub(crate) struct Unit {
    pub(crate) items: Vec<Item>,
    /// Names written to somewhere: the other variables are never copied.
    pub(crate) assigned: std::collections::HashSet<Name>,
}
