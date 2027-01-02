//! Formats of the texels, and their conversion from and to the bytes of the
//! page.
//!
//! Everything is kept as four components: the missing ones are 0, and 1 for
//! the opacity. Eight-bit formats take four bytes a texel, the others
//! sixteen.

use crate::gl;
use crate::math;

/// What a component is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Unorm,
    Snorm,
    Float,
    Int,
    Uint,
    Depth,
    DepthStencil,
    Stencil,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) internal: u32,
    /// Format and types the page may give.
    pub(crate) external: u32,
    pub(crate) types: &'static [u32],
    pub(crate) kind: Kind,
    /// Components that exist: 1 red, 2 green, 4 blue, 8 opacity.
    pub(crate) channels: u8,
    pub(crate) srgb: bool,
    pub(crate) renderable: bool,
    pub(crate) filterable: bool,
    /// Size of the components, in bits.
    pub(crate) bits: [u8; 4],
}

const R: u8 = 1;
const RG: u8 = 3;
const RGB: u8 = 7;
const RGBA: u8 = 15;

const fn make(
    internal: u32,
    external: u32,
    types: &'static [u32],
    kind: Kind,
    channels: u8,
    bits: [u8; 4],
    (renderable, filterable): (bool, bool),
) -> Format {
    Format {
        internal,
        external,
        types,
        kind,
        channels,
        srgb: internal == gl::SRGB8 || internal == gl::SRGB8_ALPHA8,
        renderable,
        filterable,
        bits,
    }
}

const BYTE: &[u32] = &[gl::UNSIGNED_BYTE];
const HALF: &[u32] = &[gl::HALF_FLOAT, gl::FLOAT, gl::HALF_FLOAT_OES];
const FLOAT: &[u32] = &[gl::FLOAT];
const BOTH: (bool, bool) = (true, true);
const READ: (bool, bool) = (false, true);
const DRAW: (bool, bool) = (true, false);
const NEITHER: (bool, bool) = (false, false);

