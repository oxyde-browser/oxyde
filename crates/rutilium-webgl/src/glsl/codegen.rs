//! Types and instructions.
//!
//! A value is the list of its components ([`Slot`]), so that selecting,
//! building or passing components costs nothing. What depends on constants
//! and uniforms alone goes to the preamble, run once for a whole draw.
//! Functions are expanded where they are called.
//!
//! KNOWN LIMITS: precision qualifiers are read and ignored (everything is
//! computed on 32 bits); a branch whose condition is constant and false is
//! not checked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::ast::{
    Binary, Block, Case, Declaration, Expr, ExprKind, Function, Item, Name, Stmt, Storage,
    TypeKind, TypeName, Unary, Unit,
};
use super::types::{BOOL, Base, FLOAT, INT, Struct, Type};
use super::{Result, Stage, builtins, error, optimize};
use crate::vm::{Code, Inst, Op, TexOp};

/// Bit of the registers that live during the whole run, until their final
/// numbers are given.
pub(crate) const STATIC: u32 = 1 << 31;
/// Bounds of a compiled shader.
const MAX_INSTRUCTIONS: usize = 1 << 17;
const MAX_REGISTERS: u32 = 1 << 17;
const MAX_CALL_DEPTH: usize = 48;
/// Largest variable, in components, and components of uniforms.
const MAX_VARIABLE: usize = 1 << 16;
/// Numbers of components of the inputs and outputs of a stage.
pub(crate) const MAX_VARYING_COMPONENTS: usize = 128;
pub(crate) const MAX_DRAW_BUFFERS: usize = 8;

/// Expressions, statements and components gone through to generate a shader.
/// Calls are copied in place: a few functions that call each other twice
/// make a tree without end, even if nothing comes out of it.
const MAX_WORK: usize = 1 << 21;

pub(crate) const TRUE: u32 = u32::MAX;

/// One component of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    Reg(u32),
    Const(u32),
    /// Rank among the words of the uniforms.
    Uniform(u32),
}

#[derive(Clone, Debug)]
pub(crate) struct Val {
    pub(crate) ty: Type,
    pub(crate) slots: Vec<Slot>,
}

#[derive(Clone, Debug)]
struct Symbol {
    ty: Type,
    slots: Vec<Slot>,
    /// Number of blocks open where it was declared.
    level: usize,
    writable: bool,
    /// Declared as a constant. Variables never written also have values
    /// known in advance, but the language still takes them for variables.
    constant: bool,
}

/// Something that can be read, and maybe written.
struct Place {
    ty: Type,
    /// Components, for an index of zero if there is one.
    slots: Vec<Slot>,
    /// Index added to the registers, and the end of the group they are in.
    dynamic: Option<(Slot, u32)>,
    level: usize,
    writable: bool,
}

/// A uniform that the page can set: a leaf of its type.
#[derive(Clone, Debug)]
pub(crate) struct UniformDecl {
    pub(crate) name: String,
    pub(crate) ty: Type,
    /// Number of elements of an array.
    pub(crate) array: Option<u32>,
    pub(crate) rank: u32,
    pub(crate) used: bool,
}

/// Member of a uniform block, laid out as std140.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) array: Option<u32>,
    pub(crate) offset: u32,
    pub(crate) array_stride: u32,
    pub(crate) matrix_stride: u32,
    pub(crate) row_major: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct BlockDecl {
    pub(crate) name: String,
    /// Number of elements, for an array of blocks.
    pub(crate) array: Option<u32>,
    /// Size of one element, in bytes.
    pub(crate) size: u32,
    pub(crate) members: Vec<Member>,
    /// Byte offset of each word, for one element, in the order of uniforms.
    pub(crate) words: Vec<u32>,
    pub(crate) rank: u32,
    pub(crate) used: bool,
}

/// Input or output of a stage.
#[derive(Clone, Debug)]
pub(crate) struct Io {
    pub(crate) name: String,
    pub(crate) ty: Type,
    /// First of its registers.
    pub(crate) register: u32,
    pub(crate) location: Option<u32>,
    pub(crate) flat: bool,
    pub(crate) used: bool,
}

/// Registers of the built-in variables that the shader uses.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Special {
    pub(crate) position: Option<u32>,
    pub(crate) point_size: Option<u32>,
    pub(crate) vertex_id: Option<u32>,
    pub(crate) instance_id: Option<u32>,
    pub(crate) frag_coord: Option<u32>,
    pub(crate) front_facing: Option<u32>,
    pub(crate) point_coord: Option<u32>,
    pub(crate) frag_depth: Option<u32>,
    /// `gl_FragColor` (one color for every target) or `gl_FragData`.
    pub(crate) frag_color: Option<u32>,
    pub(crate) frag_data: Option<u32>,
    /// First of the three words of `gl_DepthRange` among the uniforms.
    pub(crate) depth_range: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct Compiled {
    pub(crate) version: u32,
    pub(crate) code: Code,
    pub(crate) uniforms: Vec<UniformDecl>,
    pub(crate) uniform_words: u32,
    pub(crate) blocks: Vec<BlockDecl>,
    pub(crate) inputs: Vec<Io>,
    pub(crate) outputs: Vec<Io>,
    pub(crate) special: Special,
    pub(crate) discards: bool,
}

/// An open block of the instructions.
struct Open {
    kind: OpenKind,
    /// Instructions to send to the end of the current part of the block.
    exits: Vec<usize>,
    /// Those to send to the end of the block.
    end_exits: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenKind {
    If,
    Loop,
    Switch,
    Function,
}

/// Function being expanded.
struct Frame {
    returns: Type,
    /// Where the result goes, if the function returns from several places.
    result: Option<Vec<Slot>>,
    /// Result of a function whose only `return` ends it.
    value: Option<Val>,
}

pub(crate) struct Generator<'a> {
    unit: &'a Unit,
    pub(crate) stage: Stage,
    pub(crate) version: u32,
    pub(crate) body: Vec<Inst>,
    preamble: Vec<Inst>,
    textures: Vec<TexOp>,
    temporaries: u32,
    statics: u32,
    /// Temporaries that must stay side by side: first, number.
    groups: BTreeMap<u32, u32>,
    /// Constant arrays already copied to registers.
    tables: HashMap<Vec<Slot>, u32>,
    constants: HashMap<u32, u32>,
    uniform_registers: HashMap<u32, u32>,
    /// Registers of the preamble, and what they hold.
    hoisted: HashMap<(Op, [Slot; 3]), u32>,
    hoisted_registers: HashSet<u32>,
    /// Registers of variables that change.
    mutable: HashSet<u32>,
    zeroed: Vec<u32>,
    scopes: Vec<HashMap<Name, Symbol>>,
    structs: Vec<HashMap<Name, Type>>,
    functions: HashMap<Name, Vec<Arc<Function>>>,
    call_stack: Vec<Name>,
    frames: Vec<Frame>,
    open: Vec<Open>,
    /// Exits outside of every block.
    final_exits: Vec<usize>,
    uniforms: Vec<UniformDecl>,
    uniform_words: u32,
    used_uniforms: HashSet<u32>,
    blocks: Vec<BlockDecl>,
    inputs: Vec<Io>,
    outputs: Vec<Io>,
    used_statics: HashSet<u32>,
    special: Special,
    discards: bool,
    /// See [`MAX_WORK`].
    work: usize,
}

/// Generates the instructions of a whole shader.
pub(crate) fn generate(unit: &Unit, stage: Stage, version: u32) -> Result<Compiled> {
    let g = Generator {
        unit,
        stage,
        version,
        body: Vec::new(),
        preamble: Vec::new(),
        textures: Vec::new(),
        temporaries: 0,
        statics: 0,
        groups: BTreeMap::new(),
        tables: HashMap::new(),
        constants: HashMap::new(),
        uniform_registers: HashMap::new(),
        hoisted: HashMap::new(),
        hoisted_registers: HashSet::new(),
        mutable: HashSet::new(),
        zeroed: Vec::new(),
        scopes: vec![HashMap::new()],
        structs: vec![HashMap::new()],
        functions: HashMap::new(),
        call_stack: Vec::new(),
        frames: Vec::new(),
        open: Vec::new(),
        final_exits: Vec::new(),
        uniforms: Vec::new(),
        uniform_words: 0,
        used_uniforms: HashSet::new(),
        blocks: Vec::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        used_statics: HashSet::new(),
        special: Special::default(),
        discards: false,
        work: 0,
    };
    g.whole()
}

/// Closest index to `index` in an array of `count` elements.
fn clamped(index: u32, base: Base, count: u32) -> u32 {
    if base == Base::Int && index.cast_signed() < 0 {
        0
    } else {
        index.min(count - 1)
    }
}

/// Number of `return` in `body`.
fn returns(body: &[Stmt]) -> usize {
    body.iter()
        .map(|s| match s {
            Stmt::Return(..) => 1,
            Stmt::Block(b) => returns(b),
            Stmt::If(_, a, b) => {
                returns(std::slice::from_ref(&**a))
                    + b.as_ref()
                        .map_or(0, |b| returns(std::slice::from_ref(&**b)))
            }
            Stmt::For { body, .. } => returns(std::slice::from_ref(&**body)),
            Stmt::Switch(_, cases) => cases.iter().map(|c| returns(&c.body)).sum(),
            _ => 0,
        })
        .sum()
}

fn children(expr: &Expr) -> Vec<&Expr> {
    match &expr.kind {
        ExprKind::Int(_)
        | ExprKind::Uint(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_) => vec![],
        ExprKind::Unary(_, a) | ExprKind::Field(a, _) | ExprKind::Length(a) => vec![a],
        ExprKind::Step { target, .. } => vec![target],
        ExprKind::Binary(_, a, b)
        | ExprKind::Assign(_, a, b)
        | ExprKind::Index(a, b)
        | ExprKind::Comma(a, b) => vec![a, b],
        ExprKind::Ternary(a, b, c) => vec![a, b, c],
        ExprKind::Call(_, list) | ExprKind::Construct(_, list) => list.iter().collect(),
    }
}

