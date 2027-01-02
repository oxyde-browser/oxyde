//! Conversions de types (ECMA-262 §7.1) et opérateurs (§13).

use std::sync::Arc;

use crate::ast::BinaryOp;
use crate::bigint::BigInt;
use crate::bytecode::UnaryKind;
use crate::heap::{Heap, Kind, Property, Slot};
use crate::value::{
    JsStr, ObjId, PropertyKey, Symbol, Value, number_to_string, string_to_number, to_int32,
    to_uint32,
};
use crate::vm::{JsResult, Vm};

/// Type préféré d'une conversion en primitive (ECMA-262, « hint »).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hint {
    /// Pas de préférence (`+`, `==`) : nombre, sauf pour les dates.
    Default,
    Number,
    String,
}
/// What `typeof` may answer.
const TYPE_NAMES: [&str; 8] = [
    "undefined",
    "object",
    "boolean",
    "number",
    "string",
    "symbol",
    "bigint",
    "function",
];

/// Rank in [`TYPE_NAMES`] of the type of `value`.
fn type_rank(heap: &Heap, value: &Value) -> usize {
    match value {
        Value::Undefined | Value::Hole => 0,
        Value::Null => 1,
        Value::Bool(_) => 2,
        Value::Number(_) => 3,
        Value::String(_) | Value::Concat(_) => 4,
        Value::Symbol(_) => 5,
        Value::BigInt(_) => 6,
        Value::Object(_) if heap.is_undetectable(value) => 0,
        Value::Object(id) if heap.get(*id).is_callable() => 7,
        Value::Object(_) => 1,
    }
}

/// `typeof value` as a string of the script, made once for all.
pub(crate) fn type_name(heap: &Heap, value: &Value) -> Value {
    static NAMES: std::sync::LazyLock<[JsStr; 8]> =
        std::sync::LazyLock::new(|| TYPE_NAMES.map(JsStr::from));
    Value::String(JsStr::clone(&NAMES[type_rank(heap, value)]))
}