/// The sized formats, then those of WebGL 1 that have none.
#[rustfmt::skip]
pub(crate) static FORMATS: [Format; 63] = [
    make(gl::RGBA8, gl::RGBA, &[gl::UNSIGNED_BYTE], Kind::Unorm, RGBA, [8; 4], BOTH),
    make(gl::RGB8, gl::RGB, &[gl::UNSIGNED_BYTE], Kind::Unorm, RGB, [8, 8, 8, 0], BOTH),
    make(gl::R8, gl::RED, BYTE, Kind::Unorm, R, [8, 0, 0, 0], BOTH),
    make(gl::RG8, gl::RG, BYTE, Kind::Unorm, RG, [8, 8, 0, 0], BOTH),
    make(gl::SRGB8, gl::RGB, BYTE, Kind::Unorm, RGB, [8, 8, 8, 0], READ),
    make(gl::SRGB8_ALPHA8, gl::RGBA, BYTE, Kind::Unorm, RGBA, [8; 4], BOTH),
    make(gl::RGB565, gl::RGB, &[gl::UNSIGNED_BYTE, gl::UNSIGNED_SHORT_5_6_5], Kind::Unorm, RGB, [5, 6, 5, 0], BOTH),
    make(gl::RGBA4, gl::RGBA, &[gl::UNSIGNED_BYTE, gl::UNSIGNED_SHORT_4_4_4_4], Kind::Unorm, RGBA, [4; 4], BOTH),
    make(gl::RGB5_A1, gl::RGBA, &[gl::UNSIGNED_BYTE, gl::UNSIGNED_SHORT_5_5_5_1, gl::UNSIGNED_INT_2_10_10_10_REV], Kind::Unorm, RGBA, [5, 5, 5, 1], BOTH),
    make(gl::RGB10_A2, gl::RGBA, &[gl::UNSIGNED_INT_2_10_10_10_REV], Kind::Unorm, RGBA, [10, 10, 10, 2], BOTH),
    make(gl::RGB10_A2UI, gl::RGBA_INTEGER, &[gl::UNSIGNED_INT_2_10_10_10_REV], Kind::Uint, RGBA, [10, 10, 10, 2], DRAW),
    make(gl::R8_SNORM, gl::RED, &[gl::BYTE], Kind::Snorm, R, [8, 0, 0, 0], READ),
    make(gl::RG8_SNORM, gl::RG, &[gl::BYTE], Kind::Snorm, RG, [8, 8, 0, 0], READ),
    make(gl::RGB8_SNORM, gl::RGB, &[gl::BYTE], Kind::Snorm, RGB, [8, 8, 8, 0], READ),
    make(gl::RGBA8_SNORM, gl::RGBA, &[gl::BYTE], Kind::Snorm, RGBA, [8; 4], READ),
    make(gl::R16F, gl::RED, HALF, Kind::Float, R, [16, 0, 0, 0], BOTH),
    make(gl::RG16F, gl::RG, HALF, Kind::Float, RG, [16, 16, 0, 0], BOTH),
    make(gl::RGB16F, gl::RGB, HALF, Kind::Float, RGB, [16, 16, 16, 0], READ),
    make(gl::RGBA16F, gl::RGBA, HALF, Kind::Float, RGBA, [16; 4], BOTH),
    make(gl::R32F, gl::RED, FLOAT, Kind::Float, R, [32, 0, 0, 0], BOTH),
    make(gl::RG32F, gl::RG, FLOAT, Kind::Float, RG, [32, 32, 0, 0], BOTH),
    make(gl::RGB32F, gl::RGB, FLOAT, Kind::Float, RGB, [32, 32, 32, 0], READ),
    make(gl::RGBA32F, gl::RGBA, FLOAT, Kind::Float, RGBA, [32; 4], BOTH),
    make(gl::R11F_G11F_B10F, gl::RGB, &[gl::UNSIGNED_INT_10F_11F_11F_REV, gl::HALF_FLOAT, gl::FLOAT], Kind::Float, RGB, [11, 11, 10, 0], BOTH),
    make(gl::RGB9_E5, gl::RGB, &[gl::UNSIGNED_INT_5_9_9_9_REV, gl::HALF_FLOAT, gl::FLOAT], Kind::Float, RGB, [9, 9, 9, 0], READ),
    make(gl::R8I, gl::RED_INTEGER, &[gl::BYTE], Kind::Int, R, [8, 0, 0, 0], DRAW),
    make(gl::R8UI, gl::RED_INTEGER, BYTE, Kind::Uint, R, [8, 0, 0, 0], DRAW),
    make(gl::R16I, gl::RED_INTEGER, &[gl::SHORT], Kind::Int, R, [16, 0, 0, 0], DRAW),
    make(gl::R16UI, gl::RED_INTEGER, &[gl::UNSIGNED_SHORT], Kind::Uint, R, [16, 0, 0, 0], DRAW),
    make(gl::R32I, gl::RED_INTEGER, &[gl::INT], Kind::Int, R, [32, 0, 0, 0], DRAW),
    make(gl::R32UI, gl::RED_INTEGER, &[gl::UNSIGNED_INT], Kind::Uint, R, [32, 0, 0, 0], DRAW),
    make(gl::RG8I, gl::RG_INTEGER, &[gl::BYTE], Kind::Int, RG, [8, 8, 0, 0], DRAW),
    make(gl::RG8UI, gl::RG_INTEGER, BYTE, Kind::Uint, RG, [8, 8, 0, 0], DRAW),
    make(gl::RG16I, gl::RG_INTEGER, &[gl::SHORT], Kind::Int, RG, [16, 16, 0, 0], DRAW),
    make(gl::RG16UI, gl::RG_INTEGER, &[gl::UNSIGNED_SHORT], Kind::Uint, RG, [16, 16, 0, 0], DRAW),
    make(gl::RG32I, gl::RG_INTEGER, &[gl::INT], Kind::Int, RG, [32, 32, 0, 0], DRAW),
    make(gl::RG32UI, gl::RG_INTEGER, &[gl::UNSIGNED_INT], Kind::Uint, RG, [32, 32, 0, 0], DRAW),
    make(gl::RGB8I, gl::RGB_INTEGER, &[gl::BYTE], Kind::Int, RGB, [8, 8, 8, 0], NEITHER),
    make(gl::RGB8UI, gl::RGB_INTEGER, BYTE, Kind::Uint, RGB, [8, 8, 8, 0], NEITHER),
    make(gl::RGB16I, gl::RGB_INTEGER, &[gl::SHORT], Kind::Int, RGB, [16, 16, 16, 0], NEITHER),
    make(gl::RGB16UI, gl::RGB_INTEGER, &[gl::UNSIGNED_SHORT], Kind::Uint, RGB, [16, 16, 16, 0], NEITHER),
    make(gl::RGB32I, gl::RGB_INTEGER, &[gl::INT], Kind::Int, RGB, [32, 32, 32, 0], NEITHER),
    make(gl::RGB32UI, gl::RGB_INTEGER, &[gl::UNSIGNED_INT], Kind::Uint, RGB, [32, 32, 32, 0], NEITHER),
    make(gl::RGBA8I, gl::RGBA_INTEGER, &[gl::BYTE], Kind::Int, RGBA, [8; 4], DRAW),
    make(gl::RGBA8UI, gl::RGBA_INTEGER, BYTE, Kind::Uint, RGBA, [8; 4], DRAW),
    make(gl::RGBA16I, gl::RGBA_INTEGER, &[gl::SHORT], Kind::Int, RGBA, [16; 4], DRAW),
    make(gl::RGBA16UI, gl::RGBA_INTEGER, &[gl::UNSIGNED_SHORT], Kind::Uint, RGBA, [16; 4], DRAW),
    make(gl::RGBA32I, gl::RGBA_INTEGER, &[gl::INT], Kind::Int, RGBA, [32; 4], DRAW),
    make(gl::RGBA32UI, gl::RGBA_INTEGER, &[gl::UNSIGNED_INT], Kind::Uint, RGBA, [32; 4], DRAW),
    make(gl::DEPTH_COMPONENT16, gl::DEPTH_COMPONENT, &[gl::UNSIGNED_SHORT, gl::UNSIGNED_INT], Kind::Depth, R, [16, 0, 0, 0], DRAW),
    make(gl::DEPTH_COMPONENT24, gl::DEPTH_COMPONENT, &[gl::UNSIGNED_INT], Kind::Depth, R, [24, 0, 0, 0], DRAW),
    make(gl::DEPTH_COMPONENT32F, gl::DEPTH_COMPONENT, FLOAT, Kind::Depth, R, [32, 0, 0, 0], DRAW),
    make(gl::DEPTH24_STENCIL8, gl::DEPTH_STENCIL, &[gl::UNSIGNED_INT_24_8], Kind::DepthStencil, R, [24, 0, 0, 0], DRAW),
    make(gl::DEPTH32F_STENCIL8, gl::DEPTH_STENCIL, &[gl::FLOAT_32_UNSIGNED_INT_24_8_REV], Kind::DepthStencil, R, [32, 0, 0, 0], DRAW),
    make(gl::STENCIL_INDEX8, 0, &[], Kind::Stencil, 0, [0; 4], DRAW),
    // Gray levels are given to the three colors.
    make(gl::LUMINANCE, gl::LUMINANCE, BYTE, Kind::Unorm, RGB, [8, 8, 8, 0], READ),
    make(gl::LUMINANCE_ALPHA, gl::LUMINANCE_ALPHA, BYTE, Kind::Unorm, RGBA, [8; 4], READ),
    make(gl::ALPHA, gl::ALPHA, BYTE, Kind::Unorm, 8, [0, 0, 0, 8], READ),
    make(gl::LUMINANCE | FLOAT_BIT, gl::LUMINANCE, HALF, Kind::Float, RGB, [32, 32, 32, 0], READ),
    make(gl::LUMINANCE_ALPHA | FLOAT_BIT, gl::LUMINANCE_ALPHA, HALF, Kind::Float, RGBA, [32; 4], READ),
    make(gl::ALPHA | FLOAT_BIT, gl::ALPHA, HALF, Kind::Float, 8, [0, 0, 0, 32], READ),
    make(gl::RGB | FLOAT_BIT, gl::RGB, HALF, Kind::Float, RGB, [32, 32, 32, 0], BOTH),
    make(gl::RGBA | FLOAT_BIT, gl::RGBA, HALF, Kind::Float, RGBA, [32; 4], BOTH),
];

