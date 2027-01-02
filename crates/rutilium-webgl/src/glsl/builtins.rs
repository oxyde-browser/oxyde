//! Built-in functions (GLSL ES 3.00 §8).

use super::codegen::{Generator, Slot, Val};
use super::types::{BOOL, Base, Dim, FLOAT, INT, Sampler, Type, UINT};
use super::{Result, Stage, error};
use crate::vm::{Lod, Op, TexKind, TexOp};

/// Functions cheap enough to be computed even if their value is not used.
pub(crate) fn is_light(name: &str) -> bool {
    matches!(
        name,
        "abs"
            | "sign"
            | "floor"
            | "ceil"
            | "fract"
            | "trunc"
            | "round"
            | "roundEven"
            | "min"
            | "max"
            | "mod"
            | "clamp"
            | "mix"
            | "step"
            | "smoothstep"
            | "dot"
            | "cross"
            | "length"
            | "distance"
            | "normalize"
            | "sqrt"
            | "inversesqrt"
            | "sin"
            | "cos"
            | "exp"
            | "exp2"
            | "log"
            | "log2"
            | "pow"
            | "radians"
            | "degrees"
            | "lessThan"
            | "greaterThan"
            | "lessThanEqual"
            | "greaterThanEqual"
            | "equal"
            | "notEqual"
            | "any"
            | "all"
            | "not"
            | "transpose"
    )
}

/// Comparison `<` or `<=` of components of kind `base`.
pub(crate) fn order(base: Base, strict: bool) -> Op {
    match (base, strict) {
        (Base::Float, true) => Op::Lt,
        (Base::Float, false) => Op::Le,
        (Base::Int, true) => Op::LtI,
        (Base::Int, false) => Op::LeI,
        (_, true) => Op::LtU,
        (_, false) => Op::LeU,
    }
}

const fn number(value: f32) -> Slot {
    Slot::Const(value.to_bits())
}

const ONE: Slot = number(1.0);
const ZERO: Slot = number(0.0);

/// The arguments are of kind `base`, with the same number of components
/// except those of rank `scalars`, which may have one.
fn similar(args: &[Val], base: Base, scalars: &[usize]) -> Option<Type> {
    let ty = args
        .iter()
        .map(|a| &a.ty)
        .max_by_key(|ty| ty.slots())
        .filter(|ty| matches!(ty, Type::Vec(b, _) if *b == base))?;
    args.iter()
        .enumerate()
        .all(|(rank, a)| a.ty == *ty || (scalars.contains(&rank) && a.ty == Type::Vec(base, 1)))
        .then(|| ty.clone())
}

fn vector(slots: Vec<Slot>) -> Val {
    Val {
        ty: Type::Vec(Base::Float, u8::try_from(slots.len()).unwrap_or(4)),
        slots,
    }
}

