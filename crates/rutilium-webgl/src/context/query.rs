//! What the page asks about the state: `getParameter` and its kind.

use super::{COLORS, Context, FEEDBACK_BINDINGS, MAX_SIDE, Object, UNIFORM_BINDINGS, UNITS};
use crate::format::{Format, Kind};
use crate::gl;
use crate::program::{MAX_ATTRIBUTES, MAX_BLOCKS};

/// A value given to the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// `null`.
    Null,
    /// A boolean.
    Bool(bool),
    /// Any number.
    Number(f64),
    /// An array of booleans.
    Bools(Vec<bool>),
    /// An `Int32Array`.
    Ints(Vec<i32>),
    /// A `Uint32Array`.
    Uints(Vec<u32>),
    /// A `Float32Array`.
    Floats(Vec<f32>),
    /// A text.
    Text(&'static str),
    /// An object, or `null` for 0.
    Object(Object, u32),
}

fn number(value: u32) -> Parameter {
    Parameter::Number(f64::from(value))
}

impl Context {
    fn known(&mut self, found: Option<Parameter>) -> Parameter {
        found.unwrap_or_else(|| {
            self.fail(gl::INVALID_ENUM);
            Parameter::Null
        })
    }

    /// `getParameter`.
    pub fn parameter(&mut self, name: u32) -> Parameter {
        let found = self
            .common_parameter(name)
            .or_else(|| self.limit(name))
            .or_else(|| {
                self.options
                    .version_2
                    .then(|| self.new_parameter(name))
                    .flatten()
            });
        self.known(found)
    }

