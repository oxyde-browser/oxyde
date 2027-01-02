//! State of a WebGL context, and the functions that change it.
//!
//! Objects (buffers, textures…) are known by a number; 0 is none. What a
//! page does wrong is kept as an error that `getError` gives, never a panic:
//! every size, offset and name is checked here, before any pixel is touched.
//!
//! KNOWN LIMITS: no compressed texture formats; the images of one
//! framebuffer must all be different and of the same size.

mod buffers;
mod drawing;
mod framebuffers;
mod programs;
mod query;
mod textures;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::gl;
use crate::glsl::Compiled;
use crate::program::{MAX_ATTRIBUTES, Program};
use crate::raster::{Blend, StencilFace};
use crate::texture::{Image, Sampling, Texture};

pub use drawing::Vertices;
pub use framebuffers::{ClearValue, ReadTarget};
pub use programs::{ActiveInfo, UniformData};
pub use query::Parameter;
pub use textures::{Area, Texels};

/// Longest side of an image.
pub const MAX_SIDE: u32 = 8192;
/// Memory that the contexts of a page may take together, in bytes.
const MAX_MEMORY: u64 = 256 * 1024 * 1024;
/// Most objects a context may hold.
const MAX_OBJECTS: usize = 1 << 16;
/// Texture units.
pub(crate) const UNITS: usize = 32;
pub(crate) const COLORS: usize = 8;
const UNIFORM_BINDINGS: usize = 32;
const FEEDBACK_BINDINGS: usize = 4;
/// Instructions, for 64 vertices or pixels, that one part of a draw may run:
/// several seconds. Beyond, the context is lost.
const BUDGET: u64 = if cfg!(test) { 1_000_000 } else { 120_000_000 };

/// What `getContext` was asked for.
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "attributes of the specification"
)]
pub struct Options {
    /// WebGL 2.
    pub version_2: bool,
    /// Keep the opacity of the pixels.
    pub alpha: bool,
    /// With a depth buffer.
    pub depth: bool,
    /// With a stencil buffer.
    pub stencil: bool,
    /// Four samples per pixel.
    pub antialias: bool,
    /// Colors are already multiplied by the opacity.
    pub premultiplied: bool,
    /// Keep the image once it is shown.
    pub preserve: bool,
}

/// Kinds of objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "names of the interfaces")]
pub enum Object {
    Buffer,
    Texture,
    Renderbuffer,
    Framebuffer,
    Shader,
    Program,
    VertexArray,
    Sampler,
    Query,
    Sync,
    TransformFeedback,
}

#[derive(Debug, Default)]
struct Buffer {
    data: Vec<u8>,
    usage: u32,
    /// Holds indices (true) or something else, once bound.
    indices: Option<bool>,
    deleted: bool,
}

#[derive(Debug)]
struct Shader {
    kind: u32,
    source: String,
    compiled: Option<Arc<Compiled>>,
    log: String,
    deleted: bool,
}

#[derive(Debug, Default)]
struct ProgramObject {
    shaders: [u32; 2],
    bound: HashMap<String, u32>,
    varyings: Vec<String>,
    separate: bool,
    linked: Option<Box<Program>>,
    /// Number of times it was linked.
    links: u32,
    log: String,
    deleted: bool,
}

#[derive(Clone, Copy, Debug)]
struct Pointer {
    enabled: bool,
    buffer: u32,
    size: u32,
    ty: u32,
    normalized: bool,
    integer: bool,
    stride: u32,
    offset: u32,
    divisor: u32,
}

#[derive(Debug)]
struct VertexArray {
    pointers: [Pointer; MAX_ATTRIBUTES],
    elements: u32,
}

impl Default for VertexArray {
    fn default() -> Self {
        Self {
            pointers: [Pointer {
                enabled: false,
                buffer: 0,
                size: 4,
                ty: gl::FLOAT,
                normalized: false,
                integer: false,
                stride: 0,
                offset: 0,
                divisor: 0,
            }; MAX_ATTRIBUTES],
            elements: 0,
        }
    }
}

#[derive(Debug)]
struct TextureObject {
    /// None until it is bound.
    texture: Option<Texture>,
    deleted: bool,
}

#[derive(Debug, Default)]
struct Renderbuffer {
    image: Option<Image>,
    deleted: bool,
}

/// An image attached to a framebuffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Attachment {
    texture: bool,
    id: u32,
    face: usize,
    level: u32,
    layer: u32,
}