impl Generator<'_> {
    fn clamp(&mut self, x: &[Slot], low: &[Slot], high: &[Slot]) -> Vec<Slot> {
        let x = self.zip(Op::Max, x, low);
        self.zip(Op::Min, &x, high)
    }

    fn normalize(&mut self, x: &[Slot]) -> Vec<Slot> {
        let square = self.dot(x, x);
        let scale = self.emit(Op::InverseSqrt, &[square]);
        self.zip(Op::Mul, x, &[scale])
    }

    /// `a * b - c * d`.
    fn minor(&mut self, a: Slot, b: Slot, c: Slot, d: Slot) -> Slot {
        let left = self.emit(Op::Mul, &[a, b]);
        let right = self.emit(Op::Mul, &[c, d]);
        self.emit(Op::Sub, &[left, right])
    }

    /// Determinant of a square matrix, and its cofactors in the order of its
    /// transposed columns.
    fn cofactors(&mut self, n: usize, m: &[Slot]) -> (Slot, Vec<Slot>) {
        let at = |c: usize, r: usize| m[c * n + r];
        let mut out = Vec::new();
        match n {
            2 => {
                let (b, c) = (at(1, 0), at(0, 1));
                let (b, c) = (self.emit(Op::Neg, &[b]), self.emit(Op::Neg, &[c]));
                out.extend([at(1, 1), c, b, at(0, 0)]);
            }
            3 => {
                for c in 0..3 {
                    for r in 0..3 {
                        // Cyclic ranks give the sign.
                        let (c1, c2) = ((r + 1) % 3, (r + 2) % 3);
                        let (r1, r2) = ((c + 1) % 3, (c + 2) % 3);
                        out.push(self.minor(at(c1, r1), at(c2, r2), at(c2, r1), at(c1, r2)));
                    }
                }
            }
            _ => {
                for c in 0..4 {
                    for r in 0..4 {
                        let columns: Vec<usize> = (0..4).filter(|i| *i != r).collect();
                        let rows: Vec<usize> = (0..4).filter(|i| *i != c).collect();
                        let mut terms = Vec::new();
                        for i in 0..3 {
                            let (i1, i2) = ((i + 1) % 3, (i + 2) % 3);
                            let small = self.minor(
                                at(columns[i1], rows[1]),
                                at(columns[i2], rows[2]),
                                at(columns[i2], rows[1]),
                                at(columns[i1], rows[2]),
                            );
                            terms.push(self.emit(Op::Mul, &[at(columns[i], rows[0]), small]));
                        }
                        let sum = self.sum(Op::Add, &terms);
                        out.push(if (c + r) % 2 == 1 {
                            self.emit(Op::Neg, &[sum])
                        } else {
                            sum
                        });
                    }
                }
            }
        }
        // First column by its cofactors, which are the first row of `out`.
        let first: Vec<Slot> = (0..n).map(|r| at(0, r)).collect();
        let matching: Vec<Slot> = (0..n).map(|r| out[r * n]).collect();
        let determinant = self.dot(&first, &matching);
        (determinant, out)
    }
}

/// Calls the built-in function `name`. `None` if no form of it takes these
/// arguments.
pub(crate) fn call(
    g: &mut Generator<'_>,
    name: &str,
    args: &[Val],
    line: u32,
) -> Result<Option<Val>> {
    if name.starts_with("texture") || name.starts_with("texel") || name.starts_with("shadow") {
        return texture(g, name, args, line);
    }
    Ok(ordinary(g, name, args))
}

