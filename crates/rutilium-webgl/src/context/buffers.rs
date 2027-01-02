//! Buffers, vertex arrays, transform feedback and queries.

use super::{Context, Object, Range, UNIFORM_BINDINGS};
use crate::draw::type_size;
use crate::gl;
use crate::program::MAX_ATTRIBUTES;

impl Context {
    /// Number of the buffer bound to `target`.
    fn binding(&mut self, target: u32) -> Option<&mut u32> {
        let new = self.options.version_2;
        Some(match target {
            gl::ARRAY_BUFFER => &mut self.array_buffer,
            gl::ELEMENT_ARRAY_BUFFER => &mut self.arrays.get_mut(&self.vertex_array)?.elements,
            gl::UNIFORM_BUFFER if new => &mut self.others[0],
            gl::COPY_READ_BUFFER if new => &mut self.others[1],
            gl::COPY_WRITE_BUFFER if new => &mut self.others[2],
            gl::PIXEL_PACK_BUFFER if new => &mut self.others[3],
            gl::PIXEL_UNPACK_BUFFER if new => &mut self.others[4],
            gl::TRANSFORM_FEEDBACK_BUFFER if new => &mut self.others[5],
            _ => return None,
        })
    }

    /// `bindBuffer`.
    pub fn bind_buffer(&mut self, target: u32, id: u32) {
        if self.binding(target).is_none() {
            return self.fail(gl::INVALID_ENUM);
        }
        if id != 0 {
            let Some(buffer) = self.buffers.get_mut(&id).filter(|b| !b.deleted) else {
                return self.fail(gl::INVALID_OPERATION);
            };
            // A buffer of indices never serves for something else.
            let indices = match target {
                gl::ELEMENT_ARRAY_BUFFER => Some(true),
                gl::COPY_READ_BUFFER | gl::COPY_WRITE_BUFFER => None,
                _ => Some(false),
            };
            if let Some(indices) = indices {
                if buffer.indices.is_some_and(|i| i != indices) {
                    return self.fail(gl::INVALID_OPERATION);
                }
                buffer.indices = Some(indices);
            }
        }
        if let Some(bound) = self.binding(target) {
            *bound = id;
        }
    }

    /// Buffer bound to `target`, or an error.
    fn bound_buffer(&mut self, target: u32) -> Option<u32> {
        let Some(id) = self.binding(target).map(|b| *b) else {
            self.fail(gl::INVALID_ENUM);
            return None;
        };
        if id == 0 || !self.buffers.contains_key(&id) {
            self.fail(gl::INVALID_OPERATION);
            return None;
        }
        Some(id)
    }

    /// `bufferData`: `size` bytes, at zero after those of `data`.
    pub fn buffer_data(&mut self, target: u32, size: usize, data: &[u8], usage: u32) {
        if !(gl::STREAM_DRAW..=gl::DYNAMIC_COPY).contains(&usage) || (usage & 3) == 3 {
            return self.fail(gl::INVALID_ENUM);
        }
        let Some(id) = self.bound_buffer(target) else {
            return;
        };
        let old = self.buffers.get(&id).map_or(0, |b| b.data.len() as u64);
        if !self.reserve(size as u64, old) {
            return;
        }
        if let Some(buffer) = self.buffers.get_mut(&id) {
            buffer.data.clear();
            buffer.data.extend_from_slice(&data[..data.len().min(size)]);
            buffer.data.resize(size, 0);
            buffer.data.shrink_to_fit();
            buffer.usage = usage;
        }
    }

    /// `bufferSubData`.
    pub fn buffer_sub_data(&mut self, target: u32, offset: usize, data: &[u8]) {
        let Some(id) = self.bound_buffer(target) else {
            return;
        };
        let place = self
            .buffers
            .get_mut(&id)
            .and_then(|b| b.data.get_mut(offset..offset.checked_add(data.len())?));
        match place {
            Some(place) => place.copy_from_slice(data),
            None => self.fail(gl::INVALID_VALUE),
        }
    }

    /// `getBufferSubData`.
    pub fn get_buffer_sub_data(&mut self, target: u32, offset: usize, out: &mut [u8]) {
        let Some(id) = self.bound_buffer(target) else {
            return;
        };
        let from = self
            .buffers
            .get(&id)
            .and_then(|b| b.data.get(offset..offset.checked_add(out.len())?));
        match from {
            Some(from) => out.copy_from_slice(from),
            None => self.fail(gl::INVALID_VALUE),
        }
    }

