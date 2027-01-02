//! Vertices to triangles: runs the vertex shader, puts the primitives
//! together and clips them.

use crate::gl;
use crate::glsl::types::Type;
use crate::program::Program;
use crate::raster::{self, Job, Outcome, Queue, State, Targets};
use crate::texture::Unit;
use crate::vm::{LANES, Machine, Meter};

/// Triangles kept before they are drawn.
const MAX_QUEUE: usize = 16_384;
/// Vertices computed at once.
const MAX_BATCH: usize = 8192;
/// How far from the center clipped positions may be, in viewports.
const GUARD: f32 = 4.0;
/// Mark between two strips in a list of indices.
pub(crate) const RESTART: u32 = u32::MAX;

/// Where an attribute is read.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source<'a> {
    Constant([u32; 4]),
    Buffer {
        bytes: &'a [u8],
        offset: usize,
        stride: usize,
        size: usize,
        ty: u32,
        normalized: bool,
        /// Given as integers, without conversion.
        integer: bool,
        divisor: u32,
    },
}

pub(crate) fn type_size(ty: u32) -> usize {
    match ty {
        gl::BYTE | gl::UNSIGNED_BYTE => 1,
        gl::SHORT | gl::UNSIGNED_SHORT | gl::HALF_FLOAT => 2,
        _ => 4,
    }
}

impl Source<'_> {
    /// Value for a vertex, as bits. Out of the buffer: zero.
    #[expect(clippy::cast_precision_loss, reason = "conversion of OpenGL")]
    fn fetch(&self, vertex: u32, instance: u32) -> [u32; 4] {
        let (bytes, offset, stride, size, ty, normalized, integer, divisor) = match *self {
            Self::Constant(value) => return value,
            Self::Buffer {
                bytes,
                offset,
                stride,
                size,
                ty,
                normalized,
                integer,
                divisor,
            } => (
                bytes, offset, stride, size, ty, normalized, integer, divisor,
            ),
        };
        let rank = instance.checked_div(divisor).unwrap_or(vertex);
        let mut out = [0, 0, 0, if integer { 1 } else { 1.0f32.to_bits() }];
        let at = offset.saturating_add(stride.saturating_mul(rank as usize));
        let Some(bytes) = bytes.get(at..) else {
            return out;
        };
        if ty == gl::FLOAT {
            let (words, _) = bytes.as_chunks::<4>();
            for (out, word) in out.iter_mut().take(size).zip(words) {
                *out = u32::from_le_bytes(*word);
            }
            return out;
        }
        if matches!(ty, gl::INT_2_10_10_10_REV | gl::UNSIGNED_INT_2_10_10_10_REV) {
            let Some(word) = bytes.first_chunk::<4>() else {
                return out;
            };
            let word = u32::from_le_bytes(*word);
            for (i, out) in out.iter_mut().enumerate() {
                let bits = if i == 3 { 2 } else { 10 };
                let low = word >> (i * 10);
                let value = if ty == gl::INT_2_10_10_10_REV {
                    let signed = (low << (32 - bits)).cast_signed() >> (32 - bits);
                    let max = ((1 << (bits - 1)) - 1) as f32;
                    if normalized {
                        (signed as f32 / max).max(-1.0)
                    } else {
                        signed as f32
                    }
                } else {
                    let value = (low & ((1 << bits) - 1)) as f32;
                    if normalized {
                        value / ((1 << bits) - 1) as f32
                    } else {
                        value
                    }
                };
                *out = value.to_bits();
            }
            return out;
        }
        let width = type_size(ty);
        for (out, c) in out.iter_mut().take(size).zip(bytes.chunks_exact(width)) {
            let signed = |v: i32, max: f32| {
                if integer {
                    v.cast_unsigned()
                } else if normalized {
                    (v as f32 / max).max(-1.0).to_bits()
                } else {
                    (v as f32).to_bits()
                }
            };
            let unsigned = |v: u32, max: f32| {
                if integer {
                    v
                } else if normalized {
                    (v as f32 / max).to_bits()
                } else {
                    (v as f32).to_bits()
                }
            };
            *out = match ty {
                gl::BYTE => signed(i32::from(c[0].cast_signed()), 127.0),
                gl::UNSIGNED_BYTE => unsigned(u32::from(c[0]), 255.0),
                gl::SHORT => signed(i32::from(i16::from_le_bytes([c[0], c[1]])), 32767.0),
                gl::UNSIGNED_SHORT => {
                    unsigned(u32::from(u16::from_le_bytes([c[0], c[1]])), 65535.0)
                }
                gl::HALF_FLOAT => {
                    crate::math::from_half(u16::from_le_bytes([c[0], c[1]])).to_bits()
                }
                gl::INT => signed(
                    i32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    2_147_483_647.0,
                ),
                _ => unsigned(
                    u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    4_294_967_295.0,
                ),
            };
        }
        out
    }
}

