//! WebGL: what the engine gives to `webgl.js`.
//!
//! The contexts live here, by surface number of their canvas; the script
//! keeps the objects that the page sees and turns each call into numbers.
//! The drawing itself is in `rutilium-webgl`, which checks everything it is
//! given: this module only converts.

use std::borrow::Cow;
use std::time::Instant;

use anatase::{JsResult, NativeFn, Value, Vm};
use rutilium_webgl::{
    Area, ClearValue, Context, Object, Options, Parameter, ReadTarget, Texels, UniformData,
    Vertices,
};

use super::{arg, host};

/// Most contexts a page may have; beyond, the oldest one is lost.
const MAX_CONTEXTS: usize = 16;
/// Most numbers given to a call.
const MAX_ARGS: usize = 14;

/// Numbers of a call, after the surface.
struct Numbers([f64; MAX_ARGS]);

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "conversions of Web IDL: modulo 2^32, NaN gives 0"
)]
impl Numbers {
    /// `GLint`.
    fn i(&self, at: usize) -> i32 {
        self.u(at).cast_signed()
    }

    /// `GLuint`, `GLenum`.
    fn u(&self, at: usize) -> u32 {
        let n = self.0[at];
        if n.abs() < 9.0e15 {
            (n as i64) as u32
        } else {
            0
        }
    }

    /// `GLintptr`.
    fn l(&self, at: usize) -> i64 {
        self.0[at] as i64
    }

    fn f(&self, at: usize) -> f32 {
        self.0[at] as f32
    }

    fn b(&self, at: usize) -> bool {
        self.0[at] != 0.0 && !self.0[at].is_nan()
    }

    fn four<T>(&self, at: usize, read: impl Fn(&Self, usize) -> T) -> [T; 4] {
        std::array::from_fn(|i| read(self, at + i))
    }
}

/// Number of the surface that the script names.
fn surface(value: &Value) -> u32 {
    match value {
        Value::Number(n) => Numbers([*n; MAX_ARGS]).u(0),
        _ => 0,
    }
}

fn numbers(vm: &mut Vm, args: &[Value]) -> JsResult<Numbers> {
    let mut out = [0.0; MAX_ARGS];
    for (out, value) in out.iter_mut().zip(args) {
        *out = match value {
            Value::Number(n) => *n,
            Value::Bool(b) => f64::from(u8::from(*b)),
            value => vm.to_number(value)?,
        };
    }
    Ok(Numbers(out))
}

fn context(vm: &mut Vm, id: u32) -> Option<&mut Context> {
    host(vm)?.webgl.get_mut(&id).map(|c| &mut **c)
}

/// Runs `act` on a context taken out of the host: `vm` can then be read.
fn lend<T>(vm: &mut Vm, id: u32, act: impl FnOnce(&mut Vm, &mut Context) -> T) -> Option<T> {
    let mut context = host(vm)?.webgl.remove(&id)?;
    let out = act(vm, &mut context);
    if let Some(h) = host(vm) {
        h.webgl.insert(id, context);
    }
    Some(out)
}