    /// `copyBufferSubData`.
    pub fn copy_buffer(&mut self, from: u32, to: u32, source: usize, target: usize, size: usize) {
        let (Some(from), Some(to)) = (self.bound_buffer(from), self.bound_buffer(to)) else {
            return;
        };
        let kind = |id| {
            self.buffers
                .get(&id)
                .and_then(|b: &super::Buffer| b.indices)
        };
        if let (Some(a), Some(b)) = (kind(from), kind(to))
            && a != b
        {
            return self.fail(gl::INVALID_OPERATION);
        }
        let ends = source.checked_add(size).zip(target.checked_add(size));
        let Some((source_end, target_end)) = ends else {
            return self.fail(gl::INVALID_VALUE);
        };
        let overlap = from == to && source < target_end && target < source_end;
        let copied = self
            .buffers
            .get(&from)
            .and_then(|b| b.data.get(source..source_end))
            .filter(|_| !overlap)
            .map(<[u8]>::to_vec);
        let place = self
            .buffers
            .get_mut(&to)
            .and_then(|b| b.data.get_mut(target..target_end));
        match (copied, place) {
            (Some(copied), Some(place)) => place.copy_from_slice(&copied),
            _ => self.fail(gl::INVALID_VALUE),
        }
    }

    /// `bindBufferBase` and `bindBufferRange`.
    pub fn bind_buffer_range(
        &mut self,
        target: u32,
        index: u32,
        id: u32,
        range: Option<(u32, u32)>,
    ) {
        let index = index as usize;
        let (count, step) = match target {
            gl::UNIFORM_BUFFER => (UNIFORM_BINDINGS, 256),
            gl::TRANSFORM_FEEDBACK_BUFFER => (super::FEEDBACK_BINDINGS, 4),
            _ => return self.fail(gl::INVALID_ENUM),
        };
        if index >= count || range.is_some_and(|(o, s)| o % step != 0 || s == 0) {
            return self.fail(gl::INVALID_VALUE);
        }
        if target == gl::TRANSFORM_FEEDBACK_BUFFER
            && self
                .feedbacks
                .get(&self.feedback)
                .is_some_and(|f| f.active.is_some())
        {
            return self.fail(gl::INVALID_OPERATION);
        }
        self.bind_buffer(target, id);
        if self.binding(target).is_none_or(|b| *b != id) {
            return;
        }
        let range = Range {
            buffer: id,
            offset: range.map_or(0, |r| r.0),
            size: range.map(|r| r.1),
        };
        if target == gl::UNIFORM_BUFFER {
            self.uniform_ranges[index] = range;
        } else if let Some(feedback) = self.feedbacks.get_mut(&self.feedback) {
            feedback.ranges[index] = range;
        }
    }

    // ---- Vertex arrays -----------------------------------------------------