    fn common_parameter(&self, name: u32) -> Option<Parameter> {
        use Parameter::{Bool, Bools, Floats, Ints, Number, Text, Uints};
        let bound = |target| {
            let rank = super::textures::target_rank(target).unwrap_or(0);
            Parameter::Object(Object::Texture, self.units[self.unit][rank])
        };
        let object = Parameter::Object;
        let [front, back] = self.faces;
        let new = self.options.version_2;
        Some(match name {
            _ if self.is_capability(name) => Bool(self.enabled.contains(&name)),
            gl::VIEWPORT => Ints(self.viewport.to_vec()),
            gl::SCISSOR_BOX => Ints(self.scissor.to_vec()),
            gl::COLOR_CLEAR_VALUE => Floats(self.clear_color.to_vec()),
            gl::DEPTH_CLEAR_VALUE => Number(f64::from(self.clear_depth)),
            gl::STENCIL_CLEAR_VALUE => Number(f64::from(self.clear_stencil)),
            gl::COLOR_WRITEMASK => Bools(self.color_mask.to_vec()),
            gl::DEPTH_WRITEMASK => Bool(self.depth_mask),
            gl::DEPTH_FUNC => number(self.depth_test),
            gl::DEPTH_RANGE => Floats(self.depth_range.to_vec()),
            gl::CULL_FACE_MODE => number(self.cull),
            gl::FRONT_FACE => number(if self.clockwise { gl::CW } else { gl::CCW }),
            gl::BLEND_COLOR => Floats(self.blend.constant.to_vec()),
            gl::BLEND_EQUATION_RGB => number(self.blend.equation[0]),
            gl::BLEND_EQUATION_ALPHA => number(self.blend.equation[1]),
            gl::BLEND_SRC_RGB => number(self.blend.source[0]),
            gl::BLEND_SRC_ALPHA => number(self.blend.source[1]),
            gl::BLEND_DST_RGB => number(self.blend.destination[0]),
            gl::BLEND_DST_ALPHA => number(self.blend.destination[1]),
            gl::STENCIL_FUNC => number(front.test),
            gl::STENCIL_REF => Number(f64::from(front.reference)),
            gl::STENCIL_VALUE_MASK => number(front.read_mask),
            gl::STENCIL_WRITEMASK => number(front.write_mask),
            gl::STENCIL_FAIL => number(front.fail),
            gl::STENCIL_PASS_DEPTH_FAIL => number(front.depth_fail),
            gl::STENCIL_PASS_DEPTH_PASS => number(front.pass),
            gl::STENCIL_BACK_FUNC => number(back.test),
            gl::STENCIL_BACK_REF => Number(f64::from(back.reference)),
            gl::STENCIL_BACK_VALUE_MASK => number(back.read_mask),
            gl::STENCIL_BACK_WRITEMASK => number(back.write_mask),
            gl::STENCIL_BACK_FAIL => number(back.fail),
            gl::STENCIL_BACK_PASS_DEPTH_FAIL => number(back.depth_fail),
            gl::STENCIL_BACK_PASS_DEPTH_PASS => number(back.pass),
            gl::POLYGON_OFFSET_FACTOR => Number(f64::from(self.polygon_offset.0)),
            gl::POLYGON_OFFSET_UNITS => Number(f64::from(self.polygon_offset.1)),
            gl::SAMPLE_COVERAGE_VALUE => Number(f64::from(self.sample_coverage.0)),
            gl::SAMPLE_COVERAGE_INVERT => Bool(self.sample_coverage.1),
            gl::LINE_WIDTH => Number(f64::from(self.line_width)),
            gl::GENERATE_MIPMAP_HINT => number(self.hints[0]),
            gl::FRAGMENT_SHADER_DERIVATIVE_HINT if new || self.has("OES_standard_derivatives") => {
                number(self.hints[1])
            }
            gl::UNPACK_ALIGNMENT => number(self.unpack.alignment),
            gl::PACK_ALIGNMENT => number(self.pack.alignment),
            gl::UNPACK_FLIP_Y_WEBGL => Bool(self.unpack.flip),
            gl::UNPACK_PREMULTIPLY_ALPHA_WEBGL => Bool(self.unpack.premultiply),
            gl::UNPACK_COLORSPACE_CONVERSION_WEBGL => number(self.colorspace),
            gl::ACTIVE_TEXTURE => Number(f64::from(gl::TEXTURE0) + self.unit as f64),
            gl::TEXTURE_BINDING_2D => bound(gl::TEXTURE_2D),
            gl::TEXTURE_BINDING_CUBE_MAP => bound(gl::TEXTURE_CUBE_MAP),
            gl::ARRAY_BUFFER_BINDING => object(Object::Buffer, self.array_buffer),
            gl::ELEMENT_ARRAY_BUFFER_BINDING => {
                let array = self.arrays.get(&self.vertex_array);
                object(Object::Buffer, array.map_or(0, |a| a.elements))
            }
            gl::CURRENT_PROGRAM => object(Object::Program, self.program),
            gl::FRAMEBUFFER_BINDING => object(Object::Framebuffer, self.draw_framebuffer),
            gl::RENDERBUFFER_BINDING => object(Object::Renderbuffer, self.renderbuffer),
            gl::VERTEX_ARRAY_BINDING if new || self.has("OES_vertex_array_object") => {
                object(Object::VertexArray, self.vertex_array)
            }
            gl::IMPLEMENTATION_COLOR_READ_FORMAT => number(self.read_format().0),
            gl::IMPLEMENTATION_COLOR_READ_TYPE => number(self.read_format().1),
            gl::COMPRESSED_TEXTURE_FORMATS => Uints(Vec::new()),
            gl::VENDOR => Text("WebKit"),
            gl::RENDERER => Text("WebKit WebGL"),
            gl::UNMASKED_VENDOR if self.has("WEBGL_debug_renderer_info") => Text("Rutilium"),
            gl::UNMASKED_RENDERER if self.has("WEBGL_debug_renderer_info") => {
                Text("Rutilium software renderer")
            }
            gl::VERSION => Text(if new {
                "WebGL 2.0 (OpenGL ES 3.0 Rutilium)"
            } else {
                "WebGL 1.0 (OpenGL ES 2.0 Rutilium)"
            }),
            gl::SHADING_LANGUAGE_VERSION => Text(if new {
                "WebGL GLSL ES 3.00 (OpenGL ES GLSL ES 3.0 Rutilium)"
            } else {
                "WebGL GLSL ES 1.0 (OpenGL ES GLSL ES 1.0 Rutilium)"
            }),
            gl::RED_BITS | gl::GREEN_BITS | gl::BLUE_BITS | gl::ALPHA_BITS => {
                let rank = (name - gl::RED_BITS) as usize;
                let image = match self.framebuffers.get(&self.draw_framebuffer) {
                    Some(f) => f.colors[0].and_then(|a| self.attached_image(&a)),
                    None => Some(&self.color),
                };
                number(image.map_or(0, |i| u32::from(i.format.bits[rank])))
            }
            gl::DEPTH_BITS | gl::STENCIL_BITS => {
                let stencil = name == gl::STENCIL_BITS;
                let image = match self.framebuffers.get(&self.draw_framebuffer) {
                    Some(f) if stencil => f.stencil.and_then(|a| self.attached_image(&a)),
                    Some(f) => f.depth.and_then(|a| self.attached_image(&a)),
                    None => self.depth.as_ref(),
                };
                let bits = image.map_or([0; 2], |i| depth_bits(i.format));
                number(bits[usize::from(stencil)])
            }
            gl::SAMPLES | gl::SAMPLE_BUFFERS => {
                let samples = match self.framebuffers.get(&self.draw_framebuffer) {
                    Some(f) => f
                        .attachments()
                        .next()
                        .and_then(|a| self.attached_image(a))
                        .map_or(1, |i| i.samples),
                    None => self.color.samples,
                };
                let several = samples > 1;
                number(match name {
                    gl::SAMPLES if several => samples,
                    _ => u32::from(several),
                })
            }
            _ => return None,
        })
    }