/// Takes the time spent since `start` from that of the script, as if it had
/// run instructions of 20 ns: each call is bounded, this bounds their sum.
///
/// # Errors
/// The script has used all its time; it cannot catch the error.
fn charge(vm: &mut Vm, start: Instant) -> JsResult<()> {
    let steps = start.elapsed().as_nanos() / 20;
    vm.tick(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// A call that takes only numbers.
fn call(vm: &mut Vm, args: &[Value], act: fn(&mut Context, &Numbers)) -> JsResult {
    let numbers = numbers(vm, args.get(1..).unwrap_or(&[]))?;
    let start = Instant::now();
    if let Some(context) = context(vm, surface(&arg(args, 0)))
        && !context.is_lost()
    {
        act(context, &numbers);
        charge(vm, start)?;
    }
    Ok(Value::Undefined)
}

/// Same, with a result.
fn ask(vm: &mut Vm, args: &[Value], act: fn(&mut Context, &Numbers) -> Parameter) -> JsResult {
    let numbers = numbers(vm, args.get(1..).unwrap_or(&[]))?;
    let found = context(vm, surface(&arg(args, 0))).map(|context| act(context, &numbers));
    Ok(value(vm, found.unwrap_or(Parameter::Null)))
}

/// A drawing call. Gives true if it lost the context.
fn draw(vm: &mut Vm, args: &[Value], act: fn(&mut Context, &Numbers)) -> JsResult {
    let numbers = numbers(vm, args.get(1..).unwrap_or(&[]))?;
    let Some(h) = host(vm) else {
        return Ok(Value::Bool(false));
    };
    h.dirty = true;
    let Some(context) = h.webgl.get_mut(&surface(&arg(args, 0))) else {
        return Ok(Value::Bool(false));
    };
    if context.is_lost() {
        return Ok(Value::Bool(false));
    }
    let start = Instant::now();
    act(context, &numbers);
    let lost = context.is_lost();
    charge(vm, start)?;
    Ok(Value::Bool(lost))
}

fn kind(rank: u32) -> Object {
    match rank {
        0 => Object::Buffer,
        1 => Object::Texture,
        2 => Object::Renderbuffer,
        3 => Object::Framebuffer,
        4 => Object::Shader,
        5 => Object::Program,
        6 => Object::VertexArray,
        7 => Object::Sampler,
        8 => Object::Query,
        9 => Object::Sync,
        _ => Object::TransformFeedback,
    }
}

fn rank(object: Object) -> u32 {
    (0..10).find(|r| kind(*r) == object).unwrap_or(10)
}

/// Value given to the script. What is not a plain value is an array: a
/// letter, then the contents.
fn value(vm: &mut Vm, parameter: Parameter) -> Value {
    let list = |vm: &mut Vm, letter: &str, items: Vec<Value>| {
        let items = vm.new_array(items);
        vm.new_array(vec![Value::string(letter), items])
    };
    match parameter {
        Parameter::Null => Value::Null,
        Parameter::Bool(b) => Value::Bool(b),
        Parameter::Number(n) => Value::Number(n),
        Parameter::Text(text) => Value::string(text),
        Parameter::Object(_, 0) => Value::Null,
        Parameter::Object(kind, id) => {
            let id = vec![number(rank(kind)), number(id)];
            list(vm, "o", id)
        }
        Parameter::Bools(v) => vm.new_array(v.into_iter().map(Value::Bool).collect()),
        Parameter::Ints(v) => {
            let items = v.into_iter().map(|n| Value::Number(f64::from(n)));
            list(vm, "i", items.collect())
        }
        Parameter::Uints(v) => list(vm, "u", v.into_iter().map(number).collect()),
        Parameter::Floats(v) => {
            let items = v.into_iter().map(|n| Value::Number(f64::from(n)));
            list(vm, "f", items.collect())
        }
    }
}

fn number(n: u32) -> Value {
    Value::Number(f64::from(n))
}

fn answer(n: u32) -> Parameter {
    Parameter::Number(f64::from(n))
}

/// Functions of numbers only: name given to the script, and action.
macro_rules! natives {
    ($($name:literal $how:ident |$gl:ident, $a:ident| $body:expr;)*) => {
        &[$(($name, |vm, _this, args| $how(vm, args, |$gl, $a| $body))),*]
    };
}

const SIMPLE: &[(&str, NativeFn)] = natives! {
    "fail" call |gl, a| gl.fail(a.u(0));
    "getError" ask |gl, _a| answer(gl.take_error());
    "isContextLost" ask |gl, _a| Parameter::Bool(gl.is_lost());
    "lose" draw |gl, _a| gl.lose();
    "create" ask |gl, a| answer(gl.create(kind(a.u(0))));
    "createShader" ask |gl, a| answer(gl.create_shader(a.u(0)));
    "delete" call |gl, a| gl.delete(kind(a.u(0)), a.u(1));
    "is" ask |gl, a| Parameter::Bool(gl.is(kind(a.u(0)), a.u(1)));
    "enable" call |gl, a| gl.enable(a.u(0), true);
    "disable" call |gl, a| gl.enable(a.u(0), false);
    "isEnabled" ask |gl, a| Parameter::Bool(gl.is_enabled(a.u(0)));
    "getParameter" ask |gl, a| gl.parameter(a.u(0));
    "getIndexedParameter" ask |gl, a| gl.indexed_parameter(a.u(0), a.u(1));
    "viewport" call |gl, a| gl.set_area(false, a.four(0, Numbers::i));
    "scissor" call |gl, a| gl.set_area(true, a.four(0, Numbers::i));
    "clearColor" call |gl, a| gl.clear_color(a.four(0, Numbers::f));
    "clearDepth" call |gl, a| gl.clear_depth(a.f(0));
    "clearStencil" call |gl, a| gl.clear_stencil(a.i(0));
    "clear" draw |gl, a| gl.clear(a.u(0));
    "colorMask" call |gl, a| gl.color_mask(a.four(0, Numbers::b));
    "depthMask" call |gl, a| gl.depth_mask(a.b(0));
    "depthFunc" call |gl, a| gl.depth_func(a.u(0));
    "depthRange" call |gl, a| gl.depth_range(a.f(0), a.f(1));
    "stencilFuncSeparate" call |gl, a| gl.stencil_func(a.u(0), a.u(1), a.i(2), a.u(3));
    "stencilMaskSeparate" call |gl, a| gl.stencil_mask(a.u(0), a.u(1));
    "stencilOpSeparate" call |gl, a| gl.stencil_op(a.u(0), [a.u(1), a.u(2), a.u(3)]);
    "blendColor" call |gl, a| gl.blend_color(a.four(0, Numbers::f));
    "blendEquationSeparate" call |gl, a| gl.blend_equation(a.u(0), a.u(1));
    "blendFuncSeparate" call |gl, a| gl.blend_func([a.u(0), a.u(2)], [a.u(1), a.u(3)]);
    "cullFace" call |gl, a| gl.cull_face(a.u(0));
    "frontFace" call |gl, a| gl.front_face(a.u(0));
    "polygonOffset" call |gl, a| gl.polygon_offset(a.f(0), a.f(1));
    "sampleCoverage" call |gl, a| gl.sample_coverage(a.f(0), a.b(1));
    "lineWidth" call |gl, a| gl.line_width(a.f(0));
    "hint" call |gl, a| gl.hint(a.u(0), a.u(1));
    "pixelStorei" call |gl, a| gl.pixel_store(a.u(0), a.i(1));

    "bindBuffer" call |gl, a| gl.bind_buffer(a.u(0), a.u(1));
    "bindBufferBase" call |gl, a| gl.bind_buffer_range(a.u(0), a.u(1), a.u(2), None);
    "bindBufferRange" call |gl, a| {
        gl.bind_buffer_range(a.u(0), a.u(1), a.u(2), Some((a.u(3), a.u(4))));
    };
    "copyBufferSubData" call |gl, a| {
        let at = |i| usize::try_from(a.l(i)).unwrap_or(usize::MAX);
        gl.copy_buffer(a.u(0), a.u(1), at(2), at(3), at(4));
    };
    "getBufferParameter" ask |gl, a| gl.buffer_parameter(a.u(0), a.u(1));
    "bindVertexArray" call |gl, a| gl.bind_vertex_array(a.u(0));
    "enableVertexAttribArray" call |gl, a| gl.enable_attribute(a.u(0), true);
    "disableVertexAttribArray" call |gl, a| gl.enable_attribute(a.u(0), false);
    "vertexAttribDivisor" call |gl, a| gl.attribute_divisor(a.u(0), a.u(1));
    "vertexAttribPointer" call |gl, a| {
        gl.attribute_pointer(a.u(0), a.u(1), a.u(2), a.b(3), false, a.i(4), a.l(5));
    };
    "vertexAttribIPointer" call |gl, a| {
        gl.attribute_pointer(a.u(0), a.u(1), a.u(2), false, true, a.i(3), a.l(4));
    };
    "attributeFloat" call |gl, a| {
        gl.attribute_constant(a.u(0), a.four(1, Numbers::f).map(f32::to_bits), true);
    };
    "attributeInteger" call |gl, a| {
        gl.attribute_constant(a.u(0), a.four(1, Numbers::u), false);
    };
    "getVertexAttrib" ask |gl, a| gl.attribute_parameter(a.u(0), a.u(1));
    "getVertexAttribOffset" ask |gl, a| answer(gl.attribute_offset(a.u(0)));
    "bindTransformFeedback" call |gl, a| {
        // The only target is TRANSFORM_FEEDBACK.
        if a.u(0) == rutilium_webgl::gl::TRANSFORM_FEEDBACK {
            gl.bind_feedback(a.u(1));
        } else {
            gl.fail(rutilium_webgl::gl::INVALID_ENUM);
        }
    };
    "beginTransformFeedback" call |gl, a| gl.begin_feedback(a.u(0));
    "endTransformFeedback" call |gl, _a| gl.end_feedback();
    "pauseTransformFeedback" call |gl, _a| gl.pause_feedback(true);
    "resumeTransformFeedback" call |gl, _a| gl.pause_feedback(false);
    "beginQuery" call |gl, a| gl.begin_query(a.u(0), a.u(1));
    "endQuery" call |gl, a| gl.end_query(a.u(0));
    "getQuery" ask |gl, a| Parameter::Object(Object::Query, gl.current_query(a.u(0)));
    "queryResult" ask |gl, a| gl.query_result(a.u(0)).map_or(Parameter::Null, answer);

    "compileShader" call |gl, a| gl.compile_shader(a.u(0));
    "getShaderParameter" ask |gl, a| gl.shader_parameter(a.u(0), a.u(1));
    "attachShader" call |gl, a| gl.attach_shader(a.u(0), a.u(1));
    "detachShader" call |gl, a| gl.detach_shader(a.u(0), a.u(1));
    "getAttachedShaders" ask |gl, a| {
        gl.attached_shaders(a.u(0)).map_or(Parameter::Null, Parameter::Uints)
    };
    "linkProgram" call |gl, a| gl.link_program(a.u(0));
    "validateProgram" call |gl, a| gl.validate_program(a.u(0));
    "useProgram" call |gl, a| gl.use_program(a.u(0));
    "getProgramParameter" ask |gl, a| gl.program_parameter(a.u(0), a.u(1));
    "getUniform" ask |gl, a| gl.get_uniform((a.u(0), a.u(1), a.u(2)));
    "uniformBlockBinding" call |gl, a| gl.bind_block(a.u(0), a.u(1), a.u(2));
    "getActiveUniformBlockParameter" ask |gl, a| gl.block_parameter(a.u(0), a.u(1), a.u(2));
    // Program, link, location, kind (0 float, 1 int, 2 uint), number, values.
    "uniform" call |gl, a| {
        let count = a.0[4].clamp(1.0, 4.0) as u8;
        let (data, words) = match a.u(3) {
            0 => (UniformData::Float(count), a.four(5, Numbers::f).map(f32::to_bits)),
            1 => (UniformData::Int(count), a.four(5, Numbers::u)),
            _ => (UniformData::Uint(count), a.four(5, Numbers::u)),
        };
        gl.uniform((a.u(0), a.u(1), a.u(2)), data, &words[..usize::from(count)]);
    };

    "activeTexture" call |gl, a| gl.active_texture(a.u(0));
    "bindTexture" call |gl, a| gl.bind_texture(a.u(0), a.u(1));
    "texParameter" call |gl, a| gl.texture_parameter(a.u(0), a.u(1), a.f(2));
    "getTexParameter" ask |gl, a| gl.get_texture_parameter(a.u(0), a.u(1));
    "generateMipmap" call |gl, a| gl.generate_mipmap(a.u(0));
    "texStorage" call |gl, a| {
        gl.texture_storage(a.u(0), a.i(1), a.u(2), [a.i(3), a.i(4), a.i(5)]);
    };
    "copyTexImage2D" call |gl, a| {
        if a.i(7) == 0 {
            gl.copy_texture_image(a.u(0), a.i(1), a.u(2), a.four(3, Numbers::i));
        } else {
            gl.fail(rutilium_webgl::gl::INVALID_VALUE);
        }
    };
    // Target, level, then the place (three numbers) and the rectangle.
    "copyTexSubImage" call |gl, a| {
        gl.copy_texture_sub_image(
            a.u(0), a.i(1), [a.i(2), a.i(3), a.i(4)], a.four(5, Numbers::i),
        );
    };
    "bindSampler" call |gl, a| gl.bind_sampler(a.u(0), a.u(1));
    "samplerParameter" call |gl, a| gl.sampler_parameter(a.u(0), a.u(1), a.f(2));
    "getSamplerParameter" ask |gl, a| gl.get_sampler_parameter(a.u(0), a.u(1));

    "bindRenderbuffer" call |gl, a| {
        if a.u(0) == rutilium_webgl::gl::RENDERBUFFER {
            gl.bind_renderbuffer(a.u(1));
        } else {
            gl.fail(rutilium_webgl::gl::INVALID_ENUM);
        }
    };
    // Target, samples, format, width, height.
    "renderbufferStorage" call |gl, a| {
        if a.u(0) == rutilium_webgl::gl::RENDERBUFFER {
            gl.renderbuffer_storage(a.i(1), a.u(2), a.i(3), a.i(4));
        } else {
            gl.fail(rutilium_webgl::gl::INVALID_ENUM);
        }
    };
    "getRenderbufferParameter" ask |gl, a| gl.renderbuffer_parameter(a.u(1));
    "getInternalformatSamples" ask |gl, a| {
        gl.format_samples(a.u(0), a.u(1)).map_or(Parameter::Null, Parameter::Ints)
    };
    "bindFramebuffer" call |gl, a| gl.bind_framebuffer(a.u(0), a.u(1));
    "framebufferTexture2D" call |gl, a| {
        gl.attach_texture(a.u(0), a.u(1), a.u(2), a.u(3), a.i(4));
    };
    "framebufferTextureLayer" call |gl, a| {
        gl.attach_layer(a.u(0), a.u(1), a.u(2), a.i(3), a.i(4));
    };
    "framebufferRenderbuffer" call |gl, a| {
        gl.attach_renderbuffer(a.u(0), a.u(1), a.u(3));
    };
    "checkFramebufferStatus" ask |gl, a| answer(gl.framebuffer_status(a.u(0)));
    "getFramebufferAttachmentParameter" ask |gl, a| {
        gl.attachment_parameter(a.u(0), a.u(1), a.u(2))
    };
    "readBuffer" call |gl, a| gl.read_buffer(a.u(0));
    "invalidateFramebuffer" call |gl, a| gl.invalidate(a.u(0));
    "blitFramebuffer" draw |gl, a| {
        gl.blit(a.four(0, Numbers::i), a.four(4, Numbers::i), a.u(8), a.u(9));
    };
    "clearBufferfi" draw |gl, a| {
        gl.clear_buffer(a.u(0), a.i(1), ClearValue::DepthStencil(a.f(2), a.i(3)));
    };
    // Kind, buffer, rank, values.
    "clearBuffer" draw |gl, a| {
        let value = match a.u(0) {
            0 => ClearValue::Float(a.four(3, Numbers::f)),
            1 => ClearValue::Int(a.four(3, Numbers::i)),
            _ => ClearValue::Uint(a.four(3, Numbers::u)),
        };
        gl.clear_buffer(a.u(1), a.i(2), value);
    };

    "drawArrays" draw |gl, a| {
        gl.draw(a.u(0), Vertices::Arrays(a.i(1), a.i(2)), a.i(3));
    };
    "drawElements" draw |gl, a| {
        gl.draw(a.u(0), Vertices::Elements(a.i(1), a.u(2), a.l(3)), a.i(4));
    };
};

/// Functions that take texts, bytes or lists.
const OTHERS: &[(&str, NativeFn)] = &[
    ("open", open),
    ("restore", restore),
    ("resize", resize),
    ("size", size),
    ("snapshot", snapshot),
    ("enableExtension", enable_extension),
    ("shaderSource", shader_source),
    ("getShaderSource", get_shader_source),
    ("getShaderInfoLog", shader_log),
    ("getProgramInfoLog", program_log),
    ("bindAttribLocation", bind_attribute),
    ("transformFeedbackVaryings", feedback_varyings),
    ("find", find),
    ("getUniformLocation", uniform_location),
    ("active", active),
    ("getActiveUniformBlockName", block_name),
    ("getUniformIndices", uniform_indices),
    ("getActiveUniforms", active_uniforms),
    ("uniforms", uniforms),
    ("drawBuffers", draw_buffers),
    ("bufferData", buffer_data),
    ("bufferSubData", buffer_sub_data),
    ("getBufferSubData", get_buffer_sub_data),
    ("texImage", texture_image),
    ("texPicture", texture_picture),
    ("readPixels", read_pixels),
];

/// Object whose methods are the functions of this module.
pub(super) fn natives(vm: &mut Vm) -> Value {
    let object = vm.new_object();
    for (name, function) in SIMPLE.iter().chain(OTHERS) {
        let function = vm.new_function(name, 0, *function);
        vm.define_hidden(object, name, Value::Object(function));
    }
    Value::Object(object)
}

/// `open(id, width, height, version2, alpha, depth, stencil, antialias,
/// premultiplied, preserve)`: creates a context. Gives null if it cannot,
/// or the number of a surface whose context was lost to make room, or -1.
fn open(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, args)?;
    let options = Options {
        version_2: a.b(3),
        alpha: a.b(4),
        depth: a.b(5),
        stencil: a.b(6),
        antialias: a.b(7),
        premultiplied: a.b(8),
        preserve: a.b(9),
    };
    let Some(h) = host(vm) else {
        return Ok(Value::Null);
    };
    let Some(new) = Context::new(options, a.u(1), a.u(2), &h.webgl_pool) else {
        return Ok(Value::Null);
    };
    let live = h.webgl.iter().filter(|(_, c)| !c.is_lost());
    let (count, oldest) = (live.clone().count(), live.map(|(id, _)| *id).min());
    let mut lost = Value::Number(-1.0);
    if count >= MAX_CONTEXTS
        && let Some(id) = oldest
        && let Some(context) = h.webgl.get_mut(&id)
    {
        context.lose();
        lost = number(id);
    }
    h.webgl.insert(a.u(0), Box::new(new));
    h.dirty = true;
    Ok(lost)
}

fn restore(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let done = context(vm, surface(&arg(args, 0))).is_some_and(Context::restore);
    Ok(Value::Bool(done))
}

/// `resize(id, width, height)`: a new, empty image.
fn resize(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, args)?;
    if let Some(h) = host(vm)
        && let Some(context) = h.webgl.get_mut(&a.u(0))
    {
        context.resize(a.u(1), a.u(2));
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

/// `size(id)`: width and height of the image, as one number.
fn size(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let (width, height) = context(vm, surface(&arg(args, 0))).map_or((0, 0), |c| c.size());
    Ok(Value::Number(
        f64::from(width) * 65_536.0 + f64::from(height),
    ))
}

/// `snapshot(id)`: copies the image to the surface of the canvas, where
/// `toDataURL` and `drawImage` find it. False if there is no room.
fn snapshot(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let id = surface(&arg(args, 0));
    let Some(frame) = context(vm, id).map(Context::snapshot) else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(super::canvas::store_picture(
        vm,
        id,
        frame.width,
        frame.height,
        &frame.pixels,
    )))
}

fn text(vm: &mut Vm, args: &[Value], at: usize) -> JsResult<String> {
    Ok(vm.to_string(&arg(args, at))?.to_string())
}

/// Texts of an array of the script.
fn texts(vm: &mut Vm, list: &Value) -> JsResult<Vec<String>> {
    let length = vm.get(list, "length")?;
    let length = vm.to_number(&length)?.clamp(0.0, 4096.0) as usize;
    (0..length)
        .map(|i| {
            let item = vm.get(list, &i.to_string())?;
            Ok(vm.to_string(&item)?.to_string())
        })
        .collect()
}

fn enable_extension(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = text(vm, args, 1)?;
    if let Some(context) = context(vm, surface(&arg(args, 0))) {
        context.enable_extension(&name);
    }
    Ok(Value::Undefined)
}

fn shader_source(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let source = text(vm, args, 2)?;
    let a = numbers(vm, &args[..2.min(args.len())])?;
    if let Some(context) = context(vm, a.u(0)) {
        context.shader_source(a.u(1), source);
    }
    Ok(Value::Undefined)
}

/// Text that `read` finds for the object in `args`.
fn read_text(vm: &mut Vm, args: &[Value], read: fn(&Context, u32) -> Option<&str>) -> JsResult {
    let a = numbers(vm, args)?;
    let found = context(vm, a.u(0)).and_then(|c| read(c, a.u(1)).map(Value::string));
    Ok(found.unwrap_or(Value::Null))
}

fn get_shader_source(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    read_text(vm, args, Context::get_shader_source)
}

fn shader_log(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    read_text(vm, args, Context::shader_log)
}

fn program_log(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    read_text(vm, args, Context::program_log)
}

/// `bindAttribLocation(id, program, location, name)`.
fn bind_attribute(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = text(vm, args, 3)?;
    let a = numbers(vm, &args[..3.min(args.len())])?;
    if let Some(context) = context(vm, a.u(0)) {
        context.bind_attribute_location(a.u(1), a.u(2), &name);
    }
    Ok(Value::Undefined)
}

/// `transformFeedbackVaryings(id, program, mode, names)`.
fn feedback_varyings(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let names = texts(vm, &arg(args, 3))?;
    let a = numbers(vm, &args[..3.min(args.len())])?;
    if let Some(context) = context(vm, a.u(0)) {
        context.feedback_varyings(a.u(1), names, a.u(2));
    }
    Ok(Value::Undefined)
}

/// `find(id, what, program, name)`: place of an attribute (0), of an output
/// (1) or of a uniform block (2).
fn find(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = text(vm, args, 3)?;
    let a = numbers(vm, &args[..3.min(args.len())])?;
    let found = context(vm, a.u(0)).map(|c| match a.u(1) {
        0 => f64::from(c.attribute_location(a.u(2), &name)),
        1 => f64::from(c.output_location(a.u(2), &name)),
        _ => f64::from(c.block_index(a.u(2), &name)),
    });
    Ok(Value::Number(found.unwrap_or(-1.0)))
}

/// `getUniformLocation(id, program, name)`: location and link, or null.
fn uniform_location(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = text(vm, args, 2)?;
    let a = numbers(vm, &args[..2.min(args.len())])?;
    let found = context(vm, a.u(0)).and_then(|c| c.uniform_location(a.u(1), &name));
    Ok(match found {
        Some((location, link)) => vm.new_array(vec![number(location), number(link)]),
        None => Value::Null,
    })
}

/// `active(id, what, program, index)`: name, size and type of an attribute
/// (0), of a uniform (1) or of a captured value (2), or null.
fn active(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, args)?;
    let found = context(vm, a.u(0)).and_then(|c| match a.u(1) {
        0 => c.active_attribute(a.u(2), a.u(3)),
        1 => c.active_uniform(a.u(2), a.u(3)),
        _ => c.feedback_varying(a.u(2), a.u(3)),
    });
    Ok(match found {
        Some(info) => vm.new_array(vec![
            Value::string(&info.name),
            number(info.size),
            number(info.ty),
        ]),
        None => Value::Null,
    })
}

