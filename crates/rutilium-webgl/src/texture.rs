//! Images, textures, and how a shader reads them (OpenGL ES 3.0 §3.8).
//!
//! KNOWN LIMITS: no anisotropic filtering; the edges of the faces of a cube
//! are not filtered together.

use std::sync::LazyLock;

use crate::format::{Format, Kind, Pixels};
use crate::gl;
use crate::glsl::types::{Base, Dim};
use crate::math;
use crate::vm::{LANES, Lane, Lod, TexKind, TexOp};

/// A rectangle (or a pile) of texels.
///
/// INVARIANT: `pixels` holds `width × height × depth × samples` texels.
#[derive(Clone, Debug)]
pub(crate) struct Image {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    /// Samples of a pixel: 1, or 4 side by side.
    pub(crate) samples: u32,
    pub(crate) format: &'static Format,
    pub(crate) pixels: Pixels,
}

impl Image {
    pub(crate) fn new(
        format: &'static Format,
        (width, height, depth): (u32, u32, u32),
        samples: u32,
    ) -> Self {
        let count = width as usize * height as usize * depth as usize * samples as usize;
        Self {
            width,
            height,
            depth,
            samples,
            format,
            pixels: Pixels::zeroed(format, count),
        }
    }

    /// Memory of an image, in bytes.
    pub(crate) fn cost(format: &Format, size: (u32, u32, u32), samples: u32) -> u64 {
        (u64::from(size.0) * u64::from(size.1))
            .saturating_mul(u64::from(size.2) * u64::from(samples))
            .saturating_mul(Pixels::bytes(format))
    }

    pub(crate) fn size(&self) -> (u32, u32, u32) {
        (self.width, self.height, self.depth)
    }

    /// Rank of the first sample of a texel, which must exist.
    pub(crate) fn rank(&self, x: u32, y: u32, z: u32) -> usize {
        (((z as usize * self.height as usize + y as usize) * self.width as usize) + x as usize)
            * self.samples as usize
    }

    /// Color at `rank`, with linear components.
    #[inline(always)]
    pub(crate) fn linear(&self, rank: usize) -> [f32; 4] {
        match &self.pixels {
            Pixels::U8(p) => {
                let [r, g, b, a] = p[rank];
                if self.format.srgb {
                    let table = &*FROM_SRGB;
                    [
                        table[usize::from(r)],
                        table[usize::from(g)],
                        table[usize::from(b)],
                        f32::from(a) * (1.0 / 255.0),
                    ]
                } else {
                    [r, g, b, a].map(|c| f32::from(c) * (1.0 / 255.0))
                }
            }
            Pixels::F32(p) => p[rank],
            Pixels::I32(p) => p[rank].map(f32::from_bits),
            Pixels::Depth(p, _) => [p.get(rank).copied().unwrap_or(0.0), 0.0, 0.0, 1.0],
        }
    }

    pub(crate) fn store_linear(&mut self, rank: usize, color: [f32; 4]) {
        let srgb = self.format.srgb;
        let opaque = self.format.channels & 8 == 0;
        match &mut self.pixels {
            Pixels::U8(p) => {
                p[rank] = encode(color, srgb);
                if opaque {
                    p[rank][3] = 255;
                }
            }
            Pixels::F32(p) => {
                p[rank] = color;
                if opaque {
                    p[rank][3] = 1.0;
                }
            }
            Pixels::I32(p) => p[rank] = color.map(f32::to_bits),
            Pixels::Depth(p, _) => {
                if let Some(p) = p.get_mut(rank) {
                    *p = color[0];
                }
            }
        }
    }