    /// Limits of this implementation.
    fn limit(&self, name: u32) -> Option<Parameter> {
        let count = |n: usize| number(u32::try_from(n).unwrap_or(u32::MAX));
        let new = self.options.version_2;
        Some(match name {
            gl::MAX_TEXTURE_SIZE | gl::MAX_CUBE_MAP_TEXTURE_SIZE | gl::MAX_RENDERBUFFER_SIZE => {
                number(MAX_SIDE)
            }
            gl::MAX_VIEWPORT_DIMS => Parameter::Ints(vec![MAX_SIDE.cast_signed(); 2]),
            gl::MAX_VERTEX_ATTRIBS => count(MAX_ATTRIBUTES),
            gl::MAX_TEXTURE_IMAGE_UNITS | gl::MAX_VERTEX_TEXTURE_IMAGE_UNITS => number(16),
            gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS => count(UNITS),
            gl::MAX_VERTEX_UNIFORM_VECTORS | gl::MAX_FRAGMENT_UNIFORM_VECTORS => number(1024),
            gl::MAX_VARYING_VECTORS => number(30),
            gl::ALIASED_LINE_WIDTH_RANGE => Parameter::Floats(vec![1.0, 1.0]),
            gl::ALIASED_POINT_SIZE_RANGE => Parameter::Floats(vec![1.0, 1024.0]),
            gl::SUBPIXEL_BITS => number(8),
            gl::MAX_DRAW_BUFFERS | gl::MAX_COLOR_ATTACHMENTS
                if new || self.has("WEBGL_draw_buffers") =>
            {
                count(COLORS)
            }
            _ if !new => return None,
            gl::MAX_3D_TEXTURE_SIZE | gl::MAX_ARRAY_TEXTURE_LAYERS => number(2048),
            gl::MAX_SAMPLES => number(4),
            gl::MAX_VERTEX_UNIFORM_BLOCKS | gl::MAX_FRAGMENT_UNIFORM_BLOCKS => number(12),
            gl::MAX_COMBINED_UNIFORM_BLOCKS => count(MAX_BLOCKS),
            gl::MAX_UNIFORM_BUFFER_BINDINGS => count(UNIFORM_BINDINGS),
            gl::MAX_UNIFORM_BLOCK_SIZE => number(65_536),
            gl::UNIFORM_BUFFER_OFFSET_ALIGNMENT => number(256),
            gl::MAX_VERTEX_UNIFORM_COMPONENTS | gl::MAX_FRAGMENT_UNIFORM_COMPONENTS => number(4096),
            gl::MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS
            | gl::MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS => number(4096 + 12 * 16_384),
            gl::MAX_VARYING_COMPONENTS
            | gl::MAX_VERTEX_OUTPUT_COMPONENTS
            | gl::MAX_FRAGMENT_INPUT_COMPONENTS => number(120),
            gl::MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS => number(120),
            gl::MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS => count(FEEDBACK_BINDINGS),
            gl::MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS => number(4),
            gl::MAX_ELEMENTS_VERTICES | gl::MAX_ELEMENTS_INDICES => number(1 << 20),
            gl::MAX_ELEMENT_INDEX => number(0xffff_fffe),
            gl::MAX_TEXTURE_LOD_BIAS => number(16),
            gl::MIN_PROGRAM_TEXEL_OFFSET => Parameter::Number(-8.0),
            gl::MAX_PROGRAM_TEXEL_OFFSET => number(7),
            gl::MAX_SERVER_WAIT_TIMEOUT | gl::MAX_CLIENT_WAIT_TIMEOUT_WEBGL => number(0),
            _ => return None,
        })
    }