fn block_name(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, args)?;
    let found = context(vm, a.u(0)).and_then(|c| c.block_name(a.u(1), a.u(2)));
    Ok(found.map_or(Value::Null, |name| Value::string(&name)))
}

/// `getUniformIndices(id, program, names)`.
fn uniform_indices(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let names = texts(vm, &arg(args, 2))?;
    let a = numbers(vm, &args[..2.min(args.len())])?;
    let found = context(vm, a.u(0)).and_then(|c| c.uniform_indices(a.u(1), &names));
    Ok(match found {
        Some(list) => vm.new_array(list.into_iter().map(number).collect()),
        None => Value::Null,
    })
}

/// Words of a view of 32-bit numbers, from the element `at` on.
fn words(vm: &Vm, view: &Value, at: usize, count: Option<usize>) -> Option<Vec<u32>> {
    let bytes = vm.buffer_bytes(view)?;
    let (all, _) = bytes.as_chunks::<4>();
    let from = all.get(at..)?;
    let from = match count {
        Some(count) => from.get(..count)?,
        None => from,
    };
    Some(from.iter().map(|b| u32::from_le_bytes(*b)).collect())
}

/// `getActiveUniforms(id, program, name, indices)`, the last one a
/// `Uint32Array`.
fn active_uniforms(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..3.min(args.len())])?;
    let indices = words(vm, &arg(args, 3), 0, None).unwrap_or_default();
    let found = context(vm, a.u(0)).and_then(|c| c.active_uniforms(a.u(1), &indices, a.u(2)));
    Ok(match found {
        Some(list) => vm.new_array(
            list.into_iter()
                .map(|n| Value::Number(f64::from(n)))
                .collect(),
        ),
        None => Value::Null,
    })
}