    /// The image with one sample per pixel: their mean.
    pub(crate) fn resolved(&self) -> Self {
        let samples = self.samples as usize;
        if samples == 1 {
            return self.clone();
        }
        let pixels = match &self.pixels {
            Pixels::U8(p) if !self.format.srgb => {
                let (pixels, _) = p.as_chunks::<4>();
                Pixels::U8(
                    pixels
                        .iter()
                        .map(|s| {
                            if s[1..].iter().all(|o| *o == s[0]) {
                                return s[0];
                            }
                            std::array::from_fn(|c| {
                                let sum: u16 = s.iter().map(|s| u16::from(s[c])).sum();
                                u8::try_from((sum + 2) / 4).unwrap_or(255)
                            })
                        })
                        .collect(),
                )
            }
            // The mean of integers or depths has no meaning.
            Pixels::I32(p) => Pixels::I32(p.iter().step_by(samples).copied().collect()),
            Pixels::Depth(d, s) => Pixels::Depth(
                d.iter().step_by(samples).copied().collect(),
                s.iter().step_by(samples).copied().collect(),
            ),
            _ => {
                let mut out = Self::new(self.format, self.size(), 1);
                let count = out.width as usize * out.height as usize;
                for at in 0..count {
                    let mut sum = [0.0; 4];
                    for s in 0..samples {
                        let color = self.linear(at * samples + s);
                        sum.iter_mut().zip(color).for_each(|(t, c)| *t += c * 0.25);
                    }
                    out.store_linear(at, sum);
                }
                return out;
            }
        };
        Self {
            samples: 1,
            pixels,
            ..*self
        }
    }
}

static FROM_SRGB: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let c = i as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
});

pub(crate) fn encode(color: [f32; 4], srgb: bool) -> [u8; 4] {
    let mut color = color;
    if srgb {
        for c in &mut color[..3] {
            let v = c.clamp(0.0, 1.0);
            *c = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
        }
    }
    color.map(crate::format::to_byte)
}

/// How a texture is read: its own settings, or those of a sampler object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sampling {
    pub(crate) min: u32,
    pub(crate) mag: u32,
    pub(crate) wrap: [u32; 3],
    pub(crate) min_lod: f32,
    pub(crate) max_lod: f32,
    pub(crate) compare_mode: u32,
    pub(crate) compare: u32,
}

impl Default for Sampling {
    fn default() -> Self {
        Self {
            min: gl::NEAREST_MIPMAP_LINEAR,
            mag: gl::LINEAR,
            wrap: [gl::REPEAT; 3],
            min_lod: -1000.0,
            max_lod: 1000.0,
            compare_mode: gl::NONE,
            compare: gl::LEQUAL,
        }
    }
}

impl Sampling {
    fn mipmaps(&self) -> bool {
        !matches!(self.min, gl::NEAREST | gl::LINEAR)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Texture {
    /// `TEXTURE_2D`, `TEXTURE_CUBE_MAP`…
    pub(crate) target: u32,
    /// Levels of each face (one face, or six for a cube).
    pub(crate) faces: Vec<Vec<Option<Image>>>,
    pub(crate) sampling: Sampling,
    pub(crate) base_level: u32,
    pub(crate) max_level: u32,
    /// Number of levels of a texture whose size no longer changes.
    pub(crate) immutable: Option<u32>,
}

impl Texture {
    pub(crate) fn new(target: u32) -> Self {
        let faces = if target == gl::TEXTURE_CUBE_MAP { 6 } else { 1 };
        Self {
            target,
            faces: vec![Vec::new(); faces],
            sampling: Sampling::default(),
            base_level: 0,
            max_level: 1000,
            immutable: None,
        }
    }

    pub(crate) fn image(&self, face: usize, level: u32) -> Option<&Image> {
        self.faces.get(face)?.get(level as usize)?.as_ref()
    }

    pub(crate) fn image_mut(&mut self, face: usize, level: u32) -> Option<&mut Image> {
        self.faces.get_mut(face)?.get_mut(level as usize)?.as_mut()
    }

    pub(crate) fn cost(&self) -> u64 {
        self.faces
            .iter()
            .flatten()
            .flatten()
            .map(|i| Image::cost(i.format, i.size(), i.samples))
            .sum()
    }

    /// The texture as a shader reads it. `old`: with the restrictions of
    /// WebGL 1 on the sizes that are not powers of two.
    pub(crate) fn unit(&self, sampler: Option<&Sampling>, old: bool) -> Unit<'_> {
        self.complete(*sampler.unwrap_or(&self.sampling), old)
            .unwrap_or_default()
    }

    /// Last level that `base` may have.
    pub(crate) fn last_level(base: &Image, volume: bool) -> u32 {
        let side = base
            .width
            .max(base.height)
            .max(if volume { base.depth } else { 1 });
        side.max(1).ilog2()
    }

    fn complete(&self, sampling: Sampling, old: bool) -> Option<Unit<'_>> {
        let mut base = self.base_level;
        let mut last = self.max_level;
        if let Some(levels) = self.immutable {
            base = base.min(levels - 1);
            last = last.clamp(base, levels - 1);
        }
        if last < base {
            return None;
        }
        let first = self.image(0, base)?;
        if first.width == 0 || first.height == 0 || first.depth == 0 {
            return None;
        }
        let linear = sampling.mag == gl::LINEAR
            || !matches!(sampling.min, gl::NEAREST | gl::NEAREST_MIPMAP_NEAREST);
        let compared = sampling.compare_mode != gl::NONE;
        if linear && !first.format.filterable && !compared {
            return None;
        }
        let power = first.width.is_power_of_two() && first.height.is_power_of_two();
        if old
            && !power
            && (sampling.mipmaps() || sampling.wrap[..2].iter().any(|w| *w != gl::CLAMP_TO_EDGE))
        {
            return None;
        }
        let volume = self.target == gl::TEXTURE_3D;
        let count = if sampling.mipmaps() {
            (last - base).min(Self::last_level(first, volume)) + 1
        } else {
            1
        };
        let mut faces = Vec::with_capacity(self.faces.len());
        for face in 0..self.faces.len() {
            let mut levels = Vec::with_capacity(count as usize);
            for rank in 0..count {
                let image = self.image(face, base + rank)?;
                let half = |side: u32| (side >> rank).max(1);
                let depth = if volume {
                    half(first.depth)
                } else {
                    first.depth
                };
                let wanted = (half(first.width), half(first.height), depth);
                if image.size() != wanted || image.format != first.format {
                    return None;
                }
                levels.push(image);
            }
            faces.push(levels);
        }
        Some(Unit {
            faces,
            sampling,
            kind: Some(first.format.kind),
        })
    }