    /// State that only WebGL 2 has.
    fn new_parameter(&self, name: u32) -> Option<Parameter> {
        let object = Parameter::Object;
        let units = &self.units[self.unit];
        let feedback = self.feedbacks.get(&self.feedback);
        Some(match name {
            gl::TEXTURE_BINDING_3D => object(Object::Texture, units[2]),
            gl::TEXTURE_BINDING_2D_ARRAY => object(Object::Texture, units[3]),
            gl::SAMPLER_BINDING => object(Object::Sampler, self.unit_samplers[self.unit]),
            gl::READ_FRAMEBUFFER_BINDING => object(Object::Framebuffer, self.read_framebuffer),
            gl::UNIFORM_BUFFER_BINDING => object(Object::Buffer, self.others[0]),
            gl::COPY_READ_BUFFER_BINDING => object(Object::Buffer, self.others[1]),
            gl::COPY_WRITE_BUFFER_BINDING => object(Object::Buffer, self.others[2]),
            gl::PIXEL_PACK_BUFFER_BINDING => object(Object::Buffer, self.others[3]),
            gl::PIXEL_UNPACK_BUFFER_BINDING => object(Object::Buffer, self.others[4]),
            gl::TRANSFORM_FEEDBACK_BUFFER_BINDING => object(Object::Buffer, self.others[5]),
            gl::TRANSFORM_FEEDBACK_BINDING => object(Object::TransformFeedback, self.feedback),
            gl::TRANSFORM_FEEDBACK_ACTIVE => {
                Parameter::Bool(feedback.is_some_and(|f| f.active.is_some()))
            }
            gl::TRANSFORM_FEEDBACK_PAUSED => Parameter::Bool(feedback.is_some_and(|f| f.paused)),
            gl::UNPACK_ROW_LENGTH => number(self.unpack.row_length),
            gl::UNPACK_IMAGE_HEIGHT => number(self.unpack.image_height),
            gl::UNPACK_SKIP_PIXELS => number(self.unpack.skip_pixels),
            gl::UNPACK_SKIP_ROWS => number(self.unpack.skip_rows),
            gl::UNPACK_SKIP_IMAGES => number(self.unpack.skip_images),
            gl::PACK_ROW_LENGTH => number(self.pack.row_length),
            gl::PACK_SKIP_PIXELS => number(self.pack.skip_pixels),
            gl::PACK_SKIP_ROWS => number(self.pack.skip_rows),
            gl::READ_BUFFER => number(
                self.framebuffers
                    .get(&self.read_framebuffer)
                    .map_or(self.back_read, |f| f.read_buffer),
            ),
            _ => {
                let rank = name.checked_sub(gl::DRAW_BUFFER0)? as usize;
                if rank >= COLORS {
                    return None;
                }
                number(match self.framebuffers.get(&self.draw_framebuffer) {
                    Some(f) => f.draw_buffers[rank],
                    None if rank == 0 => self.back,
                    None => gl::NONE,
                })
            }
        })
    }

    /// `getIndexedParameter`.
    pub fn indexed_parameter(&mut self, name: u32, index: u32) -> Parameter {
        let index = index as usize;
        let range = match name {
            gl::UNIFORM_BUFFER_BINDING | gl::UNIFORM_BUFFER_START | gl::UNIFORM_BUFFER_SIZE => {
                self.uniform_ranges.get(index)
            }
            gl::TRANSFORM_FEEDBACK_BUFFER_BINDING
            | gl::TRANSFORM_FEEDBACK_BUFFER_START
            | gl::TRANSFORM_FEEDBACK_BUFFER_SIZE => self
                .feedbacks
                .get(&self.feedback)
                .and_then(|f| f.ranges.get(index)),
            _ => {
                self.fail(gl::INVALID_ENUM);
                return Parameter::Null;
            }
        };
        let Some(range) = range.copied() else {
            self.fail(gl::INVALID_VALUE);
            return Parameter::Null;
        };
        match name {
            gl::UNIFORM_BUFFER_BINDING | gl::TRANSFORM_FEEDBACK_BUFFER_BINDING => {
                Parameter::Object(Object::Buffer, range.buffer)
            }
            gl::UNIFORM_BUFFER_START | gl::TRANSFORM_FEEDBACK_BUFFER_START => number(range.offset),
            _ => number(range.size.unwrap_or(0)),
        }
    }

