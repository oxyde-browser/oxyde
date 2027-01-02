//! Drawing calls.

use std::collections::HashMap;

use super::{BUDGET, Context, Range, UNITS};
use crate::draw::{self, Call, RESTART, Source, type_size};
use crate::format::{Format, Kind};
use crate::gl;
use crate::glsl::types::{Base, Dim, Sampler};
use crate::program::{MAX_ATTRIBUTES, Program};
use crate::raster::{Blend, Outcome, State, StencilFace};
use crate::texture::{Sampling, Texture, Unit};
use crate::vm::Meter;

/// Vertices given at once to the pipeline, when primitives can be split.
/// A multiple of the vertices of each primitive.
const PART: usize = 49_152;
/// Most vertices of a strip.
const MAX_STRIP: usize = 1 << 20;
/// Most indices of a draw: they are copied.
const MAX_INDICES: usize = 1 << 25;

/// Vertices of a draw.
#[derive(Clone, Copy, Debug)]
pub enum Vertices {
    /// `drawArrays`: first one and number.
    Arrays(i32, i32),
    /// `drawElements`: number, type and first byte.
    Elements(i32, u32, i64),
}

/// A list of vertices, each one once, and the order they are used in.
struct Part {
    order: Vec<u32>,
    vertices: Vec<u32>,
}

impl Part {
    fn new(indices: &[u32]) -> Self {
        let largest = indices.iter().filter(|i| **i != RESTART).max();
        let mut vertices = Vec::new();
        let mut order = Vec::with_capacity(indices.len());
        let largest = largest.map_or(0, |l| *l as usize);
        let next = |vertices: &mut Vec<u32>, index: u32| {
            vertices.push(index);
            u32::try_from(vertices.len() - 1).unwrap_or(0)
        };
        if largest < indices.len() * 4 + 4096 {
            let mut known = vec![RESTART; largest + 1];
            for index in indices {
                if *index == RESTART {
                    order.push(RESTART);
                    continue;
                }
                let place = &mut known[*index as usize];
                if *place == RESTART {
                    *place = next(&mut vertices, *index);
                }
                order.push(*place);
            }
        } else {
            let mut known = HashMap::new();
            for index in indices {
                order.push(match *index {
                    RESTART => RESTART,
                    index => *known
                        .entry(index)
                        .or_insert_with(|| next(&mut vertices, index)),
                });
            }
        }
        Self { order, vertices }
    }
}

/// Vertices of a draw, in order.
enum List<'a> {
    Range(std::ops::Range<u32>),
    Indices(&'a [u32]),
}

impl List<'_> {
    /// The parts of `size` vertices, each built when it is asked for.
    fn parts(&self, size: usize) -> impl Iterator<Item = Part> {
        let count = match self {
            Self::Range(range) => range.len(),
            Self::Indices(list) => list.len(),
        };
        (0..count).step_by(size).map(move |at| match self {
            Self::Range(range) => {
                let vertices: Vec<u32> = range.clone().skip(at).take(size).collect();
                Part {
                    order: (0..).take(vertices.len()).collect(),
                    vertices,
                }
            }
            Self::Indices(list) => Part::new(&list[at..count.min(at + size)]),
        })
    }
}

/// Number of primitives in strips of these lengths.
fn primitives(mode: u32, count: usize) -> usize {
    match mode {
        gl::POINTS => count,
        gl::LINES => count / 2,
        gl::LINE_STRIP => count.saturating_sub(1),
        gl::LINE_LOOP => {
            if count < 2 {
                0
            } else {
                count
            }
        }
        gl::TRIANGLES => count / 3,
        _ => count.saturating_sub(2),
    }
}

fn sampler_target(sampler: Sampler) -> usize {
    match sampler.dim {
        Dim::D2 => 0,
        Dim::Cube => 1,
        Dim::D3 => 2,
        Dim::Array => 3,
    }
}

fn integer(format: &Format) -> Option<Base> {
    match format.kind {
        Kind::Int => Some(Base::Int),
        Kind::Uint => Some(Base::Uint),
        _ => None,
    }
}