impl Generator<'_> {
    // ---- Registers and instructions -----------------------------------------------

    fn temporaries(&mut self, count: usize, line: u32) -> Result<u32> {
        let first = self.temporaries;
        self.temporaries = first.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        if self.temporaries > MAX_REGISTERS * 4 {
            return error(line, "shader too complex");
        }
        if count > 1 {
            self.groups.insert(first, self.temporaries - first);
        }
        Ok(first)
    }

    fn statics(&mut self, count: usize, line: u32) -> Result<u32> {
        let first = self.statics;
        self.statics = first.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        if self.statics > MAX_REGISTERS {
            return error(line, "too many variables");
        }
        Ok(first | STATIC)
    }

    /// Register that holds `slot`.
    pub(crate) fn register(&mut self, slot: Slot) -> u32 {
        let next = self.statics | STATIC;
        let (table, key) = match slot {
            Slot::Reg(r) => {
                if r & STATIC != 0 {
                    self.used_statics.insert(r);
                }
                return r;
            }
            Slot::Const(bits) => (&mut self.constants, bits),
            Slot::Uniform(rank) => {
                self.used_uniforms.insert(rank);
                (&mut self.uniform_registers, rank)
            }
        };
        let found = *table.entry(key).or_insert(next);
        if found == next {
            self.statics += 1;
        }
        found
    }

    pub(crate) fn push(&mut self, op: Op, dst: u32, a: u32, b: u32, c: u32) -> usize {
        self.body.push(Inst { op, dst, a, b, c });
        self.body.len() - 1
    }

    fn is_fixed(&self, slot: Slot) -> bool {
        match slot {
            Slot::Reg(r) => self.hoisted_registers.contains(&r),
            _ => true,
        }
    }

    /// Result of `op` on `operands`.
    pub(crate) fn emit(&mut self, op: Op, operands: &[Slot]) -> Slot {
        const ONE: Slot = Slot::Const(0x3f80_0000);
        const ZERO: Slot = Slot::Const(0);
        const MINUS_ZERO: Slot = Slot::Const(0x8000_0000);
        const ALL: Slot = Slot::Const(TRUE);
        match (op, operands) {
            (Op::Mul, [x, ONE] | [ONE, x])
            | (Op::Add, [x, ZERO | MINUS_ZERO] | [ZERO | MINUS_ZERO, x])
            | (Op::Div, [x, ONE])
            | (Op::Sub | Op::AddI | Op::SubI, [x, ZERO])
            | (Op::AddI, [ZERO, x])
            | (Op::MulI, [x, Slot::Const(1)] | [Slot::Const(1), x])
            | (Op::And, [x, ALL] | [ALL, x])
            | (Op::Or, [x, ZERO] | [ZERO, x]) => return *x,
            _ => {}
        }
        let mut key = [ZERO; 3];
        key[..operands.len()].copy_from_slice(operands);
        let values = operands
            .iter()
            .map(|s| match s {
                Slot::Const(bits) => Some(*bits),
                _ => None,
            })
            .collect::<Option<Vec<u32>>>();
        if let Some(values) = values.filter(|_| op.is_pure()) {
            let mut all = [0; 3];
            all[..values.len()].copy_from_slice(&values);
            return Slot::Const(crate::vm::fold(op, all));
        }
        let fixed = op.is_pure() && operands.iter().all(|s| self.is_fixed(*s));
        if fixed && let Some(found) = self.hoisted.get(&(op, key)) {
            return Slot::Reg(*found);
        }
        let mut registers = [0; 3];
        for (r, s) in registers.iter_mut().zip(operands) {
            *r = self.register(*s);
        }
        let [a, b, c] = registers;
        if fixed {
            let dst = self.statics | STATIC;
            self.statics += 1;
            self.preamble.push(Inst { op, dst, a, b, c });
            self.hoisted.insert((op, key), dst);
            self.hoisted_registers.insert(dst);
            return Slot::Reg(dst);
        }
        let dst = self.temporaries;
        self.temporaries += 1;
        self.push(op, dst, a, b, c);
        Slot::Reg(dst)
    }

    pub(crate) fn map(&mut self, op: Op, a: &[Slot]) -> Vec<Slot> {
        a.iter().map(|a| self.emit(op, &[*a])).collect()
    }

    /// `op` component by component; a scalar stands for all components.
    pub(crate) fn zip(&mut self, op: Op, a: &[Slot], b: &[Slot]) -> Vec<Slot> {
        let n = a.len().max(b.len());
        let pick = |s: &[Slot], i: usize| if s.len() == 1 { s[0] } else { s[i] };
        (0..n)
            .map(|i| self.emit(op, &[pick(a, i), pick(b, i)]))
            .collect()
    }

    pub(crate) fn sum(&mut self, op: Op, slots: &[Slot]) -> Slot {
        let mut slots = slots.iter().copied();
        let first = slots.next().unwrap_or(Slot::Const(0));
        slots.fold(first, |sum, s| self.emit(op, &[sum, s]))
    }

    pub(crate) fn dot(&mut self, a: &[Slot], b: &[Slot]) -> Slot {
        let products = self.zip(Op::Mul, a, b);
        self.sum(Op::Add, &products)
    }

    pub(crate) fn texture(&mut self, read: TexOp) {
        let rank = u32::try_from(self.textures.len()).unwrap_or(u32::MAX);
        self.textures.push(read);
        self.push(Op::Texture, 0, rank, 0, 0);
    }

    /// Four temporaries, for the result of a texture read.
    pub(crate) fn texel(&mut self) -> [u32; 4] {
        let first = self.temporaries;
        self.temporaries += 4;
        [first, first + 1, first + 2, first + 3]
    }

    /// Copies what a later write could change.
    fn stabilize(&mut self, val: &mut Val) {
        for slot in &mut val.slots {
            if let Slot::Reg(r) = *slot
                && self.mutable.contains(&r)
            {
                let dst = self.temporaries;
                self.temporaries += 1;
                self.push(Op::Mov, dst, r, 0, 0);
                *slot = Slot::Reg(dst);
            }
        }
    }

    fn check_size(&self, line: u32) -> Result<()> {
        if self.body.len() + self.preamble.len() > MAX_INSTRUCTIONS
            || self.temporaries > MAX_REGISTERS * 4
            || self.statics > MAX_REGISTERS
            || self.work > MAX_WORK
        {
            return error(line, "shader too complex");
        }
        Ok(())
    }

    // ---- Blocks -------------------------------------------------------------------

    fn open(&mut self, kind: OpenKind) {
        self.open.push(Open {
            kind,
            exits: Vec::new(),
            end_exits: Vec::new(),
        });
    }

    fn here(&self) -> u32 {
        u32::try_from(self.body.len()).unwrap_or(u32::MAX)
    }

    fn patch(&mut self, list: &[usize], target: u32) {
        for at in list {
            self.body[*at].b = target;
        }
    }

    /// Sends the exits of the current part of the block here.
    fn end_part(&mut self) {
        let here = self.here();
        if let Some(open) = self.open.last_mut() {
            let exits = std::mem::take(&mut open.exits);
            self.patch(&exits, here);
        }
    }

    /// Ends the innermost block with `op`, which may leave the next one.
    fn close(&mut self, op: Op) {
        self.end_part();
        let here = self.here();
        if let Some(open) = self.open.pop() {
            self.patch(&open.end_exits, here);
        }
        let end = self.push(op, 0, 0, 0, 0);
        match self.open.last_mut() {
            Some(open) => open.exits.push(end),
            None => self.final_exits.push(end),
        }
    }

    fn open_if(&mut self, condition: Slot) {
        let condition = self.register(condition);
        let at = self.push(Op::If, 0, condition, 0, 0);
        self.open(OpenKind::If);
        if let Some(open) = self.open.last_mut() {
            open.exits.push(at);
        }
    }

    fn open_else(&mut self) {
        self.end_part();
        let at = self.push(Op::Else, 0, 0, 0, 0);
        if let Some(open) = self.open.last_mut() {
            open.exits.push(at);
        }
    }

    /// Number of blocks inside of the innermost one that `kind` accepts.
    fn blocks_inside(&self, kind: impl Fn(OpenKind) -> bool) -> Option<u32> {
        // Not beyond the function being expanded.
        let blocks = self.open.iter().rev();
        for (count, block) in blocks.enumerate() {
            if kind(block.kind) {
                return u32::try_from(count).ok();
            }
            if block.kind == OpenKind::Function {
                return None;
            }
        }
        None
    }

    // ---- Types --------------------------------------------------------------------

    /// Value of a constant integer expression.
    fn constant_integer(&mut self, expr: &Expr) -> Result<u32> {
        let value = self.expr(expr)?;
        match (&value.ty, value.slots.as_slice()) {
            (Type::Vec(Base::Int | Base::Uint, 1), [Slot::Const(bits)]) => Ok(*bits),
            _ => error(expr.line, "a constant integer is expected"),
        }
    }

    fn find_struct(&self, name: &Name) -> Option<Type> {
        self.structs.iter().rev().find_map(|s| s.get(name).cloned())
    }

    /// Type written as `written`; `unsized_length` completes `[]`.
    fn resolve(
        &mut self,
        written: &TypeName,
        unsized_length: Option<u32>,
        line: u32,
    ) -> Result<Type> {
        let mut ty = match &written.kind {
            TypeKind::Known(ty) => ty.clone(),
            TypeKind::Named(name) => match self.find_struct(name) {
                Some(ty) => ty,
                None => return error(line, format!("'{name}' : unknown type")),
            },
            TypeKind::Struct(declared) => {
                let known = declared
                    .name
                    .as_ref()
                    .and_then(|name| self.find_struct(name))
                    .filter(|ty| matches!(ty, Type::Struct(s) if s.id == declared.id));
                if let Some(known) = known {
                    known
                } else {
                    let mut fields: Vec<(Name, Type)> = Vec::new();
                    for field in &declared.fields {
                        if fields.iter().any(|(n, _)| *n == field.name) {
                            return error(field.line, format!("'{}' : redefinition", field.name));
                        }
                        let ty = self.resolve(&field.ty, None, field.line)?;
                        fields.push((field.name.clone(), ty));
                    }
                    let ty = Type::Struct(Arc::new(Struct {
                        name: declared.name.clone().unwrap_or_else(|| "".into()),
                        fields,
                        id: declared.id,
                    }));
                    if let (Some(name), Some(scope)) = (&declared.name, self.structs.last_mut()) {
                        scope.insert(name.clone(), ty.clone());
                    }
                    ty
                }
            }
        };
        for (rank, size) in written.arrays.iter().enumerate().rev() {
            let length = match size {
                Some(size) => self.constant_integer(size)?,
                None => match unsized_length.filter(|_| rank == 0) {
                    Some(length) => length,
                    None => return error(line, "an array size is expected"),
                },
            };
            if length == 0 || length.cast_signed() < 0 {
                return error(line, "array size must be greater than zero");
            }
            if ty == Type::Void {
                return error(line, "'void' cannot be in an array");
            }
            ty = Type::Array(Arc::new(ty), length);
        }
        if ty.slots() > MAX_VARIABLE {
            return error(line, "variable too large");
        }
        Ok(ty)
    }

    // ---- Variables ----------------------------------------------------------------

    fn insert(&mut self, name: &Name, symbol: Symbol, line: u32) -> Result<()> {
        if name.starts_with("gl_") {
            return error(line, format!("'{name}' : reserved name"));
        }
        let Some(scope) = self.scopes.last_mut() else {
            return Ok(());
        };
        if scope.insert(name.clone(), symbol).is_some() {
            return error(line, format!("'{name}' : redefinition"));
        }
        Ok(())
    }

    /// A variable that changes, without a value yet.
    fn variable(&mut self, ty: &Type, line: u32) -> Result<Symbol> {
        let count = ty.slots();
        let first = if self.scopes.len() == 1 {
            self.statics(count, line)?
        } else {
            self.temporaries(count, line)?
        };
        let registers = first..first + u32::try_from(count).unwrap_or(0);
        self.mutable.extend(registers.clone());
        Ok(Symbol {
            ty: ty.clone(),
            slots: registers.map(Slot::Reg).collect(),
            level: self.open.len(),
            writable: true,
            constant: false,
        })
    }

    fn clear(&mut self, symbol: &Symbol) {
        let zero = self.register(Slot::Const(0));
        for slot in &symbol.slots {
            if let Slot::Reg(r) = slot {
                self.push(Op::Mov, *r, zero, 0, 0);
            }
        }
    }

    fn declare(&mut self, declaration: &Declaration) -> Result<()> {
        let line = declaration.line;
        let name = &declaration.name;
        // The size of `float a[] = …` is that of the value.
        let init = match &declaration.init {
            Some(init) => Some(self.expr(init)?),
            None => None,
        };
        let length = match init.as_ref().map(|v| &v.ty) {
            Some(Type::Array(_, n)) => Some(*n),
            _ => None,
        };
        let ty = self.resolve(&declaration.ty, length, line)?;
        if ty == Type::Void {
            return error(line, format!("'{name}' : a variable cannot be void"));
        }
        let global = self.scopes.len() == 1;
        let qualifiers = declaration.qualifiers;
        if let Some(init) = &init
            && init.ty != ty
        {
            return error(
                line,
                format!("'=' : cannot convert from '{}' to '{ty}'", init.ty),
            );
        }
        match qualifiers.storage {
            Storage::None | Storage::Const => {}
            Storage::Uniform if global => return self.uniform(declaration, &ty),
            _ if global => return self.interface(declaration, &ty),
            _ => return error(line, "this qualifier is for global variables"),
        }
        if ty.has_sampler() {
            return error(line, format!("'{name}' : samplers must be uniform"));
        }
        let constant = qualifiers.storage == Storage::Const;
        if constant && init.is_none() {
            return error(line, format!("'{name}' : a constant needs a value"));
        }
        let Some(mut init) = init else {
            let symbol = self.variable(&ty, line)?;
            if global {
                self.zeroed
                    .extend(symbol.slots.iter().filter_map(|s| match s {
                        Slot::Reg(r) => Some(*r),
                        _ => None,
                    }));
            } else {
                self.clear(&symbol);
            }
            return self.insert(name, symbol, line);
        };
        if !constant && self.unit.assigned.contains(name) {
            let symbol = self.variable(&ty, line)?;
            self.copy(&symbol.slots, &init.slots, Op::Mov);
            return self.insert(name, symbol, line);
        }
        self.stabilize(&mut init);
        let symbol = Symbol {
            ty,
            slots: init.slots,
            level: self.open.len(),
            writable: false,
            constant,
        };
        self.insert(name, symbol, line)
    }

    /// Moves `from` to the registers `to`.
    fn copy(&mut self, to: &[Slot], from: &[Slot], op: Op) {
        let mut from = from.to_vec();
        // `v.xy = v.yx`: a source must be read before it is overwritten.
        let clash = from
            .iter()
            .enumerate()
            .any(|(i, s)| to[..i.min(to.len())].contains(s));
        if clash {
            let mut val = Val {
                ty: Type::Void,
                slots: from,
            };
            self.stabilize(&mut val);
            from = val.slots;
        }
        for (to, from) in to.iter().zip(from) {
            if let Slot::Reg(dst) = *to
                && *to != from
            {
                let a = self.register(from);
                self.push(op, dst, a, 0, 0);
            }
        }
    }

    fn take_words(&mut self, count: usize, line: u32) -> Result<u32> {
        let first = self.uniform_words;
        self.uniform_words = first.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        // 4,096 vectors, what `MAX_VERTEX_UNIFORM_VECTORS` may reach, and
        // as many for the blocks.
        if self.uniform_words > 1 << 18 {
            return error(line, "too many uniforms");
        }
        Ok(first)
    }

    /// Leaves of a uniform of type `ty`.
    fn uniform_leaves(&mut self, name: String, ty: &Type, rank: u32) {
        match ty {
            Type::Struct(s) => {
                let mut rank = rank;
                for (field, ty) in &s.fields {
                    self.uniform_leaves(format!("{name}.{field}"), ty, rank);
                    rank += u32::try_from(ty.slots()).unwrap_or(0);
                }
            }
            Type::Array(of, n) if matches!(**of, Type::Struct(_) | Type::Array(..)) => {
                let size = u32::try_from(of.slots()).unwrap_or(0);
                for i in 0..*n {
                    self.uniform_leaves(format!("{name}[{i}]"), of, rank + i * size);
                }
            }
            Type::Array(of, n) => self.uniforms.push(UniformDecl {
                name,
                ty: (**of).clone(),
                array: Some(*n),
                rank,
                used: false,
            }),
            _ => self.uniforms.push(UniformDecl {
                name,
                ty: ty.clone(),
                array: None,
                rank,
                used: false,
            }),
        }
    }

    fn uniform(&mut self, declaration: &Declaration, ty: &Type) -> Result<()> {
        let line = declaration.line;
        if declaration.init.is_some() {
            return error(line, "a uniform cannot have an initial value");
        }
        let rank = self.take_words(ty.slots(), line)?;
        self.uniform_leaves(declaration.name.to_string(), ty, rank);
        if self.uniforms.len() > 1 << 14 {
            return error(line, "too many uniforms");
        }
        let symbol = Symbol {
            ty: ty.clone(),
            slots: (0..ty.slots())
                .map(|i| Slot::Uniform(rank + u32::try_from(i).unwrap_or(0)))
                .collect(),
            level: 0,
            writable: false,
            constant: false,
        };
        self.insert(&declaration.name, symbol, line)
    }

    fn block(&mut self, block: &Block) -> Result<()> {
        let line = block.line;
        let mut fields = Vec::new();
        for field in &block.fields {
            let ty = self.resolve(&field.ty, None, field.line)?;
            if ty.has_sampler() {
                return error(field.line, "a sampler cannot be in a block");
            }
            let row_major = field.qualifiers.row_major.unwrap_or(block.row_major);
            fields.push((field.name.clone(), ty, row_major));
        }
        let array = match block.arrays.as_slice() {
            [] => None,
            [Some(size)] => Some(self.constant_integer(size)?),
            _ => return error(line, "invalid array of blocks"),
        };
        let mut layout = Layout::default();
        for (name, ty, row_major) in &fields {
            layout.add(name, ty, *row_major);
        }
        let size = layout.offset.next_multiple_of(16);
        let words = layout.words.len();
        let count = array.unwrap_or(1);
        if count == 0 || count > 64 || size > 1 << 18 {
            return error(line, "block too large");
        }
        let rank = self.take_words(words * count as usize, line)?;
        let element = Type::Struct(Arc::new(Struct {
            name: block.name.clone(),
            fields: fields
                .iter()
                .map(|(n, t, _)| (n.clone(), t.clone()))
                .collect(),
            id: usize::MAX - self.blocks.len(),
        }));
        let slot = |i: usize| Slot::Uniform(rank + u32::try_from(i).unwrap_or(0));
        if let Some(instance) = &block.instance {
            let ty = match array {
                Some(n) => Type::Array(Arc::new(element), n),
                None => element,
            };
            let symbol = Symbol {
                slots: (0..ty.slots()).map(slot).collect(),
                ty,
                level: 0,
                writable: false,
                constant: false,
            };
            self.insert(instance, symbol, line)?;
        } else {
            let mut at = 0;
            for (name, ty, _) in &fields {
                let symbol = Symbol {
                    slots: (at..at + ty.slots()).map(slot).collect(),
                    ty: ty.clone(),
                    level: 0,
                    writable: false,
                    constant: false,
                };
                at += ty.slots();
                self.insert(name, symbol, line)?;
            }
        }
        // Members of a named instance are known as `Block.member`.
        if block.instance.is_some() {
            for member in &mut layout.members {
                member.name = format!("{}.{}", block.name, member.name);
            }
        }
        self.blocks.push(BlockDecl {
            name: block.name.to_string(),
            array,
            size,
            members: layout.members,
            words: layout.words,
            rank,
            used: false,
        });
        Ok(())
    }

    /// Input or output of the stage.
    fn interface(&mut self, declaration: &Declaration, ty: &Type) -> Result<()> {
        let line = declaration.line;
        let qualifiers = declaration.qualifiers;
        if declaration.init.is_some() {
            return error(line, "this variable cannot have an initial value");
        }
        let input = match (qualifiers.storage, self.stage, self.version) {
            (Storage::In, Stage::Vertex, _) | (Storage::In, Stage::Fragment, 300) => true,
            (Storage::Out, _, 300) => false,
            (Storage::Varying, stage, 100) => stage == Stage::Fragment,
            _ => return error(line, "this qualifier is not allowed here"),
        };
        if ty.has_sampler() || ty.base() == Some(Base::Bool) {
            return error(line, format!("'{}' : invalid type", declaration.name));
        }
        let count = ty.slots();
        let register = self.statics(count, line)?;
        let registers = register..register + u32::try_from(count).unwrap_or(0);
        if !input {
            self.mutable.extend(registers.clone());
            self.zeroed.extend(registers.clone());
        }
        let io = Io {
            name: declaration.name.to_string(),
            ty: ty.clone(),
            register,
            location: qualifiers.location,
            flat: qualifiers.flat,
            used: !input,
        };
        let list = if input {
            &mut self.inputs
        } else {
            &mut self.outputs
        };
        list.push(io);
        let words: usize = list
            .iter()
            .map(|io| io.ty.slots().next_multiple_of(4))
            .sum();
        if words > MAX_VARYING_COMPONENTS {
            return error(line, "too many inputs or outputs");
        }
        let symbol = Symbol {
            ty: ty.clone(),
            slots: registers.map(Slot::Reg).collect(),
            level: 0,
            writable: !input,
            constant: false,
        };
        self.insert(&declaration.name, symbol, line)
    }

    /// Built-in variable or constant called `name`.
    fn builtin(&mut self, name: &str, line: u32) -> Result<Option<Symbol>> {
        let constant = |value: i32| {
            Ok(Some(Symbol {
                ty: INT,
                slots: vec![Slot::Const(value.cast_unsigned())],
                level: 0,
                writable: false,
                constant: true,
            }))
        };
        let modern = self.version >= 300;
        match name {
            "gl_MaxVertexAttribs" => return constant(16),
            "gl_MaxVertexUniformVectors" | "gl_MaxFragmentUniformVectors" => return constant(1024),
            "gl_MaxVaryingVectors" if !modern => return constant(30),
            "gl_MaxVertexOutputVectors" | "gl_MaxFragmentInputVectors" if modern => {
                return constant(30);
            }
            "gl_MaxVertexTextureImageUnits" | "gl_MaxTextureImageUnits" => return constant(16),
            "gl_MaxCombinedTextureImageUnits" => return constant(32),
            "gl_MaxDrawBuffers" => return constant(8),
            "gl_MinProgramTexelOffset" if modern => return constant(-8),
            "gl_MaxProgramTexelOffset" if modern => return constant(7),
            "gl_DepthRange" => {
                let rank = self.take_words(3, line)?;
                self.special.depth_range = Some(rank);
                let field = |name: &str| (Name::from(name), FLOAT);
                return Ok(Some(Symbol {
                    ty: Type::Struct(Arc::new(Struct {
                        name: "gl_DepthRangeParameters".into(),
                        fields: vec![field("near"), field("far"), field("diff")],
                        id: 0,
                    })),
                    slots: (rank..rank + 3).map(Slot::Uniform).collect(),
                    level: 0,
                    writable: false,
                    constant: false,
                }));
            }
            _ => {}
        }
        let vector = |n| Type::Vec(Base::Float, n);
        let data = Type::Array(Arc::new(vector(4)), 8);
        let vertex = self.stage == Stage::Vertex;
        let special = &mut self.special;
        let (ty, field, writable) = match name {
            "gl_Position" if vertex => (vector(4), &mut special.position, true),
            "gl_PointSize" if vertex => (FLOAT, &mut special.point_size, true),
            "gl_VertexID" if vertex && modern => (INT, &mut special.vertex_id, false),
            "gl_InstanceID" if vertex && modern => (INT, &mut special.instance_id, false),
            "gl_FragCoord" if !vertex => (vector(4), &mut special.frag_coord, false),
            "gl_FrontFacing" if !vertex => (BOOL, &mut special.front_facing, false),
            "gl_PointCoord" if !vertex => (vector(2), &mut special.point_coord, false),
            "gl_FragDepth" if !vertex && modern => (FLOAT, &mut special.frag_depth, true),
            "gl_FragDepthEXT" if !vertex && !modern => (FLOAT, &mut special.frag_depth, true),
            "gl_FragColor" if !vertex && !modern => (vector(4), &mut special.frag_color, true),
            "gl_FragData" if !vertex && !modern => (data, &mut special.frag_data, true),
            _ => return Ok(None),
        };
        let count = u32::try_from(ty.slots()).unwrap_or(0);
        let first = self.statics | STATIC;
        self.statics += count;
        *field = Some(first);
        if writable {
            self.mutable.extend(first..first + count);
            self.zeroed.extend(first..first + count);
        }
        Ok(Some(Symbol {
            ty,
            slots: (first..first + count).map(Slot::Reg).collect(),
            level: 0,
            writable,
            constant: false,
        }))
    }

    fn lookup(&mut self, name: &Name, line: u32) -> Result<Symbol> {
        if let Some(found) = self.scopes.iter().rev().find_map(|s| s.get(name)) {
            return Ok(found.clone());
        }
        if name.starts_with("gl_")
            && let Some(symbol) = self.builtin(name, line)?
        {
            self.scopes[0].insert(name.clone(), symbol.clone());
            return Ok(symbol);
        }
        error(line, format!("'{name}' : undeclared identifier"))
    }

    // ---- Places -------------------------------------------------------------------

    fn place(&mut self, expr: &Expr) -> Result<Place> {
        let line = expr.line;
        match &expr.kind {
            ExprKind::Name(name) => {
                let symbol = self.lookup(name, line)?;
                // All the components of an array are copied.
                self.work += symbol.slots.len() / 16;
                Ok(Place {
                    ty: symbol.ty,
                    slots: symbol.slots,
                    dynamic: None,
                    level: symbol.level,
                    writable: symbol.writable,
                })
            }
            ExprKind::Field(of, field) => {
                let mut place = self.place(of)?;
                let (ty, picked) = match &place.ty {
                    Type::Struct(s) => {
                        let mut at = 0;
                        let mut found = None;
                        for (name, ty) in &s.fields {
                            if name == field {
                                found = Some((ty.clone(), (at..at + ty.slots()).collect()));
                                break;
                            }
                            at += ty.slots();
                        }
                        match found {
                            Some(found) => found,
                            None => return error(line, format!("'{field}' : no such member")),
                        }
                    }
                    Type::Vec(base, n) if *n > 1 => {
                        let Some(picked) = swizzle(field, *n) else {
                            return error(line, format!("'{field}' : invalid components"));
                        };
                        let count = u8::try_from(picked.len()).unwrap_or(4);
                        (Type::Vec(*base, count), picked)
                    }
                    ty => return error(line, format!("'{field}' : '{ty}' has no members")),
                };
                if matches!(place.ty, Type::Vec(..)) {
                    let mut seen = [false; 4];
                    for i in &picked {
                        // `v.xx` can be read but not written.
                        place.writable &= !std::mem::replace(&mut seen[*i], true);
                    }
                }
                place.slots = picked.iter().map(|i| place.slots[*i]).collect();
                place.ty = ty;
                Ok(place)
            }
            ExprKind::Index(of, index) => {
                let mut place = self.place(of)?;
                let (element, count) = match &place.ty {
                    Type::Array(of, n) => ((**of).clone(), *n),
                    Type::Mat(c, r) => (Type::Vec(Base::Float, *r), u32::from(*c)),
                    Type::Vec(base, n) if *n > 1 => (Type::Vec(*base, 1), u32::from(*n)),
                    ty => return error(line, format!("'[]' : '{ty}' cannot be indexed")),
                };
                let written = index;
                let index = self.expr(index)?;
                let Type::Vec(base @ (Base::Int | Base::Uint), 1) = index.ty else {
                    return error(line, "'[]' : an integer is expected");
                };
                let size = element.slots();
                place.ty = element;
                if let Slot::Const(i) = index.slots[0] {
                    // A variable whose value is known here is still a
                    // variable: its value is clamped, as when it runs.
                    let i = if i < count {
                        i
                    } else if !self.is_constant(written) {
                        clamped(i, base, count)
                    } else {
                        return error(
                            line,
                            format!("'[]' : index {} out of range", i.cast_signed()),
                        );
                    };
                    let at = i as usize * size;
                    place.slots = place.slots[at..at + size].to_vec();
                    return Ok(place);
                }
                let stride = u32::try_from(size).unwrap_or(1);
                let last = Slot::Const(count - 1);
                let index = match base {
                    Base::Int => self.emit(Op::MaxI, &[index.slots[0], Slot::Const(0)]),
                    _ => index.slots[0],
                };
                let index = self.emit(Op::MinU, &[index, last]);
                let index = self.emit(Op::MulI, &[index, Slot::Const(stride)]);
                let end = self.contiguous(&mut place, line)?;
                let index = match place.dynamic {
                    Some((before, _)) => self.emit(Op::AddI, &[before, index]),
                    None => index,
                };
                place.dynamic = Some((index, end));
                place.slots.truncate(size);
                Ok(place)
            }
            _ => {
                let val = self.expr(expr)?;
                Ok(Place {
                    ty: val.ty,
                    slots: val.slots,
                    dynamic: None,
                    level: 0,
                    writable: false,
                })
            }
        }
    }

    /// A constant expression, for the language: made of literals, of
    /// constants and of built-in functions.
    fn is_constant(&mut self, expr: &Expr) -> bool {
        let own = match &expr.kind {
            ExprKind::Name(name) => self.lookup(name, expr.line).is_ok_and(|s| s.constant),
            ExprKind::Call(name, _) => !self.functions.contains_key(name),
            ExprKind::Assign(..) | ExprKind::Step { .. } => false,
            _ => true,
        };
        own && children(expr).into_iter().all(|e| self.is_constant(e))
    }

    /// Makes sure the components of `place` are side by side, and gives the
    /// end of the registers (or uniforms) they are in.
    fn contiguous(&mut self, place: &mut Place, line: u32) -> Result<u32> {
        if let Some((_, end)) = place.dynamic {
            return Ok(end);
        }
        let count = u32::try_from(place.slots.len()).unwrap_or(0);
        let follow = |slots: &[Slot]| match slots {
            [Slot::Uniform(first), rest @ ..] => rest
                .iter()
                .zip(first + 1..)
                .all(|(s, rank)| *s == Slot::Uniform(rank))
                .then_some(first + count),
            [Slot::Reg(first), rest @ ..] => rest
                .iter()
                .zip(first + 1..)
                .all(|(s, r)| *s == Slot::Reg(r))
                .then_some(first + count),
            _ => None,
        };
        // Only those of one variable are known to stay side by side.
        let kept = match place.slots.first() {
            Some(Slot::Reg(r)) if r & STATIC == 0 => self
                .groups
                .range(..=r)
                .next_back()
                .is_some_and(|(first, size)| r + count <= first + size),
            _ => true,
        };
        if kept && let Some(end) = follow(&place.slots) {
            return Ok(end);
        }
        if let Some(first) = self.tables.get(&place.slots) {
            place.slots = (*first..first + count).map(Slot::Reg).collect();
            place.writable = false;
            return Ok(first + count);
        }
        // An input, a value or a table of constants: copied.
        let fixed = place.slots.iter().all(|s| self.is_fixed(*s));
        let first = if fixed {
            let first = self.statics(place.slots.len(), line)?;
            self.tables.insert(place.slots.clone(), first);
            first
        } else {
            self.temporaries(place.slots.len(), line)?
        };
        for (dst, slot) in (first..).zip(place.slots.clone()) {
            let a = self.register(slot);
            if fixed {
                self.preamble.push(Inst {
                    op: Op::Mov,
                    dst,
                    a,
                    b: 0,
                    c: 0,
                });
            } else {
                self.push(Op::Mov, dst, a, 0, 0);
            }
        }
        place.slots = (first..first + count).map(Slot::Reg).collect();
        place.writable = false;
        Ok(first + count)
    }

    fn load(&mut self, place: &Place) -> Val {
        let slots = match place.dynamic {
            None => place.slots.clone(),
            Some((index, end)) => {
                let index = self.register(index);
                place
                    .slots
                    .iter()
                    .map(|slot| {
                        let dst = self.temporaries;
                        self.temporaries += 1;
                        match slot {
                            Slot::Uniform(rank) => {
                                // Any element may be read.
                                self.used_uniforms.insert(*rank);
                                self.push(Op::LoadUniform, dst, index, *rank, end - rank);
                            }
                            Slot::Reg(r) => {
                                self.used_statics.insert(*r);
                                self.push(Op::LoadReg, dst, index, *r, end - r);
                            }
                            Slot::Const(_) => {}
                        }
                        Slot::Reg(dst)
                    })
                    .collect()
            }
        };
        Val {
            ty: place.ty.clone(),
            slots,
        }
    }

    fn store(&mut self, place: &Place, val: &Val, line: u32) -> Result<()> {
        if !place.writable {
            return error(line, "'=' : this expression cannot be assigned");
        }
        if place.ty != val.ty {
            return error(
                line,
                format!("'=' : cannot convert from '{}' to '{}'", val.ty, place.ty),
            );
        }
        if let Some((index, end)) = place.dynamic {
            let index = self.register(index);
            for (slot, value) in place.slots.iter().zip(&val.slots) {
                if let Slot::Reg(dst) = *slot {
                    let b = self.register(*value);
                    self.push(Op::StoreReg, dst, index, b, end - dst);
                }
            }
            return Ok(());
        }
        let op = if place.level < self.open.len() {
            Op::MovMasked
        } else {
            Op::Mov
        };
        self.copy(&place.slots, &val.slots, op);
        Ok(())
    }

    // ---- Expressions --------------------------------------------------------------

    /// The expression writes to a variable, or costs enough to be skipped
    /// when its value is not needed.
    fn heavy(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Assign(..) | ExprKind::Step { .. } => true,
            ExprKind::Call(name, _) if !builtins::is_light(name) => true,
            _ => children(expr).into_iter().any(Self::heavy),
        }
    }

    pub(crate) fn convert(&mut self, slot: Slot, from: Base, to: Base) -> Slot {
        let zero = Slot::Const(0);
        match (from, to) {
            _ if from == to => slot,
            (Base::Int, Base::Uint) | (Base::Uint, Base::Int) => slot,
            (Base::Float, Base::Int) => self.emit(Op::FloatToInt, &[slot]),
            (Base::Float, Base::Uint) => self.emit(Op::FloatToUint, &[slot]),
            (Base::Int, _) if to == Base::Float => self.emit(Op::IntToFloat, &[slot]),
            (Base::Uint, _) if to == Base::Float => self.emit(Op::UintToFloat, &[slot]),
            (Base::Bool, Base::Float) => self.emit(Op::And, &[slot, Slot::Const(1.0f32.to_bits())]),
            (Base::Bool, _) => self.emit(Op::And, &[slot, Slot::Const(1)]),
            (Base::Float, _) => self.emit(Op::Ne, &[slot, zero]),
            _ => self.emit(Op::NeI, &[slot, zero]),
        }
    }

    fn construct(&mut self, ty: Type, args: &[Val], line: u32) -> Result<Val> {
        let wrong = |why: &str| error(line, format!("'{ty}' constructor : {why}"));
        match &ty {
            Type::Array(of, n) => {
                if args.len() != *n as usize || args.iter().any(|a| a.ty != **of) {
                    return wrong("wrong elements");
                }
            }
            Type::Struct(s) => {
                if args.len() != s.fields.len()
                    || args.iter().zip(&s.fields).any(|(a, (_, ty))| a.ty != *ty)
                {
                    return wrong("wrong members");
                }
            }
            Type::Vec(..) | Type::Mat(..) => {}
            _ => return wrong("cannot be built"),
        }
        let (Some(to), count) = (ty.base(), ty.slots()) else {
            let slots = args.iter().flat_map(|a| a.slots.iter().copied()).collect();
            return Ok(Val { ty, slots });
        };
        if args.is_empty() {
            return wrong("not enough values");
        }
        // A matrix from a matrix: the rest is that of the identity.
        if let (
            Type::Mat(c, r),
            [
                Val {
                    ty: Type::Mat(from_c, from_r),
                    slots,
                },
            ],
        ) = (&ty, args)
        {
            let mut out = Vec::new();
            for column in 0..*c {
                for row in 0..*r {
                    out.push(if column < *from_c && row < *from_r {
                        slots[usize::from(column) * usize::from(*from_r) + usize::from(row)]
                    } else {
                        Slot::Const(if column == row { 1.0f32.to_bits() } else { 0 })
                    });
                }
            }
            return Ok(Val { ty, slots: out });
        }
        let mut given = Vec::new();
        for (rank, arg) in args.iter().enumerate() {
            let Some(from) = arg.ty.base() else {
                return wrong("wrong value");
            };
            if matches!(ty, Type::Mat(..)) && matches!(arg.ty, Type::Mat(..)) {
                return wrong("a matrix must be the only value");
            }
            if given.len() >= count && rank > 0 {
                return wrong("too many values");
            }
            for slot in &arg.slots {
                let slot = self.convert(*slot, from, to);
                given.push(slot);
            }
        }
        let scalar = args.len() == 1 && args[0].ty.is_scalar();
        let slots = match &ty {
            Type::Vec(..) if scalar => vec![given[0]; count],
            Type::Mat(c, r) if scalar => (0..*c)
                .flat_map(|column| (0..*r).map(move |row| column == row))
                .map(|diagonal| if diagonal { given[0] } else { Slot::Const(0) })
                .collect(),
            _ if given.len() < count => return wrong("not enough values"),
            Type::Mat(..) if given.len() > count => return wrong("too many values"),
            _ => {
                given.truncate(count);
                given
            }
        };
        Ok(Val { ty, slots })
    }

    fn multiply(&mut self, a: &Val, b: &Val) -> Option<Val> {
        let column = |v: &Val, i: u8, rows: u8| {
            let (i, rows) = (usize::from(i), usize::from(rows));
            v.slots[i * rows..(i + 1) * rows].to_vec()
        };
        let row = |v: &Val, i: u8, rows: u8| {
            v.slots
                .iter()
                .skip(usize::from(i))
                .step_by(usize::from(rows))
                .copied()
                .collect::<Vec<_>>()
        };
        match (&a.ty, &b.ty) {
            (Type::Mat(c, r), Type::Mat(c2, r2)) if c == r2 => {
                let mut slots = Vec::new();
                for j in 0..*c2 {
                    let right = column(b, j, *r2);
                    for i in 0..*r {
                        let left = row(a, i, *r);
                        slots.push(self.dot(&left, &right));
                    }
                }
                Some(Val {
                    ty: Type::Mat(*c2, *r),
                    slots,
                })
            }
            (Type::Mat(c, r), Type::Vec(Base::Float, n)) if c == n => {
                let slots = (0..*r)
                    .map(|i| {
                        let left = row(a, i, *r);
                        self.dot(&left, &b.slots)
                    })
                    .collect();
                Some(Val {
                    ty: Type::Vec(Base::Float, *r),
                    slots,
                })
            }
            (Type::Vec(Base::Float, n), Type::Mat(c, r)) if n == r => {
                let slots = (0..*c)
                    .map(|i| {
                        let right = column(b, i, *r);
                        self.dot(&a.slots, &right)
                    })
                    .collect();
                Some(Val {
                    ty: Type::Vec(Base::Float, *c),
                    slots,
                })
            }
            _ => None,
        }
    }

    fn equal(&mut self, a: &Val, b: &Val) -> Slot {
        let mut bases = Vec::new();
        a.ty.bases(&mut bases);
        let mut result = Slot::Const(TRUE);
        for ((a, b), base) in a.slots.iter().zip(&b.slots).zip(bases) {
            let op = if base == Base::Float { Op::Eq } else { Op::EqI };
            let same = self.emit(op, &[*a, *b]);
            result = self.emit(Op::And, &[result, same]);
        }
        result
    }

    fn arithmetic(&mut self, operator: Binary, a: &Val, b: &Val, line: u32) -> Result<Val> {
        let wrong = || {
            error(
                line,
                format!(
                    "wrong operand types: no operation on '{}' and '{}'",
                    a.ty, b.ty
                ),
            )
        };
        let boolean = |slot| {
            Ok(Val {
                ty: BOOL,
                slots: vec![slot],
            })
        };
        if matches!(operator, Binary::Eq | Binary::Ne) {
            if a.ty != b.ty || a.ty.has_sampler() || a.ty == Type::Void {
                return wrong();
            }
            let same = self.equal(a, b);
            return boolean(if operator == Binary::Eq {
                same
            } else {
                self.emit(Op::Not, &[same])
            });
        }
        let (Some(base), Some(other)) = (a.ty.base(), b.ty.base()) else {
            return wrong();
        };
        if operator == Binary::LogicalXor {
            if a.ty != BOOL || b.ty != BOOL {
                return wrong();
            }
            return boolean(self.emit(Op::Xor, &[a.slots[0], b.slots[0]]));
        }
        if matches!(operator, Binary::Lt | Binary::Gt | Binary::Le | Binary::Ge) {
            if a.ty != b.ty || !a.ty.is_scalar() || base == Base::Bool {
                return wrong();
            }
            let (strict, swapped) = match operator {
                Binary::Lt => (true, false),
                Binary::Gt => (true, true),
                Binary::Le => (false, false),
                _ => (false, true),
            };
            let op = builtins::order(base, strict);
            let (a, b) = (a.slots[0], b.slots[0]);
            return boolean(self.emit(op, &if swapped { [b, a] } else { [a, b] }));
        }
        let shift = matches!(operator, Binary::Shl | Binary::Shr);
        if base == Base::Bool || other == Base::Bool || (base != other && !shift) {
            return wrong();
        }
        if operator == Binary::Mul
            && (matches!(a.ty, Type::Mat(..)) || matches!(b.ty, Type::Mat(..)))
            && !a.ty.is_scalar()
            && !b.ty.is_scalar()
        {
            return match self.multiply(a, b) {
                Some(val) => Ok(val),
                None => wrong(),
            };
        }
        let ty = if a.ty == b.ty || b.ty.is_scalar() {
            a.ty.clone()
        } else if a.ty.is_scalar() && !shift {
            b.ty.clone()
        } else if shift && a.slots.len() == b.slots.len() {
            a.ty.clone()
        } else {
            return wrong();
        };
        let op = match (operator, base) {
            (Binary::Add, Base::Float) => Op::Add,
            (Binary::Sub, Base::Float) => Op::Sub,
            (Binary::Mul, Base::Float) => Op::Mul,
            (Binary::Div, Base::Float) => Op::Div,
            (_, Base::Float) => return wrong(),
            (Binary::Add, _) => Op::AddI,
            (Binary::Sub, _) => Op::SubI,
            (Binary::Mul, _) => Op::MulI,
            (Binary::Div, Base::Int) => Op::DivI,
            (Binary::Div, _) => Op::DivU,
            _ if self.version < 300 => return wrong(),
            (Binary::Rem, Base::Int) => Op::RemI,
            (Binary::Rem, _) => Op::RemU,
            (Binary::And, _) => Op::And,
            (Binary::Or, _) => Op::Or,
            (Binary::Xor, _) => Op::Xor,
            (Binary::Shl, _) => Op::Shl,
            (Binary::Shr, Base::Int) => Op::ShrI,
            _ => Op::ShrU,
        };
        let slots = self.zip(op, &a.slots, &b.slots);
        Ok(Val { ty, slots })
    }

    /// Evaluates both operands; the first is copied if the second may
    /// change it.
    fn pair(&mut self, a: &Expr, b: &Expr) -> Result<(Val, Val)> {
        let mut left = self.expr(a)?;
        if Self::heavy(b) {
            self.stabilize(&mut left);
        }
        Ok((left, self.expr(b)?))
    }

    fn condition(&mut self, expr: &Expr) -> Result<Slot> {
        let val = self.expr(expr)?;
        if val.ty != BOOL {
            return error(expr.line, "a boolean expression is expected");
        }
        Ok(val.slots[0])
    }

    /// Value of `yes` or `no`, each evaluated only where it is needed.
    fn branches(
        &mut self,
        condition: Slot,
        yes: impl FnOnce(&mut Self) -> Result<Val>,
        no: impl FnOnce(&mut Self) -> Result<Val>,
        line: u32,
    ) -> Result<Val> {
        self.open_if(condition);
        let first = yes(self)?;
        // The result belongs to the code around the branch.
        let count = first.slots.len();
        let register = self.temporaries(count, line)?;
        let registers: Vec<Slot> = (register..).take(count).map(Slot::Reg).collect();
        self.copy(&registers, &first.slots, Op::MovMasked);
        self.open_else();
        let second = no(self)?;
        if first.ty != second.ty {
            return error(line, "'?:' : both values must have the same type");
        }
        self.copy(&registers, &second.slots, Op::MovMasked);
        self.close(Op::EndIf);
        Ok(Val {
            ty: first.ty,
            slots: registers,
        })
    }

    pub(crate) fn expr(&mut self, expr: &Expr) -> Result<Val> {
        let line = expr.line;
        self.work += 1;
        self.check_size(line)?;
        let constant = |ty, bits| {
            Ok(Val {
                ty,
                slots: vec![Slot::Const(bits)],
            })
        };
        match &expr.kind {
            ExprKind::Int(n) => constant(INT, n.cast_unsigned()),
            ExprKind::Uint(n) => constant(super::types::UINT, *n),
            ExprKind::Float(n) => constant(FLOAT, n.to_bits()),
            ExprKind::Bool(b) => constant(BOOL, if *b { TRUE } else { 0 }),
            ExprKind::Name(_) | ExprKind::Index(..) | ExprKind::Field(..) => {
                let place = self.place(expr)?;
                Ok(self.load(&place))
            }
            ExprKind::Length(of) => match self.place(of)?.ty {
                Type::Array(_, n) => constant(INT, n),
                _ => error(line, "'length' : an array is expected"),
            },
            ExprKind::Unary(operator, of) => {
                let val = self.expr(of)?;
                let op = match (operator, val.ty.base()) {
                    (Unary::Plus, Some(Base::Float | Base::Int | Base::Uint)) => return Ok(val),
                    (Unary::Minus, Some(Base::Float)) => Op::Neg,
                    (Unary::Minus, Some(Base::Int | Base::Uint)) => {
                        let slots = self.zip(Op::SubI, &[Slot::Const(0)], &val.slots);
                        return Ok(Val { ty: val.ty, slots });
                    }
                    (Unary::Not, _) if val.ty == BOOL => Op::Not,
                    (Unary::BitNot, Some(Base::Int | Base::Uint)) if self.version >= 300 => Op::Not,
                    _ => return error(line, format!("wrong operand type '{}'", val.ty)),
                };
                let slots = self.map(op, &val.slots);
                Ok(Val { ty: val.ty, slots })
            }
            ExprKind::Step {
                target,
                delta,
                prefix,
            } => {
                let place = self.place(target)?;
                let mut before = self.load(&place);
                let (op, one) = match before.ty.base() {
                    Some(Base::Float) => (Op::Add, f32::from(*delta).to_bits()),
                    Some(Base::Int | Base::Uint) => (Op::AddI, i32::from(*delta).cast_unsigned()),
                    _ => return error(line, "'++' : wrong operand type"),
                };
                if !prefix {
                    self.stabilize(&mut before);
                }
                let slots = self.zip(op, &before.slots, &[Slot::Const(one)]);
                let after = Val {
                    ty: before.ty.clone(),
                    slots,
                };
                self.store(&place, &after, line)?;
                Ok(if *prefix { after } else { before })
            }
            ExprKind::Binary(Binary::LogicalAnd | Binary::LogicalOr, a, b) => {
                let and = matches!(expr.kind, ExprKind::Binary(Binary::LogicalAnd, ..));
                let mut left = self.condition(a)?;
                if let Slot::Const(bits) = left {
                    if (bits == TRUE) != and {
                        return constant(BOOL, bits);
                    }
                    left = self.condition(b)?;
                } else if Self::heavy(b) {
                    let known = Val {
                        ty: BOOL,
                        slots: vec![Slot::Const(if and { 0 } else { TRUE })],
                    };
                    let right = |g: &mut Self| {
                        let slot = g.condition(b)?;
                        Ok(Val {
                            ty: BOOL,
                            slots: vec![slot],
                        })
                    };
                    return if and {
                        self.branches(left, right, |_| Ok(known), line)
                    } else {
                        self.branches(left, |_| Ok(known), right, line)
                    };
                } else {
                    let right = self.condition(b)?;
                    left = self.emit(if and { Op::And } else { Op::Or }, &[left, right]);
                }
                Ok(Val {
                    ty: BOOL,
                    slots: vec![left],
                })
            }
            ExprKind::Binary(operator, a, b) => {
                let (left, right) = self.pair(a, b)?;
                self.arithmetic(*operator, &left, &right, line)
            }
            ExprKind::Assign(operator, target, value) => {
                // The index of the target is read first, then the value.
                let (place, val) = match operator {
                    None => {
                        let val = self.expr(value)?;
                        (self.place(target)?, val)
                    }
                    Some(operator) => {
                        let val = self.expr(value)?;
                        let place = self.place(target)?;
                        let before = self.load(&place);
                        let val = self.arithmetic(*operator, &before, &val, line)?;
                        (place, val)
                    }
                };
                self.store(&place, &val, line)?;
                Ok(val)
            }
            ExprKind::Ternary(condition, yes, no) => {
                let condition = self.condition(condition)?;
                if let Slot::Const(bits) = condition {
                    return self.expr(if bits == 0 { no } else { yes });
                }
                if Self::heavy(yes) || Self::heavy(no) {
                    return self.branches(condition, |g| g.expr(yes), |g| g.expr(no), line);
                }
                let (yes, no) = (self.expr(yes)?, self.expr(no)?);
                if yes.ty != no.ty {
                    return error(line, "'?:' : both values must have the same type");
                }
                let slots = yes
                    .slots
                    .iter()
                    .zip(&no.slots)
                    .map(|(a, b)| self.emit(Op::Select, &[condition, *a, *b]))
                    .collect();
                Ok(Val { ty: yes.ty, slots })
            }
            ExprKind::Comma(a, b) => {
                self.expr(a)?;
                self.expr(b)
            }
            ExprKind::Construct(written, args) => {
                let args = self.arguments(args)?;
                let count = u32::try_from(args.len()).ok();
                let ty = self.resolve(written, count, line)?;
                self.construct(ty, &args, line)
            }
            ExprKind::Call(name, args) => self.call(name, args, line),
        }
    }

    fn arguments(&mut self, args: &[Expr]) -> Result<Vec<Val>> {
        let mut out = Vec::with_capacity(args.len());
        for (rank, arg) in args.iter().enumerate() {
            let mut val = self.expr(arg)?;
            if args[rank + 1..].iter().any(Self::heavy) {
                self.stabilize(&mut val);
            }
            out.push(val);
        }
        Ok(out)
    }

    // ---- Functions ----------------------------------------------------------------

    fn call(&mut self, name: &Name, args: &[Expr], line: u32) -> Result<Val> {
        if let Some(candidates) = self.functions.get(name).cloned() {
            return self.call_user(name, &candidates, args, line);
        }
        if &**name == "modf"
            && self.version >= 300
            && let [x, whole] = args
        {
            let x = self.expr(x)?;
            let place = self.place(whole)?;
            let part = Val {
                slots: self.map(Op::Trunc, &x.slots),
                ty: x.ty.clone(),
            };
            let slots = self.zip(Op::Sub, &x.slots, &part.slots);
            self.store(&place, &part, line)?;
            return Ok(Val { ty: x.ty, slots });
        }
        let values = self.arguments(args)?;
        match builtins::call(self, name, &values, line)? {
            Some(val) => Ok(val),
            None => {
                let types: Vec<String> = values.iter().map(|v| v.ty.to_string()).collect();
                error(
                    line,
                    format!(
                        "'{name}' : no matching overloaded function found ({})",
                        types.join(", ")
                    ),
                )
            }
        }
    }

    fn call_user(
        &mut self,
        name: &Name,
        candidates: &[Arc<Function>],
        args: &[Expr],
        line: u32,
    ) -> Result<Val> {
        if self.call_stack.contains(name) && candidates.len() == 1
            || self.call_stack.len() >= MAX_CALL_DEPTH
        {
            return error(line, format!("'{name}' : recursion is not allowed"));
        }
        // Arguments are evaluated once, as places: any may be written to.
        let mut places = Vec::with_capacity(args.len());
        for (rank, arg) in args.iter().enumerate() {
            let mut place = self.place(arg)?;
            if !place.writable && args[rank + 1..].iter().any(Self::heavy) {
                let mut val = self.load(&place);
                self.stabilize(&mut val);
                place.slots = val.slots;
                place.dynamic = None;
            }
            places.push(place);
        }
        let mut found = None;
        for candidate in candidates.iter().rev() {
            if candidate.params.len() != places.len() {
                continue;
            }
            let mut types = Vec::new();
            for param in &candidate.params {
                types.push(self.resolve(&param.ty, None, param.line)?);
            }
            if types.iter().zip(&places).all(|(ty, place)| *ty == place.ty) {
                // A prototype gives way to the definition.
                found = Some((candidate.clone(), types));
                if candidate.body.is_some() {
                    break;
                }
            }
        }
        let Some((function, types)) = found else {
            let types: Vec<String> = places.iter().map(|p| p.ty.to_string()).collect();
            return error(
                line,
                format!(
                    "'{name}' : no matching overloaded function found ({})",
                    types.join(", ")
                ),
            );
        };
        if function.body.is_none() {
            return error(line, format!("'{name}' : function has no body"));
        }
        let writes = function
            .params
            .iter()
            .any(|p| matches!(p.qualifiers.storage, Storage::Out | Storage::InOut));
        let mut params = HashMap::new();
        let mut outputs = Vec::new();
        // Built in the scope of the callee: these are local variables.
        let hidden = self.scopes.split_off(1);
        let hidden_structs = self.structs.split_off(1);
        self.scopes.push(HashMap::new());
        for ((param, ty), place) in function.params.iter().zip(&types).zip(places) {
            let output = matches!(param.qualifiers.storage, Storage::Out | Storage::InOut);
            let written = self.unit.assigned.contains(&param.name);
            let mut symbol = if output || (written && !ty.has_sampler()) {
                let symbol = self.variable(ty, line)?;
                if param.qualifiers.storage == Storage::Out {
                    self.clear(&symbol);
                } else {
                    let val = self.load(&place);
                    self.copy(&symbol.slots, &val.slots, Op::Mov);
                }
                symbol
            } else {
                let mut val = self.load(&place);
                let global = val
                    .slots
                    .iter()
                    .any(|s| matches!(s, Slot::Reg(r) if r & STATIC != 0));
                if writes || global {
                    self.stabilize(&mut val);
                }
                Symbol {
                    ty: val.ty,
                    slots: val.slots,
                    level: 0,
                    writable: false,
                    constant: false,
                }
            };
            if output {
                if !place.writable {
                    return error(line, format!("'{name}' : an output needs a variable"));
                }
                outputs.push((place, symbol.clone()));
            }
            if param.qualifiers.constant {
                symbol.writable = false;
            }
            if !param.name.is_empty() && params.insert(param.name.clone(), symbol).is_some() {
                return error(param.line, format!("'{}' : redefinition", param.name));
            }
        }
        if let Some(scope) = self.scopes.last_mut() {
            *scope = params;
        }
        self.call_stack.push(name.clone());
        let result = self.expand(&function, line)?;
        self.call_stack.pop();
        self.scopes.truncate(1);
        self.scopes.extend(hidden);
        self.structs.truncate(1);
        self.structs.extend(hidden_structs);
        for (place, symbol) in outputs {
            let val = Val {
                ty: symbol.ty,
                slots: symbol.slots,
            };
            self.store(&place, &val, line)?;
        }
        Ok(result)
    }

    /// Body of `function`, its parameters being in scope.
    fn expand(&mut self, function: &Arc<Function>, line: u32) -> Result<Val> {
        let body = function.body.as_deref().unwrap_or(&[]);
        let returns_type = self.resolve(&function.returns, None, function.line)?;
        let count = returns(body);
        let simple = count == 0 || (count == 1 && matches!(body.last(), Some(Stmt::Return(..))));
        let result = if simple || returns_type == Type::Void {
            None
        } else {
            let symbol = self.variable(&returns_type, line)?;
            self.clear(&symbol);
            Some(symbol.slots)
        };
        self.frames.push(Frame {
            returns: returns_type.clone(),
            result: result.clone(),
            value: None,
        });
        if !simple {
            self.push(Op::Function, 0, 0, 0, 0);
            self.open(OpenKind::Function);
        }
        for (rank, statement) in body.iter().enumerate() {
            self.statement(statement, rank + 1 == body.len())?;
        }
        if !simple {
            self.close(Op::End);
        }
        let frame = self.frames.pop();
        if returns_type == Type::Void {
            return Ok(Val {
                ty: Type::Void,
                slots: Vec::new(),
            });
        }
        if let Some(slots) = result {
            return Ok(Val {
                ty: returns_type,
                slots,
            });
        }
        match frame.and_then(|f| f.value) {
            Some(mut val) => {
                if val
                    .slots
                    .iter()
                    .any(|s| matches!(s, Slot::Reg(r) if r & STATIC != 0))
                {
                    self.stabilize(&mut val);
                }
                Ok(val)
            }
            None => error(
                function.line,
                format!("'{}' : function does not return a value", function.name),
            ),
        }
    }

    // ---- Statements ---------------------------------------------------------------

    fn scoped<T>(&mut self, inside: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.scopes.push(HashMap::new());
        self.structs.push(HashMap::new());
        let out = inside(self);
        self.scopes.pop();
        self.structs.pop();
        out
    }

    /// `last`: the statement ends the body of the function.
    fn statement(&mut self, statement: &Stmt, last: bool) -> Result<()> {
        self.work += 1;
        match statement {
            Stmt::Empty => {}
            Stmt::Struct(ty, line) => {
                self.resolve(ty, None, *line)?;
            }
            Stmt::Declare(list) => {
                for declaration in list {
                    self.declare(declaration)?;
                }
            }
            Stmt::Expr(expr) => {
                self.expr(expr)?;
            }
            Stmt::Block(list) => {
                self.scoped(|g| list.iter().try_for_each(|s| g.statement(s, false)))?;
            }
            Stmt::If(condition, then, otherwise) => {
                let condition = self.condition(condition)?;
                if let Slot::Const(bits) = condition {
                    let taken = if bits != 0 {
                        Some(then)
                    } else {
                        otherwise.as_ref()
                    };
                    if let Some(taken) = taken {
                        self.scoped(|g| g.statement(taken, false))?;
                    }
                    return Ok(());
                }
                self.open_if(condition);
                self.scoped(|g| g.statement(then, false))?;
                if let Some(otherwise) = otherwise {
                    self.open_else();
                    self.scoped(|g| g.statement(otherwise, false))?;
                }
                self.close(Op::EndIf);
            }
            Stmt::For {
                init,
                condition,
                step,
                body,
                body_first,
                line,
            } => {
                self.scoped(|g| {
                    g.statement(init, false)?;
                    g.repeat(
                        condition.as_deref(),
                        step.as_ref(),
                        body,
                        *body_first,
                        *line,
                    )
                })?;
            }
            Stmt::Switch(value, cases) => self.switch(value, cases)?,
            Stmt::Return(value, line) => {
                let val = match value {
                    Some(value) => self.expr(value)?,
                    None => Val {
                        ty: Type::Void,
                        slots: Vec::new(),
                    },
                };
                let Some(frame) = self.frames.last_mut() else {
                    return Ok(());
                };
                if frame.returns != val.ty {
                    return error(
                        *line,
                        format!(
                            "'return' : cannot convert from '{}' to '{}'",
                            val.ty, frame.returns
                        ),
                    );
                }
                let framed = self.blocks_inside(|k| k == OpenKind::Function);
                match self.frames.last_mut() {
                    Some(Frame {
                        result: Some(slots),
                        ..
                    }) => {
                        let slots = slots.clone();
                        self.copy(&slots, &val.slots, Op::MovMasked);
                    }
                    Some(frame) => frame.value = Some(val),
                    None => {}
                }
                if let Some(count) = framed.filter(|_| !last) {
                    self.push(Op::Return, 0, count, 0, 0);
                }
            }
            Stmt::Break(line) => {
                match self.blocks_inside(|k| matches!(k, OpenKind::Loop | OpenKind::Switch)) {
                    Some(count) => self.push(Op::Break, 0, count, 0, 0),
                    None => return error(*line, "'break' : not in a loop"),
                };
            }
            Stmt::Continue(line) => {
                match self.blocks_inside(|k| k == OpenKind::Loop) {
                    Some(count) => self.push(Op::Continue, 0, count, 0, 0),
                    None => return error(*line, "'continue' : not in a loop"),
                };
            }
            Stmt::Discard(line) => {
                if self.stage != Stage::Fragment {
                    return error(*line, "'discard' : only in a fragment shader");
                }
                self.discards = true;
                self.push(Op::Discard, 0, 0, 0, 0);
            }
        }
        Ok(())
    }

    /// Test of a loop, which leaves it where the condition is false.
    fn loop_test(&mut self, condition: Option<&Stmt>) -> Result<()> {
        let slot = match condition {
            None | Some(Stmt::Empty) => return Ok(()),
            Some(Stmt::Expr(expr)) => self.condition(expr)?,
            Some(statement @ Stmt::Declare(list)) => {
                self.statement(statement, false)?;
                let [declaration] = list.as_slice() else {
                    return Ok(());
                };
                let symbol = self.lookup(&declaration.name, declaration.line)?;
                if symbol.ty != BOOL {
                    return error(declaration.line, "a boolean is expected");
                }
                symbol.slots[0]
            }
            Some(_) => return Ok(()),
        };
        let slot = self.register(slot);
        let at = self.push(Op::LoopTest, 0, slot, 0, 0);
        if let Some(open) = self.open.last_mut() {
            open.end_exits.push(at);
        }
        Ok(())
    }

    fn repeat(
        &mut self,
        condition: Option<&Stmt>,
        step: Option<&Expr>,
        body: &Stmt,
        body_first: bool,
        line: u32,
    ) -> Result<()> {
        self.push(Op::Loop, 0, 0, 0, 0);
        self.open(OpenKind::Loop);
        let top = self.here();
        // What leaves the test or the step leaves the loop.
        let to_the_end = |g: &mut Self| {
            if let Some(open) = g.open.last_mut() {
                let exits = std::mem::take(&mut open.exits);
                open.end_exits.extend(exits);
            }
        };
        self.scoped(|g| {
            if !body_first {
                g.loop_test(condition)?;
                to_the_end(g);
            }
            g.scoped(|g| g.statement(body, false))?;
            g.end_part();
            let next = g.push(Op::LoopNext, 0, 0, 0, 0);
            if let Some(open) = g.open.last_mut() {
                open.end_exits.push(next);
            }
            if let Some(step) = step {
                g.expr(step)?;
            }
            if body_first {
                g.loop_test(condition)?;
            }
            to_the_end(g);
            Ok(())
        })?;
        self.push(Op::LoopBack, 0, 0, top, 0);
        self.close(Op::End);
        self.check_size(line)
    }

    fn switch(&mut self, value: &Expr, cases: &[Case]) -> Result<()> {
        let mut value = self.expr(value)?;
        if !matches!(value.ty, Type::Vec(Base::Int | Base::Uint, 1)) {
            return error(0, "'switch' : an integer is expected");
        }
        self.stabilize(&mut value);
        // Lanes that match each label, and those for `default`.
        let mut labels = Vec::new();
        let mut any = Slot::Const(0);
        let mut seen = HashSet::new();
        for case in cases {
            let Some(label) = &case.label else {
                if !seen.insert(None) {
                    return error(case.line, "'default' : two default labels");
                }
                labels.push(None);
                continue;
            };
            let label = self.constant_integer(label)?;
            if !seen.insert(Some(label)) {
                return error(case.line, "'case' : label already used");
            }
            let same = self.emit(Op::EqI, &[value.slots[0], Slot::Const(label)]);
            any = self.emit(Op::Or, &[any, same]);
            labels.push(Some(same));
        }
        let other = self.emit(Op::Not, &[any]);
        self.push(Op::Loop, 0, 0, 0, 0);
        self.open(OpenKind::Switch);
        self.scoped(|g| {
            let mut entered = Slot::Const(0);
            for (case, label) in cases.iter().zip(labels) {
                entered = g.emit(Op::Or, &[entered, label.unwrap_or(other)]);
                if case.body.is_empty() {
                    continue;
                }
                g.open_if(entered);
                case.body.iter().try_for_each(|s| g.statement(s, false))?;
                g.close(Op::EndIf);
            }
            Ok(())
        })?;
        self.close(Op::End);
        Ok(())
    }

    // ---- Whole shader -------------------------------------------------------------

    fn whole(mut self) -> Result<Compiled> {
        let mut main = None;
        for item in &self.unit.items {
            match item {
                Item::Nothing => {}
                Item::Struct(ty, line) => {
                    self.resolve(ty, None, *line)?;
                }
                Item::Declare(list) => {
                    for declaration in list {
                        self.declare(declaration)?;
                    }
                }
                Item::Block(block) => self.block(block)?,
                Item::Function(function) => {
                    if function.name.starts_with("gl_") {
                        return error(function.line, "reserved name");
                    }
                    if &*function.name == "main" && function.body.is_some() {
                        main = Some(function.clone());
                    }
                    let list = self.functions.entry(function.name.clone()).or_default();
                    list.push(function.clone());
                }
            }
        }
        let Some(main) = main else {
            return error(1, "'main' : function not found");
        };
        self.check_functions()?;
        if !main.params.is_empty() {
            return error(main.line, "'main' : no parameter is allowed");
        }
        self.scopes.push(HashMap::new());
        self.structs.push(HashMap::new());
        self.call_stack.push("main".into());
        self.expand(&main, main.line)?;
        self.check_size(main.line)?;
        let end = self.here();
        let exits = std::mem::take(&mut self.final_exits);
        self.patch(&exits, end);
        self.finish(main.line)
    }

    /// Checks the functions that `main` may never call: each is expanded
    /// once, with unknown values, and the instructions are thrown away.
    fn check_functions(&mut self) -> Result<()> {
        let called = called_functions(self.unit);
        let functions: Vec<Arc<Function>> = self
            .functions
            .values()
            .flatten()
            .filter(|f| f.body.is_some() && &*f.name != "main" && !called.contains(&f.name))
            .cloned()
            .collect();
        for function in functions {
            let (body, textures, exits) =
                (self.body.len(), self.textures.len(), self.final_exits.len());
            let (special, discards) = (self.special, self.discards);
            let used = (self.used_uniforms.clone(), self.used_statics.clone());
            let globals = self.scopes[0].clone();
            self.scopes.push(HashMap::new());
            self.structs.push(HashMap::new());
            for param in &function.params {
                let ty = self.resolve(&param.ty, None, param.line)?;
                let mut symbol = self.variable(&ty, param.line)?;
                symbol.writable = !param.qualifiers.constant && !ty.has_sampler();
                if !param.name.is_empty() {
                    self.insert(&param.name, symbol, param.line)?;
                }
            }
            self.call_stack.push(function.name.clone());
            self.expand(&function, function.line)?;
            self.call_stack.pop();
            self.scopes.truncate(1);
            self.structs.truncate(1);
            self.scopes[0] = globals;
            self.body.truncate(body);
            self.textures.truncate(textures);
            self.final_exits.truncate(exits);
            (self.special, self.discards) = (special, discards);
            (self.used_uniforms, self.used_statics) = used;
        }
        Ok(())
    }

    fn finish(mut self, line: u32) -> Result<Compiled> {
        for uniform in &mut self.uniforms {
            let size = u32::try_from(uniform.ty.slots()).unwrap_or(0) * uniform.array.unwrap_or(1);
            uniform.used =
                (uniform.rank..uniform.rank + size).any(|rank| self.used_uniforms.contains(&rank));
        }
        for block in &mut self.blocks {
            let words = u32::try_from(block.words.len()).unwrap_or(0) * block.array.unwrap_or(1);
            block.used =
                (block.rank..block.rank + words).any(|rank| self.used_uniforms.contains(&rank));
        }
        for input in &mut self.inputs {
            let size = u32::try_from(input.ty.slots()).unwrap_or(0);
            input.used =
                (input.register..input.register + size).any(|r| self.used_statics.contains(&r));
        }
        let mut kept: HashSet<u32> = self
            .outputs
            .iter()
            .flat_map(|o| (o.register..).take(o.ty.slots()))
            .collect();
        let s = self.special;
        for (register, count) in [
            (s.position, 4),
            (s.point_size, 1),
            (s.frag_depth, 1),
            (s.frag_color, 4),
            (s.frag_data, 32),
        ] {
            kept.extend(register.into_iter().flat_map(|r| r..r + count));
        }
        let statics = self.statics;
        let mut code = Code {
            preamble: self.preamble,
            body: self.body,
            textures: self.textures,
            registers: 0,
            constants: self.constants.iter().map(|(bits, r)| (*r, *bits)).collect(),
            uniforms: self
                .uniform_registers
                .iter()
                .map(|(rank, r)| (*r, *rank))
                .collect(),
            zeroed: self.zeroed,
        };
        optimize::run(&mut code, &self.groups, &kept, statics);
        if code.registers > MAX_REGISTERS {
            return error(line, "shader too complex");
        }
        let plain = |r: &mut u32| *r &= !STATIC;
        for io in self.inputs.iter_mut().chain(&mut self.outputs) {
            plain(&mut io.register);
        }
        for register in [
            &mut self.special.position,
            &mut self.special.point_size,
            &mut self.special.vertex_id,
            &mut self.special.instance_id,
            &mut self.special.frag_coord,
            &mut self.special.front_facing,
            &mut self.special.point_coord,
            &mut self.special.frag_depth,
            &mut self.special.frag_color,
            &mut self.special.frag_data,
        ]
        .into_iter()
        .flatten()
        {
            plain(register);
        }
        if self.special.frag_color.is_some() && self.special.frag_data.is_some() {
            return error(line, "gl_FragColor and gl_FragData are both written");
        }
        Ok(Compiled {
            version: self.version,
            code,
            uniforms: self.uniforms,
            uniform_words: self.uniform_words,
            blocks: self.blocks,
            inputs: self.inputs,
            outputs: self.outputs,
            special: self.special,
            discards: self.discards,
        })
    }
}