/// Marks, inside of this crate, the floating-point variant of a format that
/// WebGL 1 names without a size.
const FLOAT_BIT: u32 = 1 << 24;

pub(crate) fn find(internal: u32) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.internal == internal)
}

/// Format of a texture described by the three numbers of `texImage2D`.
pub(crate) fn resolve(internal: u32, external: u32, ty: u32) -> Option<&'static Format> {
    let float = matches!(ty, gl::FLOAT | gl::HALF_FLOAT | gl::HALF_FLOAT_OES);
    let sized = match (internal, ty) {
        _ if internal != external => internal,
        (gl::RGBA | gl::RGB | gl::LUMINANCE | gl::LUMINANCE_ALPHA | gl::ALPHA, _) if float => {
            internal | FLOAT_BIT
        }
        (gl::RGBA, gl::UNSIGNED_SHORT_4_4_4_4) => gl::RGBA4,
        (gl::RGBA, gl::UNSIGNED_SHORT_5_5_5_1) => gl::RGB5_A1,
        (gl::RGBA, _) => gl::RGBA8,
        (gl::RGB, gl::UNSIGNED_SHORT_5_6_5) => gl::RGB565,
        (gl::RGB, _) => gl::RGB8,
        (gl::DEPTH_COMPONENT, gl::UNSIGNED_SHORT) => gl::DEPTH_COMPONENT16,
        (gl::DEPTH_COMPONENT, gl::UNSIGNED_INT) => gl::DEPTH_COMPONENT24,
        (gl::DEPTH_STENCIL, _) => gl::DEPTH24_STENCIL8,
        _ => internal,
    };
    find(sized).filter(|f| f.external == external && f.types.contains(&ty))
}

