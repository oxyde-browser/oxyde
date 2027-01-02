//! The shader machine: runs one instruction at a time over [`LANES`]
//! vertices or fragments.
//!
//! A register holds one 32-bit component for every lane; the cost of reading
//! an instruction is thus shared, and the loops over the lanes are
//! vectorized by the compiler. Branches are followed with a mask of active
//! lanes: an instruction computes all lanes, and only the writes that matter
//! outside of the branch ([`Op::MovMasked`], [`Op::StoreReg`]) look at it.
//!
//! Fragments come in groups of four, in the order (0, 0), (1, 0), (0, 1),
//! (1, 1), which is what derivatives are taken from.
//!
//! Nothing a shader does can leave its registers: indexes are clamped, and a
//! budget ends the loops that never end.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::glsl::types::Sampler;
use crate::math;
use crate::texture::{self, Unit};

/// Vertices or fragments computed together.
pub(crate) const LANES: usize = 64;

/// One component for every lane, as bits.
pub(crate) type Lane = [u32; LANES];

const ALL: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Op {
    Mov,
    /// Only for the active lanes.
    MovMasked,
    /// `a ? b : c`.
    Select,
    // Floats.
    Add,
    Sub,
    Mul,
    Div,
    /// `a * b + c`.
    Mad,
    Min,
    Max,
    Mod,
    Pow,
    Atan2,
    Neg,
    Abs,
    Sign,
    Floor,
    Ceil,
    Fract,
    Trunc,
    Round,
    Sqrt,
    InverseSqrt,
    Exp2,
    Log2,
    Exp,
    Log,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    IsNan,
    IsInf,
    Eq,
    Ne,
    Lt,
    Le,
    // Integers.
    AddI,
    SubI,
    MulI,
    DivI,
    DivU,
    RemI,
    RemU,
    MinI,
    MaxI,
    MinU,
    MaxU,
    AbsI,
    SignI,
    And,
    Or,
    Xor,
    Not,
    Shl,
    ShrI,
    ShrU,
    EqI,
    NeI,
    LtI,
    LeI,
    LtU,
    LeU,
    // Conversions.
    FloatToInt,
    FloatToUint,
    IntToFloat,
    UintToFloat,
    PackSnorm,
    PackUnorm,
    PackHalf,
    /// Half `b` (0 or 1) of `a`.
    UnpackSnorm,
    UnpackUnorm,
    UnpackHalf,
    // Derivatives.
    Dfdx,
    Dfdy,
    /// Uniform `b + a`, `a` being below `c`.
    LoadUniform,
    /// Register `b + a`, `a` being below `c`.
    LoadReg,
    /// Writes `b` to register `dst + a`, `a` being below `c`.
    StoreReg,
    /// Entry `a` of the table of texture reads.
    Texture,
    // Control: see `Machine::run`. `a` is a condition, `b` where to go.
    If,
    Else,
    EndIf,
    Loop,
    LoopTest,
    LoopNext,
    LoopBack,
    Function,
    /// End of a loop or of a function.
    End,
    /// `a`: number of blocks to leave before the loop.
    Break,
    Continue,
    Return,
    Discard,
}

impl Op {
    /// The result depends on the operands alone.
    pub(crate) fn is_pure(self) -> bool {
        (self as u8) < (Op::Dfdx as u8) && self != Op::MovMasked
    }