/// Names of all the functions called somewhere, from `main` or not.
fn called_functions(unit: &Unit) -> HashSet<Name> {
    fn in_expr(expr: &Expr, out: &mut HashSet<Name>) {
        if let ExprKind::Call(name, _) = &expr.kind {
            out.insert(name.clone());
        }
        children(expr).into_iter().for_each(|e| in_expr(e, out));
    }
    fn in_statement(statement: &Stmt, out: &mut HashSet<Name>) {
        match statement {
            Stmt::Declare(list) => list
                .iter()
                .filter_map(|d| d.init.as_ref())
                .for_each(|e| in_expr(e, out)),
            Stmt::Expr(e) | Stmt::Return(Some(e), _) => in_expr(e, out),
            Stmt::Block(list) => list.iter().for_each(|s| in_statement(s, out)),
            Stmt::If(c, a, b) => {
                in_expr(c, out);
                in_statement(a, out);
                b.iter().for_each(|s| in_statement(s, out));
            }
            Stmt::For {
                init,
                condition,
                step,
                body,
                ..
            } => {
                in_statement(init, out);
                condition.iter().for_each(|s| in_statement(s, out));
                step.iter().for_each(|e| in_expr(e, out));
                in_statement(body, out);
            }
            Stmt::Switch(value, cases) => {
                in_expr(value, out);
                for case in cases {
                    case.body.iter().for_each(|s| in_statement(s, out));
                }
            }
            _ => {}
        }
    }
    // Functions reached from `main`.
    let mut bodies: HashMap<Name, Vec<&Function>> = HashMap::new();
    for item in &unit.items {
        if let Item::Function(f) = item {
            bodies.entry(f.name.clone()).or_default().push(f);
        }
    }
    let mut reached: HashSet<Name> = HashSet::new();
    let mut waiting: Vec<Name> = vec!["main".into()];
    while let Some(name) = waiting.pop() {
        for function in bodies.get(&name).into_iter().flatten() {
            let mut called = HashSet::new();
            function
                .body
                .iter()
                .flatten()
                .for_each(|s| in_statement(s, &mut called));
            waiting.extend(called.into_iter().filter(|n| reached.insert(n.clone())));
        }
    }
    reached
}