#[expect(clippy::too_many_lines, reason = "one arm per function")]
fn ordinary(g: &mut Generator<'_>, name: &str, args: &[Val]) -> Option<Val> {
    let modern = g.version >= 300;
    let same = |ty: &Type, slots: Vec<Slot>| {
        Some(Val {
            ty: ty.clone(),
            slots,
        })
    };
    let float_one = |slot| {
        Some(Val {
            ty: FLOAT,
            slots: vec![slot],
        })
    };

    // One float argument, component by component.
    let unary = match name {
        "sin" => Some(Op::Sin),
        "cos" => Some(Op::Cos),
        "tan" => Some(Op::Tan),
        "asin" => Some(Op::Asin),
        "acos" => Some(Op::Acos),
        "atan" if args.len() == 1 => Some(Op::Atan),
        "sinh" if modern => Some(Op::Sinh),
        "cosh" if modern => Some(Op::Cosh),
        "tanh" if modern => Some(Op::Tanh),
        "asinh" if modern => Some(Op::Asinh),
        "acosh" if modern => Some(Op::Acosh),
        "atanh" if modern => Some(Op::Atanh),
        "exp" => Some(Op::Exp),
        "log" => Some(Op::Log),
        "exp2" => Some(Op::Exp2),
        "log2" => Some(Op::Log2),
        "sqrt" => Some(Op::Sqrt),
        "inversesqrt" => Some(Op::InverseSqrt),
        "floor" => Some(Op::Floor),
        "ceil" => Some(Op::Ceil),
        "fract" => Some(Op::Fract),
        "trunc" if modern => Some(Op::Trunc),
        "round" | "roundEven" if modern => Some(Op::Round),
        "dFdx" if g.stage == Stage::Fragment => Some(Op::Dfdx),
        "dFdy" if g.stage == Stage::Fragment => Some(Op::Dfdy),
        _ => None,
    };
    if let Some(op) = unary {
        let [x] = args else { return None };
        let ty = similar(args, Base::Float, &[])?;
        let slots = g.map(op, &x.slots);
        return same(&ty, slots);
    }

    let base = args.first()?.ty.base()?;
    match (name, args) {
        ("radians" | "degrees", [x]) => {
            let ty = similar(args, Base::Float, &[])?;
            let factor = if name == "radians" {
                std::f32::consts::PI / 180.0
            } else {
                180.0 / std::f32::consts::PI
            };
            let slots = g.zip(Op::Mul, &x.slots, &[number(factor)]);
            same(&ty, slots)
        }
        ("fwidth", [x]) if g.stage == Stage::Fragment => {
            let ty = similar(args, Base::Float, &[])?;
            let (dx, dy) = (g.map(Op::Dfdx, &x.slots), g.map(Op::Dfdy, &x.slots));
            let (dx, dy) = (g.map(Op::Abs, &dx), g.map(Op::Abs, &dy));
            let slots = g.zip(Op::Add, &dx, &dy);
            same(&ty, slots)
        }
        ("abs" | "sign", [x]) => {
            let op = match (name, base) {
                ("abs", Base::Float) => Op::Abs,
                ("sign", Base::Float) => Op::Sign,
                ("abs", Base::Int) if modern => Op::AbsI,
                ("sign", Base::Int) if modern => Op::SignI,
                _ => return None,
            };
            let ty = similar(args, base, &[])?;
            let slots = g.map(op, &x.slots);
            same(&ty, slots)
        }
        ("atan", [y, x]) => {
            let ty = similar(args, Base::Float, &[])?;
            let slots = g.zip(Op::Atan2, &y.slots, &x.slots);
            same(&ty, slots)
        }
        ("pow", [x, y]) => {
            let ty = similar(args, Base::Float, &[])?;
            let slots = g.zip(Op::Pow, &x.slots, &y.slots);
            same(&ty, slots)
        }
        ("mod", [x, y]) => {
            let ty = similar(args, Base::Float, &[1])?;
            let slots = g.zip(Op::Mod, &x.slots, &y.slots);
            same(&ty, slots)
        }
        ("min" | "max", [x, y]) => {
            let op = match (name, base) {
                ("min", Base::Float) => Op::Min,
                ("max", Base::Float) => Op::Max,
                _ if !modern => return None,
                ("min", Base::Int) => Op::MinI,
                ("max", Base::Int) => Op::MaxI,
                ("min", Base::Uint) => Op::MinU,
                ("max", Base::Uint) => Op::MaxU,
                _ => return None,
            };
            let ty = similar(args, base, &[1])?;
            let slots = g.zip(op, &x.slots, &y.slots);
            same(&ty, slots)
        }
        ("clamp", [x, low, high]) => {
            let ty = similar(args, base, &[1, 2])?;
            let (max, min) = match base {
                Base::Float => (Op::Max, Op::Min),
                Base::Int if modern => (Op::MaxI, Op::MinI),
                Base::Uint if modern => (Op::MaxU, Op::MinU),
                _ => return None,
            };
            let slots = g.zip(max, &x.slots, &low.slots);
            let slots = g.zip(min, &slots, &high.slots);
            same(&ty, slots)
        }
        ("mix", [x, y, a]) => {
            if matches!(a.ty, Type::Vec(Base::Bool, _)) {
                if !modern || x.ty != y.ty || x.slots.len() != a.slots.len() {
                    return None;
                }
                let slots = a
                    .slots
                    .iter()
                    .zip(x.slots.iter().zip(&y.slots))
                    .map(|(a, (x, y))| g.emit(Op::Select, &[*a, *y, *x]))
                    .collect();
                return same(&x.ty, slots);
            }
            let ty = similar(args, Base::Float, &[2])?;
            let difference = g.zip(Op::Sub, &y.slots, &x.slots);
            let product = g.zip(Op::Mul, &difference, &a.slots);
            let slots = g.zip(Op::Add, &product, &x.slots);
            same(&ty, slots)
        }
        ("step", [edge, x]) => {
            let ty = similar(args, Base::Float, &[0])?;
            let above = g.zip(Op::Le, &edge.slots, &x.slots);
            let slots = g.zip(Op::And, &above, &[ONE]);
            same(&ty, slots)
        }
        ("smoothstep", [low, high, x]) => {
            let ty = similar(args, Base::Float, &[0, 1])?;
            let width = g.zip(Op::Sub, &high.slots, &low.slots);
            let t = g.zip(Op::Sub, &x.slots, &low.slots);
            let t = g.zip(Op::Div, &t, &width);
            let t = g.clamp(&t, &[ZERO], &[ONE]);
            let double = g.zip(Op::Mul, &t, &[number(-2.0)]);
            let rest = g.zip(Op::Add, &double, &[number(3.0)]);
            let square = g.zip(Op::Mul, &t, &t);
            let slots = g.zip(Op::Mul, &square, &rest);
            same(&ty, slots)
        }
        ("isnan" | "isinf", [x]) if modern && base == Base::Float => {
            let op = if name == "isnan" {
                Op::IsNan
            } else {
                Op::IsInf
            };
            let slots = g.map(op, &x.slots);
            let count = u8::try_from(slots.len()).ok()?;
            same(&Type::Vec(Base::Bool, count), slots)
        }
        ("floatBitsToInt" | "floatBitsToUint", [x]) if modern && base == Base::Float => {
            let to = if name.ends_with("Uint") {
                Base::Uint
            } else {
                Base::Int
            };
            let count = u8::try_from(x.slots.len()).ok()?;
            same(&Type::Vec(to, count), x.slots.clone())
        }
        ("intBitsToFloat", [x]) if modern && base == Base::Int => Some(vector(x.slots.clone())),
        ("uintBitsToFloat", [x]) if modern && base == Base::Uint => Some(vector(x.slots.clone())),
        ("packSnorm2x16" | "packUnorm2x16" | "packHalf2x16", [x]) if modern => {
            if x.ty != Type::Vec(Base::Float, 2) {
                return None;
            }
            let op = match name {
                "packSnorm2x16" => Op::PackSnorm,
                "packUnorm2x16" => Op::PackUnorm,
                _ => Op::PackHalf,
            };
            let slot = g.emit(op, &x.slots);
            same(&UINT, vec![slot])
        }
        ("unpackSnorm2x16" | "unpackUnorm2x16" | "unpackHalf2x16", [x]) if modern => {
            if x.ty != UINT {
                return None;
            }
            let op = match name {
                "unpackSnorm2x16" => Op::UnpackSnorm,
                "unpackUnorm2x16" => Op::UnpackUnorm,
                _ => Op::UnpackHalf,
            };
            let slots = (0..2)
                .map(|half| g.emit(op, &[x.slots[0], Slot::Const(half)]))
                .collect();
            Some(vector(slots))
        }

        // Geometry.
        ("dot", [x, y]) => {
            similar(args, Base::Float, &[])?;
            let slot = g.dot(&x.slots, &y.slots);
            float_one(slot)
        }
        ("length", [x]) => {
            similar(args, Base::Float, &[])?;
            if x.slots.len() == 1 {
                let slot = g.emit(Op::Abs, &x.slots);
                return float_one(slot);
            }
            let square = g.dot(&x.slots, &x.slots);
            let slot = g.emit(Op::Sqrt, &[square]);
            float_one(slot)
        }
        ("distance", [x, y]) => {
            similar(args, Base::Float, &[])?;
            let d = g.zip(Op::Sub, &x.slots, &y.slots);
            let square = g.dot(&d, &d);
            let slot = g.emit(Op::Sqrt, &[square]);
            float_one(slot)
        }
        ("normalize", [x]) => {
            let ty = similar(args, Base::Float, &[])?;
            let slots = g.normalize(&x.slots);
            same(&ty, slots)
        }
        ("cross", [x, y]) => {
            let ty = similar(args, Base::Float, &[])?;
            let (x, y) = (&x.slots, &y.slots);
            if x.len() != 3 {
                return None;
            }
            let slots = (0..3)
                .map(|i| {
                    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                    g.minor(x[j], y[k], x[k], y[j])
                })
                .collect();
            same(&ty, slots)
        }
        ("faceforward", [n, i, reference]) => {
            let ty = similar(args, Base::Float, &[])?;
            let d = g.dot(&reference.slots, &i.slots);
            let front = g.emit(Op::Lt, &[d, ZERO]);
            let back = g.map(Op::Neg, &n.slots);
            let slots = n
                .slots
                .iter()
                .zip(back)
                .map(|(n, back)| g.emit(Op::Select, &[front, *n, back]))
                .collect();
            same(&ty, slots)
        }
        ("reflect", [i, n]) => {
            let ty = similar(args, Base::Float, &[])?;
            let d = g.dot(&n.slots, &i.slots);
            let scale = g.emit(Op::Mul, &[d, number(-2.0)]);
            let scaled = g.zip(Op::Mul, &n.slots, &[scale]);
            let slots = g.zip(Op::Add, &scaled, &i.slots);
            same(&ty, slots)
        }
        ("refract", [i, n, eta]) => {
            if eta.ty != FLOAT {
                return None;
            }
            let ty = similar(&args[..2], Base::Float, &[])?;
            let eta = eta.slots[0];
            let d = g.dot(&n.slots, &i.slots);
            // k = 1 - eta² (1 - d²)
            let square = g.emit(Op::Mul, &[d, d]);
            let rest = g.emit(Op::Sub, &[ONE, square]);
            let eta_square = g.emit(Op::Mul, &[eta, eta]);
            let product = g.emit(Op::Mul, &[eta_square, rest]);
            let k = g.emit(Op::Sub, &[ONE, product]);
            let passes = g.emit(Op::Le, &[ZERO, k]);
            let root = g.emit(Op::Sqrt, &[k]);
            let along = g.emit(Op::Mul, &[eta, d]);
            let scale = g.emit(Op::Add, &[along, root]);
            let incident = g.zip(Op::Mul, &i.slots, &[eta]);
            let normal = g.zip(Op::Mul, &n.slots, &[scale]);
            let out = g.zip(Op::Sub, &incident, &normal);
            let slots = g.zip(Op::And, &out, &[passes]);
            same(&ty, slots)
        }

        // Matrices.
        ("matrixCompMult", [x, y]) => {
            if x.ty != y.ty || !matches!(x.ty, Type::Mat(..)) {
                return None;
            }
            let slots = g.zip(Op::Mul, &x.slots, &y.slots);
            same(&x.ty, slots)
        }
        ("outerProduct", [c, r]) if modern => {
            let (Type::Vec(Base::Float, rows), Type::Vec(Base::Float, columns)) = (&c.ty, &r.ty)
            else {
                return None;
            };
            if *rows < 2 || *columns < 2 {
                return None;
            }
            let mut slots = Vec::new();
            for factor in &r.slots {
                slots.extend(g.zip(Op::Mul, &c.slots, &[*factor]));
            }
            same(&Type::Mat(*columns, *rows), slots)
        }
        ("transpose", [m]) if modern => {
            let Type::Mat(c, r) = m.ty else { return None };
            let (columns, rows) = (usize::from(c), usize::from(r));
            let slots = (0..rows)
                .flat_map(|row| (0..columns).map(move |column| column * rows + row))
                .map(|i| m.slots[i])
                .collect();
            same(&Type::Mat(r, c), slots)
        }
        ("determinant" | "inverse", [m]) if modern => {
            let Type::Mat(c, r) = m.ty else { return None };
            if c != r {
                return None;
            }
            let (determinant, cofactors) = g.cofactors(usize::from(c), &m.slots);
            if name == "determinant" {
                return float_one(determinant);
            }
            let scale = g.emit(Op::Div, &[ONE, determinant]);
            let slots = g.zip(Op::Mul, &cofactors, &[scale]);
            same(&m.ty, slots)
        }

        // Comparisons of vectors.
        (
            "lessThan" | "lessThanEqual" | "greaterThan" | "greaterThanEqual" | "equal"
            | "notEqual",
            [x, y],
        ) => {
            let count = u8::try_from(x.slots.len()).ok()?;
            if x.ty != y.ty || count < 2 || !matches!(x.ty, Type::Vec(..)) {
                return None;
            }
            let equality = matches!(name, "equal" | "notEqual");
            if base == Base::Bool && !equality {
                return None;
            }
            let op = match (name, base) {
                ("equal", Base::Float) => Op::Eq,
                ("equal", _) => Op::EqI,
                ("notEqual", Base::Float) => Op::Ne,
                ("notEqual", _) => Op::NeI,
                _ => order(base, !name.ends_with("Equal")),
            };
            let (x, y) = if name.starts_with("greater") {
                (y, x)
            } else {
                (x, y)
            };
            let slots = g.zip(op, &x.slots, &y.slots);
            same(&Type::Vec(Base::Bool, count), slots)
        }
        ("any" | "all", [x]) if base == Base::Bool && x.slots.len() > 1 => {
            let op = if name == "any" { Op::Or } else { Op::And };
            let slot = g.sum(op, &x.slots);
            same(&BOOL, vec![slot])
        }
        ("not", [x]) if base == Base::Bool && x.slots.len() > 1 => {
            let slots = g.map(Op::Not, &x.slots);
            same(&x.ty, slots)
        }
        _ => None,
    }
}