    /// Fills the levels after the first with the mean of four texels.
    pub(crate) fn generate_mipmap(&mut self) {
        let volume = self.target == gl::TEXTURE_3D;
        for face in 0..self.faces.len() {
            let Some(mut previous) = self.image(face, self.base_level).cloned() else {
                return;
            };
            let last = (self.base_level + Self::last_level(&previous, volume))
                .min(self.max_level)
                .min(self.immutable.map_or(u32::MAX, |n| n - 1));
            for level in self.base_level + 1..=last {
                let next = halve(&previous, volume);
                let levels = &mut self.faces[face];
                if levels.len() <= level as usize {
                    levels.resize(level as usize + 1, None);
                }
                levels[level as usize] = Some(next.clone());
                previous = next;
            }
        }
    }
}

fn halve(from: &Image, volume: bool) -> Image {
    let half = |side: u32| (side / 2).max(1);
    let depth = if volume { half(from.depth) } else { from.depth };
    let mut out = Image::new(from.format, (half(from.width), half(from.height), depth), 1);
    for z in 0..depth {
        for y in 0..out.height {
            for x in 0..out.width {
                let mut sum = [0.0; 4];
                let mut count = 0.0;
                let layers = if volume {
                    (z * 2)..(z * 2 + 2)
                } else {
                    z..z + 1
                };
                for sz in layers {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let at = from.rank(
                            (x * 2 + dx).min(from.width - 1),
                            (y * 2 + dy).min(from.height - 1),
                            sz.min(from.depth - 1),
                        );
                        let color = from.linear(at);
                        sum.iter_mut().zip(color).for_each(|(s, c)| *s += c);
                        count += 1.0;
                    }
                }
                let at = out.rank(x, y, z);
                out.store_linear(at, sum.map(|s| s / count));
            }
        }
    }
    out
}

/// A texture ready to be read: the levels of each face, from the base one.
/// Without any, it is incomplete and reads as opaque black.
#[derive(Clone, Debug, Default)]
pub(crate) struct Unit<'a> {
    pub(crate) faces: Vec<Vec<&'a Image>>,
    pub(crate) sampling: Sampling,
    pub(crate) kind: Option<Kind>,
}

/// Rank of a texel, once wrapped.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "result between 0 and the size, which is at most 8192"
)]
#[inline(always)]
fn wrap(at: i64, size: u32, mode: u32) -> u32 {
    let size = i64::from(size);
    if at >= 0 && at < size {
        return at as u32;
    }
    (match mode {
        gl::REPEAT => at.rem_euclid(size),
        gl::MIRRORED_REPEAT => {
            let turn = at.rem_euclid(2 * size);
            if turn < size {
                turn
            } else {
                2 * size - 1 - turn
            }
        }
        _ => at.clamp(0, size - 1),
    }) as u32
}