/// Ranks of the components named by `field`, in a vector of `n`.
fn swizzle(field: &str, n: u8) -> Option<Vec<usize>> {
    if field.is_empty() || field.len() > 4 {
        return None;
    }
    ["xyzw", "rgba", "stpq"].iter().find_map(|set| {
        field
            .chars()
            .map(|c| set.find(c).filter(|i| *i < usize::from(n)))
            .collect()
    })
}

/// Layout std140 (OpenGL ES 3.0 §2.12.6.4).
#[derive(Default)]
struct Layout {
    offset: u32,
    members: Vec<Member>,
    words: Vec<u32>,
}

impl Layout {
    fn alignment(ty: &Type) -> u32 {
        match ty {
            Type::Vec(_, 1) => 4,
            Type::Vec(_, 2) => 8,
            Type::Vec(..) => 16,
            Type::Struct(s) => s
                .fields
                .iter()
                .map(|(_, t)| Self::alignment(t))
                .max()
                .unwrap_or(16)
                .next_multiple_of(16),
            _ => 16,
        }
    }

    /// Columns (or rows) and components of each.
    fn vectors(c: u8, r: u8, row_major: bool) -> (u8, u8) {
        if row_major { (r, c) } else { (c, r) }
    }

    fn size(ty: &Type, row_major: bool) -> u32 {
        match ty {
            Type::Vec(_, n) => u32::from(*n) * 4,
            Type::Mat(c, r) => u32::from(Self::vectors(*c, *r, row_major).0) * 16,
            Type::Array(of, n) => Self::stride(of, row_major).saturating_mul(*n),
            Type::Struct(s) => {
                let mut at = 0u32;
                for (_, t) in &s.fields {
                    at = at.next_multiple_of(Self::alignment(t));
                    at = at.saturating_add(Self::size(t, row_major)).min(1 << 20);
                }
                at.next_multiple_of(16)
            }
            _ => 0,
        }
    }