#[derive(Debug)]
struct Framebuffer {
    colors: [Option<Attachment>; COLORS],
    depth: Option<Attachment>,
    stencil: Option<Attachment>,
    draw_buffers: [u32; COLORS],
    read_buffer: u32,
}

/// Part of a buffer.
#[derive(Clone, Copy, Debug, Default)]
struct Range {
    buffer: u32,
    offset: u32,
    /// None: up to the end of the buffer.
    size: Option<u32>,
}

#[derive(Debug, Default)]
struct Feedback {
    ranges: [Range; FEEDBACK_BINDINGS],
    /// Kind of primitive being captured.
    active: Option<u32>,
    paused: bool,
    program: u32,
    /// Bytes already written to each buffer.
    written: [usize; FEEDBACK_BINDINGS],
}

#[derive(Debug, Default)]
struct Query {
    target: u32,
    result: u32,
}

/// How the bytes of the page are laid out.
#[derive(Clone, Copy, Debug)]
struct Layout {
    alignment: u32,
    row_length: u32,
    image_height: u32,
    skip_pixels: u32,
    skip_rows: u32,
    skip_images: u32,
    flip: bool,
    premultiply: bool,
}

const LAYOUT: Layout = Layout {
    alignment: 4,
    row_length: 0,
    image_height: 0,
    skip_pixels: 0,
    skip_rows: 0,
    skip_images: 0,
    flip: false,
    premultiply: false,
};

/// An image ready to show: rows from the top, colors not multiplied by the
/// opacity.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four bytes per pixel: red, green, blue, opacity.
    pub pixels: Vec<u8>,
}

/// Memory taken by the contexts of a page, which share one limit.
#[derive(Clone, Debug, Default)]
pub struct Pool(Arc<AtomicU64>);

/// A WebGL context.
#[derive(Debug)]
pub struct Context {
    pool: Pool,
    options: Options,
    extensions: BTreeSet<String>,
    errors: Vec<u32>,
    lost: bool,
    pub(crate) memory: u64,
    threads: usize,

    next: u32,
    buffers: HashMap<u32, Buffer>,
    textures: HashMap<u32, TextureObject>,
    renderbuffers: HashMap<u32, Renderbuffer>,
    framebuffers: HashMap<u32, Framebuffer>,
    shaders: HashMap<u32, Shader>,
    programs: HashMap<u32, ProgramObject>,
    arrays: HashMap<u32, VertexArray>,
    samplers: HashMap<u32, Sampling>,
    queries: HashMap<u32, Query>,
    syncs: HashMap<u32, ()>,
    feedbacks: HashMap<u32, Feedback>,

    // The image of the canvas, from the bottom up.
    color: Image,
    depth: Option<Image>,
    back: u32,
    back_read: u32,
    /// Changed since the last frame.
    dirty: bool,
    /// Shown: to clear before drawing again.
    shown: bool,

    // What is bound.
    array_buffer: u32,
    /// Uniform, copy (read, write), pixels (pack, unpack), feedback.
    others: [u32; 6],
    uniform_ranges: [Range; UNIFORM_BINDINGS],
    vertex_array: u32,
    feedback: u32,
    unit: usize,
    /// 2D, cube, 3D, array.
    units: Vec<[u32; 4]>,
    unit_samplers: [u32; UNITS],
    draw_framebuffer: u32,
    read_framebuffer: u32,
    renderbuffer: u32,
    program: u32,
    /// Queries in progress: occlusion, primitives written.
    running: [u32; 2],
    /// Values of the attributes without an array, and whether they are
    /// floats.
    constants: [([u32; 4], bool); MAX_ATTRIBUTES],

    unpack: Layout,
    pack: Layout,

    viewport: [i32; 4],
    scissor: [i32; 4],
    depth_range: [f32; 2],
    depth_test: u32,
    depth_mask: bool,
    faces: [StencilFace; 2],
    blend: Blend,
    color_mask: [bool; 4],
    cull: u32,
    clockwise: bool,
    polygon_offset: (f32, f32),
    sample_coverage: (f32, bool),
    clear_color: [f32; 4],
    clear_depth: f32,
    clear_stencil: i32,
    line_width: f32,
    hints: [u32; 2],
    colorspace: u32,
    enabled: BTreeSet<u32>,
}