    /// Number of operands that are registers.
    pub(crate) fn operands(self) -> usize {
        match self {
            Op::Select | Op::Mad => 3,
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Min
            | Op::Max
            | Op::Mod
            | Op::Pow
            | Op::Atan2
            | Op::Eq
            | Op::Ne
            | Op::Lt
            | Op::Le
            | Op::AddI
            | Op::SubI
            | Op::MulI
            | Op::DivI
            | Op::DivU
            | Op::RemI
            | Op::RemU
            | Op::MinI
            | Op::MaxI
            | Op::MinU
            | Op::MaxU
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::Shl
            | Op::ShrI
            | Op::ShrU
            | Op::EqI
            | Op::NeI
            | Op::LtI
            | Op::LeI
            | Op::LtU
            | Op::LeU
            | Op::PackSnorm
            | Op::PackUnorm
            | Op::PackHalf
            | Op::UnpackSnorm
            | Op::UnpackUnorm
            | Op::UnpackHalf
            | Op::StoreReg => 2,
            Op::Texture
            | Op::Else
            | Op::EndIf
            | Op::Loop
            | Op::LoopNext
            | Op::LoopBack
            | Op::Function
            | Op::End
            | Op::Break
            | Op::Continue
            | Op::Return
            | Op::Discard => 0,
            _ => 1,
        }
    }

    /// The instruction writes register `dst`.
    pub(crate) fn writes(self) -> bool {
        (self as u8) <= (Op::LoadReg as u8)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inst {
    pub(crate) op: Op,
    pub(crate) dst: u32,
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) c: u32,
}

/// Level of detail of a texture read.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Lod {
    /// From the derivatives of the coordinates, plus a bias.
    Implicit(Option<u32>),
    Explicit(u32),
    Gradients([u32; 3], [u32; 3]),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum TexKind {
    Sample(Lod),
    /// Whole coordinates and level.
    Fetch(u32),
    /// Size of a level.
    Size(u32),
}

/// A texture read; the numbers are registers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TexOp {
    pub(crate) kind: TexKind,
    pub(crate) sampler: Sampler,
    pub(crate) unit: u32,
    pub(crate) coord: [u32; 3],
    /// Depth to compare with.
    pub(crate) compare: Option<u32>,
    pub(crate) offset: [i32; 3],
    pub(crate) dst: [u32; 4],
}

impl TexOp {
    pub(crate) fn visit_reads(&mut self, visit: &mut dyn FnMut(&mut u32)) {
        visit(&mut self.unit);
        match &mut self.kind {
            TexKind::Size(lod) => {
                visit(lod);
                return;
            }
            TexKind::Fetch(lod)
            | TexKind::Sample(Lod::Explicit(lod) | Lod::Implicit(Some(lod))) => {
                visit(lod);
            }
            TexKind::Sample(Lod::Gradients(dx, dy)) => {
                dx.iter_mut().chain(dy).for_each(&mut *visit);
            }
            TexKind::Sample(Lod::Implicit(None)) => {}
        }
        self.coord.iter_mut().for_each(&mut *visit);
        if let Some(compare) = &mut self.compare {
            visit(compare);
        }
    }
}

/// A compiled shader.
#[derive(Debug, Default)]
pub(crate) struct Code {
    /// Instructions that depend on constants and uniforms only: run once.
    pub(crate) preamble: Vec<Inst>,
    pub(crate) body: Vec<Inst>,
    pub(crate) textures: Vec<TexOp>,
    pub(crate) registers: u32,
    /// Registers set to a constant.
    pub(crate) constants: Vec<(u32, u32)>,
    /// Registers set to a uniform: register, rank of the uniform.
    pub(crate) uniforms: Vec<(u32, u32)>,
    /// Registers that start each run at zero.
    pub(crate) zeroed: Vec<u32>,
}

/// State of an open block.
#[derive(Clone, Copy)]
struct Frame {
    /// Lanes that go on after the block.
    after: Lane,
    /// Lanes of the `else` branch, or still in the loop.
    other: Lane,
}

/// Work that a call to draw may still do, shared by its threads. The unit is
/// an instruction over [`LANES`] vertices or pixels, about 20 ns; whatever
/// else takes time is counted in it too.
pub(crate) struct Meter(AtomicU64);

impl Meter {
    pub(crate) fn new(units: u64) -> Self {
        Self(AtomicU64::new(units))
    }