/// A call to draw, checked.
pub(crate) struct Call<'a> {
    pub(crate) program: &'a Program,
    /// Uniforms of each shader.
    pub(crate) uniforms: [&'a [u32]; 2],
    pub(crate) units: &'a [Unit<'a>],
    /// By location.
    pub(crate) attributes: &'a [Source<'a>],
    pub(crate) mode: u32,
    /// Vertices in order, as ranks in `vertices`, or [`RESTART`].
    pub(crate) order: &'a [u32],
    /// Distinct vertices.
    pub(crate) vertices: &'a [u32],
    pub(crate) instances: u32,
    pub(crate) state: &'a State,
    pub(crate) threads: usize,
    /// Work left for the whole call, parts and instances included.
    pub(crate) meter: &'a Meter,
}

/// Numbers kept for each vertex: position, varyings, size of the point.
fn stride(program: &Program) -> usize {
    5 + program.sources.len()
}

/// Runs the vertex shader for each pair of a vertex and an instance.
/// Returns false if it never ends.
fn shade(
    call: &Call<'_>,
    instances: std::ops::Range<u32>,
    out: &mut [f32],
    captured: &mut [u32],
) -> bool {
    let program = call.program;
    let stride = stride(program);
    let capture: usize = program.captured.iter().map(|c| c.registers.len()).sum();
    let count = call.vertices.len();
    let first = instances.start;
    let shader = &program.vertex;
    // Reading and writing one number of 64 vertices.
    let moved = program
        .attributes
        .iter()
        .map(|a| a.ty.slots())
        .sum::<usize>()
        + stride
        + capture;
    let moved = 20 + 5 * moved as u64;
    let work = |start: usize, out: &mut [f32], captured: &mut [u32]| -> bool {
        let mut machine = Machine::new(&shader.code, call.uniforms[0], call.meter);
        let total = out.len() / stride;
        let mut done = 0;
        while done < total {
            let lanes = (total - done).min(LANES);
            if !machine.spend(moved) {
                return false;
            }
            let pair = |lane: usize| {
                let rank = start + done + lane;
                let instance = first + u32::try_from(rank / count).unwrap_or(0);
                (call.vertices[rank % count], instance)
            };
            for attribute in &program.attributes {
                let (Some(location), Some(register)) = (attribute.location, attribute.register)
                else {
                    continue;
                };
                let (columns, rows) = match attribute.ty {
                    Type::Mat(c, r) => (usize::from(c), usize::from(r)),
                    _ => (1, attribute.ty.slots()),
                };
                for column in 0..columns {
                    let Some(source) = call.attributes.get(location as usize + column) else {
                        continue;
                    };
                    let first = register as usize + column * rows;
                    for lane in 0..lanes {
                        let (vertex, instance) = pair(lane);
                        let value = source.fetch(vertex, instance);
                        let registers = &mut machine.registers[first..first + rows];
                        for (register, value) in registers.iter_mut().zip(value) {
                            register[lane] = value;
                        }
                    }
                }
            }
            for lane in 0..lanes {
                let (vertex, instance) = pair(lane);
                if let Some(register) = shader.special.vertex_id {
                    machine.registers[register as usize][lane] = vertex;
                }
                if let Some(register) = shader.special.instance_id {
                    machine.registers[register as usize][lane] = instance;
                }
            }
            let active = std::array::from_fn(|lane| if lane < lanes { u32::MAX } else { 0 });
            if !machine.run(&shader.code, active, call.uniforms[0], call.units) {
                return false;
            }
            let vertices = out[done * stride..].chunks_exact_mut(stride);
            for (lane, vertex) in vertices.take(lanes).enumerate() {
                let value = |r: u32| f32::from_bits(machine.registers[r as usize][lane]);
                if let Some(position) = shader.special.position {
                    for (i, v) in (position..position + 4).zip(&mut vertex[..4]) {
                        *v = value(i);
                    }
                }
                for (source, v) in program.sources.iter().zip(&mut vertex[4..]) {
                    *v = source.map_or(0.0, value);
                }
                vertex[stride - 1] = shader.special.point_size.map_or(1.0, value);
            }
            if capture > 0 {
                let vertices = captured[done * capture..].chunks_exact_mut(capture);
                for (lane, words) in vertices.take(lanes).enumerate() {
                    let registers = program.captured.iter().flat_map(|c| &c.registers);
                    for (word, r) in words.iter_mut().zip(registers) {
                        *word = machine.registers[*r as usize][lane];
                    }
                }
            }
            done += lanes;
        }
        true
    };
    let total = out.len() / stride;
    let cost = total.saturating_mul(shader.code.body.len());
    let threads = if cost < 400_000 { 1 } else { call.threads };
    let part = total.div_ceil(threads).next_multiple_of(LANES);
    if threads == 1 || part >= total {
        return work(0, out, captured);
    }
    std::thread::scope(|scope| {
        let mut captured = captured.chunks_mut((part * capture).max(1));
        let handles: Vec<_> = out
            .chunks_mut(part * stride)
            .enumerate()
            .map(|(i, out)| {
                let captured = captured.next().unwrap_or(&mut []);
                let work = &work;
                scope.spawn(move || work(i * part, out, captured))
            })
            .collect();
        handles.into_iter().all(|h| h.join().unwrap_or(false))
    })
}