/// What the name of a texture function asks for.
#[derive(Default)]
struct Form {
    projected: bool,
    explicit: bool,
    gradients: bool,
    offset: bool,
    fetch: bool,
}

/// Form of a function of the language 1.00, and the sampler it takes.
fn old_form(name: &str) -> Option<(Form, Dim)> {
    let name = name.strip_suffix("EXT").unwrap_or(name);
    let (rest, dim) = if let Some(rest) = name.strip_prefix("texture2D") {
        (rest, Dim::D2)
    } else {
        (name.strip_prefix("textureCube")?, Dim::Cube)
    };
    let (rest, projected) = match rest.strip_prefix("Proj") {
        Some(rest) if dim == Dim::D2 => (rest, true),
        Some(_) => return None,
        None => (rest, false),
    };
    let form = Form {
        projected,
        explicit: rest == "Lod",
        gradients: rest == "Grad",
        ..Form::default()
    };
    matches!(rest, "" | "Lod" | "Grad").then_some((form, dim))
}

fn new_form(name: &str) -> Option<Form> {
    let mut form = Form::default();
    let mut rest = match name.strip_prefix("texelFetch") {
        Some(rest) => {
            form.fetch = true;
            rest
        }
        None => name.strip_prefix("texture")?,
    };
    for (word, field) in [
        ("Proj", &mut form.projected),
        ("Lod", &mut form.explicit),
        ("Grad", &mut form.gradients),
        ("Offset", &mut form.offset),
    ] {
        if let Some(after) = rest.strip_prefix(word) {
            *field = true;
            rest = after;
        }
    }
    rest.is_empty().then_some(form)
}