impl Context {
    /// Settings that the rasterizer needs.
    pub(super) fn raster_state(&self, samples: u32) -> State {
        let on = |name: u32| self.enabled.contains(&name);
        let coverage = if on(gl::SAMPLE_COVERAGE) && samples == 4 {
            let (value, invert) = self.sample_coverage;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "between 0 and 4"
            )]
            let kept = (value * 4.0).round() as u8;
            let mask = (1u8 << kept) - 1;
            if invert { !mask & 15 } else { mask }
        } else {
            15
        };
        State {
            viewport: self.viewport,
            depth_range: self.depth_range,
            scissor: on(gl::SCISSOR_TEST).then_some(self.scissor),
            depth_test: on(gl::DEPTH_TEST).then_some(self.depth_test),
            depth_mask: self.depth_mask,
            stencil: on(gl::STENCIL_TEST).then_some(self.faces),
            blend: on(gl::BLEND).then_some(self.blend),
            color_mask: self.color_mask,
            cull: [gl::FRONT, gl::BACK].map(|side| {
                on(gl::CULL_FACE) && (self.cull == side || self.cull == gl::FRONT_AND_BACK)
            }),
            clockwise: self.clockwise,
            polygon_offset: on(gl::POLYGON_OFFSET_FILL).then_some(self.polygon_offset),
            alpha_to_coverage: on(gl::SAMPLE_ALPHA_TO_COVERAGE) && samples == 4,
            coverage,
        }
    }

    /// `drawArraysInstanced` and `drawElementsInstanced`.
    pub fn draw(&mut self, mode: u32, vertices: Vertices, instances: i32) {
        if self.lost {
            return;
        }
        if let Err(error) = self.try_draw(mode, vertices, instances) {
            self.fail(error);
        }
    }

    /// Indices of a draw, or an error.
    fn indices(&self, count: usize, ty: u32, offset: i64) -> Result<Vec<u32>, u32> {
        let new = self.options.version_2;
        let wide = new || self.has("OES_element_index_uint");
        if !matches!(ty, gl::UNSIGNED_BYTE | gl::UNSIGNED_SHORT)
            && !(ty == gl::UNSIGNED_INT && wide)
        {
            return Err(gl::INVALID_ENUM);
        }
        if count > MAX_INDICES {
            return Err(gl::OUT_OF_MEMORY);
        }
        let size = type_size(ty);
        let offset = usize::try_from(offset).map_err(|_| gl::INVALID_VALUE)?;
        if !offset.is_multiple_of(size) {
            return Err(gl::INVALID_OPERATION);
        }
        let elements = self
            .arrays
            .get(&self.vertex_array)
            .map_or(0, |a| a.elements);
        let buffer = self.buffers.get(&elements).ok_or(gl::INVALID_OPERATION)?;
        let bytes = count
            .checked_mul(size)
            .and_then(|length| offset.checked_add(length))
            .and_then(|end| buffer.data.get(offset..end))
            .ok_or(gl::INVALID_OPERATION)?;
        // In WebGL 2, the largest index starts another strip.
        let mark = |value: u32, most: u32| {
            if new && value == most { RESTART } else { value }
        };
        Ok(match size {
            1 => bytes.iter().map(|b| mark(u32::from(*b), 0xff)).collect(),
            2 => bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| mark(u32::from(u16::from_le_bytes(*b)), 0xffff))
                .collect(),
            _ => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b))
                .collect(),
        })
    }

    fn try_draw(&mut self, mode: u32, vertices: Vertices, instances: i32) -> Result<(), u32> {
        if mode > gl::TRIANGLE_FAN {
            return Err(gl::INVALID_ENUM);
        }
        let (first, count) = match vertices {
            Vertices::Arrays(first, count) => (first, count),
            Vertices::Elements(count, ..) => (0, count),
        };
        let natural = |n: i32| u32::try_from(n).map_err(|_| gl::INVALID_VALUE);
        let (first, count, instances) = (natural(first)?, natural(count)?, natural(instances)?);
        if first
            .checked_add(count)
            .is_none_or(|end| end > i32::MAX.cast_unsigned())
        {
            return Err(gl::INVALID_OPERATION);
        }
        let program_id = self.program;
        let linked = self
            .programs
            .get(&program_id)
            .and_then(|p| p.linked.as_ref())
            .ok_or(gl::INVALID_OPERATION)?;
        let capturing = self
            .feedbacks
            .get(&self.feedback)
            .filter(|f| f.active.is_some() && !f.paused)
            .map(|f| (f.active, f.program));
        if let Some((kind, program)) = capturing
            && (kind != Some(mode) || program != program_id)
        {
            return Err(gl::INVALID_OPERATION);
        }
        let indices = match vertices {
            Vertices::Elements(_, ty, offset) => Some(self.indices(count as usize, ty, offset)?),
            Vertices::Arrays(..) => None,
        };
        let largest = match &indices {
            Some(list) => list.iter().filter(|i| **i != RESTART).max().copied(),
            None => (count > 0).then(|| first + count - 1),
        };
        self.check_attributes(linked, largest, instances)?;
        self.check_samplers(linked)?;
        if !self.ready_to_draw() {
            return Ok(());
        }
        self.check_outputs()?;
        if count == 0 || instances == 0 {
            return Ok(());
        }
        let primitives = match &indices {
            Some(list) => list
                .split(|i| *i == RESTART)
                .map(|s| primitives(mode, s.len()))
                .sum(),
            None => primitives(mode, count as usize),
        };
        if capturing.is_some() {
            self.check_feedback(primitives.saturating_mul(instances as usize), mode)?;
        }
        if primitives == 0 {
            return Ok(());
        }

        let split = matches!(mode, gl::POINTS | gl::LINES | gl::TRIANGLES);
        if !split && count as usize > MAX_STRIP {
            return Err(gl::OUT_OF_MEMORY);
        }
        // Several instances are drawn one after the other, whole.
        let size = if split && instances == 1 {
            PART
        } else {
            MAX_STRIP
        };
        if split && instances > 1 && count as usize > MAX_STRIP {
            return Err(gl::OUT_OF_MEMORY);
        }
        // A restart would shift the primitives of the next part.
        let whole = |list: &Vec<u32>| list.contains(&RESTART) && list.len() <= MAX_STRIP;
        let size = if indices.as_ref().is_some_and(whole) {
            MAX_STRIP
        } else {
            size
        };
        let list = match &indices {
            Some(list) => List::Indices(list),
            None => List::Range(first..first + count),
        };
        self.run(mode, list, size, instances, capturing.is_some());
        Ok(())
    }

    fn check_attributes(
        &self,
        program: &Program,
        largest: Option<u32>,
        instances: u32,
    ) -> Result<(), u32> {
        let array = self
            .arrays
            .get(&self.vertex_array)
            .ok_or(gl::INVALID_OPERATION)?;
        // An enabled attribute always needs a buffer.
        if array.pointers.iter().any(|p| p.enabled && p.buffer == 0) {
            return Err(gl::INVALID_OPERATION);
        }
        for attribute in &program.attributes {
            let Some(location) = attribute.location else {
                continue;
            };
            let float = attribute.ty.base() == Some(Base::Float);
            for at in location..location + crate::program::columns(&attribute.ty) {
                let Some(pointer) = array.pointers.get(at as usize) else {
                    continue;
                };
                if !pointer.enabled {
                    if self.constants[at as usize].1 != float {
                        return Err(gl::INVALID_OPERATION);
                    }
                    continue;
                }
                if pointer.integer == float {
                    return Err(gl::INVALID_OPERATION);
                }
                let last = match pointer.divisor {
                    0 => largest,
                    divisor => instances.checked_sub(1).map(|i| i / divisor),
                };
                let Some(last) = last else { continue };
                let size = element_size(pointer.size, pointer.ty);
                let stride = if pointer.stride == 0 {
                    size
                } else {
                    pointer.stride as usize
                };
                let end = (last as usize)
                    .checked_mul(stride)
                    .and_then(|o| o.checked_add(pointer.offset as usize + size));
                let length = self
                    .buffers
                    .get(&pointer.buffer)
                    .map_or(0, |b| b.data.len());
                if end.is_none_or(|end| end > length) {
                    return Err(gl::INVALID_OPERATION);
                }
            }
        }
        for block in &program.blocks {
            let range = self.uniform_ranges[block.binding as usize % self.uniform_ranges.len()];
            let length = self.range_bytes(range).len();
            if length < block.size as usize {
                return Err(gl::INVALID_OPERATION);
            }
        }
        Ok(())
    }

    fn range_bytes(&self, range: Range) -> &[u8] {
        let Some(buffer) = self.buffers.get(&range.buffer) else {
            return &[];
        };
        let bytes = buffer.data.get(range.offset as usize..).unwrap_or(&[]);
        match range.size {
            Some(size) => bytes.get(..size as usize).unwrap_or(&[]),
            None => bytes,
        }
    }

    /// Two kinds of samplers never share a unit, and a texture is not read
    /// while it is drawn to.
    fn check_samplers(&self, program: &Program) -> Result<(), u32> {
        let mut kinds: [Option<Sampler>; UNITS] = [None; UNITS];
        let framebuffer = self.framebuffers.get(&self.draw_framebuffer);
        for (sampler, units) in program.samplers() {
            for unit in units {
                let unit = *unit as usize % UNITS;
                if kinds[unit].is_some_and(|k| k != sampler) {
                    return Err(gl::INVALID_OPERATION);
                }
                kinds[unit] = Some(sampler);
                let Some(framebuffer) = framebuffer else {
                    continue;
                };
                let id = self.units[unit][sampler_target(sampler)];
                let texture = self.textures.get(&id).and_then(|t| t.texture.as_ref());
                let Some(texture) = texture else { continue };
                let sampling = self.sampling(unit, texture);
                let last = if matches!(sampling.min, gl::NEAREST | gl::LINEAR) {
                    texture.base_level
                } else {
                    texture.max_level
                };
                let read = texture.base_level..=last;
                if framebuffer
                    .attachments()
                    .any(|a| a.texture && a.id == id && read.contains(&a.level))
                {
                    return Err(gl::INVALID_OPERATION);
                }
            }
        }
        Ok(())
    }

    fn sampling<'a>(&'a self, unit: usize, texture: &'a Texture) -> &'a Sampling {
        self.samplers
            .get(&self.unit_samplers[unit])
            .unwrap_or(&texture.sampling)
    }

    /// The kind of each color of the shader fits its image.
    fn check_outputs(&self) -> Result<(), u32> {
        let (Some(framebuffer), Some(program)) = (
            self.framebuffers.get(&self.draw_framebuffer),
            self.programs
                .get(&self.program)
                .and_then(|p| p.linked.as_ref()),
        ) else {
            return Ok(());
        };
        let targets = framebuffer.colors.iter().zip(framebuffer.draw_buffers);
        for ((a, buffer), output) in targets.zip(&program.outputs) {
            let image = a.and_then(|a| self.attached_image(&a));
            let (Some(image), Some(output)) = (image, output) else {
                continue;
            };
            let base = integer(image.format).unwrap_or(Base::Float);
            if buffer != gl::NONE && base != output.base {
                return Err(gl::INVALID_OPERATION);
            }
        }
        Ok(())
    }

    /// The captured values fit in the buffers.
    fn check_feedback(&self, primitives: usize, mode: u32) -> Result<(), u32> {
        let (Some(feedback), Some(program)) = (
            self.feedbacks.get(&self.feedback),
            self.programs
                .get(&self.program)
                .and_then(|p| p.linked.as_ref()),
        ) else {
            return Ok(());
        };
        let corners = [1, 2, 0, 0, 3][mode as usize % 5];
        let vertices = primitives.saturating_mul(corners);
        for (rank, words) in feedback_sizes(program).into_iter().enumerate() {
            let room = self.range_bytes(feedback.ranges[rank]).len();
            let used = feedback.written[rank];
            if vertices.saturating_mul(words * 4).saturating_add(used) > room {
                return Err(gl::INVALID_OPERATION);
            }
        }
        Ok(())
    }

    /// Runs the pipeline; everything is checked.
    /// Draws `list`, in parts of `size` vertices.
    fn run(&mut self, mode: u32, list: List<'_>, size: usize, instances: u32, capture: bool) {
        let mut taken = self.take_targets();
        let (mut color, mut depth) = self.take_back(&taken);
        let mut captured = Vec::new();
        let mut outcome = Outcome::default();
        if let Some(mut targets) = self.targets(&mut taken, color.as_mut(), depth.as_mut()) {
            let discard = self.enabled.contains(&gl::RASTERIZER_DISCARD);
            let mut state = self.raster_state(targets.samples);
            state.blend = state.blend.filter(Blend::changes);
            if state
                .stencil
                .is_some_and(|f| f.iter().all(StencilFace::idle))
            {
                state.stencil = None;
            }
            let program = self
                .programs
                .get(&self.program)
                .and_then(|p| p.linked.as_ref());
            if let Some(program) = program {
                let uniforms = self.uniforms(program);
                let units = self.texture_units(program);
                let attributes = self.sources();
                let meter = Meter::new(BUDGET);
                for part in list.parts(size) {
                    // Putting the part together takes time too.
                    if !meter.spend(part.order.len() as u64) {
                        outcome.exhausted = true;
                        break;
                    }
                    let call = Call {
                        program,
                        uniforms: [&uniforms[0], &uniforms[1]],
                        units: &units,
                        attributes: &attributes,
                        mode,
                        order: &part.order,
                        vertices: &part.vertices,
                        instances,
                        state: &state,
                        threads: self.threads,
                        meter: &meter,
                    };
                    let drawn = draw::draw(
                        &call,
                        (!discard).then_some(&mut targets),
                        capture.then_some(&mut captured),
                    );
                    outcome.passed |= drawn.passed;
                    if drawn.exhausted {
                        outcome.exhausted = true;
                        break;
                    }
                }
            }
        }
        self.return_back(color, depth);
        self.put_back(taken);
        if outcome.passed
            && let Some(query) = self.queries.get_mut(&self.running[0])
        {
            query.result = 1;
        }
        if outcome.exhausted {
            return self.lose();
        }
        if capture {
            self.store_captured(mode, &captured);
        }
    }

    fn store_captured(&mut self, mode: u32, words: &[u32]) {
        let (Some(feedback), Some(program)) = (
            self.feedbacks.get_mut(&self.feedback),
            self.programs
                .get(&self.program)
                .and_then(|p| p.linked.as_ref()),
        ) else {
            return;
        };
        let sizes = feedback_sizes(program);
        let whole: usize = sizes.iter().sum();
        if whole == 0 {
            return;
        }
        let vertices = words.len() / whole;
        let mut first = 0;
        for (rank, size) in sizes.into_iter().enumerate() {
            let range = feedback.ranges[rank];
            let start = range.offset as usize + feedback.written[rank];
            feedback.written[rank] += vertices * size * 4;
            if let Some(out) = self
                .buffers
                .get_mut(&range.buffer)
                .and_then(|b| b.data.get_mut(start..))
            {
                let values = words
                    .chunks_exact(whole)
                    .flat_map(|v| &v[first..first + size]);
                for (out, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    *out = word.to_le_bytes();
                }
            }
            first += size;
        }
        if let Some(query) = self.queries.get_mut(&self.running[1]) {
            let corners = [1, 2, 0, 0, 3][mode as usize % 5].max(1);
            let count = u32::try_from(vertices / corners).unwrap_or(u32::MAX);
            query.result = query.result.saturating_add(count);
        }
    }

    /// Uniforms of each shader, with the blocks read from their buffers.
    fn uniforms(&self, program: &Program) -> [Vec<u32>; 2] {
        let mut values = program.values.clone();
        for block in &program.blocks {
            let range = self.uniform_ranges[block.binding as usize % self.uniform_ranges.len()];
            let bytes = self.range_bytes(range);
            for (values, rank) in values.iter_mut().zip(block.ranks) {
                let Some(rank) = rank else { continue };
                let places = values.get_mut(rank as usize..).unwrap_or(&mut []);
                for ((value, offset), truth) in
                    places.iter_mut().zip(&*block.words).zip(&*block.truths)
                {
                    let at = *offset as usize;
                    let word = bytes
                        .get(at..at + 4)
                        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                    *value = if *truth && word != 0 { u32::MAX } else { word };
                }
            }
        }
        let [near, far] = self.depth_range;
        for (values, shader) in values.iter_mut().zip([&program.vertex, &program.fragment]) {
            let Some(rank) = shader.special.depth_range else {
                continue;
            };
            let places = values.get_mut(rank as usize..).unwrap_or(&mut []);
            for (place, value) in places.iter_mut().zip([near, far, far - near]) {
                *place = value.to_bits();
            }
        }
        values
    }

    /// The textures, by unit.
    fn texture_units(&self, program: &Program) -> Vec<Unit<'_>> {
        let mut units = vec![Unit::default(); UNITS];
        for (sampler, list) in program.samplers() {
            for unit in list {
                let unit = *unit as usize % UNITS;
                let id = self.units[unit][sampler_target(sampler)];
                let Some(texture) = self.textures.get(&id).and_then(|t| t.texture.as_ref()) else {
                    continue;
                };
                let sampling = self.sampling(unit, texture);
                let read = texture.unit(Some(sampling), !self.options.version_2);
                // A sampler of another kind of numbers reads nothing.
                let base = match read.kind {
                    Some(Kind::Int) => Base::Int,
                    Some(Kind::Uint) => Base::Uint,
                    _ => Base::Float,
                };
                if base == sampler.base {
                    units[unit] = read;
                }
            }
        }
        units
    }

    /// Where each attribute is read.
    fn sources(&self) -> Vec<Source<'_>> {
        let array = self.arrays.get(&self.vertex_array);
        (0..MAX_ATTRIBUTES)
            .map(|at| {
                let constant = Source::Constant(self.constants[at].0);
                let Some(pointer) = array.map(|a| a.pointers[at]).filter(|p| p.enabled) else {
                    return constant;
                };
                let Some(buffer) = self.buffers.get(&pointer.buffer) else {
                    return constant;
                };
                let size = element_size(pointer.size, pointer.ty);
                Source::Buffer {
                    bytes: &buffer.data,
                    offset: pointer.offset as usize,
                    stride: if pointer.stride == 0 {
                        size
                    } else {
                        pointer.stride as usize
                    },
                    size: pointer.size as usize,
                    ty: pointer.ty,
                    normalized: pointer.normalized,
                    integer: pointer.integer,
                    divisor: pointer.divisor,
                }
            })
            .collect()
    }
}

/// Bytes of the value of an attribute.
fn element_size(size: u32, ty: u32) -> usize {
    match ty {
        gl::INT_2_10_10_10_REV | gl::UNSIGNED_INT_2_10_10_10_REV => 4,
        _ => size as usize * type_size(ty),
    }
}

/// Words written to each buffer for a vertex.
fn feedback_sizes(program: &Program) -> Vec<usize> {
    let sizes = program.captured.iter().map(|c| c.registers.len());
    if program.separate {
        sizes.collect()
    } else {
        vec![sizes.sum()]
    }
}

impl Blend {
    /// Whether it does something else than write the new color.
    fn changes(&self) -> bool {
        self.equation != [gl::FUNC_ADD; 2]
            || self.source != [gl::ONE; 2]
            || self.destination != [gl::NONE; 2]
    }
}

impl StencilFace {
    /// Neither rejects nor writes anything.
    fn idle(&self) -> bool {
        self.test == gl::ALWAYS
            && (self.write_mask == 0 || [self.fail, self.depth_fail, self.pass] == [gl::KEEP; 3])
    }
}