/// Whole and fractional parts, far from any overflow.
#[expect(clippy::cast_possible_truncation, reason = "bounded")]
#[inline(always)]
fn split(x: f32) -> (i64, f32) {
    let x = x.clamp(-1e9, 1e9);
    let whole = math::floor(x);
    (i64::from(whole as i32), x - whole)
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Coordinates of one read.
#[derive(Clone, Copy)]
struct Point {
    face: usize,
    /// Normalized coordinates; the third is a layer for an array.
    at: [f32; 3],
    offset: [i32; 3],
}

fn compares(test: u32, reference: f32, depth: f32) -> bool {
    match test {
        gl::LESS => reference < depth,
        gl::LEQUAL => reference <= depth,
        gl::GREATER => reference > depth,
        gl::GEQUAL => reference >= depth,
        gl::EQUAL => reference == depth,
        gl::NOTEQUAL => reference != depth,
        gl::ALWAYS => true,
        _ => false,
    }
}

impl Unit<'_> {
    #[inline(always)]
    fn level(
        &self,
        level: usize,
        p: &Point,
        dim: Dim,
        linear: bool,
        compare: Option<f32>,
    ) -> [f32; 4] {
        let image = self.faces[p.face][level];
        let modes = if dim == Dim::Cube {
            [gl::CLAMP_TO_EDGE; 3]
        } else {
            self.sampling.wrap
        };
        let fetch = |x: u32, y: u32, z: u32| {
            let color = image.linear(image.rank(x, y, z));
            match compare {
                Some(reference) => {
                    let passes = compares(self.sampling.compare, reference, color[0]);
                    [if passes { 1.0 } else { 0.0 }, 0.0, 0.0, 1.0]
                }
                None => color,
            }
        };
        let (w, h) = (image.width as f32, image.height as f32);
        let layer = match dim {
            Dim::Array => {
                let (z, _) = split(p.at[2] + 0.5);
                wrap(z, image.depth, gl::CLAMP_TO_EDGE)
            }
            _ => 0,
        };
        if !linear {
            let (x, _) = split(p.at[0] * w);
            let (y, _) = split(p.at[1] * h);
            let x = wrap(x + i64::from(p.offset[0]), image.width, modes[0]);
            let y = wrap(y + i64::from(p.offset[1]), image.height, modes[1]);
            let z = if dim == Dim::D3 {
                let (z, _) = split(p.at[2] * image.depth as f32);
                wrap(z + i64::from(p.offset[2]), image.depth, modes[2])
            } else {
                layer
            };
            return fetch(x, y, z);
        }
        let (x, fx) = split(p.at[0] * w - 0.5);
        let (y, fy) = split(p.at[1] * h - 0.5);
        let (x, y) = (x + i64::from(p.offset[0]), y + i64::from(p.offset[1]));
        let (x0, x1) = (
            wrap(x, image.width, modes[0]),
            wrap(x + 1, image.width, modes[0]),
        );
        let (y0, y1) = (
            wrap(y, image.height, modes[1]),
            wrap(y + 1, image.height, modes[1]),
        );
        let plane = |z: u32| {
            let top = mix(fetch(x0, y0, z), fetch(x1, y0, z), fx);
            let bottom = mix(fetch(x0, y1, z), fetch(x1, y1, z), fx);
            mix(top, bottom, fy)
        };
        if dim == Dim::D3 {
            let (z, fz) = split(p.at[2] * image.depth as f32 - 0.5);
            let z = z + i64::from(p.offset[2]);
            return mix(
                plane(wrap(z, image.depth, modes[2])),
                plane(wrap(z + 1, image.depth, modes[2])),
                fz,
            );
        }
        plane(layer)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "level clamped to those that exist"
    )]
    #[inline(always)]
    fn sample(&self, p: &Point, dim: Dim, lod: f32, compare: Option<f32>) -> [f32; 4] {
        let s = &self.sampling;
        let lod = if lod.is_nan() { 0.0 } else { lod };
        let lod = lod.max(s.min_lod).min(s.max_lod);
        if lod <= 0.0 {
            return self.level(0, p, dim, s.mag == gl::LINEAR, compare);
        }
        let linear = matches!(
            s.min,
            gl::LINEAR | gl::LINEAR_MIPMAP_NEAREST | gl::LINEAR_MIPMAP_LINEAR
        );
        let last = self.faces[p.face].len() - 1;
        match s.min {
            gl::NEAREST | gl::LINEAR => self.level(0, p, dim, linear, compare),
            gl::NEAREST_MIPMAP_NEAREST | gl::LINEAR_MIPMAP_NEAREST => {
                let level = ((lod + 0.5).ceil() as usize).saturating_sub(1).min(last);
                self.level(level, p, dim, linear, compare)
            }
            _ => {
                let level = (lod as usize).min(last);
                let first = self.level(level, p, dim, linear, compare);
                let rest = lod - level as f32;
                if level == last || rest == 0.0 {
                    return first;
                }
                mix(first, self.level(level + 1, p, dim, linear, compare), rest)
            }
        }
    }
}