/// `uniforms(id, program, link, location, kind, columns, rows, transpose,
/// offset, length, view)`. Kind: 0 float, 1 int, 2 uint, 3 matrix; a length
/// of 0 means the rest of the view.
fn uniforms(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..10.min(args.len())])?;
    let count = usize::try_from(a.u(9)).ok().filter(|n| *n > 0);
    let found = words(vm, &arg(args, 10), a.u(8) as usize, count);
    let Some(context) = context(vm, a.u(0)) else {
        return Ok(Value::Undefined);
    };
    let Some(words) = found else {
        context.fail(rutilium_webgl::gl::INVALID_VALUE);
        return Ok(Value::Undefined);
    };
    let side = |at: usize| a.0[at].clamp(1.0, 4.0) as u8;
    let data = match a.u(4) {
        0 => UniformData::Float(side(5)),
        1 => UniformData::Int(side(5)),
        2 => UniformData::Uint(side(5)),
        _ => UniformData::Matrix(side(5), side(6), a.b(7)),
    };
    context.uniform((a.u(1), a.u(2), a.u(3)), data, &words);
    Ok(Value::Undefined)
}

/// `drawBuffers(id, list)`, a `Uint32Array`.
fn draw_buffers(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let list = words(vm, &arg(args, 1), 0, None).unwrap_or_default();
    if let Some(context) = context(vm, surface(&arg(args, 0))) {
        context.draw_buffers(&list);
    }
    Ok(Value::Undefined)
}