fn texture(g: &mut Generator<'_>, name: &str, args: &[Val], line: u32) -> Result<Option<Val>> {
    let Some((
        Val {
            ty: Type::Sampler(sampler),
            slots,
        },
        args,
    )) = args.split_first()
    else {
        return Ok(None);
    };
    let sampler = *sampler;
    let unit = g.register(slots[0]);
    let zero = g.register(ZERO);
    let integers = if sampler.dim == Dim::D2 || sampler.dim == Dim::Cube {
        2
    } else {
        3
    };
    if name == "textureSize" && g.version >= 300 {
        let [lod] = args else { return Ok(None) };
        if lod.ty != INT {
            return Ok(None);
        }
        let lod = g.register(lod.slots[0]);
        let dst = g.texel();
        g.texture(TexOp {
            kind: TexKind::Size(lod),
            sampler,
            unit,
            coord: [zero; 3],
            compare: None,
            offset: [0; 3],
            dst,
        });
        return Ok(Some(Val {
            ty: Type::Vec(Base::Int, integers),
            slots: dst[..usize::from(integers)]
                .iter()
                .map(|r| Slot::Reg(*r))
                .collect(),
        }));
    }
    let form = if g.version >= 300 {
        new_form(name)
    } else {
        old_form(name)
            .filter(|(_, dim)| *dim == sampler.dim)
            .map(|(form, _)| form)
    };
    let Some(form) = form else { return Ok(None) };
    let Some((coord, args)) = args.split_first() else {
        return Ok(None);
    };
    read(g, sampler, unit, &form, coord, args, line)
}

