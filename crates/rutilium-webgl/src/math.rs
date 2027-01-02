//! Elementary functions written so that the compiler can vectorize them:
//! no branch, no call. Accurate to about 2 units in the last place of a
//! `f32` over the ranges shaders use, which is what GLSL asks for.

use std::f32::consts::{FRAC_PI_2, LN_2, LOG2_E, PI};

/// Largest magnitude at which a `f32` may have a fractional part.
const INTEGERS: f32 = 8_388_608.0;

/// `x as i32` saturates: outside of its range `x` is already an integer.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "values of 2^23 and more are kept as they are"
)]
#[inline(always)]
pub(crate) fn trunc(x: f32) -> f32 {
    if x.abs() < INTEGERS {
        ((x as i32) as f32).copysign(x)
    } else {
        x
    }
}

#[inline(always)]
pub(crate) fn floor(x: f32) -> f32 {
    let t = trunc(x);
    t - if t > x { 1.0 } else { 0.0 }
}

#[inline(always)]
pub(crate) fn ceil(x: f32) -> f32 {
    -floor(-x)
}

#[inline(always)]
pub(crate) fn fract(x: f32) -> f32 {
    x - floor(x)
}

/// To the nearest, halves to the even integer.
#[inline(always)]
pub(crate) fn round_even(x: f32) -> f32 {
    if x.abs() < INTEGERS {
        let magic = INTEGERS.copysign(x);
        ((x + magic) - magic).copysign(x)
    } else {
        x
    }
}

const PI_A: f32 = 3.140_625;
const PI_B: f32 = 9.670_257_6e-4;
const PI_C: f32 = 6.277_114e-7;

/// Sine on `[-π/2, π/2]`.
#[inline(always)]
fn sin_reduced(r: f32) -> f32 {
    let s = r * r;
    let p = ((2.608_316e-6 * s - 1.981_069e-4) * s + 8.333_079e-3) * s - 0.166_666_6;
    r + r * s * p
}

/// `value` with its sign changed if `k` is odd.
#[expect(clippy::cast_possible_truncation, reason = "parity of a small integer")]
#[inline(always)]
fn flip_if_odd(value: f32, k: f32) -> f32 {
    f32::from_bits(value.to_bits() ^ (((k as i32) as u32) << 31))
}

#[inline(always)]
pub(crate) fn sin(x: f32) -> f32 {
    let k = round_even(x * (1.0 / PI));
    let r = ((x - k * PI_A) - k * PI_B) - k * PI_C;
    flip_if_odd(sin_reduced(r), k)
}

#[inline(always)]
pub(crate) fn cos(x: f32) -> f32 {
    let m = floor(x * (1.0 / PI));
    let k = m + 0.5;
    let r = ((x - k * PI_A) - k * PI_B) - k * PI_C;
    flip_if_odd(-sin_reduced(r), m)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "exponent clamped to the range of a f32"
)]
#[inline(always)]
pub(crate) fn exp2(x: f32) -> f32 {
    let c = x.clamp(-127.0, 128.0);
    let k = round_even(c);
    let f = c - k;
    let p = 1.535_336_2e-4;
    let p = p * f + 1.339_887_4e-3;
    let p = p * f + 9.618_437e-3;
    let p = p * f + 5.550_332_5e-2;
    let p = p * f + 2.402_264_7e-1;
    let p = p * f + 6.931_472e-1;
    let p = p * f + 1.0;
    let scaled = p * f32::from_bits(((k as i32 + 127) as u32) << 23);
    if x <= -127.0 { 0.0 } else { scaled }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    reason = "exponent of a f32"
)]
#[inline(always)]
pub(crate) fn log2(x: f32) -> f32 {
    let bits = x.to_bits();
    // Mantissa in [√½, √2).
    let shifted = bits.wrapping_sub(0x3f35_04f3);
    let exponent = (shifted as i32) >> 23;
    let m = f32::from_bits((shifted & 0x007f_ffff).wrapping_add(0x3f35_04f3));
    let s = (m - 1.0) / (m + 1.0);
    let z = s * s;
    let series = ((0.234_6 * z + 0.285_628_1) * z + 0.400_000_6) * z + 0.666_666_6;
    let ln = 2.0 * s + s * z * series;
    let value = exponent as f32 + ln * LOG2_E;
    if x > 0.0 {
        if x < f32::INFINITY { value } else { x }
    } else if x == 0.0 {
        f32::NEG_INFINITY
    } else {
        f32::NAN
    }
}

#[inline(always)]
pub(crate) fn exp(x: f32) -> f32 {
    exp2(x * LOG2_E)
}

#[inline(always)]
pub(crate) fn ln(x: f32) -> f32 {
    log2(x) * LN_2
}

#[inline(always)]
pub(crate) fn pow(x: f32, y: f32) -> f32 {
    let power = exp2(y * log2(x));
    // 0 to a positive power; `y * log2(1)` is exactly 0.
    if x == 0.0 && y > 0.0 { 0.0 } else { power }
}