fn buffers_for(options: &Options, size: (u32, u32)) -> (Image, Option<Image>) {
    let samples = if options.antialias { 4 } else { 1 };
    let size = (size.0, size.1, 1);
    let format = |internal| {
        // These formats are in the table.
        crate::format::find(internal).unwrap_or(&crate::format::FORMATS[0])
    };
    let color = Image::new(
        format(if options.alpha { gl::RGBA8 } else { gl::RGB8 }),
        size,
        samples,
    );
    let depth = match (options.depth, options.stencil) {
        (_, true) => Some(gl::DEPTH24_STENCIL8),
        (true, false) => Some(gl::DEPTH_COMPONENT24),
        _ => None,
    };
    let mut depth = depth.map(|internal| Image::new(format(internal), size, samples));
    if let Some(Image {
        pixels: crate::format::Pixels::Depth(depth, _),
        ..
    }) = &mut depth
    {
        depth.fill(1.0);
    }
    (color, depth)
}

impl Context {
    /// A context for a canvas of this size. None if it is too large.
    #[must_use]
    pub fn new(options: Options, width: u32, height: u32, pool: &Pool) -> Option<Self> {
        let size = (width.max(1), height.max(1));
        if size.0 > MAX_SIDE || size.1 > MAX_SIDE {
            return None;
        }
        let taken = pool.0.load(Ordering::Relaxed);
        if taken + u64::from(size.0) * u64::from(size.1) * 40 > MAX_MEMORY {
            return None;
        }
        let (color, depth) = buffers_for(&options, size);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let box_ = [0, 0, size.0.cast_signed(), size.1.cast_signed()];
        let mut context = Self {
            pool: pool.clone(),
            options,
            extensions: BTreeSet::new(),
            errors: Vec::new(),
            lost: false,
            memory: 0,
            threads,
            next: 1,
            buffers: HashMap::new(),
            textures: HashMap::new(),
            renderbuffers: HashMap::new(),
            framebuffers: HashMap::new(),
            shaders: HashMap::new(),
            programs: HashMap::new(),
            arrays: HashMap::from([(0, VertexArray::default())]),
            samplers: HashMap::new(),
            queries: HashMap::new(),
            syncs: HashMap::new(),
            feedbacks: HashMap::from([(0, Feedback::default())]),
            color,
            depth,
            back: gl::BACK,
            back_read: gl::BACK,
            dirty: true,
            shown: false,
            array_buffer: 0,
            others: [0; 6],
            uniform_ranges: [Range::default(); UNIFORM_BINDINGS],
            vertex_array: 0,
            feedback: 0,
            unit: 0,
            units: vec![[0; 4]; UNITS],
            unit_samplers: [0; UNITS],
            draw_framebuffer: 0,
            read_framebuffer: 0,
            renderbuffer: 0,
            program: 0,
            running: [0; 2],
            constants: [([0, 0, 0, 1.0f32.to_bits()], true); MAX_ATTRIBUTES],
            unpack: LAYOUT,
            pack: LAYOUT,
            viewport: box_,
            scissor: box_,
            depth_range: [0.0, 1.0],
            depth_test: gl::LESS,
            depth_mask: true,
            faces: [StencilFace::default(); 2],
            blend: Blend {
                equation: [gl::FUNC_ADD; 2],
                source: [gl::ONE; 2],
                destination: [gl::NONE; 2],
                constant: [0.0; 4],
            },
            color_mask: [true; 4],
            cull: gl::BACK,
            clockwise: false,
            polygon_offset: (0.0, 0.0),
            sample_coverage: (1.0, false),
            clear_color: [0.0; 4],
            clear_depth: 1.0,
            clear_stencil: 0,
            line_width: 1.0,
            hints: [gl::DONT_CARE; 2],
            colorspace: gl::BROWSER_DEFAULT_WEBGL,
            enabled: BTreeSet::from([gl::DITHER]),
        };
        context.account(context.canvas_cost(size));
        Some(context)
    }

    fn canvas_cost(&self, (width, height): (u32, u32)) -> u64 {
        let cost = |i: &Image| Image::cost(i.format, (width, height, 1), i.samples);
        cost(&self.color) + self.depth.as_ref().map_or(0, cost)
    }

    /// Changes the size of the image, which is cleared.
    pub fn resize(&mut self, width: u32, height: u32) {
        let size = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
        let old = self.canvas_cost((self.color.width, self.color.height));
        if !self.reserve(self.canvas_cost(size), old) {
            return;
        }
        (self.color, self.depth) = buffers_for(&self.options, size);
        self.shown = false;
        self.dirty = true;
    }