/// Face of a cube hit by a direction, coordinates there, and their
/// derivatives given those of the direction.
fn cube(d: [f32; 3], derivatives: [[f32; 3]; 2]) -> (usize, [f32; 2], [[f32; 2]; 2]) {
    let [x, y, z] = d;
    let (ax, ay, az) = (x.abs(), y.abs(), z.abs());
    let axis = if ax >= ay && ax >= az {
        0
    } else if ay >= az {
        1
    } else {
        2
    };
    let positive = d[axis] >= 0.0;
    let face = axis * 2 + usize::from(!positive);
    // s, t and the major axis of each face (OpenGL ES 3.0, table 3.21).
    let project = |v: [f32; 3]| -> [f32; 3] {
        let [x, y, z] = v;
        match face {
            0 => [-z, -y, x],
            1 => [z, -y, -x],
            2 => [x, z, y],
            3 => [x, -z, -y],
            4 => [x, -y, z],
            _ => [-x, -y, -z],
        }
    };
    let [s, t, m] = project(d);
    let at = [(s / m + 1.0) * 0.5, (t / m + 1.0) * 0.5];
    let scale = 0.5 / (m * m);
    let slopes = derivatives.map(|v| {
        let [ds, dt, dm] = project(v);
        [(ds * m - s * dm) * scale, (dt * m - t * dm) * scale]
    });
    (face, at, slopes)
}

/// Level of detail for the given derivatives of the coordinates.
fn level_of_detail(dx: [f32; 3], dy: [f32; 3], size: [f32; 3]) -> f32 {
    let square = |d: [f32; 3]| {
        d.iter()
            .zip(size)
            .map(|(d, s)| (d * s) * (d * s))
            .sum::<f32>()
    };
    0.5 * math::log2(square(dx).max(square(dy)))
}