    /// `bindVertexArray`.
    pub fn bind_vertex_array(&mut self, id: u32) {
        if self.arrays.contains_key(&id) {
            self.vertex_array = id;
        } else {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    fn pointer(&mut self, index: u32) -> Option<&mut super::Pointer> {
        if index as usize >= MAX_ATTRIBUTES {
            self.fail(gl::INVALID_VALUE);
            return None;
        }
        let array = self.arrays.get_mut(&self.vertex_array)?;
        array.pointers.get_mut(index as usize)
    }

    /// `enableVertexAttribArray` and `disableVertexAttribArray`.
    pub fn enable_attribute(&mut self, index: u32, on: bool) {
        if let Some(pointer) = self.pointer(index) {
            pointer.enabled = on;
        }
    }

    /// `vertexAttribDivisor`.
    pub fn attribute_divisor(&mut self, index: u32, divisor: u32) {
        if let Some(pointer) = self.pointer(index) {
            pointer.divisor = divisor;
        }
    }

    /// `vertexAttribPointer`, or `vertexAttribIPointer` with `integer`.
    #[expect(clippy::too_many_arguments, reason = "those of the function")]
    pub fn attribute_pointer(
        &mut self,
        index: u32,
        size: u32,
        ty: u32,
        normalized: bool,
        integer: bool,
        stride: i32,
        offset: i64,
    ) {
        let new = self.options.version_2;
        let packed = matches!(ty, gl::INT_2_10_10_10_REV | gl::UNSIGNED_INT_2_10_10_10_REV);
        let known = match ty {
            gl::BYTE | gl::UNSIGNED_BYTE | gl::SHORT | gl::UNSIGNED_SHORT => true,
            gl::INT | gl::UNSIGNED_INT => new,
            gl::FLOAT => !integer,
            gl::HALF_FLOAT => new && !integer,
            _ => packed && new && !integer,
        };
        if !known {
            return self.fail(gl::INVALID_ENUM);
        }
        let (Ok(stride), Ok(offset)) = (u32::try_from(stride), u32::try_from(offset)) else {
            return self.fail(gl::INVALID_VALUE);
        };
        if !(1..=4).contains(&size) || stride > 255 {
            return self.fail(gl::INVALID_VALUE);
        }
        let buffer = self.array_buffer;
        let step = u32::try_from(type_size(ty)).unwrap_or(4);
        if !stride.is_multiple_of(step)
            || !offset.is_multiple_of(step)
            || (packed && size != 4)
            || (buffer == 0 && offset != 0)
        {
            return self.fail(gl::INVALID_OPERATION);
        }
        if let Some(pointer) = self.pointer(index) {
            *pointer = super::Pointer {
                buffer,
                size,
                ty,
                normalized,
                integer,
                stride,
                offset,
                ..*pointer
            };
        }
    }

    /// `vertexAttrib4f` and the like: the value, as bits.
    pub fn attribute_constant(&mut self, index: u32, value: [u32; 4], float: bool) {
        match self.constants.get_mut(index as usize) {
            Some(constant) => *constant = (value, float),
            None => self.fail(gl::INVALID_VALUE),
        }
    }

    // ---- Transform feedback ------------------------------------------------

    /// `bindTransformFeedback`.
    pub fn bind_feedback(&mut self, id: u32) {
        let busy = self
            .feedbacks
            .get(&self.feedback)
            .is_some_and(|f| f.active.is_some() && !f.paused);
        if busy || !self.feedbacks.contains_key(&id) {
            self.fail(gl::INVALID_OPERATION);
        } else {
            self.feedback = id;
        }
    }

    /// `beginTransformFeedback`.
    pub fn begin_feedback(&mut self, mode: u32) {
        if !matches!(mode, gl::POINTS | gl::LINES | gl::TRIANGLES) {
            return self.fail(gl::INVALID_ENUM);
        }
        let program = self.program;
        let needed = self
            .programs
            .get(&program)
            .and_then(|p| p.linked.as_ref())
            .map_or(0, |p| {
                if p.separate {
                    p.captured.len()
                } else {
                    p.captured.len().min(1)
                }
            });
        let feedback = self.feedbacks.entry(self.feedback).or_default();
        let ready = needed > 0 && feedback.ranges[..needed].iter().all(|r| r.buffer != 0);
        if !ready || feedback.active.is_some() {
            return self.fail(gl::INVALID_OPERATION);
        }
        feedback.active = Some(mode);
        feedback.paused = false;
        feedback.program = program;
        feedback.written = [0; super::FEEDBACK_BINDINGS];
    }

    /// `endTransformFeedback`.
    pub fn end_feedback(&mut self) {
        let feedback = self.feedbacks.entry(self.feedback).or_default();
        if feedback.active.take().is_none() {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    /// `pauseTransformFeedback` and `resumeTransformFeedback`.
    pub fn pause_feedback(&mut self, pause: bool) {
        let program = self.program;
        let feedback = self.feedbacks.entry(self.feedback).or_default();
        let allowed = feedback.active.is_some()
            && feedback.paused != pause
            && (pause || feedback.program == program);
        if allowed {
            feedback.paused = pause;
        } else {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    // ---- Queries -----------------------------------------------------------

    fn query_rank(target: u32) -> Option<usize> {
        match target {
            gl::ANY_SAMPLES_PASSED | gl::ANY_SAMPLES_PASSED_CONSERVATIVE => Some(0),
            gl::TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN => Some(1),
            _ => None,
        }
    }

    /// `beginQuery`.
    pub fn begin_query(&mut self, target: u32, id: u32) {
        let Some(rank) = Self::query_rank(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        if self.running[rank] != 0 {
            return self.fail(gl::INVALID_OPERATION);
        }
        match self.queries.get_mut(&id) {
            Some(query) if matches!(query.target, 0) || query.target == target => {
                query.target = target;
                query.result = 0;
                self.running[rank] = id;
            }
            _ => self.fail(gl::INVALID_OPERATION),
        }
    }

    /// `endQuery`.
    pub fn end_query(&mut self, target: u32) {
        match Self::query_rank(target) {
            Some(rank) if self.running[rank] != 0 => self.running[rank] = 0,
            Some(_) => self.fail(gl::INVALID_OPERATION),
            None => self.fail(gl::INVALID_ENUM),
        }
    }

    /// `getQuery`: the query in progress.
    pub fn current_query(&mut self, target: u32) -> u32 {
        match Self::query_rank(target) {
            Some(rank) => self.running[rank],
            None => {
                self.fail(gl::INVALID_ENUM);
                0
            }
        }
    }

    /// Result of a query, 0 while it is in progress. `getQueryParameter`.
    #[must_use]
    pub fn query_result(&self, id: u32) -> Option<u32> {
        if !self.is(Object::Query, id) || self.running.contains(&id) {
            return None;
        }
        self.queries.get(&id).map(|q| q.result)
    }
}