    /// Size of the image: `drawingBufferWidth` and `drawingBufferHeight`.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.color.width, self.color.height)
    }

    /// What it was created with.
    #[must_use]
    pub fn options(&self) -> Options {
        self.options
    }

    /// Whether the context is lost: nothing works any more.
    #[must_use]
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// Loses the context, as `WEBGL_lose_context` does: its memory is freed,
    /// but for the image.
    pub fn lose(&mut self) {
        if self.lost {
            return;
        }
        let (width, height) = self.size();
        self.buffers.clear();
        self.textures.clear();
        self.renderbuffers.clear();
        self.framebuffers.clear();
        self.shaders.clear();
        self.programs.clear();
        self.account(self.canvas_cost((width, height)));
        self.lost = true;
        self.errors = vec![gl::CONTEXT_LOST_WEBGL];
    }

    /// A new context with the same options, in place of a lost one. False if
    /// there is no memory for it.
    pub fn restore(&mut self) -> bool {
        let (width, height) = self.size();
        self.account(0);
        let new = Self::new(self.options, width, height, &self.pool);
        new.is_some_and(|new| {
            *self = new;
            true
        })
    }

    /// Notes the memory that the context takes.
    fn account(&mut self, total: u64) {
        self.pool.0.fetch_add(total, Ordering::Relaxed);
        self.pool.0.fetch_sub(self.memory, Ordering::Relaxed);
        self.memory = total;
    }

    /// Keeps an error.
    pub fn fail(&mut self, error: u32) {
        if !self.errors.contains(&error) {
            self.errors.push(error);
        }
    }

    /// First error since the last call.
    pub fn take_error(&mut self) -> u32 {
        if self.errors.is_empty() {
            gl::NO_ERROR
        } else {
            self.errors.remove(0)
        }
    }

    /// Allows what the extension called `name` adds.
    pub fn enable_extension(&mut self, name: &str) {
        self.extensions.insert(name.to_owned());
    }

    fn has(&self, extension: &str) -> bool {
        self.extensions.contains(extension)
    }

    /// Counts `add` bytes more and `remove` less. False, with an error, if
    /// that is too much.
    fn reserve(&mut self, add: u64, remove: u64) -> bool {
        let all = self.pool.0.load(Ordering::Relaxed);
        if add > remove && all.saturating_add(add - remove) > MAX_MEMORY {
            self.fail(gl::OUT_OF_MEMORY);
            return false;
        }
        self.account(self.memory.saturating_sub(remove).saturating_add(add));
        true
    }

    /// Clears the image that was shown, before anything else is drawn.
    fn start(&mut self) {
        if std::mem::take(&mut self.shown) && !self.options.preserve {
            let (width, height) = self.size();
            (self.color, self.depth) = buffers_for(&self.options, (width, height));
        }
    }

    /// The image, if it changed since the last time. It is then considered
    /// shown.
    pub fn take_frame(&mut self) -> Option<Frame> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let frame = self.picture();
        self.shown = true;
        Some(frame)
    }

    /// The image as it is, for `toDataURL` or `drawImage`.
    pub fn snapshot(&mut self) -> Frame {
        self.start();
        self.picture()
    }

    fn picture(&self) -> Frame {
        let image = if self.color.samples == 1 {
            std::borrow::Cow::Borrowed(&self.color)
        } else {
            std::borrow::Cow::Owned(self.color.resolved())
        };
        let (width, height) = self.size();
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        if let crate::format::Pixels::U8(from) = &image.pixels {
            for row in from.chunks_exact(width as usize).rev() {
                if self.options.alpha && self.options.premultiplied {
                    for [r, g, b, a] in row {
                        let straight = |c: u8| match *a {
                            0 => 0,
                            255 => c,
                            a => {
                                let a = u16::from(a);
                                let v = (u16::from(c) * 255 + a / 2) / a;
                                u8::try_from(v).unwrap_or(255)
                            }
                        };
                        pixels.extend([straight(*r), straight(*g), straight(*b), *a]);
                    }
                } else {
                    pixels.extend_from_slice(row.as_flattened());
                }
            }
        }
        Frame {
            width,
            height,
            pixels,
        }
    }

    // ---- Objects -----------------------------------------------------------

    /// Creates an object. 0 if there are too many.
    pub fn create(&mut self, kind: Object) -> u32 {
        let count = self.buffers.len()
            + self.textures.len()
            + self.renderbuffers.len()
            + self.framebuffers.len()
            + self.programs.len()
            + self.shaders.len()
            + self.arrays.len()
            + self.samplers.len()
            + self.queries.len()
            + self.syncs.len()
            + self.feedbacks.len();
        if self.lost || count >= MAX_OBJECTS {
            return 0;
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        match kind {
            Object::Buffer => {
                self.buffers.insert(id, Buffer::default());
            }
            Object::Texture => {
                let new = TextureObject {
                    texture: None,
                    deleted: false,
                };
                self.textures.insert(id, new);
            }
            Object::Renderbuffer => {
                self.renderbuffers.insert(id, Renderbuffer::default());
            }
            Object::Framebuffer => {
                let mut draw_buffers = [gl::NONE; COLORS];
                draw_buffers[0] = gl::COLOR_ATTACHMENT0;
                let new = Framebuffer {
                    colors: [None; COLORS],
                    depth: None,
                    stencil: None,
                    draw_buffers,
                    read_buffer: gl::COLOR_ATTACHMENT0,
                };
                self.framebuffers.insert(id, new);
            }
            Object::Program => {
                self.programs.insert(id, ProgramObject::default());
            }
            Object::VertexArray => {
                self.arrays.insert(id, VertexArray::default());
            }
            Object::Sampler => {
                self.samplers.insert(id, Sampling::default());
            }
            Object::Query => {
                self.queries.insert(id, Query::default());
            }
            Object::Sync => {
                self.syncs.insert(id, ());
            }
            Object::TransformFeedback => {
                self.feedbacks.insert(id, Feedback::default());
            }
            Object::Shader => return 0,
        }
        id
    }

    /// Deletes an object; what still uses it keeps it alive.
    pub fn delete(&mut self, kind: Object, id: u32) {
        if id == 0 || self.lost {
            return;
        }
        match kind {
            Object::Buffer => {
                let Some(buffer) = self.buffers.get_mut(&id) else {
                    return;
                };
                buffer.deleted = true;
                let unbind = |bound: &mut u32| {
                    if *bound == id {
                        *bound = 0;
                    }
                };
                unbind(&mut self.array_buffer);
                self.others.iter_mut().for_each(unbind);
                for range in &mut self.uniform_ranges {
                    unbind(&mut range.buffer);
                }
                if let Some(array) = self.arrays.get_mut(&self.vertex_array) {
                    unbind(&mut array.elements);
                    array
                        .pointers
                        .iter_mut()
                        .for_each(|p| unbind(&mut p.buffer));
                }
                if let Some(feedback) = self.feedbacks.get_mut(&self.feedback) {
                    feedback
                        .ranges
                        .iter_mut()
                        .for_each(|r| unbind(&mut r.buffer));
                }
            }
            Object::Texture | Object::Renderbuffer => {
                let texture = kind == Object::Texture;
                if texture {
                    let Some(object) = self.textures.get_mut(&id) else {
                        return;
                    };
                    object.deleted = true;
                    for bound in self.units.iter_mut().flatten() {
                        if *bound == id {
                            *bound = 0;
                        }
                    }
                } else {
                    let Some(object) = self.renderbuffers.get_mut(&id) else {
                        return;
                    };
                    object.deleted = true;
                    if self.renderbuffer == id {
                        self.renderbuffer = 0;
                    }
                }
                for bound in [self.draw_framebuffer, self.read_framebuffer] {
                    let Some(framebuffer) = self.framebuffers.get_mut(&bound) else {
                        continue;
                    };
                    for place in framebuffer.attachments_mut() {
                        if place.is_some_and(|a| a.texture == texture && a.id == id) {
                            *place = None;
                        }
                    }
                }
            }
            Object::Framebuffer => {
                self.framebuffers.remove(&id);
                for bound in [&mut self.draw_framebuffer, &mut self.read_framebuffer] {
                    if *bound == id {
                        *bound = 0;
                    }
                }
            }
            Object::Shader => {
                if let Some(shader) = self.shaders.get_mut(&id) {
                    shader.deleted = true;
                }
            }
            Object::Program => {
                if let Some(program) = self.programs.get_mut(&id) {
                    program.deleted = true;
                }
            }
            Object::VertexArray => {
                self.arrays.remove(&id);
                if self.vertex_array == id {
                    self.vertex_array = 0;
                }
            }
            Object::Sampler => {
                self.samplers.remove(&id);
                for bound in &mut self.unit_samplers {
                    if *bound == id {
                        *bound = 0;
                    }
                }
            }
            Object::Query => {
                self.queries.remove(&id);
                for running in &mut self.running {
                    if *running == id {
                        *running = 0;
                    }
                }
            }
            Object::Sync => {
                self.syncs.remove(&id);
            }
            Object::TransformFeedback => {
                if self.feedbacks.get(&id).is_some_and(|f| f.active.is_some()) {
                    self.fail(gl::INVALID_OPERATION);
                    return;
                }
                self.feedbacks.remove(&id);
                if self.feedback == id {
                    self.feedback = 0;
                }
            }
        }
        self.sweep();
    }

    /// Frees the deleted objects that nothing uses any more.
    fn sweep(&mut self) {
        let current = self.program;
        self.programs.retain(|id, p| !p.deleted || *id == current);
        let programs = &self.programs;
        self.shaders
            .retain(|id, s| !s.deleted || programs.values().any(|p| p.shaders.contains(id)));
        let mut freed = 0;
        let (arrays, feedbacks) = (&self.arrays, &self.feedbacks);
        self.buffers.retain(|id, b| {
            let kept = !b.deleted
                || arrays
                    .values()
                    .any(|a| a.elements == *id || a.pointers.iter().any(|p| p.buffer == *id))
                || feedbacks
                    .values()
                    .any(|f| f.ranges.iter().any(|r| r.buffer == *id));
            if !kept {
                freed += b.data.len() as u64;
            }
            kept
        });
        let framebuffers = &self.framebuffers;
        let attached = |texture: bool, id: u32| {
            framebuffers
                .values()
                .any(|f| f.attachments().any(|a| a.texture == texture && a.id == id))
        };
        self.textures.retain(|id, t| {
            let kept = !t.deleted || attached(true, *id);
            if !kept {
                freed += t.texture.as_ref().map_or(0, Texture::cost);
            }
            kept
        });
        self.renderbuffers.retain(|id, r| {
            let kept = !r.deleted || attached(false, *id);
            if !kept {
                freed += r
                    .image
                    .as_ref()
                    .map_or(0, |i| Image::cost(i.format, i.size(), i.samples));
            }
            kept
        });
        self.account(self.memory.saturating_sub(freed));
    }

    /// Whether `id` is an object of this kind: `isBuffer`, `isTexture`…
    #[must_use]
    pub fn is(&self, kind: Object, id: u32) -> bool {
        if self.lost || id == 0 {
            return false;
        }
        match kind {
            Object::Buffer => self.buffers.get(&id).is_some_and(|b| !b.deleted),
            Object::Texture => self.textures.get(&id).is_some_and(|t| !t.deleted),
            Object::Renderbuffer => self.renderbuffers.get(&id).is_some_and(|r| !r.deleted),
            Object::Framebuffer => self.framebuffers.contains_key(&id),
            Object::Shader => self.shaders.contains_key(&id),
            Object::Program => self.programs.contains_key(&id),
            Object::VertexArray => self.arrays.contains_key(&id),
            Object::Sampler => self.samplers.contains_key(&id),
            Object::Query => self.queries.contains_key(&id),
            Object::Sync => self.syncs.contains_key(&id),
            Object::TransformFeedback => self.feedbacks.contains_key(&id),
        }
    }

    // ---- Fixed state -------------------------------------------------------

    fn is_capability(&self, name: u32) -> bool {
        matches!(
            name,
            gl::CULL_FACE
                | gl::BLEND
                | gl::DITHER
                | gl::STENCIL_TEST
                | gl::DEPTH_TEST
                | gl::SCISSOR_TEST
                | gl::POLYGON_OFFSET_FILL
                | gl::SAMPLE_ALPHA_TO_COVERAGE
                | gl::SAMPLE_COVERAGE
        ) || (name == gl::RASTERIZER_DISCARD && self.options.version_2)
    }

    /// `enable` and `disable`.
    pub fn enable(&mut self, name: u32, on: bool) {
        if !self.is_capability(name) {
            self.fail(gl::INVALID_ENUM);
        } else if on {
            self.enabled.insert(name);
        } else {
            self.enabled.remove(&name);
        }
    }

    /// `isEnabled`.
    pub fn is_enabled(&mut self, name: u32) -> bool {
        if !self.is_capability(name) {
            self.fail(gl::INVALID_ENUM);
        }
        self.enabled.contains(&name)
    }

    /// `viewport`, or `scissor`.
    pub fn set_area(&mut self, scissor: bool, area: [i32; 4]) {
        if area[2] < 0 || area[3] < 0 {
            return self.fail(gl::INVALID_VALUE);
        }
        if scissor {
            self.scissor = area;
        } else {
            let most = MAX_SIDE.cast_signed();
            self.viewport = [area[0], area[1], area[2].min(most), area[3].min(most)];
        }
    }

    /// `clearColor`.
    pub fn clear_color(&mut self, color: [f32; 4]) {
        self.clear_color = color.map(|c| if c.is_nan() { 0.0 } else { c });
    }

    /// `clearDepth`.
    pub fn clear_depth(&mut self, depth: f32) {
        self.clear_depth = depth.clamp(0.0, 1.0);
    }

    /// `clearStencil`.
    pub fn clear_stencil(&mut self, stencil: i32) {
        self.clear_stencil = stencil;
    }

    /// `colorMask`.
    pub fn color_mask(&mut self, mask: [bool; 4]) {
        self.color_mask = mask;
    }

    /// `depthMask`.
    pub fn depth_mask(&mut self, on: bool) {
        self.depth_mask = on;
    }

    /// `depthFunc`.
    pub fn depth_func(&mut self, test: u32) {
        if (gl::NEVER..=gl::ALWAYS).contains(&test) {
            self.depth_test = test;
        } else {
            self.fail(gl::INVALID_ENUM);
        }
    }

    /// `depthRange`.
    pub fn depth_range(&mut self, near: f32, far: f32) {
        if near > far {
            return self.fail(gl::INVALID_OPERATION);
        }
        self.depth_range = [near.clamp(0.0, 1.0), far.clamp(0.0, 1.0)];
    }

    /// Ranks of the faces that `face` names.
    fn sides(&mut self, face: u32) -> std::ops::Range<usize> {
        match face {
            gl::FRONT => 0..1,
            gl::BACK => 1..2,
            gl::FRONT_AND_BACK => 0..2,
            _ => {
                self.fail(gl::INVALID_ENUM);
                0..0
            }
        }
    }

    /// `stencilFuncSeparate`.
    pub fn stencil_func(&mut self, face: u32, test: u32, reference: i32, mask: u32) {
        if !(gl::NEVER..=gl::ALWAYS).contains(&test) {
            return self.fail(gl::INVALID_ENUM);
        }
        for side in self.sides(face) {
            let side = &mut self.faces[side];
            side.test = test;
            side.reference = reference;
            side.read_mask = mask;
        }
    }

    /// `stencilMaskSeparate`.
    pub fn stencil_mask(&mut self, face: u32, mask: u32) {
        for side in self.sides(face) {
            self.faces[side].write_mask = mask;
        }
    }

    /// `stencilOpSeparate`.
    pub fn stencil_op(&mut self, face: u32, operations: [u32; 3]) {
        let known = |op: &u32| {
            matches!(
                *op,
                gl::KEEP
                    | gl::NONE
                    | gl::REPLACE
                    | gl::INCR
                    | gl::DECR
                    | gl::INVERT
                    | gl::INCR_WRAP
                    | gl::DECR_WRAP
            )
        };
        if !operations.iter().all(known) {
            return self.fail(gl::INVALID_ENUM);
        }
        for side in self.sides(face) {
            let side = &mut self.faces[side];
            [side.fail, side.depth_fail, side.pass] = operations;
        }
    }

    /// `blendColor`.
    pub fn blend_color(&mut self, color: [f32; 4]) {
        self.blend.constant = color;
    }

    /// `blendEquationSeparate`.
    pub fn blend_equation(&mut self, color: u32, alpha: u32) {
        let more = self.options.version_2 || self.has("EXT_blend_minmax");
        let known = |e: u32| {
            matches!(
                e,
                gl::FUNC_ADD | gl::FUNC_SUBTRACT | gl::FUNC_REVERSE_SUBTRACT
            ) || (more && matches!(e, gl::MIN | gl::MAX))
        };
        if known(color) && known(alpha) {
            self.blend.equation = [color, alpha];
        } else {
            self.fail(gl::INVALID_ENUM);
        }
    }

    /// `blendFuncSeparate`.
    pub fn blend_func(&mut self, source: [u32; 2], destination: [u32; 2]) {
        let known = |f: &u32| {
            matches!(*f, gl::NONE | gl::ONE)
                || (gl::SRC_COLOR..=gl::SRC_ALPHA_SATURATE).contains(f)
                || (gl::CONSTANT_COLOR..=gl::ONE_MINUS_CONSTANT_ALPHA).contains(f)
        };
        if !source.iter().chain(&destination).all(known) {
            return self.fail(gl::INVALID_ENUM);
        }
        let color = |f: u32| matches!(f, gl::CONSTANT_COLOR | gl::ONE_MINUS_CONSTANT_COLOR);
        let alpha = |f: u32| matches!(f, gl::CONSTANT_ALPHA | gl::ONE_MINUS_CONSTANT_ALPHA);
        let (s, d) = (source[0], destination[0]);
        if (color(s) && alpha(d)) || (alpha(s) && color(d)) {
            return self.fail(gl::INVALID_OPERATION);
        }
        self.blend.source = source;
        self.blend.destination = destination;
    }

    /// `cullFace`.
    pub fn cull_face(&mut self, face: u32) {
        if !self.sides(face).is_empty() {
            self.cull = face;
        }
    }

    /// `frontFace`.
    pub fn front_face(&mut self, order: u32) {
        match order {
            gl::CW | gl::CCW => self.clockwise = order == gl::CW,
            _ => self.fail(gl::INVALID_ENUM),
        }
    }

    /// `polygonOffset`.
    pub fn polygon_offset(&mut self, factor: f32, units: f32) {
        self.polygon_offset = (factor, units);
    }

    /// `sampleCoverage`.
    pub fn sample_coverage(&mut self, value: f32, invert: bool) {
        self.sample_coverage = (value.clamp(0.0, 1.0), invert);
    }

    /// `lineWidth`: lines stay one pixel wide.
    pub fn line_width(&mut self, width: f32) {
        if width > 0.0 {
            self.line_width = width;
        } else {
            self.fail(gl::INVALID_VALUE);
        }
    }

    /// `hint`.
    pub fn hint(&mut self, target: u32, mode: u32) {
        let rank = match target {
            gl::GENERATE_MIPMAP_HINT => 0,
            gl::FRAGMENT_SHADER_DERIVATIVE_HINT => 1,
            _ => return self.fail(gl::INVALID_ENUM),
        };
        if (gl::DONT_CARE..=gl::NICEST).contains(&mode) {
            self.hints[rank] = mode;
        } else {
            self.fail(gl::INVALID_ENUM);
        }
    }

    /// `pixelStorei`.
    pub fn pixel_store(&mut self, name: u32, value: i32) {
        let Ok(number) = u32::try_from(value) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let new = self.options.version_2;
        let place = match name {
            gl::UNPACK_ALIGNMENT | gl::PACK_ALIGNMENT => {
                if !matches!(number, 1 | 2 | 4 | 8) {
                    return self.fail(gl::INVALID_VALUE);
                }
                if name == gl::PACK_ALIGNMENT {
                    &mut self.pack.alignment
                } else {
                    &mut self.unpack.alignment
                }
            }
            gl::UNPACK_FLIP_Y_WEBGL => return self.unpack.flip = value != 0,
            gl::UNPACK_PREMULTIPLY_ALPHA_WEBGL => return self.unpack.premultiply = value != 0,
            gl::UNPACK_COLORSPACE_CONVERSION_WEBGL => &mut self.colorspace,
            gl::UNPACK_ROW_LENGTH if new => &mut self.unpack.row_length,
            gl::UNPACK_IMAGE_HEIGHT if new => &mut self.unpack.image_height,
            gl::UNPACK_SKIP_PIXELS if new => &mut self.unpack.skip_pixels,
            gl::UNPACK_SKIP_ROWS if new => &mut self.unpack.skip_rows,
            gl::UNPACK_SKIP_IMAGES if new => &mut self.unpack.skip_images,
            gl::PACK_ROW_LENGTH if new => &mut self.pack.row_length,
            gl::PACK_SKIP_PIXELS if new => &mut self.pack.skip_pixels,
            gl::PACK_SKIP_ROWS if new => &mut self.pack.skip_rows,
            _ => return self.fail(gl::INVALID_ENUM),
        };
        *place = number;
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        self.account(0);
    }
}