/// Calls `visit` with the vertices of each primitive, the last one being
/// that of the flat values.
fn primitives(mode: u32, order: &[u32], visit: &mut dyn FnMut(&[u32])) {
    for strip in order.split(|i| *i == RESTART) {
        match mode {
            gl::POINTS => strip.windows(1).for_each(&mut *visit),
            gl::LINES => strip.as_chunks::<2>().0.iter().for_each(|l| visit(l)),
            gl::LINE_STRIP => strip.windows(2).for_each(&mut *visit),
            gl::LINE_LOOP => {
                strip.windows(2).for_each(&mut *visit);
                if let [first, _, .., last] | [first, last] = strip {
                    visit(&[*last, *first]);
                }
            }
            gl::TRIANGLES => strip.as_chunks::<3>().0.iter().for_each(|t| visit(t)),
            gl::TRIANGLE_STRIP => {
                for (rank, t) in strip.windows(3).enumerate() {
                    if rank % 2 == 0 {
                        visit(t);
                    } else {
                        visit(&[t[1], t[0], t[2]]);
                    }
                }
            }
            _ => {
                if let [first, rest @ ..] = strip {
                    rest.windows(2).for_each(|t| visit(&[*first, t[0], t[1]]));
                }
            }
        }
    }
}

/// Signed distances of a position to the planes that clip it.
fn distances(v: &[f32]) -> [f32; 7] {
    let (x, y, z, w) = (v[0], v[1], v[2], v[3]);
    [
        w - 1.0e-6,
        w + z,
        w - z,
        GUARD * w - x,
        GUARD * w + x,
        GUARD * w - y,
        GUARD * w + y,
    ]
}

/// Out of the view on one side.
fn hidden(vertices: &[&[f32]]) -> bool {
    let all = |f: fn(&[f32]) -> bool| vertices.iter().all(|v| f(v));
    all(|v| v[0] > v[3])
        || all(|v| v[0] < -v[3])
        || all(|v| v[1] > v[3])
        || all(|v| v[1] < -v[3])
        || all(|v| v[2] > v[3])
        || all(|v| v[2] < -v[3])
}

fn between(a: &[f32], b: &[f32], t: f32) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a + (b - a) * t).collect()
}

struct Assembly<'a, 'b> {
    call: &'a Call<'b>,
    queue: Queue,
    area: [i32; 4],
    /// Side of a pixel in clip space, for `w` = 1.
    pixel: [f32; 2],
    /// Work done and not taken from the meter yet.
    work: u64,
}

/// Work of a primitive that is not drawn, of one that is, and of one whose
/// vertices are computed again.
const SEEN: u64 = 1;
const PLACED: u64 = 10;
const REBUILT: u64 = 40;