    /// `getBufferParameter`.
    pub fn buffer_parameter(&mut self, target: u32, name: u32) -> Parameter {
        let id = match target {
            gl::ARRAY_BUFFER => self.array_buffer,
            gl::ELEMENT_ARRAY_BUFFER => self
                .arrays
                .get(&self.vertex_array)
                .map_or(0, |a| a.elements),
            _ => {
                let rank = [
                    gl::UNIFORM_BUFFER,
                    gl::COPY_READ_BUFFER,
                    gl::COPY_WRITE_BUFFER,
                    gl::PIXEL_PACK_BUFFER,
                    gl::PIXEL_UNPACK_BUFFER,
                    gl::TRANSFORM_FEEDBACK_BUFFER,
                ]
                .iter()
                .position(|t| *t == target);
                match rank.filter(|_| self.options.version_2) {
                    Some(rank) => self.others[rank],
                    None => return self.known(None),
                }
            }
        };
        let Some(buffer) = self.buffers.get(&id) else {
            self.fail(gl::INVALID_OPERATION);
            return Parameter::Null;
        };
        let found = match name {
            #[expect(clippy::cast_precision_loss, reason = "below 2^32")]
            gl::BUFFER_SIZE => Some(Parameter::Number(buffer.data.len() as f64)),
            gl::BUFFER_USAGE => Some(number(buffer.usage)),
            _ => None,
        };
        self.known(found)
    }

    fn sampling_value(sampling: &crate::texture::Sampling, name: u32) -> Option<Parameter> {
        Some(match name {
            gl::TEXTURE_MIN_FILTER => number(sampling.min),
            gl::TEXTURE_MAG_FILTER => number(sampling.mag),
            gl::TEXTURE_WRAP_S => number(sampling.wrap[0]),
            gl::TEXTURE_WRAP_T => number(sampling.wrap[1]),
            gl::TEXTURE_WRAP_R => number(sampling.wrap[2]),
            gl::TEXTURE_MIN_LOD => Parameter::Number(f64::from(sampling.min_lod)),
            gl::TEXTURE_MAX_LOD => Parameter::Number(f64::from(sampling.max_lod)),
            gl::TEXTURE_COMPARE_MODE => number(sampling.compare_mode),
            gl::TEXTURE_COMPARE_FUNC => number(sampling.compare),
            _ => return None,
        })
    }

    /// `getTexParameter`.
    pub fn get_texture_parameter(&mut self, target: u32, name: u32) -> Parameter {
        let new = self.options.version_2;
        let Some(texture) = self.bound_texture(target) else {
            return Parameter::Null;
        };
        let old = matches!(
            name,
            gl::TEXTURE_MIN_FILTER
                | gl::TEXTURE_MAG_FILTER
                | gl::TEXTURE_WRAP_S
                | gl::TEXTURE_WRAP_T
        );
        let found = match name {
            _ if !new && !old => None,
            gl::TEXTURE_BASE_LEVEL => Some(number(texture.base_level)),
            gl::TEXTURE_MAX_LEVEL => Some(number(texture.max_level)),
            gl::TEXTURE_IMMUTABLE_FORMAT => Some(Parameter::Bool(texture.immutable.is_some())),
            gl::TEXTURE_IMMUTABLE_LEVELS => Some(number(texture.immutable.unwrap_or(0))),
            _ => Self::sampling_value(&texture.sampling, name),
        };
        self.known(found)
    }

    /// `getSamplerParameter`.
    pub fn get_sampler_parameter(&mut self, id: u32, name: u32) -> Parameter {
        let Some(sampling) = self.samplers.get(&id) else {
            self.fail(gl::INVALID_OPERATION);
            return Parameter::Null;
        };
        let found = Self::sampling_value(sampling, name);
        self.known(found)
    }