/// Part of the bytes of a view: `length` of them (the rest if negative)
/// from `offset` on.
fn part(bytes: &[u8], offset: i64, length: i64) -> Option<&[u8]> {
    let rest = bytes.get(usize::try_from(offset).ok()?..)?;
    match usize::try_from(length) {
        Ok(length) => rest.get(..length),
        Err(_) => Some(rest),
    }
}

/// `bufferData(id, target, usage, size, offset, length, view)`: a view, or
/// null and a size.
fn buffer_data(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..6.min(args.len())])?;
    let view = arg(args, 6);
    lend(vm, a.u(0), |vm, context| {
        if view == Value::Null {
            match usize::try_from(a.l(3)) {
                Ok(size) => context.buffer_data(a.u(1), size, &[], a.u(2)),
                Err(_) => context.fail(rutilium_webgl::gl::INVALID_VALUE),
            }
            return;
        }
        let bytes = vm.buffer_bytes(&view).unwrap_or(Cow::Borrowed(&[]));
        match part(&bytes, a.l(4), a.l(5)) {
            Some(data) => context.buffer_data(a.u(1), data.len(), data, a.u(2)),
            None => context.fail(rutilium_webgl::gl::INVALID_VALUE),
        }
    });
    Ok(Value::Undefined)
}

