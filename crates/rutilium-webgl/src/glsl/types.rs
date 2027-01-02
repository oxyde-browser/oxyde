//! Types of the language.

use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Base {
    Float,
    Int,
    Uint,
    Bool,
}

/// Shape of the texture a sampler reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Dim {
    D2,
    Cube,
    D3,
    Array,
}

/// A sampler type: shape, kind of texel, comparison with a depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Sampler {
    pub(crate) dim: Dim,
    pub(crate) base: Base,
    pub(crate) shadow: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Struct {
    pub(crate) name: Arc<str>,
    pub(crate) fields: Vec<(Arc<str>, Type)>,
    /// Two structures are the same type only if declared at the same place.
    pub(crate) id: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Type {
    Void,
    /// Scalar (one component) or vector.
    Vec(Base, u8),
    /// Columns, rows.
    Mat(u8, u8),
    Sampler(Sampler),
    Array(Arc<Type>, u32),
    Struct(Arc<Struct>),
}

pub(crate) const FLOAT: Type = Type::Vec(Base::Float, 1);
pub(crate) const INT: Type = Type::Vec(Base::Int, 1);
pub(crate) const UINT: Type = Type::Vec(Base::Uint, 1);
pub(crate) const BOOL: Type = Type::Vec(Base::Bool, 1);

impl Type {
    /// Number of 32-bit components.
    pub(crate) fn slots(&self) -> usize {
        match self {
            Self::Void => 0,
            Self::Vec(_, n) => usize::from(*n),
            Self::Mat(c, r) => usize::from(*c) * usize::from(*r),
            Self::Sampler(_) => 1,
            Self::Array(of, n) => of.slots().saturating_mul(*n as usize),
            Self::Struct(s) => s
                .fields
                .iter()
                .fold(0, |sum, (_, t)| t.slots().saturating_add(sum)),
        }
    }

    /// Kind of component of a scalar, a vector or a matrix.
    pub(crate) fn base(&self) -> Option<Base> {
        match self {
            Self::Vec(base, _) => Some(*base),
            Self::Mat(..) => Some(Base::Float),
            _ => None,
        }
    }

    pub(crate) fn is_scalar(&self) -> bool {
        matches!(self, Self::Vec(_, 1))
    }

    pub(crate) fn has_sampler(&self) -> bool {
        match self {
            Self::Sampler(_) => true,
            Self::Array(of, _) => of.has_sampler(),
            Self::Struct(s) => s.fields.iter().any(|(_, t)| t.has_sampler()),
            _ => false,
        }
    }

    /// Kinds of components, in order.
    pub(crate) fn bases(&self, out: &mut Vec<Base>) {
        match self {
            Self::Void => {}
            Self::Vec(base, n) => out.extend((0..*n).map(|_| *base)),
            Self::Mat(..) => out.extend((0..self.slots()).map(|_| Base::Float)),
            Self::Sampler(_) => out.push(Base::Int),
            Self::Array(of, n) => (0..*n).for_each(|_| of.bases(out)),
            Self::Struct(s) => s.fields.iter().for_each(|(_, t)| t.bases(out)),
        }
    }

    /// Type named by a keyword.
    pub(crate) fn from_keyword(name: &str, version: u32) -> Option<Self> {
        let vector = |base, rest: &str| match rest {
            "2" => Some(Self::Vec(base, 2)),
            "3" => Some(Self::Vec(base, 3)),
            "4" => Some(Self::Vec(base, 4)),
            _ => None,
        };
        let modern = version >= 300;
        match name {
            "void" => return Some(Self::Void),
            "float" => return Some(FLOAT),
            "int" => return Some(INT),
            "bool" => return Some(BOOL),
            "uint" if modern => return Some(UINT),
            _ => {}
        }
        if let Some(rest) = name.strip_prefix("vec") {
            return vector(Base::Float, rest);
        }
        if let Some(rest) = name.strip_prefix("ivec") {
            return vector(Base::Int, rest);
        }
        if let Some(rest) = name.strip_prefix("bvec") {
            return vector(Base::Bool, rest);
        }
        if let Some(rest) = name.strip_prefix("uvec").filter(|_| modern) {
            return vector(Base::Uint, rest);
        }
        if let Some(rest) = name.strip_prefix("mat") {
            let side = |b: u8| (b'2'..=b'4').contains(&b).then(|| b - b'0');
            return match rest.as_bytes() {
                [n] => side(*n).map(|n| Self::Mat(n, n)),
                [c, b'x', r] if modern => Some(Self::Mat(side(*c)?, side(*r)?)),
                _ => None,
            };
        }
        let (base, rest) = match name.as_bytes().first() {
            Some(b'i') if modern => (Base::Int, &name[1..]),
            Some(b'u') if modern => (Base::Uint, &name[1..]),
            _ => (Base::Float, name),
        };
        let (rest, shadow) = match rest.strip_suffix("Shadow") {
            Some(rest) if modern && base == Base::Float => (rest, true),
            Some(_) => return None,
            None => (rest, false),
        };
        let dim = match rest {
            "sampler2D" => Dim::D2,
            "samplerCube" => Dim::Cube,
            "sampler3D" if modern && !shadow => Dim::D3,
            "sampler2DArray" if modern => Dim::Array,
            _ => return None,
        };
        Some(Self::Sampler(Sampler { dim, base, shadow }))
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Void => f.write_str("void"),
            Self::Vec(base, n) => {
                let (scalar, prefix) = match base {
                    Base::Float => ("float", ""),
                    Base::Int => ("int", "i"),
                    Base::Uint => ("uint", "u"),
                    Base::Bool => ("bool", "b"),
                };
                if *n == 1 {
                    f.write_str(scalar)
                } else {
                    write!(f, "{prefix}vec{n}")
                }
            }
            Self::Mat(c, r) if c == r => write!(f, "mat{c}"),
            Self::Mat(c, r) => write!(f, "mat{c}x{r}"),
            Self::Sampler(_) => f.write_str("sampler"),
            Self::Array(of, n) => write!(f, "{of}[{n}]"),
            Self::Struct(s) => f.write_str(&s.name),
        }
    }
}