/// Runs a texture read for the lanes of `mask`.
pub(crate) fn read(registers: &mut [Lane], op: &TexOp, mask: &Lane, units: &[Unit<'_>]) {
    let Some(first) = mask.iter().position(|m| *m != 0) else {
        return;
    };
    // The unit is the same for all lanes, as the language requires.
    let rank = registers[op.unit as usize][first] as usize;
    let missing = Unit::default();
    let unit = units.get(rank).unwrap_or(&missing);
    let black = match op.sampler.base {
        Base::Float => [0, 0, 0, 1.0f32.to_bits()],
        _ => [0, 0, 0, 1],
    };
    let mut out = [[0; LANES]; 4];
    let Some(base) = unit.faces.first().and_then(|f| f.first()).copied() else {
        for (register, value) in op.dst.iter().zip(black) {
            registers[*register as usize] = [value; LANES];
        }
        return;
    };
    match op.kind {
        TexKind::Size(lod) => {
            let lods = registers[lod as usize];
            for lane in 0..LANES {
                let level = lods[lane].min(31);
                let half = |side: u32| (side >> level).max(1);
                out[0][lane] = half(base.width);
                out[1][lane] = half(base.height);
                out[2][lane] = if op.sampler.dim == Dim::D3 {
                    half(base.depth)
                } else {
                    base.depth
                };
            }
        }
        TexKind::Fetch(lod) => {
            let lods = &registers[lod as usize];
            let coord = op.coord.map(|r| &registers[r as usize]);
            for lane in (0..LANES).filter(|lane| mask[*lane] != 0) {
                let Some(image) = unit.faces[0].get(lods[lane] as usize) else {
                    continue;
                };
                let at = |i: usize| coord[i][lane].wrapping_add_signed(op.offset[i]);
                let (x, y) = (at(0), at(1));
                let z = if op.sampler.dim == Dim::D2 { 0 } else { at(2) };
                let inside = x < image.width && y < image.height && z < image.depth;
                // Outside of the texture, nothing: never other data.
                let texel = if inside {
                    image.linear(image.rank(x, y, z)).map(f32::to_bits)
                } else {
                    [0; 4]
                };
                out.iter_mut().zip(texel).for_each(|(o, t)| o[lane] = t);
            }
        }
        TexKind::Sample(lod) => {
            sample(registers, op, lod, mask, unit, base, &mut out);
        }
    }
    for (register, out) in op.dst.iter().zip(&out) {
        registers[*register as usize] = *out;
    }
}

fn sample(
    registers: &[Lane],
    op: &TexOp,
    lod: Lod,
    mask: &Lane,
    unit: &Unit<'_>,
    base: &Image,
    out: &mut [Lane; 4],
) {
    let dim = op.sampler.dim;
    let coord = op.coord.map(|r| &registers[r as usize]);
    let read = |lanes: &[&Lane; 3], lane: usize| lanes.map(|l| f32::from_bits(l[lane]));
    let depth = if dim == Dim::D3 {
        base.depth as f32
    } else {
        0.0
    };
    let size = [base.width as f32, base.height as f32, depth];
    // One filter for everything: the level of detail does not matter.
    let single = unit.sampling.min == unit.sampling.mag;
    let compare = op
        .compare
        .filter(|_| unit.sampling.compare_mode != gl::NONE)
        .map(|r| &registers[r as usize]);
    let clamped = base.format.bits[0] < 32;
    for lane in (0..LANES).filter(|lane| mask[*lane] != 0) {
        let at = read(&coord, lane);
        let slopes = |lane: usize| match lod {
            Lod::Gradients(dx, dy) => [
                read(&dx.map(|r| &registers[r as usize]), lane),
                read(&dy.map(|r| &registers[r as usize]), lane),
            ],
            _ => {
                let quad = lane & !3;
                let row = quad + (lane & 2);
                let column = quad + (lane & 1);
                let (left, right) = (read(&coord, row), read(&coord, row + 1));
                let (low, high) = (read(&coord, column), read(&coord, column + 2));
                [
                    std::array::from_fn(|i| right[i] - left[i]),
                    std::array::from_fn(|i| high[i] - low[i]),
                ]
            }
        };
        let needs_slopes = !single && !matches!(lod, Lod::Explicit(_));
        let (point, slopes) = if dim == Dim::Cube {
            let given = if needs_slopes {
                slopes(lane)
            } else {
                [[0.0; 3]; 2]
            };
            let (face, [s, t], [dx, dy]) = cube(at, given);
            let point = Point {
                face,
                at: [s, t, 0.0],
                offset: [0; 3],
            };
            (point, [[dx[0], dx[1], 0.0], [dy[0], dy[1], 0.0]])
        } else {
            let point = Point {
                face: 0,
                at,
                offset: op.offset,
            };
            (
                point,
                if needs_slopes {
                    slopes(lane)
                } else {
                    [[0.0; 3]; 2]
                },
            )
        };
        let level = match lod {
            _ if single => 0.0,
            Lod::Explicit(r) => f32::from_bits(registers[r as usize][lane]),
            Lod::Gradients(..) | Lod::Implicit(None) => level_of_detail(slopes[0], slopes[1], size),
            Lod::Implicit(Some(bias)) => {
                level_of_detail(slopes[0], slopes[1], size)
                    + f32::from_bits(registers[bias as usize][lane])
            }
        };
        let reference = compare.map(|r| {
            let value = f32::from_bits(r[lane]);
            if clamped {
                value.clamp(0.0, 1.0)
            } else {
                value
            }
        });
        let color = unit.sample(&point, dim, level, reference);
        for (o, c) in out.iter_mut().zip(color) {
            o[lane] = c.to_bits();
        }
    }
}