/// `bufferSubData(id, target, place, offset, length, view)`.
fn buffer_sub_data(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..5.min(args.len())])?;
    let view = arg(args, 5);
    lend(vm, a.u(0), |vm, context| {
        let bytes = vm.buffer_bytes(&view).unwrap_or(Cow::Borrowed(&[]));
        let data = part(&bytes, a.l(3), a.l(4));
        match (usize::try_from(a.l(2)), data) {
            (Ok(place), Some(data)) => context.buffer_sub_data(a.u(1), place, data),
            _ => context.fail(rutilium_webgl::gl::INVALID_VALUE),
        }
    });
    Ok(Value::Undefined)
}

/// `getBufferSubData(id, target, place, offset, length, view)`.
fn get_buffer_sub_data(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..5.min(args.len())])?;
    let view = arg(args, 5);
    lend(vm, a.u(0), |vm, context| {
        let copy = vm
            .buffer_bytes(&view)
            .and_then(|bytes| part(&bytes, a.l(3), a.l(4)).map(<[u8]>::to_vec));
        let (Ok(place), Ok(offset), Some(mut out)) =
            (usize::try_from(a.l(2)), usize::try_from(a.l(3)), copy)
        else {
            return context.fail(rutilium_webgl::gl::INVALID_VALUE);
        };
        context.get_buffer_sub_data(a.u(1), place, &mut out);
        vm.write_buffer_bytes(&view, offset, &out);
    });
    Ok(Value::Undefined)
}