impl Vm {
    /// Résultat de `typeof`.
    #[must_use]
    pub fn type_of(&self, value: &Value) -> &'static str {
        TYPE_NAMES[type_rank(&self.heap, value)]
    }

    /// `ToPrimitive` : `prefer_string` choisit l'ordre `toString` / `valueOf`.
    pub(crate) fn to_primitive(&mut self, value: &Value, prefer_string: bool) -> JsResult {
        let hint = if prefer_string {
            Hint::String
        } else {
            Hint::Number
        };
        self.to_primitive_hint(value, hint)
    }

    /// `ToPrimitive` avec son indication : la méthode `Symbol.toPrimitive` de
    /// l'objet l'emporte, sinon `valueOf` et `toString` sont essayées.
    pub(crate) fn to_primitive_hint(&mut self, value: &Value, hint: Hint) -> JsResult {
        if value.as_object().is_none() {
            return Ok(value.clone());
        }
        let key = PropertyKey::Symbol(self.well_known.to_primitive.clone());
        let exotic = self.get_key(value, &key)?;
        if !exotic.is_nullish() {
            let name = match hint {
                Hint::Default => "default",
                Hint::Number => "number",
                Hint::String => "string",
            };
            // Appeler une valeur non appelable lève la `TypeError` attendue.
            let result = self.call(&exotic, value, &[Value::string(name)])?;
            if result.as_object().is_some() {
                return Err(self.type_error("Symbol.toPrimitive returned an object"));
            }
            return Ok(result);
        }
        self.ordinary_to_primitive(value, hint == Hint::String)
    }

    /// `OrdinaryToPrimitive` : `toString` puis `valueOf`, ou l'inverse.
    pub(crate) fn ordinary_to_primitive(&mut self, value: &Value, prefer_string: bool) -> JsResult {
        if value.as_object().is_none() {
            return Ok(value.clone());
        }
        // Une enveloppe (`new Number(1)`) passe par `valueOf` et `toString`
        // comme tout objet : le script peut les avoir redéfinies.
        let order = if prefer_string {
            ["toString", "valueOf"]
        } else {
            ["valueOf", "toString"]
        };
        for name in order {
            let method = self.get(value, name)?;
            if method
                .as_object()
                .is_some_and(|m| self.heap.get(m).is_callable())
            {
                let result = self.call(&method, value, &[])?;
                if result.as_object().is_none() {
                    return Ok(result);
                }
            }
        }
        Err(self.type_error("cannot convert the object to a primitive value"))
    }

    /// `ToNumber`.
    ///
    /// # Errors
    /// Toute valeur levée par `valueOf` ou `toString` d'un objet.
    pub fn to_number(&mut self, value: &Value) -> JsResult<f64> {
        Ok(match value {
            Value::Undefined | Value::Hole => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => f64::from(u8::from(*b)),
            Value::Number(n) => *n,
            Value::String(s) => string_to_number(s),
            Value::Concat(c) => string_to_number(&c.flat()),
            Value::Symbol(_) => {
                return Err(self.type_error("cannot convert a symbol to a number"));
            }
            Value::BigInt(_) => {
                return Err(
                    self.type_error("cannot convert a BigInt to a number; use Number(value)")
                );
            }
            Value::Object(_) => {
                let primitive = self.to_primitive(value, false)?;
                return self.to_number(&primitive);
            }
        })
    }

    /// `ToString`.
    ///
    /// # Errors
    /// Toute valeur levée par `toString` ou `valueOf` d'un objet.
    pub fn to_string(&mut self, value: &Value) -> JsResult<JsStr> {
        Ok(match value {
            Value::Undefined | Value::Hole => JsStr::from("undefined"),
            Value::Null => JsStr::from("null"),
            Value::Bool(b) => JsStr::from(if *b { "true" } else { "false" }),
            Value::Number(n) => JsStr::from(number_to_string(*n)),
            Value::String(s) => JsStr::clone(s),
            Value::Concat(c) => c.flat(),
            Value::Symbol(_) => {
                return Err(self.type_error("cannot convert a symbol to a string"));
            }
            Value::BigInt(b) => JsStr::from(b.to_string()),
            Value::Object(_) => {
                let primitive = self.to_primitive(value, true)?;
                return self.to_string(&primitive);
            }
        })
    }

    /// `ToPropertyKey` : chaîne ou symbole.
    ///
    /// # Errors
    /// Toute valeur levée par la conversion d'un objet en chaîne.
    pub fn to_key(&mut self, value: &Value) -> JsResult<PropertyKey> {
        match value {
            Value::Symbol(s) => Ok(PropertyKey::Symbol(s.clone())),
            // Un objet est d'abord réduit à une primitive, qui peut être un symbole.
            Value::Object(_) => match self.to_primitive_hint(value, Hint::String)? {
                Value::Symbol(s) => Ok(PropertyKey::Symbol(s)),
                primitive => self.to_property_key(&primitive).map(PropertyKey::String),
            },
            other => self.to_property_key(other).map(PropertyKey::String),
        }
    }

    /// `ToPropertyKey` restreint aux clés chaînes (un symbole lève `TypeError`).
    pub(crate) fn to_property_key(&mut self, value: &Value) -> JsResult<JsStr> {
        match value {
            Value::String(s) => Ok(JsStr::clone(s)),
            // Chemin rapide : petits entiers (index de tableau).
            Value::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n < 1e15 => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "entier positif borné"
                )]
                let index = *n as u64;
                Ok(JsStr::from(index.to_string()))
            }
            other => self.to_string(other),
        }
    }

    /// `ToNumeric` : nombre ou `BigInt`.
    pub(crate) fn to_numeric(&mut self, value: &Value) -> JsResult {
        match value {
            Value::BigInt(_) => Ok(value.clone()),
            Value::Object(_) => {
                let primitive = self.to_primitive(value, false)?;
                self.to_numeric(&primitive)
            }
            other => Ok(Value::Number(self.to_number(other)?)),
        }
    }

    /// `ToObject` : enveloppe une primitive.
    pub(crate) fn to_object(&mut self, value: &Value) -> JsResult {
        let proto = match value {
            Value::Object(_) => return Ok(value.clone()),
            Value::Concat(c) => return self.to_object(&Value::String(c.flat())),
            Value::Undefined | Value::Null | Value::Hole => {
                return Err(self.type_error("cannot convert undefined or null to an object"));
            }
            Value::Bool(_) => self.intrinsics.boolean_proto,
            Value::Number(_) => self.intrinsics.number_proto,
            Value::String(_) => self.intrinsics.string_proto,
            Value::Symbol(_) => self.intrinsics.symbol_proto,
            Value::BigInt(_) => self.intrinsics.bigint_proto,
        };
        let object = crate::heap::Object::new(Some(proto), Kind::Primitive(value.clone()));
        Ok(Value::Object(self.heap.alloc(object)))
    }

    /// Égalité stricte (`===`).
    #[must_use]
    pub fn strict_equals(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x == y,
            (Value::Undefined | Value::Hole, Value::Undefined | Value::Hole) => true,
            _ => a == b,
        }
    }

    /// Égalité « SameValueZero » (`includes`, `Map`, `Set`).
    #[must_use]
    pub fn same_value_zero(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x == y || (x.is_nan() && y.is_nan()),
            _ => Self::strict_equals(a, b),
        }
    }

    /// Égalité lâche (`==`).
    pub(crate) fn loose_equals(&mut self, a: &Value, b: &Value) -> JsResult<bool> {
        Ok(match (a, b) {
            (
                Value::Undefined | Value::Null | Value::Hole,
                Value::Undefined | Value::Null | Value::Hole,
            ) => true,
            (Value::Undefined | Value::Null | Value::Hole, other)
            | (other, Value::Undefined | Value::Null | Value::Hole) => {
                self.heap.is_undetectable(other)
            }
            (Value::Number(_), Value::String(s)) => {
                Self::strict_equals(a, &Value::Number(string_to_number(s)))
            }
            (Value::String(s), Value::Number(_)) => {
                Self::strict_equals(&Value::Number(string_to_number(s)), b)
            }
            (Value::Bool(x), _) => {
                return self.loose_equals(&Value::Number(f64::from(u8::from(*x))), b);
            }
            (_, Value::Bool(y)) => {
                return self.loose_equals(a, &Value::Number(f64::from(u8::from(*y))));
            }
            (Value::BigInt(x), Value::Number(y)) | (Value::Number(y), Value::BigInt(x)) => {
                x.compare_f64(*y) == Some(std::cmp::Ordering::Equal)
            }
            (Value::BigInt(x), Value::String(s)) | (Value::String(s), Value::BigInt(x)) => {
                BigInt::parse_string(s).is_some_and(|parsed| parsed == **x)
            }
            (
                Value::Object(_),
                Value::Number(_) | Value::String(_) | Value::BigInt(_) | Value::Symbol(_),
            ) => {
                let primitive = self.to_primitive_hint(a, Hint::Default)?;
                return self.loose_equals(&primitive, b);
            }
            (
                Value::Number(_) | Value::String(_) | Value::BigInt(_) | Value::Symbol(_),
                Value::Object(_),
            ) => {
                let primitive = self.to_primitive_hint(b, Hint::Default)?;
                return self.loose_equals(a, &primitive);
            }
            _ => Self::strict_equals(a, b),
        })
    }

    /// Comparaison `a < b` ; `None` si l'un des opérandes est `NaN`.
    /// `a < b` (ECMA-262 §7.2.13). `left_first` : `a` est l'opérande gauche
    /// du source, converti le premier ; sinon c'est `b` (`x > y` vaut `y < x`,
    /// mais `x` reste converti avant `y`).
    fn less_than(&mut self, a: &Value, b: &Value, left_first: bool) -> JsResult<Option<bool>> {
        let (a, b) = if left_first {
            let a = self.to_primitive(a, false)?;
            (a, self.to_primitive(b, false)?)
        } else {
            let b = self.to_primitive(b, false)?;
            (self.to_primitive(a, false)?, b)
        };
        if let (Value::String(x), Value::String(y)) = (&a, &b) {
            // Ordre des unités UTF-16, comme l'exige le langage.
            return Ok(Some(x.encode_utf16().lt(y.encode_utf16())));
        }
        match (&a, &b) {
            (Value::BigInt(x), Value::BigInt(y)) => return Ok(Some(x < y)),
            // Une chaîne qui n'est pas un entier rend la comparaison indéfinie.
            (Value::BigInt(x), Value::String(s)) => {
                return Ok(BigInt::parse_string(s).map(|parsed| **x < parsed));
            }
            (Value::String(s), Value::BigInt(y)) => {
                return Ok(BigInt::parse_string(s).map(|parsed| parsed < **y));
            }
            (Value::BigInt(x), _) => {
                let n = self.to_number(&b)?;
                return Ok(x.compare_f64(n).map(std::cmp::Ordering::is_lt));
            }
            (_, Value::BigInt(y)) => {
                let n = self.to_number(&a)?;
                return Ok(y.compare_f64(n).map(std::cmp::Ordering::is_gt));
            }
            _ => {}
        }
        let (x, y) = (self.to_number(&a)?, self.to_number(&b)?);
        Ok(x.partial_cmp(&y).map(std::cmp::Ordering::is_lt))
    }

    /// `value instanceof constructor`.
    pub(crate) fn instance_of(&mut self, value: &Value, constructor: &Value) -> JsResult<bool> {
        if let Some(answer) = self.plain_instance_of(value, constructor) {
            return Ok(answer);
        }
        if constructor.as_object().is_none() {
            return Err(self.type_error("the right-hand side of instanceof is not an object"));
        }
        let key = PropertyKey::Symbol(self.well_known.has_instance.clone());
        let method = self.get_key(constructor, &key)?;
        if !method.is_nullish() && method.as_object() != self.has_instance_function {
            if !crate::builtins::is_callable(self, &method) {
                return Err(self.type_error("Symbol.hasInstance is not a function"));
            }
            return Ok(self
                .call(&method, constructor, std::slice::from_ref(value))?
                .truthy());
        }
        if !crate::builtins::is_callable(self, constructor) {
            return Err(self.type_error("the right-hand side of instanceof is not a function"));
        }
        self.ordinary_has_instance(value, constructor)
    }

    /// What `value instanceof constructor` gives when finding it out runs no
    /// script: a function that nothing gives another `Symbol.hasInstance`,
    /// whose `prototype` is a stored object, and no proxy on the way. `None`
    /// leaves the answer to the general way.
    pub(crate) fn plain_instance_of(&self, value: &Value, constructor: &Value) -> Option<bool> {
        let has_instance = (&self.well_known.has_instance, self.has_instance_function);
        plain_instance_of(&self.heap, has_instance, value, constructor)
    }

    /// `OrdinaryHasInstance` (ECMA-262 §7.3.21).
    pub(crate) fn ordinary_has_instance(
        &mut self,
        value: &Value,
        constructor: &Value,
    ) -> JsResult<bool> {
        let Some(ctor) = constructor
            .as_object()
            .filter(|c| self.heap.get(*c).is_callable())
        else {
            return Ok(false);
        };
        // Fonction liée : on teste contre la fonction d'origine.
        if let Kind::Bound(bound) = &self.heap.get(ctor).kind {
            let target = Value::Object(bound.target);
            return self.instance_of(value, &target);
        }
        let Some(mut current) = value.as_object() else {
            return Ok(false);
        };
        let Some(proto) = self.get(constructor, "prototype")?.as_object() else {
            return Err(self.type_error("the prototype of the constructor is not an object"));
        };
        for _ in 0..10_000 {
            match self.get_prototype_of(current)? {
                Some(p) if p == proto => return Ok(true),
                Some(p) => current = p,
                None => break,
            }
        }
        Ok(false)
    }

    pub(crate) fn unary(&mut self, op: UnaryKind, value: &Value) -> JsResult {
        Ok(match op {
            UnaryKind::Neg => match self.to_numeric(value)? {
                Value::BigInt(b) => Value::BigInt(Arc::new(b.neg())),
                other => Value::Number(-self.to_number(&other)?),
            },
            UnaryKind::Plus => Value::Number(self.to_number(value)?),
            UnaryKind::Not => Value::Bool(!self.heap.truthy(value)),
            UnaryKind::BitNot => match self.to_numeric(value)? {
                Value::BigInt(b) => Value::BigInt(Arc::new(b.bit_not())),
                other => Value::Number(f64::from(!to_int32(self.to_number(&other)?))),
            },
            UnaryKind::Typeof => type_name(&self.heap, value),
        })
    }

    pub(crate) fn binary(&mut self, op: BinaryOp, a: &Value, b: &Value) -> JsResult {
        // Chemin rapide : arithmétique et comparaisons sur deux nombres.
        if let (Value::Number(x), Value::Number(y)) = (a, b) {
            let (x, y) = (*x, *y);
            return Ok(match op {
                BinaryOp::Add => Value::Number(x + y),
                BinaryOp::Sub => Value::Number(x - y),
                BinaryOp::Mul => Value::Number(x * y),
                BinaryOp::Div => Value::Number(x / y),
                BinaryOp::Rem => Value::Number(crate::value::remainder(x, y)),
                BinaryOp::Exp => Value::Number(js_pow(x, y)),
                BinaryOp::Lt => Value::Bool(x < y),
                BinaryOp::Le => Value::Bool(x <= y),
                BinaryOp::Gt => Value::Bool(x > y),
                BinaryOp::Ge => Value::Bool(x >= y),
                BinaryOp::Eq | BinaryOp::StrictEq => Value::Bool(x == y),
                BinaryOp::Ne | BinaryOp::StrictNe => Value::Bool(x != y),
                _ => return self.binary_slow(op, a, b),
            });
        }
        self.binary_slow(op, a, b)
    }

    /// Opération entre deux `BigInt`.
    fn bigint_binary(&mut self, op: BinaryOp, x: &BigInt, y: &BigInt) -> JsResult {
        let shift = |amount: &BigInt, left: bool| match amount.to_i64() {
            Some(bits) => x.shift_left(if left { bits } else { bits.saturating_neg() }),
            // Décalage démesuré : zéro ou -1 vers la droite, trop grand vers la gauche.
            None if left != amount.is_negative() && !x.is_zero() => Err(crate::bigint::TooBig),
            None if x.is_negative() => Ok(BigInt::from_i64(-1)),
            None => Ok(BigInt::zero()),
        };
        let result = match op {
            BinaryOp::Add => x.add(y),
            BinaryOp::Sub => x.sub(y),
            BinaryOp::Mul => x.mul(y),
            BinaryOp::Div | BinaryOp::Rem => match x.div_rem(y) {
                Some((quotient, _)) if op == BinaryOp::Div => Ok(quotient),
                Some((_, remainder)) => Ok(remainder),
                None => return Err(self.error("RangeError", "BigInt division by zero")),
            },
            BinaryOp::Exp => {
                if y.is_negative() {
                    return Err(self.error("RangeError", "negative BigInt exponent"));
                }
                match y.to_i64() {
                    Some(exponent) => x.pow(exponent.unsigned_abs()),
                    // Exposant démesuré : seuls 0, 1 et -1 restent calculables.
                    None if x.bits() <= 1 => {
                        let odd = !y.bit_and(&BigInt::from_u64(1)).is_zero();
                        Ok(if x.is_negative() && !odd {
                            x.neg()
                        } else {
                            x.clone()
                        })
                    }
                    None => Err(crate::bigint::TooBig),
                }
            }
            BinaryOp::Shl => shift(y, true),
            BinaryOp::Shr => shift(y, false),
            BinaryOp::UShr => {
                return Err(self.type_error("a BigInt has no unsigned shift (>>>)"));
            }
            BinaryOp::BitAnd => Ok(x.bit_and(y)),
            BinaryOp::BitOr => Ok(x.bit_or(y)),
            BinaryOp::BitXor => Ok(x.bit_xor(y)),
            _ => return Err(self.type_error("invalid operation on a BigInt")),
        };
        match result {
            Ok(big) => Ok(Value::BigInt(Arc::new(big))),
            Err(_) => Err(self.error("RangeError", "BigInt too large")),
        }
    }

    fn binary_slow(&mut self, op: BinaryOp, a: &Value, b: &Value) -> JsResult {
        let arithmetic = matches!(
            op,
            BinaryOp::Add
                | BinaryOp::Sub
                | BinaryOp::Mul
                | BinaryOp::Div
                | BinaryOp::Rem
                | BinaryOp::Exp
                | BinaryOp::Shl
                | BinaryOp::Shr
                | BinaryOp::UShr
                | BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor
        );
        let special = |v: &Value| matches!(v, Value::Object(_) | Value::BigInt(_));
        if arithmetic && (special(a) || special(b)) {
            // Seul `+` convertit sans préférence (une date y devient une chaîne).
            let hint = if op == BinaryOp::Add {
                Hint::Default
            } else {
                Hint::Number
            };
            if op != BinaryOp::Add {
                // Chaque opérande est converti en entier avant l'autre.
                let x = self.to_numeric(a)?;
                let y = self.to_numeric(b)?;
                return match (&x, &y) {
                    (Value::BigInt(p), Value::BigInt(q)) => self.bigint_binary(op, p, q),
                    (Value::BigInt(_), _) | (_, Value::BigInt(_)) => Err(self
                        .type_error("cannot mix BigInt and other types; use explicit conversions")),
                    _ => self.binary(op, &x, &y),
                };
            }
            // Les objets sont convertis une seule fois ; un `BigInt` ne se
            // mêle à aucun autre type numérique.
            let (x, y) = (
                self.to_primitive_hint(a, hint)?,
                self.to_primitive_hint(b, hint)?,
            );
            if op == BinaryOp::Add
                && (matches!(x, Value::String(_)) || matches!(y, Value::String(_)))
            {
                let (x, y) = (self.to_string(&x)?, self.to_string(&y)?);
                let mut out = String::with_capacity(x.len() + y.len());
                out.push_str(&x);
                out.push_str(&y);
                return Ok(Value::String(JsStr::from(out)));
            }
            let (x, y) = (self.to_numeric(&x)?, self.to_numeric(&y)?);
            return match (&x, &y) {
                (Value::BigInt(p), Value::BigInt(q)) => self.bigint_binary(op, p, q),
                (Value::BigInt(_), _) | (_, Value::BigInt(_)) => {
                    Err(self
                        .type_error("cannot mix BigInt and other types; use explicit conversions"))
                }
                _ => self.binary(op, &x, &y),
            };
        }
        let number = |vm: &mut Self, f: fn(f64, f64) -> f64| -> JsResult {
            let (x, y) = (vm.to_number(a)?, vm.to_number(b)?);
            Ok(Value::Number(f(x, y)))
        };
        let int = |vm: &mut Self, f: fn(i32, u32) -> f64| -> JsResult {
            let (x, y) = (to_int32(vm.to_number(a)?), to_uint32(vm.to_number(b)?));
            Ok(Value::Number(f(x, y)))
        };
        match op {
            BinaryOp::Add => {
                let (x, y) = (self.to_primitive(a, false)?, self.to_primitive(b, false)?);
                if matches!(x, Value::String(_)) || matches!(y, Value::String(_)) {
                    let (x, y) = (self.to_string(&x)?, self.to_string(&y)?);
                    let mut out = String::with_capacity(x.len() + y.len());
                    out.push_str(&x);
                    out.push_str(&y);
                    Ok(Value::String(JsStr::from(out)))
                } else {
                    Ok(Value::Number(self.to_number(&x)? + self.to_number(&y)?))
                }
            }
            BinaryOp::Sub => number(self, |x, y| x - y),
            BinaryOp::Mul => number(self, |x, y| x * y),
            BinaryOp::Div => number(self, |x, y| x / y),
            BinaryOp::Rem => number(self, crate::value::remainder),
            BinaryOp::Exp => number(self, js_pow),
            BinaryOp::Shl => int(self, |x, y| f64::from(x.wrapping_shl(y & 31))),
            BinaryOp::Shr => int(self, |x, y| f64::from(x.wrapping_shr(y & 31))),
            BinaryOp::UShr => int(self, |x, y| {
                f64::from(x.cast_unsigned().wrapping_shr(y & 31))
            }),
            BinaryOp::BitAnd => int(self, |x, y| f64::from(x & y.cast_signed())),
            BinaryOp::BitOr => int(self, |x, y| f64::from(x | y.cast_signed())),
            BinaryOp::BitXor => int(self, |x, y| f64::from(x ^ y.cast_signed())),
            BinaryOp::Eq => Ok(Value::Bool(self.loose_equals(a, b)?)),
            BinaryOp::Ne => Ok(Value::Bool(!self.loose_equals(a, b)?)),
            BinaryOp::StrictEq => Ok(Value::Bool(Self::strict_equals(a, b))),
            BinaryOp::StrictNe => Ok(Value::Bool(!Self::strict_equals(a, b))),
            BinaryOp::Lt => Ok(Value::Bool(self.less_than(a, b, true)? == Some(true))),
            BinaryOp::Gt => Ok(Value::Bool(self.less_than(b, a, false)? == Some(true))),
            // `a <= b` vaut `!(b < a)`, sauf en présence de NaN.
            BinaryOp::Le => Ok(Value::Bool(self.less_than(b, a, false)? == Some(false))),
            BinaryOp::Ge => Ok(Value::Bool(self.less_than(a, b, true)? == Some(false))),
            BinaryOp::In => {
                let Some(id) = b.as_object() else {
                    return Err(self.type_error("the right-hand side of 'in' is not an object"));
                };
                let key = self.to_key(a)?;
                Ok(Value::Bool(self.has_property_op(id, &key)?))
            }
            BinaryOp::Instanceof => Ok(Value::Bool(self.instance_of(a, b)?)),
        }
    }
}