/// Number of components of an external format.
pub(crate) fn components(external: u32) -> Option<usize> {
    Some(match external {
        gl::RED | gl::RED_INTEGER | gl::ALPHA | gl::LUMINANCE | gl::DEPTH_COMPONENT => 1,
        gl::RG | gl::RG_INTEGER | gl::LUMINANCE_ALPHA | gl::DEPTH_STENCIL => 2,
        gl::RGB | gl::RGB_INTEGER => 3,
        gl::RGBA | gl::RGBA_INTEGER => 4,
        _ => return None,
    })
}

/// Bytes of a texel given as `external` and `ty`.
pub(crate) fn texel_bytes(external: u32, ty: u32) -> Option<usize> {
    let count = components(external)?;
    Some(match ty {
        gl::BYTE | gl::UNSIGNED_BYTE => count,
        gl::SHORT | gl::UNSIGNED_SHORT | gl::HALF_FLOAT | gl::HALF_FLOAT_OES => count * 2,
        gl::INT | gl::UNSIGNED_INT | gl::FLOAT => count * 4,
        gl::UNSIGNED_SHORT_4_4_4_4 | gl::UNSIGNED_SHORT_5_5_5_1 | gl::UNSIGNED_SHORT_5_6_5 => 2,
        gl::UNSIGNED_INT_2_10_10_10_REV
        | gl::UNSIGNED_INT_10F_11F_11F_REV
        | gl::UNSIGNED_INT_5_9_9_9_REV
        | gl::UNSIGNED_INT_24_8 => 4,
        gl::FLOAT_32_UNSIGNED_INT_24_8_REV => 8,
        _ => return None,
    })
}

/// Texels of an image.
#[derive(Clone, Debug)]
pub(crate) enum Pixels {
    U8(Vec<[u8; 4]>),
    F32(Vec<[f32; 4]>),
    /// Integers, signed or not, as bits.
    I32(Vec<[u32; 4]>),
    /// Depths, and stencils if the format has some.
    Depth(Vec<f32>, Vec<u8>),
}