    fn stride(element: &Type, row_major: bool) -> u32 {
        Self::size(element, row_major)
            .min(1 << 20)
            .next_multiple_of(16)
    }

    fn add(&mut self, name: &str, ty: &Type, row_major: bool) {
        let at = self.offset.next_multiple_of(Self::alignment(ty));
        self.place(name.to_owned(), ty, at, row_major);
        self.offset = at.saturating_add(Self::size(ty, row_major)).min(1 << 20);
    }

    fn element_words(&mut self, ty: &Type, at: u32, row_major: bool) {
        match ty {
            Type::Mat(c, r) => {
                for column in 0..u32::from(*c) {
                    for row in 0..u32::from(*r) {
                        self.words.push(if row_major {
                            at + row * 16 + column * 4
                        } else {
                            at + column * 16 + row * 4
                        });
                    }
                }
            }
            _ => {
                let count = u32::try_from(ty.slots()).unwrap_or(0);
                self.words.extend((0..count).map(|i| at + i * 4));
            }
        }
    }

    fn place(&mut self, name: String, ty: &Type, at: u32, row_major: bool) {
        // A block that large is refused once it is measured.
        if self.words.len() > MAX_VARIABLE {
            return;
        }
        let (element, array) = match ty {
            Type::Struct(s) => {
                let mut offset = at;
                for (field, ty) in &s.fields {
                    offset = offset.next_multiple_of(Self::alignment(ty));
                    self.place(format!("{name}.{field}"), ty, offset, row_major);
                    offset = offset.saturating_add(Self::size(ty, row_major));
                }
                return;
            }
            Type::Array(of, n) if matches!(**of, Type::Struct(_) | Type::Array(..)) => {
                let stride = Self::stride(of, row_major);
                for i in 0..*n {
                    self.place(format!("{name}[{i}]"), of, at + i * stride, row_major);
                }
                return;
            }
            Type::Array(of, n) => (&**of, Some(*n)),
            _ => (ty, None),
        };
        let array_stride = array.map_or(0, |_| Self::stride(element, row_major));
        for i in 0..array.unwrap_or(1) {
            self.element_words(element, at + i * array_stride, row_major);
        }
        let matrix = matches!(element, Type::Mat(..));
        self.members.push(Member {
            name,
            ty: element.clone(),
            array,
            offset: at,
            array_stride,
            matrix_stride: if matrix { 16 } else { 0 },
            row_major: matrix && row_major,
        });
    }
}