fn read(
    g: &mut Generator<'_>,
    sampler: Sampler,
    unit: u32,
    form: &Form,
    coord: &Val,
    args: &[Val],
    line: u32,
) -> Result<Option<Val>> {
    let zero = g.register(ZERO);
    let needed = if sampler.dim == Dim::D2 { 2 } else { 3 };
    let given = coord.slots.len();
    let kind = if form.fetch { Base::Int } else { Base::Float };
    if coord.ty.base() != Some(kind) || matches!(coord.ty, Type::Mat(..)) {
        return Ok(None);
    }
    let mut slots = coord.slots.clone();
    let mut compare = None;
    let fits = if form.projected {
        // (x, y, w), (x, y, ignored, w), or (x, y, z, w) for a volume.
        sampler.dim != Dim::Cube
            && sampler.dim != Dim::Array
            && (given == needed + 1 || given == 4)
            && !(sampler.shadow && given != 4)
    } else {
        // A comparison takes the component after the coordinates.
        given == needed + usize::from(sampler.shadow)
            || (sampler.shadow && needed == 2 && given == 3)
    };
    if !fits || (form.fetch && (sampler.dim == Dim::Cube || sampler.shadow)) {
        return Ok(None);
    }
    if form.projected {
        let w = slots[given - 1];
        slots.truncate(given - 1);
        slots = g.zip(Op::Div, &slots, &[w]);
    }
    if sampler.shadow {
        compare = Some(g.register(slots[needed]));
    }
    slots.truncate(needed);
    let mut registers = [zero; 3];
    for (r, slot) in registers.iter_mut().zip(&slots) {
        *r = g.register(*slot);
    }

    let mut args = args.iter();
    let scalar = |v: &Val, ty: &Type| (v.ty == *ty).then(|| v.slots[0]);
    let kind = if form.fetch {
        let Some(lod) = args.next().and_then(|v| scalar(v, &INT)) else {
            return Ok(None);
        };
        TexKind::Fetch(g.register(lod))
    } else if form.explicit {
        let Some(lod) = args.next().and_then(|v| scalar(v, &FLOAT)) else {
            return Ok(None);
        };
        TexKind::Sample(Lod::Explicit(g.register(lod)))
    } else if form.gradients {
        let count = if matches!(sampler.dim, Dim::D2 | Dim::Array) {
            2
        } else {
            3
        };
        let mut both = [[zero; 3]; 2];
        for gradient in &mut both {
            let Some(v) = args
                .next()
                .filter(|v| v.ty == Type::Vec(Base::Float, count))
            else {
                return Ok(None);
            };
            for (r, slot) in gradient.iter_mut().zip(&v.slots) {
                *r = g.register(*slot);
            }
        }
        TexKind::Sample(Lod::Gradients(both[0], both[1]))
    } else if g.stage == Stage::Vertex {
        // No derivatives there: the first level.
        TexKind::Sample(Lod::Explicit(zero))
    } else {
        TexKind::Sample(Lod::Implicit(None))
    };
    let mut offset = [0; 3];
    if form.offset {
        let count = if sampler.dim == Dim::D3 { 3 } else { 2 };
        let Some(v) = args.next().filter(|v| v.ty == Type::Vec(Base::Int, count)) else {
            return Ok(None);
        };
        for (o, slot) in offset.iter_mut().zip(&v.slots) {
            let Slot::Const(bits) = slot else {
                return error(line, "a texture offset must be constant");
            };
            *o = bits.cast_signed();
            if !(-8..=7).contains(o) {
                return error(line, "texture offset out of range");
            }
        }
    }
    let kind = match (kind, args.next()) {
        (TexKind::Sample(Lod::Implicit(None)), Some(bias)) => {
            let Some(bias) = scalar(bias, &FLOAT) else {
                return Ok(None);
            };
            TexKind::Sample(Lod::Implicit(Some(g.register(bias))))
        }
        (kind, None) => kind,
        // The bias of a vertex shader has no effect, but is accepted.
        (kind, Some(_)) if g.stage == Stage::Vertex => kind,
        _ => return Ok(None),
    };
    if args.next().is_some() {
        return Ok(None);
    }
    let dst = g.texel();
    g.texture(TexOp {
        kind,
        sampler,
        unit,
        coord: registers,
        compare,
        offset,
        dst,
    });
    Ok(Some(if sampler.shadow {
        Val {
            ty: FLOAT,
            slots: vec![Slot::Reg(dst[0])],
        }
    } else {
        Val {
            ty: Type::Vec(sampler.base, 4),
            slots: dst.iter().map(|r| Slot::Reg(*r)).collect(),
        }
    }))
}