/// Numbers that describe an upload: target, level, internal format, place
/// (x, y, z), size (width, height, depth), format and type. An internal
/// format of 0 fills a part of an existing image.
fn upload(context: &mut Context, a: &Numbers, texels: Texels<'_>) {
    let size = [a.i(7), a.i(8), a.i(9)];
    let format = (a.u(10), a.u(11));
    if a.u(3) == 0 {
        let at = [a.i(4), a.i(5), a.i(6)];
        context.texture_sub_image(a.u(1), a.i(2), Area { at, size }, format, texels);
    } else {
        context.texture_image(a.u(1), a.i(2), a.u(3), size, format, texels);
    }
}

/// `texImage(id, …upload, offset, view)`: bytes of a view from `offset` on;
/// without a view, those of the buffer bound, or nothing if the offset is
/// negative.
fn texture_image(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..13.min(args.len())])?;
    let view = arg(args, 13);
    lend(vm, a.u(0), |vm, context| {
        if view == Value::Null {
            let texels = match u32::try_from(a.l(12)) {
                Ok(offset) => Texels::Buffer(offset),
                Err(_) => Texels::Empty,
            };
            return upload(context, &a, texels);
        }
        let bytes = vm.buffer_bytes(&view).unwrap_or(Cow::Borrowed(&[]));
        match part(&bytes, a.l(12), -1) {
            Some(bytes) => upload(context, &a, Texels::Bytes(bytes)),
            None => context.fail(rutilium_webgl::gl::INVALID_OPERATION),
        }
    });
    Ok(Value::Undefined)
}