impl Pixels {
    /// `count` texels of `format` as WebGL starts them: zero, and the far plane
    /// for a depth, which three.js counts on.
    pub(crate) fn zeroed(format: &Format, count: usize) -> Self {
        let opaque = format.channels & 8 == 0;
        match format.kind {
            Kind::Unorm if format.bits[0] <= 8 => {
                Self::U8(vec![[0, 0, 0, if opaque { 255 } else { 0 }]; count])
            }
            Kind::Unorm | Kind::Snorm | Kind::Float => {
                Self::F32(vec![[0.0, 0.0, 0.0, if opaque { 1.0 } else { 0.0 }]; count])
            }
            Kind::Int | Kind::Uint => Self::I32(vec![[0, 0, 0, u32::from(opaque)]; count]),
            Kind::Depth => Self::Depth(vec![1.0; count], Vec::new()),
            Kind::DepthStencil => Self::Depth(vec![1.0; count], vec![0; count]),
            Kind::Stencil => Self::Depth(Vec::new(), vec![0; count]),
        }
    }

    /// Memory of a texel of `format`.
    pub(crate) fn bytes(format: &Format) -> u64 {
        match format.kind {
            Kind::Unorm if format.bits[0] <= 8 => 4,
            Kind::Depth => 4,
            Kind::DepthStencil => 5,
            Kind::Stencil => 1,
            _ => 16,
        }
    }
}

const fn unpack(value: u32, shift: u32, bits: u32) -> u32 {
    (value >> shift) & ((1 << bits) - 1)
}

#[expect(clippy::cast_precision_loss, reason = "at most 11 bits")]
fn unorm(value: u32, shift: u32, bits: u32) -> f32 {
    unpack(value, shift, bits) as f32 / ((1 << bits) - 1) as f32
}

/// Unsigned float of 11 or 10 bits.
#[expect(clippy::cast_possible_truncation, reason = "11 bits at most")]
fn small_float(bits: u32, mantissa: u32) -> f32 {
    // Same exponent as a half float: only the mantissa is shorter.
    math::from_half((bits << (10 - mantissa)) as u16)
}

/// Places the components of an external format.
fn spread<T: Copy>(external: u32, c: [T; 4], zero: T, one: T) -> [T; 4] {
    match external {
        gl::LUMINANCE => [c[0], c[0], c[0], one],
        gl::LUMINANCE_ALPHA => [c[0], c[0], c[0], c[1]],
        gl::ALPHA => [zero, zero, zero, c[0]],
        _ => match components(external) {
            Some(1) => [c[0], zero, zero, one],
            Some(2) => [c[0], c[1], zero, one],
            Some(3) => [c[0], c[1], c[2], one],
            _ => c,
        },
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "value ramped to a byte"
)]
pub(crate) fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Texel `bytes`, as floats.
#[expect(clippy::cast_precision_loss, reason = "normalized numbers")]
fn floats(external: u32, ty: u32, bytes: &[u8]) -> [f32; 4] {
    let two = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let four = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let mut c = [0.0; 4];
    let count = components(external).unwrap_or(4);
    let list = c.iter_mut().take(count).enumerate();
    match ty {
        gl::UNSIGNED_BYTE => list.for_each(|(i, c)| *c = f32::from(bytes[i]) / 255.0),
        gl::BYTE => list.for_each(|(i, c)| {
            *c = (f32::from(bytes[i].cast_signed()) / 127.0).max(-1.0);
        }),
        gl::HALF_FLOAT | gl::HALF_FLOAT_OES => {
            list.for_each(|(i, c)| *c = math::from_half(two(i * 2)));
        }
        gl::FLOAT => list.for_each(|(i, c)| *c = f32::from_bits(four(i * 4))),
        gl::UNSIGNED_SHORT => list.for_each(|(i, c)| *c = f32::from(two(i * 2)) / 65535.0),
        gl::UNSIGNED_INT => {
            list.for_each(|(i, c)| *c = (f64::from(four(i * 4)) / f64::from(u32::MAX)) as f32);
        }
        gl::UNSIGNED_SHORT_4_4_4_4 => {
            let v = u32::from(two(0));
            return [
                unorm(v, 12, 4),
                unorm(v, 8, 4),
                unorm(v, 4, 4),
                unorm(v, 0, 4),
            ];
        }
        gl::UNSIGNED_SHORT_5_5_5_1 => {
            let v = u32::from(two(0));
            return [
                unorm(v, 11, 5),
                unorm(v, 6, 5),
                unorm(v, 1, 5),
                unorm(v, 0, 1),
            ];
        }
        gl::UNSIGNED_SHORT_5_6_5 => {
            let v = u32::from(two(0));
            return [unorm(v, 11, 5), unorm(v, 5, 6), unorm(v, 0, 5), 1.0];
        }
        gl::UNSIGNED_INT_2_10_10_10_REV => {
            let v = four(0);
            return [
                unorm(v, 0, 10),
                unorm(v, 10, 10),
                unorm(v, 20, 10),
                unorm(v, 30, 2),
            ];
        }
        gl::UNSIGNED_INT_10F_11F_11F_REV => {
            let v = four(0);
            return [
                small_float(unpack(v, 0, 11), 6),
                small_float(unpack(v, 11, 11), 6),
                small_float(unpack(v, 22, 10), 5),
                1.0,
            ];
        }
        gl::UNSIGNED_INT_5_9_9_9_REV => {
            let v = four(0);
            let scale = (unpack(v, 27, 5) as f32 - 24.0).exp2();
            let part = |shift| unpack(v, shift, 9) as f32 * scale;
            return [part(0), part(9), part(18), 1.0];
        }
        _ => {}
    }
    spread(external, c, 0.0, 1.0)
}

