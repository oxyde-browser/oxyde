//! Arbre syntaxique abstrait d'ECMAScript.

use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VarKind {
    Var,
    Let,
    Const,
    /// `using x = …` : constante dont la ressource est libérée en sortie de portée.
    Using,
    /// `await using x = …` : de même, la libération étant attendue.
    AwaitUsing,
}

impl VarKind {
    /// Vrai pour `using` et `await using`.
    pub(crate) fn is_using(self) -> bool {
        matches!(self, Self::Using | Self::AwaitUsing)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Neg,
    Plus,
    Not,
    BitNot,
    Typeof,
    Void,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    Shl,
    Shr,
    UShr,
    BitAnd,
    BitOr,
    BitXor,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    Instanceof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LogicalOp {
    And,
    Or,
    Nullish,
}

/// Opérateur d'affectation : simple, composé arithmétique ou composé logique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssignOp {
    Assign,
    Binary(BinaryOp),
    Logical(LogicalOp),
}

/// Clé d'une propriété dans un littéral objet, une classe ou un motif.
#[derive(Clone, Debug)]
pub(crate) enum PropKey {
    Name(Arc<str>),
    Computed(Box<Expr>),
}

#[derive(Clone, Debug)]
pub(crate) enum PropKind {
    /// `clé: valeur`, raccourci ou méthode.
    Value(Expr),
    Getter(Arc<Function>),
    Setter(Arc<Function>),
    /// `...objet`
    Spread(Expr),
    /// `__proto__: valeur` : fixe le prototype de l'objet créé.
    Proto(Expr),
}

#[derive(Clone, Debug)]
pub(crate) struct Property {
    pub(crate) key: PropKey,
    pub(crate) kind: PropKind,
}

/// Pieces of text of a tagged template, as read and as written.
#[derive(Clone, Debug)]
pub(crate) struct TemplateParts {
    pub(crate) cooked: Vec<Option<Arc<str>>>,
    pub(crate) raw: Vec<Arc<str>>,
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Number(f64),
    BigInt(Arc<crate::bigint::BigInt>),
    String(Arc<str>),
    Bool(bool),
    Null,
    Ident(Arc<str>),
    This,
    /// `quasis.len() == exprs.len() + 1`
    Template {
        quasis: Box<[Arc<str>]>,
        exprs: Vec<Expr>,
    },
    /// Gabarit étiqueté ``tag`…` `` : `cooked[i]` vaut `None` si le morceau
    /// contient un échappement invalide.
    TaggedTemplate {
        tag: Box<Expr>,
        parts: Box<TemplateParts>,
        exprs: Vec<Expr>,
    },
    Regex {
        pattern: Arc<str>,
        flags: Arc<str>,
    },
    /// `None` : trou (`[1, , 3]`).
    Array(Vec<Option<Expr>>),
    Object(Vec<Property>),
    Function(Arc<Function>),
    Class(Box<Class>),
    Unary {
        op: UnaryOp,
        arg: Box<Expr>,
    },
    /// `++x`, `x--`…
    Update {
        increment: bool,
        prefix: bool,
        target: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Logical {
        op: LogicalOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Assign {
        op: AssignOp,
        target: Box<Pattern>,
        value: Box<Expr>,
    },
    Cond {
        test: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        optional: bool,
    },
    New {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Member {
        object: Box<Expr>,
        name: Arc<str>,
        optional: bool,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        optional: bool,
    },
    /// Borne d'une chaîne optionnelle : un `?.` court-circuite jusqu'ici.
    OptionalChain(Box<Expr>),
    Sequence(Vec<Expr>),
    /// `...x` dans un appel ou un littéral de tableau.
    Spread(Box<Expr>),
    /// `super.nom` ou `super[expr]`
    SuperMember(PropKey),
    /// `super(...)`
    SuperCall(Vec<Expr>),
    NewTarget,
    /// `import(spécificateur)` et son second argument éventuel (options) ;
    /// l'entier est la phase : 0 `import()`, 1 `import.source()`, 2
    /// `import.defer()`.
    ImportCall(Box<Expr>, Option<Box<Expr>>, u8),
    /// `yield expr`, `yield* expr` (dans un générateur seulement).
    Yield {
        arg: Option<Box<Expr>>,
        delegate: bool,
    },
    /// `await expr` (dans une fonction async seulement).
    Await(Box<Expr>),
    /// Appel pris pour cible d'affectation hors mode strict (annexe B,
    /// `f() = 1`) : l'appel est évalué, puis `ReferenceError` est levée.
    InvalidTarget(Box<Expr>),
    /// Nom privé (`#x`) : vaut la clé du membre privé, liée dans le corps de
    /// la classe qui le déclare. N'apparaît que comme index (`obj.#x`) ou à
    /// gauche de `in`.
    PrivateName(Arc<str>),
    /// Initialisation d'un champ d'instance : définit la propriété `key` de
    /// `this` (sans passer par un mutateur hérité).
    FieldInit {
        key: PropKey,
        value: Box<Expr>,
    },
    /// Installation d'une méthode ou d'un accesseur privé sur `this`, à la
    /// construction : `key` est le nom privé, `binding` la liaison cachée
    /// qui porte la fonction, `kind` vaut 0 (méthode), 1 (`get`) ou 2 (`set`).
    PrivateInit {
        key: Arc<str>,
        binding: Arc<str>,
        kind: u8,
    },
}

/// Cible d'affectation ou de déclaration.
#[derive(Clone, Debug)]
pub(crate) enum Pattern {
    Ident(Arc<str>),
    /// Cible quelconque (`a.b`, `a[i]`) — affectation seulement.
    Expr(Expr),
    Object {
        props: Vec<(PropKey, Pattern, Option<Expr>)>,
        rest: Option<Box<Pattern>>,
    },
    Array {
        elements: Vec<Option<(Pattern, Option<Expr>)>>,
        rest: Option<Box<Pattern>>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Param {
    pub(crate) pattern: Pattern,
    pub(crate) default: Option<Expr>,
}

/// Texte source d'une fonction ou d'une classe, que rend
/// `Function.prototype.toString` : un intervalle du source analysé.
#[derive(Clone)]
pub(crate) struct SourceSpan {
    pub(crate) text: Arc<SourceText>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// The text of a script, kept as long as its functions: one byte for most
/// characters, and places still counted in characters.
pub(crate) struct SourceText {
    text: Box<str>,
    /// Place in `text` of one character out of [`SourceText::STEP`]; empty
    /// if each character is one byte.
    marks: Vec<usize>,
}

impl SourceText {
    const STEP: usize = 256;

    pub(crate) fn new(source: &str) -> Self {
        let marks = if source.is_ascii() {
            Vec::new()
        } else {
            let places = source.char_indices().map(|(at, _)| at);
            places.step_by(Self::STEP).collect()
        };
        Self {
            text: source.into(),
            marks,
        }
    }

    /// Place in `text` of the character of rank `rank`, or the end.
    fn place(&self, rank: usize) -> usize {
        if self.marks.is_empty() {
            return rank.min(self.text.len());
        }
        let Some(mark) = self.marks.get(rank / Self::STEP).copied() else {
            return self.text.len();
        };
        let mut after = self.text.get(mark..).unwrap_or_default().char_indices();
        let found = after.nth(rank % Self::STEP);
        found.map_or(self.text.len(), |(at, _)| mark + at)
    }

    /// The characters from rank `start` up to `end`, not included.
    pub(crate) fn between(&self, start: usize, end: usize) -> &str {
        self.text
            .get(self.place(start)..self.place(end))
            .unwrap_or_default()
    }

    /// Line and column, from one, of the character of rank `rank`.
    pub(crate) fn position(&self, rank: usize) -> (usize, usize) {
        let before = self.between(0, rank);
        let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
        (line, column)
    }
}

impl SourceSpan {
    /// Le texte de l'intervalle.
    pub(crate) fn text(&self) -> String {
        self.text.between(self.start, self.end).to_owned()
    }
}

impl std::fmt::Debug for SourceSpan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SourceSpan({}..{})", self.start, self.end)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Function {
    /// Texte source, absent d'une fonction synthétisée par le compilateur.
    pub(crate) source: Option<SourceSpan>,
    pub(crate) name: Option<Arc<str>>,
    pub(crate) params: Vec<Param>,
    pub(crate) rest: Option<Pattern>,
    pub(crate) body: Vec<Stmt>,
    pub(crate) is_arrow: bool,
    /// Méthode, accesseur ou constructeur de classe : n'a pas de `prototype`
    /// (sauf constructeur) et peut utiliser `super`.
    pub(crate) is_method: bool,
    /// `async function`, méthode ou fonction fléchée `async`.
    pub(crate) is_async: bool,
    /// `function*` ou méthode `*nom() {}`.
    pub(crate) is_generator: bool,
    /// Le corps est du code en mode strict.
    pub(crate) strict: bool,
    /// La fonction (ou une fonction fléchée qu'elle contient) appelle
    /// `eval(…)` : le code évalué peut y créer des variables.
    pub(crate) has_direct_eval: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ClassMember {
    pub(crate) key: PropKey,
    pub(crate) is_static: bool,
    pub(crate) kind: ClassMemberKind,
}

#[derive(Clone, Debug)]
pub(crate) enum ClassMemberKind {
    Method(Arc<Function>),
    Getter(Arc<Function>),
    Setter(Arc<Function>),
    Field(Option<Expr>),
    /// Bloc `static { … }` : une méthode sans paramètre, appelée une fois sur
    /// la classe.
    StaticBlock(Arc<Function>),
}

#[derive(Clone, Debug)]
pub(crate) struct Class {
    /// Texte source de la classe entière.
    pub(crate) source: Option<SourceSpan>,
    pub(crate) name: Option<Arc<str>>,
    pub(crate) parent: Option<Expr>,
    pub(crate) constructor: Option<Arc<Function>>,
    pub(crate) members: Vec<ClassMember>,
}

#[derive(Clone, Debug)]
pub(crate) enum ForInit {
    Decl(VarKind, Vec<(Pattern, Option<Expr>)>),
    Expr(Expr),
}

/// Variable de boucle de `for…in` / `for…of`.
#[derive(Clone, Debug)]
pub(crate) enum ForTarget {
    Decl(VarKind, Pattern),
    Pattern(Pattern),
}

// A page has hundreds of thousands of these: the large and rare variants
// are boxed.
#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Expr(Expr),
    VarDecl(VarKind, Vec<(Pattern, Option<Expr>)>),
    Function(Arc<Function>),
    Class(Box<Class>),
    Return(Option<Expr>),
    If {
        test: Expr,
        then: Box<Stmt>,
        otherwise: Option<Box<Stmt>>,
    },
    For {
        init: Option<Box<ForInit>>,
        test: Option<Box<Expr>>,
        update: Option<Box<Expr>>,
        body: Box<Stmt>,
    },
    ForIn {
        target: Box<ForTarget>,
        object: Box<Expr>,
        body: Box<Stmt>,
        of: bool,
        /// `for await (… of …)`.
        is_await: bool,
    },
    While {
        test: Expr,
        body: Box<Stmt>,
    },
    DoWhile {
        body: Box<Stmt>,
        test: Expr,
    },
    Break(Option<Arc<str>>),
    Continue(Option<Arc<str>>),
    Throw(Expr),
    Try {
        block: Vec<Stmt>,
        param: Option<Box<Pattern>>,
        handler: Option<Box<[Stmt]>>,
        finalizer: Option<Box<[Stmt]>>,
    },
    Switch {
        discriminant: Box<Expr>,
        cases: Vec<(Option<Expr>, Vec<Stmt>)>,
    },
    Block(Vec<Stmt>),
    Labeled(Arc<str>, Box<Stmt>),
    /// `with (objet) instruction`.
    With(Expr, Box<Stmt>),
    Empty,
}

#[cfg(test)]
mod tests {
    use super::SourceText;

    #[test]
    fn a_kept_source_counts_in_characters() {
        for unit in ["ab\n", "é\u{1F600}x\n", "\u{2028}"] {
            let source = unit.repeat(400);
            let chars: Vec<char> = source.chars().collect();
            let kept = SourceText::new(&source);
            for (start, end) in [
                (0, 0),
                (1, 5),
                (255, 257),
                (256, 700),
                (390, 5000),
                (9000, 9001),
            ] {
                let end_known = end.min(chars.len());
                let wanted: String = chars
                    .get(start..end_known)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                assert_eq!(kept.between(start, end), wanted, "{unit:?} {start} {end}");
            }
            let before = chars.get(..300).expect("long enough");
            let line = before.iter().filter(|c| **c == '\n').count() + 1;
            let column = before.iter().rev().take_while(|c| **c != '\n').count() + 1;
            assert_eq!(kept.position(300), (line, column));
        }
    }
}