    /// Takes `wanted` units, or what is left.
    fn part(&self, wanted: u64) -> u64 {
        let mut left = self.0.load(Ordering::Relaxed);
        loop {
            let taken = left.min(wanted);
            let after = left - taken;
            let order = Ordering::Relaxed;
            match self.0.compare_exchange_weak(left, after, order, order) {
                Ok(_) => return taken,
                Err(now) => left = now,
            }
        }
    }

    /// Takes `units`. Returns false if they are not there.
    pub(crate) fn spend(&self, units: u64) -> bool {
        self.part(units) == units
    }
}

/// Units a machine takes at once from its meter.
const SHARE: u64 = 10_000;
/// Units of a texture read, next to those of other instructions.
const READ: u64 = 40;

/// Registers and masks of a shader being run.
pub(crate) struct Machine<'a> {
    pub(crate) registers: Vec<Lane>,
    mask: Lane,
    stack: Vec<Frame>,
    killed: Lane,
    /// Units taken from the meter and not spent yet.
    budget: u64,
    meter: &'a Meter,
}

impl Drop for Machine<'_> {
    fn drop(&mut self) {
        self.meter.0.fetch_add(self.budget, Ordering::Relaxed);
    }
}

fn none(mask: &Lane) -> bool {
    mask.iter().fold(0, |any, m| any | m) == 0
}

#[inline(always)]
fn truth(value: bool) -> u32 {
    if value { ALL } else { 0 }
}