/// `x ** y` avec les cas particuliers d'ECMAScript (§6.1.6.1.3).
fn js_pow(x: f64, y: f64) -> f64 {
    if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
        return f64::NAN;
    }
    x.powf(y)
}

/// See [`Vm::plain_instance_of`]; `original`: the function that `symbol`,
/// `Symbol.hasInstance`, gives at first.
pub(crate) fn plain_instance_of(
    heap: &Heap,
    (symbol, original): (&Symbol, Option<ObjId>),
    value: &Value,
    constructor: &Value,
) -> Option<bool> {
    /// Prototypes looked at; beyond, the general way answers.
    const WALK: usize = 64;
    let constructor = constructor.as_object()?;
    let function = heap.get(constructor);
    if !matches!(
        function.kind,
        Kind::Closure(_) | Kind::Native { .. } | Kind::NativeData { .. }
    ) {
        return None;
    }
    let mut holder = function;
    let mut left = WALK;
    loop {
        match holder.symbols.get(symbol) {
            Some(Property {
                slot: Slot::Data(Value::Object(method)),
                ..
            }) if Some(*method) == original => break,
            Some(_) => return None,
            None => {}
        }
        let Some(next) = holder.proto else { break };
        holder = heap.get(next);
        left = left.checked_sub(1)?;
        if !matches!(
            holder.kind,
            Kind::Closure(_) | Kind::Native { .. } | Kind::NativeData { .. } | Kind::Ordinary
        ) {
            return None;
        }
    }
    let Some(Property {
        slot: Slot::Data(Value::Object(proto)),
        ..
    }) = function.props.get("prototype")
    else {
        return None;
    };
    let Some(mut current) = value.as_object() else {
        return Some(false);
    };
    for _ in 0..WALK {
        let object = heap.get(current);
        if matches!(object.kind, Kind::Proxy(_)) {
            return None;
        }
        match object.proto {
            Some(next) if next == *proto => return Some(true),
            Some(next) => current = next,
            None => return Some(false),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_and_same_value_zero() {
        let nan = Value::Number(f64::NAN);
        assert!(!Vm::strict_equals(&nan, &nan));
        assert!(Vm::same_value_zero(&nan, &nan));
        assert!(Vm::strict_equals(&Value::Number(0.0), &Value::Number(-0.0)));
        assert!(!Vm::strict_equals(&Value::Null, &Value::Undefined));
        assert!(Vm::strict_equals(&Value::string("a"), &Value::string("a")));
    }

    #[test]
    fn power_special_cases() {
        assert!(js_pow(1.0, f64::INFINITY).is_nan());
        assert!(js_pow(2.0, f64::NAN).is_nan());
        assert_eq!(js_pow(2.0, 10.0), 1024.0);
        assert_eq!(js_pow(f64::NAN, 0.0), 1.0);
    }
}