/// Texel `bytes`, as integers.
fn integers(external: u32, ty: u32, bytes: &[u8]) -> [u32; 4] {
    let mut c = [0; 4];
    let count = components(external).unwrap_or(4);
    for (i, c) in c.iter_mut().take(count).enumerate() {
        *c = match ty {
            gl::BYTE => i32::from(bytes[i].cast_signed()).cast_unsigned(),
            gl::UNSIGNED_BYTE => u32::from(bytes[i]),
            gl::SHORT => {
                i32::from(i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]])).cast_unsigned()
            }
            gl::UNSIGNED_SHORT => u32::from(u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]])),
            gl::UNSIGNED_INT_2_10_10_10_REV => {
                let v = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                return [
                    unpack(v, 0, 10),
                    unpack(v, 10, 10),
                    unpack(v, 20, 10),
                    unpack(v, 30, 2),
                ];
            }
            _ => {
                let at = i * 4;
                u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
            }
        };
    }
    spread(external, c, 0, 1)
}

/// Reads texels written as `external` and `ty`, one after the other, into
/// `out` from rank `at`. `bytes` holds whole texels.
#[expect(clippy::cast_precision_loss, reason = "24-bit depth")]
#[expect(clippy::cast_possible_truncation, reason = "byte of the stencil")]
pub(crate) fn read_texels(
    out: &mut Pixels,
    at: usize,
    external: u32,
    ty: u32,
    bytes: &[u8],
    premultiply: bool,
) {
    let Some(size) = texel_bytes(external, ty) else {
        return;
    };
    let texels = bytes.chunks_exact(size);
    match out {
        Pixels::U8(out) => {
            let out = out[at..].iter_mut().zip(texels);
            if external == gl::RGBA && ty == gl::UNSIGNED_BYTE && !premultiply {
                out.for_each(|(o, t)| o.copy_from_slice(t));
            } else if ty == gl::UNSIGNED_BYTE && !premultiply {
                let count = components(external).unwrap_or(4);
                out.for_each(|(o, t)| {
                    let mut c = [0; 4];
                    c[..count].copy_from_slice(t);
                    *o = spread(external, c, 0, 255);
                });
            } else {
                out.for_each(|(o, t)| {
                    let mut c = floats(external, ty, t);
                    if premultiply {
                        let a = c[3];
                        c[..3].iter_mut().for_each(|c| *c *= a);
                    }
                    *o = c.map(to_byte);
                });
            }
        }
        Pixels::F32(out) => {
            for (o, t) in out[at..].iter_mut().zip(texels) {
                *o = floats(external, ty, t);
                if premultiply {
                    let a = o[3];
                    o[..3].iter_mut().for_each(|c| *c *= a);
                }
            }
        }
        Pixels::I32(out) => {
            for (o, t) in out[at..].iter_mut().zip(texels) {
                *o = integers(external, ty, t);
            }
        }
        Pixels::Depth(depth, stencil) => {
            for (i, t) in texels.enumerate() {
                let Some(depth) = depth.get_mut(at + i) else {
                    return;
                };
                match ty {
                    gl::UNSIGNED_INT_24_8 => {
                        let v = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
                        *depth = (v >> 8) as f32 / 16_777_215.0;
                        if let Some(s) = stencil.get_mut(at + i) {
                            *s = v as u8;
                        }
                    }
                    gl::FLOAT_32_UNSIGNED_INT_24_8_REV => {
                        *depth = f32::from_le_bytes([t[0], t[1], t[2], t[3]]);
                        if let Some(s) = stencil.get_mut(at + i) {
                            *s = t[4];
                        }
                    }
                    _ => *depth = floats(external, ty, t)[0],
                }
            }
        }
    }
}