#[inline(always)]
fn f(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// Registers `d`, `a` and `b`, which are distinct after register allocation.
#[inline(always)]
fn binary(registers: &mut [Lane], i: &Inst, compute: impl Fn(u32, u32) -> u32) {
    let (d, a, b) = (i.dst as usize, i.a as usize, i.b as usize);
    if let Ok([d, a, b]) = registers.get_disjoint_mut([d, a, b]) {
        for ((d, a), b) in d.iter_mut().zip(a.iter()).zip(b.iter()) {
            *d = compute(*a, *b);
        }
    } else {
        let (a, b) = (registers[a], registers[b]);
        for ((d, a), b) in registers[d].iter_mut().zip(a).zip(b) {
            *d = compute(a, b);
        }
    }
}

#[inline(always)]
fn unary(registers: &mut [Lane], i: &Inst, compute: impl Fn(u32) -> u32) {
    let (d, a) = (i.dst as usize, i.a as usize);
    if let Ok([d, a]) = registers.get_disjoint_mut([d, a]) {
        for (d, a) in d.iter_mut().zip(a.iter()) {
            *d = compute(*a);
        }
    } else {
        registers[d].iter_mut().for_each(|d| *d = compute(*d));
    }
}

#[inline(always)]
fn ternary(registers: &mut [Lane], i: &Inst, compute: impl Fn(u32, u32, u32) -> u32) {
    let (d, a, b, c) = (i.dst as usize, i.a as usize, i.b as usize, i.c as usize);
    if let Ok([d, a, b, c]) = registers.get_disjoint_mut([d, a, b, c]) {
        for (((d, a), b), c) in d.iter_mut().zip(a.iter()).zip(b.iter()).zip(c.iter()) {
            *d = compute(*a, *b, *c);
        }
    } else {
        let (a, b, c) = (registers[a], registers[b], registers[c]);
        for (((d, a), b), c) in registers[d].iter_mut().zip(a).zip(b).zip(c) {
            *d = compute(a, b, c);
        }
    }
}

#[inline(always)]
fn float(compute: impl Fn(f32) -> f32) -> impl Fn(u32) -> u32 {
    move |a| compute(f(a)).to_bits()
}

#[inline(always)]
fn floats(compute: impl Fn(f32, f32) -> f32) -> impl Fn(u32, u32) -> u32 {
    move |a, b| compute(f(a), f(b)).to_bits()
}

#[inline(always)]
fn ints(compute: impl Fn(i32, i32) -> i32) -> impl Fn(u32, u32) -> u32 {
    move |a, b| compute(a.cast_signed(), b.cast_signed()).cast_unsigned()
}

fn derivative(registers: &mut [Lane], i: &Inst, horizontal: bool) {
    let a = registers[i.a as usize];
    let (quads, _) = a.as_chunks::<4>();
    let (out, _) = registers[i.dst as usize].as_chunks_mut::<4>();
    for (out, [p, q, r, s]) in out.iter_mut().zip(quads) {
        let (p, q, r, s) = (f(*p), f(*q), f(*r), f(*s));
        *out = if horizontal {
            let (low, high) = ((q - p).to_bits(), (s - r).to_bits());
            [low, low, high, high]
        } else {
            let (left, right) = ((r - p).to_bits(), (s - q).to_bits());
            [left, right, left, right]
        };
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "conversions of the language, which saturate here"
)]
fn compute(registers: &mut [Lane], i: &Inst) {
    let r = registers;
    match i.op {
        Op::Mov => unary(r, i, |a| a),
        Op::Select => ternary(r, i, |a, b, c| (a & b) | (!a & c)),
        Op::Add => binary(r, i, floats(|a, b| a + b)),
        Op::Sub => binary(r, i, floats(|a, b| a - b)),
        Op::Mul => binary(r, i, floats(|a, b| a * b)),
        Op::Div => binary(r, i, floats(|a, b| a / b)),
        Op::Mad => ternary(r, i, |a, b, c| (f(a) * f(b) + f(c)).to_bits()),
        Op::Min => binary(r, i, floats(|a, b| if b < a { b } else { a })),
        Op::Max => binary(r, i, floats(|a, b| if a < b { b } else { a })),
        Op::Mod => binary(r, i, floats(|a, b| a - b * math::floor(a / b))),
        Op::Pow => binary(r, i, floats(math::pow)),
        Op::Atan2 => binary(r, i, floats(math::atan2)),
        Op::Neg => unary(r, i, |a| a ^ 0x8000_0000),
        Op::Abs => unary(r, i, |a| a & 0x7fff_ffff),
        Op::Sign => unary(
            r,
            i,
            float(|a| f32::from(i8::from(a > 0.0) - i8::from(a < 0.0))),
        ),
        Op::Floor => unary(r, i, float(math::floor)),
        Op::Ceil => unary(r, i, float(math::ceil)),
        Op::Fract => unary(r, i, float(math::fract)),
        Op::Trunc => unary(r, i, float(math::trunc)),
        Op::Round => unary(r, i, float(math::round_even)),
        Op::Sqrt => unary(r, i, float(f32::sqrt)),
        Op::InverseSqrt => unary(r, i, float(|a| 1.0 / a.sqrt())),
        Op::Exp2 => unary(r, i, float(math::exp2)),
        Op::Log2 => unary(r, i, float(math::log2)),
        Op::Exp => unary(r, i, float(math::exp)),
        Op::Log => unary(r, i, float(math::ln)),
        Op::Sin => unary(r, i, float(math::sin)),
        Op::Cos => unary(r, i, float(math::cos)),
        Op::Tan => unary(r, i, float(|a| math::sin(a) / math::cos(a))),
        Op::Asin => unary(r, i, float(math::asin)),
        Op::Acos => unary(r, i, float(math::acos)),
        Op::Atan => unary(r, i, float(math::atan)),
        Op::Sinh => unary(r, i, float(f32::sinh)),
        Op::Cosh => unary(r, i, float(f32::cosh)),
        Op::Tanh => unary(r, i, float(f32::tanh)),
        Op::Asinh => unary(r, i, float(f32::asinh)),
        Op::Acosh => unary(r, i, float(f32::acosh)),
        Op::Atanh => unary(r, i, float(f32::atanh)),
        Op::IsNan => unary(r, i, |a| truth(f(a).is_nan())),
        Op::IsInf => unary(r, i, |a| truth(f(a).is_infinite())),
        Op::Eq => binary(r, i, |a, b| truth(f(a) == f(b))),
        Op::Ne => binary(r, i, |a, b| truth(f(a) != f(b))),
        Op::Lt => binary(r, i, |a, b| truth(f(a) < f(b))),
        Op::Le => binary(r, i, |a, b| truth(f(a) <= f(b))),
        Op::AddI => binary(r, i, u32::wrapping_add),
        Op::SubI => binary(r, i, u32::wrapping_sub),
        Op::MulI => binary(r, i, u32::wrapping_mul),
        Op::DivI => binary(
            r,
            i,
            ints(|a, b| if b == 0 { 0 } else { a.wrapping_div(b) }),
        ),
        Op::DivU => binary(r, i, |a, b| a.checked_div(b).unwrap_or(0)),
        Op::RemI => binary(
            r,
            i,
            ints(|a, b| if b == 0 { 0 } else { a.wrapping_rem(b) }),
        ),
        Op::RemU => binary(r, i, |a, b| a.checked_rem(b).unwrap_or(0)),
        Op::MinI => binary(r, i, ints(i32::min)),
        Op::MaxI => binary(r, i, ints(i32::max)),
        Op::MinU => binary(r, i, u32::min),
        Op::MaxU => binary(r, i, u32::max),
        Op::AbsI => unary(r, i, |a| a.cast_signed().wrapping_abs().cast_unsigned()),
        Op::SignI => unary(r, i, |a| a.cast_signed().signum().cast_unsigned()),
        Op::And => binary(r, i, |a, b| a & b),
        Op::Or => binary(r, i, |a, b| a | b),
        Op::Xor => binary(r, i, |a, b| a ^ b),
        Op::Not => unary(r, i, |a| !a),
        Op::Shl => binary(r, i, u32::wrapping_shl),
        Op::ShrI => binary(r, i, |a, b| a.cast_signed().wrapping_shr(b).cast_unsigned()),
        Op::ShrU => binary(r, i, u32::wrapping_shr),
        Op::EqI => binary(r, i, |a, b| truth(a == b)),
        Op::NeI => binary(r, i, |a, b| truth(a != b)),
        Op::LtI => binary(r, i, |a, b| truth(a.cast_signed() < b.cast_signed())),
        Op::LeI => binary(r, i, |a, b| truth(a.cast_signed() <= b.cast_signed())),
        Op::LtU => binary(r, i, |a, b| truth(a < b)),
        Op::LeU => binary(r, i, |a, b| truth(a <= b)),
        Op::FloatToInt => unary(r, i, |a| (f(a) as i32).cast_unsigned()),
        // A negative number has no meaning here; most cards wrap it.
        Op::FloatToUint => unary(r, i, |a| {
            if f(a) < 0.0 {
                (f(a) as i32).cast_unsigned()
            } else {
                f(a) as u32
            }
        }),
        Op::IntToFloat => unary(r, i, |a| (a.cast_signed() as f32).to_bits()),
        Op::UintToFloat => unary(r, i, |a| (a as f32).to_bits()),
        Op::PackSnorm => binary(r, i, |a, b| {
            let pack = |v: f32| (math::round_even(v.clamp(-1.0, 1.0) * 32767.0) as i32) as u32;
            (pack(f(a)) & 0xffff) | (pack(f(b)) << 16)
        }),
        Op::PackUnorm => binary(r, i, |a, b| {
            let pack = |v: f32| math::round_even(v.clamp(0.0, 1.0) * 65535.0) as u32;
            pack(f(a)) | (pack(f(b)) << 16)
        }),
        Op::PackHalf => binary(r, i, |a, b| {
            u32::from(math::to_half(f(a))) | (u32::from(math::to_half(f(b))) << 16)
        }),
        Op::UnpackSnorm => binary(r, i, |a, b| {
            let half = (a >> ((b & 1) * 16)) as u16;
            (f32::from(half.cast_signed()) / 32767.0)
                .max(-1.0)
                .to_bits()
        }),
        Op::UnpackUnorm => binary(r, i, |a, b| {
            (f32::from((a >> ((b & 1) * 16)) as u16) / 65535.0).to_bits()
        }),
        Op::UnpackHalf => binary(r, i, |a, b| {
            math::from_half((a >> ((b & 1) * 16)) as u16).to_bits()
        }),
        Op::Dfdx => derivative(r, i, true),
        Op::Dfdy => derivative(r, i, false),
        // The others need the state of the machine.
        _ => {}
    }
}

/// Value of a pure operation on constants.
pub(crate) fn fold(op: Op, operands: [u32; 3]) -> u32 {
    let mut registers = [[0; LANES]; 4];
    for (register, value) in registers[1..].iter_mut().zip(operands) {
        *register = [value; LANES];
    }
    let inst = Inst {
        op,
        dst: 0,
        a: 1,
        b: 2,
        c: 3,
    };
    compute(&mut registers, &inst);
    registers[0][0]
}

impl<'a> Machine<'a> {
    /// A machine ready to run `code`, its uniforms read.
    pub(crate) fn new(code: &Code, uniforms: &[u32], meter: &'a Meter) -> Self {
        let mut registers = vec![[0; LANES]; code.registers as usize];
        for (register, value) in &code.constants {
            registers[*register as usize] = [*value; LANES];
        }
        for (register, rank) in &code.uniforms {
            let value = uniforms.get(*rank as usize).copied().unwrap_or(0);
            registers[*register as usize] = [value; LANES];
        }
        for inst in &code.preamble {
            compute(&mut registers, inst);
        }
        let size = registers.len() as u64;
        let mut machine = Self {
            registers,
            mask: [0; LANES],
            stack: Vec::new(),
            killed: [0; LANES],
            budget: 0,
            meter,
        };
        // If there is not that much left, the first run fails.
        machine.spend(size);
        machine
    }

    /// Spends `units`. Returns false if the call has no more.
    #[inline]
    pub(crate) fn spend(&mut self, units: u64) -> bool {
        if self.budget < units {
            self.budget += self.meter.part(units.max(SHARE));
            if self.budget < units {
                return false;
            }
        }
        self.budget -= units;
        true
    }

    /// Lanes discarded by the last run.
    pub(crate) fn killed(&self) -> &Lane {
        &self.killed
    }

    /// Takes the active lanes out of the `count` innermost blocks.
    fn leave(&mut self, count: usize) {
        let from = self.stack.len().saturating_sub(count);
        for frame in &mut self.stack[from..] {
            for ((after, other), m) in frame.after.iter_mut().zip(&mut frame.other).zip(&self.mask)
            {
                *after &= !m;
                *other &= !m;
            }
        }
    }

    /// Runs `code` for the lanes of `active`. Returns false if the budget
    /// ran out.
    pub(crate) fn run(
        &mut self,
        code: &Code,
        active: Lane,
        uniforms: &[u32],
        units: &[Unit<'_>],
    ) -> bool {
        if !self.spend((code.body.len() + code.zeroed.len()) as u64) {
            return false;
        }
        self.mask = active;
        self.killed = [0; LANES];
        self.stack.clear();
        for register in &code.zeroed {
            self.registers[*register as usize] = [0; LANES];
        }
        let mut at = 0;
        while let Some(i) = code.body.get(at) {
            at += 1;
            match i.op {
                Op::MovMasked => {
                    let value = self.registers[i.a as usize];
                    let target = &mut self.registers[i.dst as usize];
                    for ((d, v), m) in target.iter_mut().zip(&value).zip(&self.mask) {
                        *d = (*v & m) | (*d & !m);
                    }
                }
                Op::LoadUniform => {
                    let index = self.registers[i.a as usize];
                    let last = i.c.saturating_sub(1);
                    for (d, index) in self.registers[i.dst as usize].iter_mut().zip(index) {
                        let rank = i.b + index.min(last);
                        *d = uniforms.get(rank as usize).copied().unwrap_or(0);
                    }
                }
                Op::LoadReg => {
                    let index = self.registers[i.a as usize];
                    let last = i.c.saturating_sub(1);
                    let mut out = [0; LANES];
                    for (lane, (d, index)) in out.iter_mut().zip(index).enumerate() {
                        *d = self.registers[(i.b + index.min(last)) as usize][lane];
                    }
                    self.registers[i.dst as usize] = out;
                }
                Op::StoreReg => {
                    let index = self.registers[i.a as usize];
                    let value = self.registers[i.b as usize];
                    let last = i.c.saturating_sub(1);
                    for lane in 0..LANES {
                        if self.mask[lane] != 0 {
                            let register = (i.dst + index[lane].min(last)) as usize;
                            self.registers[register][lane] = value[lane];
                        }
                    }
                }
                Op::Texture => {
                    if !self.spend(READ) {
                        return false;
                    }
                    if let Some(read) = code.textures.get(i.a as usize) {
                        texture::read(&mut self.registers, read, &self.mask, units);
                    }
                }
                Op::If => {
                    let condition = &self.registers[i.a as usize];
                    let mut frame = Frame {
                        after: self.mask,
                        other: [0; LANES],
                    };
                    for ((m, other), c) in self.mask.iter_mut().zip(&mut frame.other).zip(condition)
                    {
                        *other = *m & !c;
                        *m &= c;
                    }
                    self.stack.push(frame);
                    if none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::Else => {
                    if let Some(frame) = self.stack.last() {
                        self.mask = frame.other;
                    }
                    if none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::EndIf => {
                    if let Some(frame) = self.stack.pop() {
                        self.mask = frame.after;
                    }
                    // Every lane has left the enclosing block.
                    if i.b != 0 && none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::Loop | Op::Function => self.stack.push(Frame {
                    after: self.mask,
                    other: self.mask,
                }),
                Op::LoopTest => {
                    let condition = self.registers[i.a as usize];
                    if let Some(frame) = self.stack.last_mut() {
                        for (other, c) in frame.other.iter_mut().zip(condition) {
                            *other &= c;
                        }
                        self.mask = frame.other;
                    }
                    if none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::LoopNext => {
                    if let Some(frame) = self.stack.last() {
                        self.mask = frame.other;
                    }
                    if none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::LoopBack => {
                    let length = at as u64 - u64::from(i.b);
                    if !self.spend(length) {
                        return false;
                    }
                    at = i.b as usize;
                }
                Op::End => {
                    if let Some(frame) = self.stack.pop() {
                        self.mask = frame.after;
                    }
                    if i.b != 0 && none(&self.mask) {
                        at = i.b as usize;
                    }
                }
                Op::Break => {
                    self.leave(i.a as usize);
                    let depth = self.stack.len();
                    if let Some(frame) = depth
                        .checked_sub(i.a as usize + 1)
                        .and_then(|at| self.stack.get_mut(at))
                    {
                        for (other, m) in frame.other.iter_mut().zip(&self.mask) {
                            *other &= !m;
                        }
                    }
                    self.mask = [0; LANES];
                }
                Op::Continue | Op::Return => {
                    self.leave(i.a as usize);
                    self.mask = [0; LANES];
                }
                Op::Discard => {
                    self.leave(usize::MAX);
                    for (k, m) in self.killed.iter_mut().zip(&self.mask) {
                        *k |= m;
                    }
                    self.mask = [0; LANES];
                }
                _ => compute(&mut self.registers, i),
            }
        }
        true
    }
}