    /// `getRenderbufferParameter`.
    pub fn renderbuffer_parameter(&mut self, name: u32) -> Parameter {
        let Some(renderbuffer) = self.renderbuffers.get(&self.renderbuffer) else {
            self.fail(gl::INVALID_OPERATION);
            return Parameter::Null;
        };
        let image = renderbuffer.image.as_ref();
        let of = |f: &dyn Fn(&crate::texture::Image) -> u32| Some(number(image.map_or(0, f)));
        let found = match name {
            gl::RENDERBUFFER_WIDTH => of(&|i| i.width),
            gl::RENDERBUFFER_HEIGHT => of(&|i| i.height),
            gl::RENDERBUFFER_INTERNAL_FORMAT => {
                Some(number(image.map_or(gl::RGBA4, |i| i.format.internal)))
            }
            gl::RENDERBUFFER_RED_SIZE..=gl::RENDERBUFFER_ALPHA_SIZE => {
                of(&|i| color_bits(i.format, name - gl::RENDERBUFFER_RED_SIZE))
            }
            gl::RENDERBUFFER_DEPTH_SIZE => of(&|i| depth_bits(i.format)[0]),
            gl::RENDERBUFFER_STENCIL_SIZE => of(&|i| depth_bits(i.format)[1]),
            gl::RENDERBUFFER_SAMPLES => of(&|i| if i.samples > 1 { i.samples } else { 0 }),
            _ => None,
        };
        self.known(found)
    }

    /// `getFramebufferAttachmentParameter`.
    pub fn attachment_parameter(&mut self, target: u32, point: u32, name: u32) -> Parameter {
        let Some(id) = self.framebuffer_for(target) else {
            return Parameter::Null;
        };
        let (object, image) = if let Some(framebuffer) = self.framebuffers.get(&id) {
            let attachment = match point {
                gl::DEPTH_ATTACHMENT => framebuffer.depth,
                gl::STENCIL_ATTACHMENT => framebuffer.stencil,
                gl::DEPTH_STENCIL_ATTACHMENT => {
                    if framebuffer.depth != framebuffer.stencil {
                        self.fail(gl::INVALID_OPERATION);
                        return Parameter::Null;
                    }
                    framebuffer.depth
                }
                _ => {
                    let rank = point.wrapping_sub(gl::COLOR_ATTACHMENT0) as usize;
                    match framebuffer.colors.get(rank) {
                        Some(a) => *a,
                        None => return self.known(None),
                    }
                }
            };
            (attachment, attachment.and_then(|a| self.attached_image(&a)))
        } else {
            if !self.options.version_2 {
                self.fail(gl::INVALID_OPERATION);
                return Parameter::Null;
            }
            let image = match point {
                gl::BACK => Some(&self.color),
                gl::DEPTH | gl::STENCIL => self.depth.as_ref(),
                _ => return self.known(None),
            };
            if name == gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE {
                return number(image.map_or(gl::NONE, |_| gl::FRAMEBUFFER_DEFAULT));
            }
            (None, image)
        };
        if name == gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE {
            return number(match object {
                None => gl::NONE,
                Some(a) if a.texture => gl::TEXTURE,
                Some(_) => gl::RENDERBUFFER,
            });
        }
        if object.is_none() && id != 0 {
            self.fail(gl::INVALID_OPERATION);
            return Parameter::Null;
        }
        let of = |f: &dyn Fn(&Format) -> u32| Some(number(image.map_or(0, |i| f(i.format))));
        let found = match (name, object) {
            (gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, Some(a)) => {
                let kind = if a.texture {
                    Object::Texture
                } else {
                    Object::Renderbuffer
                };
                Some(Parameter::Object(kind, a.id))
            }
            (gl::FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL, Some(a)) => Some(number(a.level)),
            (gl::FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER, Some(a)) => Some(number(a.layer)),
            (gl::FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE, Some(a)) => {
                let cube = self
                    .textures
                    .get(&a.id)
                    .and_then(|t| t.texture.as_ref())
                    .is_some_and(|t| a.texture && t.target == gl::TEXTURE_CUBE_MAP);
                let face = u32::try_from(a.face).unwrap_or(0);
                Some(number(if cube {
                    gl::TEXTURE_CUBE_MAP_POSITIVE_X + face
                } else {
                    0
                }))
            }
            (gl::FRAMEBUFFER_ATTACHMENT_RED_SIZE..=gl::FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE, _) => {
                of(&|f| color_bits(f, name - gl::FRAMEBUFFER_ATTACHMENT_RED_SIZE))
            }
            (gl::FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE, _) => of(&|f| depth_bits(f)[0]),
            (gl::FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE, _) => of(&|f| depth_bits(f)[1]),
            (gl::FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING, _) => {
                of(&|f| if f.srgb { gl::SRGB } else { gl::LINEAR })
            }
            (gl::FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE, _) => of(&|f| match f.kind {
                Kind::Float => gl::FLOAT,
                Kind::Int => gl::INT,
                Kind::Uint => gl::UNSIGNED_INT,
                Kind::Snorm => gl::SIGNED_NORMALIZED,
                _ => gl::UNSIGNED_NORMALIZED,
            }),
            _ => None,
        };
        self.known(found)
    }