impl Assembly<'_, '_> {
    /// Takes from the meter what was done. Returns false if it is empty.
    fn settle(&mut self) -> bool {
        self.call.meter.spend(std::mem::take(&mut self.work))
    }

    fn triangle(&mut self, vertices: [&[f32]; 3]) {
        if hidden(&vertices) {
            return;
        }
        self.work += PLACED;
        let state = self.call.state;
        let flat = vertices[2];
        let all = vertices.map(distances);
        if all.iter().flatten().all(|d| *d >= 0.0) {
            self.queue.push(state, self.area, vertices, flat, None);
            return;
        }
        // Not a number somewhere: nothing to draw.
        if all.iter().flatten().any(|d| d.is_nan()) {
            return;
        }
        self.work += REBUILT;
        let mut polygon: Vec<Vec<f32>> = vertices.iter().map(|v| v.to_vec()).collect();
        for plane in 0..7 {
            let mut kept = Vec::with_capacity(polygon.len() + 1);
            for (i, a) in polygon.iter().enumerate() {
                let b = &polygon[(i + 1) % polygon.len()];
                let (da, db) = (distances(a)[plane], distances(b)[plane]);
                if da >= 0.0 {
                    kept.push(a.clone());
                }
                if (da >= 0.0) != (db >= 0.0) {
                    // Always from the same side: two triangles then share
                    // the same new vertex.
                    kept.push(if da >= 0.0 {
                        between(b, a, db / (db - da))
                    } else {
                        between(a, b, da / (da - db))
                    });
                }
            }
            polygon = kept;
            if polygon.len() < 3 {
                return;
            }
        }
        for i in 1..polygon.len() - 1 {
            let part = [&*polygon[0], &*polygon[i], &*polygon[i + 1]];
            self.queue.push(state, self.area, part, flat, None);
        }
    }

    /// A line one pixel wide.
    fn line(&mut self, a: &[f32], b: &[f32]) {
        if hidden(&[a, b]) {
            return;
        }
        let (mut from, mut to) = (0.0f32, 1.0f32);
        for (da, db) in distances(a).iter().zip(distances(b)) {
            if *da < 0.0 && db < 0.0 || da.is_nan() || db.is_nan() {
                return;
            }
            if *da < 0.0 {
                from = from.max(da / (da - db));
            } else if db < 0.0 {
                to = to.min(da / (da - db));
            }
        }
        if from >= to {
            return;
        }
        self.work += REBUILT;
        let flat = b;
        let (a, b) = (between(a, b, from), between(a, b, to));
        let [w, h] = self.pixel;
        let dx = (b[0] / b[3] - a[0] / a[3]) / w;
        let dy = (b[1] / b[3] - a[1] / a[3]) / h;
        // Wide along the axis it follows the least.
        let (ox, oy) = if dx.abs() >= dy.abs() {
            (0.0, h * 0.5)
        } else {
            (w * 0.5, 0.0)
        };
        let shifted = |v: &[f32], sign: f32| {
            let mut v = v.to_vec();
            v[0] += sign * ox * v[3];
            v[1] += sign * oy * v[3];
            v
        };
        let corners = [
            shifted(&a, -1.0),
            shifted(&b, -1.0),
            shifted(&b, 1.0),
            shifted(&a, 1.0),
        ];
        self.square(&corners, flat);
    }

    fn square(&mut self, c: &[Vec<f32>; 4], flat: &[f32]) {
        let state = self.call.state;
        for [i, j, k] in [[0, 1, 2], [0, 2, 3]] {
            let part = [&*c[i], &*c[j], &*c[k]];
            self.queue.push(state, self.area, part, flat, Some(true));
        }
    }