/// `texPicture(id, …upload, kind, source)`: pixels of a canvas (kind 0), of
/// an image (1), or of an `ImageData` whose array is the source (2).
fn texture_picture(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..13.min(args.len())])?;
    let source = arg(args, 13);
    let wanted = [a.i(7), a.i(8)];
    let fits = |width: u32, height: u32| wanted == [width.cast_signed(), height.cast_signed()];
    if a.u(12) == 2 {
        lend(vm, a.u(0), |vm, context| {
            let bytes = vm.buffer_bytes(&source).unwrap_or(Cow::Borrowed(&[]));
            let size = i64::from(wanted[0]) * i64::from(wanted[1]) * 4;
            if i64::try_from(bytes.len()) == Ok(size) {
                upload(context, &a, Texels::Picture(&bytes));
            }
        });
        return Ok(Value::Undefined);
    }
    let id = surface(&source);
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    let Some(context) = h.webgl.get_mut(&a.u(0)) else {
        return Ok(Value::Undefined);
    };
    if a.u(12) == 1 {
        let image = h
            .doc
            .id_from_index(id as usize)
            .and_then(|node| h.layout_env.as_ref()?.pictures.get(&node));
        if let Some(image) = image {
            let data = image.data();
            if fits(data.width, data.height) {
                upload(context, &a, Texels::Picture(data.data.data()));
            }
        }
    } else if let Some((width, height, pixels)) =
        h.canvases.get(&id).map(super::canvas::Surface::straight)
        && fits(width, height)
    {
        upload(context, &a, Texels::Picture(&pixels));
    }
    Ok(Value::Undefined)
}

/// `readPixels(id, x, y, width, height, format, type, offset, view)`: to the
/// view from the byte `offset` on or, without a view, to the buffer bound.
fn read_pixels(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let a = numbers(vm, &args[..8.min(args.len())])?;
    let view = arg(args, 8);
    lend(vm, a.u(0), |vm, context| {
        let area = a.four(1, Numbers::i);
        let Ok(offset) = usize::try_from(a.l(7)) else {
            return context.fail(rutilium_webgl::gl::INVALID_VALUE);
        };
        if view == Value::Null {
            let target = ReadTarget::Buffer(a.u(7));
            return context.read_pixels(area, a.u(5), a.u(6), target);
        }
        let copy = vm
            .buffer_bytes(&view)
            .and_then(|bytes| bytes.get(offset..).map(<[u8]>::to_vec));
        let Some(mut out) = copy else {
            return context.fail(rutilium_webgl::gl::INVALID_OPERATION);
        };
        context.read_pixels(area, a.u(5), a.u(6), ReadTarget::Bytes(&mut out));
        vm.write_buffer_bytes(&view, offset, &out);
    });
    Ok(Value::Undefined)
}