    /// `getVertexAttrib`.
    pub fn attribute_parameter(&mut self, index: u32, name: u32) -> Parameter {
        let pointer = self
            .arrays
            .get(&self.vertex_array)
            .and_then(|a| a.pointers.get(index as usize));
        let Some(p) = pointer.copied() else {
            self.fail(gl::INVALID_VALUE);
            return Parameter::Null;
        };
        let new = self.options.version_2;
        let found = match name {
            gl::VERTEX_ATTRIB_ARRAY_ENABLED => Some(Parameter::Bool(p.enabled)),
            gl::VERTEX_ATTRIB_ARRAY_SIZE => Some(number(p.size)),
            gl::VERTEX_ATTRIB_ARRAY_STRIDE => Some(number(p.stride)),
            gl::VERTEX_ATTRIB_ARRAY_TYPE => Some(number(p.ty)),
            gl::VERTEX_ATTRIB_ARRAY_NORMALIZED => Some(Parameter::Bool(p.normalized)),
            gl::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING => {
                Some(Parameter::Object(Object::Buffer, p.buffer))
            }
            gl::VERTEX_ATTRIB_ARRAY_INTEGER if new => Some(Parameter::Bool(p.integer)),
            gl::VERTEX_ATTRIB_ARRAY_DIVISOR if new || self.has("ANGLE_instanced_arrays") => {
                Some(number(p.divisor))
            }
            gl::CURRENT_VERTEX_ATTRIB => {
                let (value, float) = self.constants[index as usize];
                Some(if float {
                    Parameter::Floats(value.map(f32::from_bits).to_vec())
                } else {
                    Parameter::Ints(value.map(u32::cast_signed).to_vec())
                })
            }
            _ => None,
        };
        self.known(found)
    }

    /// `getVertexAttribOffset`.
    pub fn attribute_offset(&mut self, index: u32) -> u32 {
        let pointer = self
            .arrays
            .get(&self.vertex_array)
            .and_then(|a| a.pointers.get(index as usize));
        match pointer {
            Some(pointer) => pointer.offset,
            None => {
                self.fail(gl::INVALID_VALUE);
                0
            }
        }
    }

    /// `getInternalformatParameter` with `SAMPLES`.
    pub fn format_samples(&mut self, target: u32, internal: u32) -> Option<Vec<i32>> {
        let found = crate::format::find(internal).filter(|f| self.renderable(f));
        let Some(format) = found.filter(|_| target == gl::RENDERBUFFER) else {
            self.fail(gl::INVALID_ENUM);
            return None;
        };
        let integer = matches!(format.kind, Kind::Int | Kind::Uint);
        Some(if integer { Vec::new() } else { vec![4] })
    }
}

fn color_bits(format: &Format, rank: u32) -> u32 {
    match format.kind {
        Kind::Depth | Kind::DepthStencil | Kind::Stencil => 0,
        _ => u32::from(format.bits[rank as usize & 3]),
    }
}

/// Bits of the depth and of the stencil.
fn depth_bits(format: &Format) -> [u32; 2] {
    match format.internal {
        gl::DEPTH_COMPONENT16 => [16, 0],
        gl::DEPTH_COMPONENT24 => [24, 0],
        gl::DEPTH_COMPONENT32F => [32, 0],
        gl::DEPTH24_STENCIL8 => [24, 8],
        gl::DEPTH32F_STENCIL8 => [32, 8],
        gl::STENCIL_INDEX8 => [0, 8],
        _ => [0, 0],
    }
}