/// Writes one texel as `external` and `ty` at the start of `out`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "values brought to the range of the type"
)]
pub(crate) fn write_floats(out: &mut [u8], external: u32, ty: u32, c: [f32; 4]) {
    let c = if external == gl::ALPHA { [c[3]; 4] } else { c };
    let count = components(external).unwrap_or(4);
    let scaled = |v: f32, max: f32| (v.clamp(0.0, 1.0) * max + 0.5) as u32;
    let packed = match ty {
        gl::UNSIGNED_SHORT_5_6_5 => {
            scaled(c[0], 31.0) << 11 | scaled(c[1], 63.0) << 5 | scaled(c[2], 31.0)
        }
        gl::UNSIGNED_SHORT_4_4_4_4 => c.iter().fold(0, |v, c| v << 4 | scaled(*c, 15.0)),
        gl::UNSIGNED_SHORT_5_5_5_1 => {
            c[..3].iter().fold(0, |v, c| v << 5 | scaled(*c, 31.0)) << 1 | scaled(c[3], 1.0)
        }
        gl::UNSIGNED_INT_2_10_10_10_REV => {
            scaled(c[3], 3.0) << 30
                | scaled(c[2], 1023.0) << 20
                | scaled(c[1], 1023.0) << 10
                | scaled(c[0], 1023.0)
        }
        _ => 0,
    };
    for (i, c) in c.iter().take(count).enumerate() {
        match ty {
            gl::UNSIGNED_BYTE => out[i] = to_byte(*c),
            gl::BYTE => out[i] = ((c.clamp(-1.0, 1.0) * 127.0).round() as i8).cast_unsigned(),
            gl::FLOAT => out[i * 4..i * 4 + 4].copy_from_slice(&c.to_le_bytes()),
            gl::HALF_FLOAT | gl::HALF_FLOAT_OES => {
                out[i * 2..i * 2 + 2].copy_from_slice(&math::to_half(*c).to_le_bytes());
            }
            gl::UNSIGNED_SHORT => {
                let v = scaled(*c, 65535.0) as u16;
                out[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
            }
            _ => {
                let bytes = packed.to_le_bytes();
                let size = out.len().min(4);
                out[..size].copy_from_slice(&bytes[..size]);
                return;
            }
        }
    }
}

/// Same, for a texel of integers.
#[expect(clippy::cast_possible_truncation, reason = "low bits of the component")]
pub(crate) fn write_integers(out: &mut [u8], external: u32, ty: u32, c: [u32; 4]) {
    let count = components(external).unwrap_or(4);
    if ty == gl::UNSIGNED_INT_2_10_10_10_REV {
        let v = c[3].min(3) << 30 | c[2].min(1023) << 20 | c[1].min(1023) << 10 | c[0].min(1023);
        out[..4].copy_from_slice(&v.to_le_bytes());
        return;
    }
    for (i, c) in c.iter().take(count).enumerate() {
        match ty {
            gl::BYTE | gl::UNSIGNED_BYTE => out[i] = *c as u8,
            gl::SHORT | gl::UNSIGNED_SHORT => {
                out[i * 2..i * 2 + 2].copy_from_slice(&(*c as u16).to_le_bytes());
            }
            _ => out[i * 4..i * 4 + 4].copy_from_slice(&c.to_le_bytes()),
        }
    }
}