    fn point(&mut self, v: &[f32]) {
        // A point whose center is out of the view still shows its side that
        // is in it, as browsers do.
        let (z, w) = (v[2], v[3]);
        if !(w > 0.0 && z.abs() <= w) {
            return;
        }
        let size = v.last().copied().unwrap_or(1.0);
        if size.is_nan() || size <= 0.0 {
            return;
        }
        let size = size.clamp(1.0, 1024.0);
        self.work += REBUILT;
        let [pw, ph] = self.pixel;
        let program = self.call.program;
        let corner = |right: f32, up: f32| {
            let mut v = v.to_vec();
            v[0] += (right - 0.5) * size * pw * w;
            v[1] += (up - 0.5) * size * ph * w;
            for (i, source) in program.sources.iter().take(program.smooth).enumerate() {
                // The last two smooth values, if they come from nowhere.
                if source.is_none() {
                    let first = program.sources.get(i + 1).is_some_and(Option::is_none)
                        && i + 1 < program.smooth;
                    v[4 + i] = if first { right } else { 1.0 - up };
                }
            }
            v
        };
        let corners = [
            corner(0.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.0),
            corner(0.0, 1.0),
        ];
        self.square(&corners, v);
    }
}

/// Draws, and gives to `feedback` the captured values of each vertex of each
/// primitive.
pub(crate) fn draw(
    call: &Call<'_>,
    targets: Option<&mut Targets<'_>>,
    mut feedback: Option<&mut Vec<u32>>,
) -> Outcome {
    let program = call.program;
    let mut outcome = Outcome::default();
    let count = call.vertices.len();
    if count == 0 || call.instances == 0 {
        return outcome;
    }
    let stride = stride(program);
    let capture: usize = match feedback {
        Some(_) => program.captured.iter().map(|c| c.registers.len()).sum(),
        None => 0,
    };
    let whole: usize = program.captured.iter().map(|c| c.registers.len()).sum();
    let [_, _, vw, vh] = call.state.viewport.map(|v| v.max(1) as f32);
    let mut targets = targets;
    let area = targets
        .as_ref()
        .map_or([0; 4], |t| raster::draw_area(call.state, t.width, t.height));
    let mut assembly = Assembly {
        call,
        queue: Queue::new(program.smooth, program.sources.len() - program.smooth),
        area,
        pixel: [2.0 / vw, 2.0 / vh],
        work: 0,
    };
    let job = Job {
        program,
        uniforms: call.uniforms[1],
        units: call.units,
        state: call.state,
        threads: call.threads,
        meter: call.meter,
    };
    let visible = targets.is_some() && program.vertex.special.position.is_some();
    let group = u32::try_from((MAX_BATCH / count).max(1)).unwrap_or(1);
    let mut first = 0;
    let mut shaded = Vec::new();
    let mut captured = Vec::new();
    while first < call.instances {
        let last = first.saturating_add(group).min(call.instances);
        let total = count * (last - first) as usize;
        shaded.clear();
        shaded.resize(total * stride, 0.0);
        captured.clear();
        captured.resize(total * whole, 0);
        if !shade(call, first..last, &mut shaded, &mut captured) {
            outcome.exhausted = true;
            return outcome;
        }
        for instance in 0..(last - first) as usize {
            let vertices = &shaded[instance * count * stride..][..count * stride];
            let values = &captured[instance * count * whole..][..count * whole];
            let vertex = |i: u32| &vertices[i as usize * stride..][..stride];
            let mut failed = false;
            primitives(call.mode, call.order, &mut |p| {
                if failed {
                    return;
                }
                assembly.work += SEEN;
                if assembly.work >= 10_000 && !assembly.settle() {
                    failed = true;
                    return;
                }
                if capture > 0
                    && let Some(feedback) = &mut feedback
                {
                    for i in p {
                        feedback.extend_from_slice(&values[*i as usize * whole..][..whole]);
                    }
                }
                let Some(targets) = targets.as_deref_mut().filter(|_| visible) else {
                    return;
                };
                match *p {
                    [a] => assembly.point(vertex(a)),
                    [a, b] => assembly.line(vertex(a), vertex(b)),
                    [a, b, c] => assembly.triangle([vertex(a), vertex(b), vertex(c)]),
                    _ => {}
                }
                if assembly.queue.len() >= MAX_QUEUE {
                    let drawn = raster::draw(&assembly.queue, targets, &job);
                    assembly.queue.clear();
                    outcome.passed |= drawn.passed;
                    failed |= drawn.exhausted;
                }
            });
            if failed || !assembly.settle() {
                outcome.exhausted = true;
                return outcome;
            }
        }
        first = last;
    }
    if let Some(targets) = targets.filter(|_| visible) {
        let drawn = raster::draw(&assembly.queue, targets, &job);
        outcome.passed |= drawn.passed;
        outcome.exhausted |= drawn.exhausted;
    }
    outcome
}