/// Arc tangent, over the whole line.
#[inline(always)]
pub(crate) fn atan(x: f32) -> f32 {
    let a = x.abs();
    let big = a > 1.0;
    let t = if big { 1.0 / a } else { a };
    let z = t * t;
    let p = 2.866_226e-3;
    let p = p * z - 1.616_573_7e-2;
    let p = p * z + 4.290_961_4e-2;
    let p = p * z - 7.528_964e-2;
    let p = p * z + 1.065_626_4e-1;
    let p = p * z - 1.420_89e-1;
    let p = p * z + 1.999_355_1e-1;
    let p = p * z - 3.333_314_5e-1;
    let r = t + t * z * p;
    let r = if big { FRAC_PI_2 - r } else { r };
    r.copysign(x)
}

#[inline(always)]
pub(crate) fn atan2(y: f32, x: f32) -> f32 {
    let r = atan(y / x);
    if x < 0.0 {
        r + PI.copysign(y)
    } else if x == 0.0 {
        if y == 0.0 { 0.0 } else { FRAC_PI_2.copysign(y) }
    } else {
        r
    }
}

#[inline(always)]
pub(crate) fn asin(x: f32) -> f32 {
    atan2(x, (1.0 - x * x).max(0.0).sqrt())
}

#[inline(always)]
pub(crate) fn acos(x: f32) -> f32 {
    atan2((1.0 - x * x).max(0.0).sqrt(), x)
}

/// Bits of the half float nearest to `x`.
pub(crate) fn to_half(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let magnitude = bits & 0x7fff_ffff;
    if magnitude > 0x7f80_0000 {
        return sign | 0x7e00;
    }
    if magnitude >= 0x477f_f000 {
        return sign | 0x7c00;
    }
    let (value, shift) = if magnitude < 0x3880_0000 {
        // Denormal: a multiple of 2^-24.
        let shift = 126 - (magnitude >> 23);
        if shift > 24 {
            return sign;
        }
        ((magnitude & 0x007f_ffff) | 0x0080_0000, shift)
    } else {
        (magnitude - 0x3800_0000, 13)
    };
    let half = 1 << (shift - 1);
    let rest = value & ((1 << shift) - 1);
    let rounded =
        (value >> shift) + u32::from(rest > half || (rest == half && (value >> shift) & 1 == 1));
    sign | rounded as u16
}

pub(crate) fn from_half(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10) & 0x1f;
    let mantissa = u32::from(bits & 0x3ff);
    let magnitude = match exponent {
        0 => (mantissa as f32 * (1.0 / 16_777_216.0)).to_bits(),
        31 => 0x7f80_0000 | (mantissa << 13),
        _ => ((exponent + 112) << 23) | (mantissa << 13),
    };
    f32::from_bits(sign | magnitude)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Largest error of `f` against `reference`, relative above 1.
    fn worst(f: fn(f32) -> f32, reference: fn(f64) -> f64, from: f32, to: f32) -> f64 {
        (0..=20_000)
            .map(|i| from + (to - from) * i as f32 / 20_000.0)
            .map(|x| {
                let wanted = reference(f64::from(x));
                (f64::from(f(x)) - wanted).abs() / wanted.abs().max(1.0)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn functions_are_accurate() {
        assert!(worst(sin, f64::sin, -50.0, 50.0) < 2e-6);
        assert!(worst(cos, f64::cos, -50.0, 50.0) < 2e-6);
        assert!(worst(exp2, f64::exp2, -20.0, 20.0) < 1e-6);
        assert!(worst(log2, f64::log2, 1e-3, 100.0) < 1e-6);
        assert!(worst(atan, f64::atan, -20.0, 20.0) < 1e-6);
        assert!(worst(asin, f64::asin, -1.0, 1.0) < 1e-6);
        assert!(worst(acos, f64::acos, -1.0, 1.0) < 1e-6);
        assert!((pow(2.0, 10.0) - 1024.0).abs() < 1e-3);
        assert_eq!(
            (pow(0.0, 2.0), pow(5.0, 0.0), pow(1.0, 9.0)),
            (0.0, 1.0, 1.0)
        );
    }

    #[test]
    fn rounding_matches_the_standard_library() {
        for x in [
            -2.5f32,
            -1.5,
            -1.0,
            -0.5,
            -0.25,
            -0.0,
            0.0,
            0.25,
            0.5,
            1.5,
            2.5,
            7.9,
            1e9,
            -1e9,
            8_388_607.5,
        ] {
            assert_eq!(floor(x), x.floor(), "floor {x}");
            assert_eq!(ceil(x), x.ceil(), "ceil {x}");
            assert_eq!(trunc(x), x.trunc(), "trunc {x}");
            assert_eq!(round_even(x), x.round_ties_even(), "round {x}");
        }
    }

    #[test]
    fn half_floats_round_trip() {
        for bits in 0..=u16::MAX {
            let value = from_half(bits);
            if value.is_nan() {
                assert!(from_half(to_half(value)).is_nan());
            } else {
                assert_eq!(to_half(value), bits, "{value}");
            }
        }
        assert_eq!(to_half(1e9), 0x7c00);
        assert_eq!(to_half(1e-9), 0);
    }
}
