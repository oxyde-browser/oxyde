//! Triangles to pixels.
//!
//! Positions are rounded to 1/256 of a pixel, so that two triangles that
//! share an edge never leave a hole nor draw a pixel twice. Rows are given
//! from the bottom up, as OpenGL counts them. The image is cut in strips of
//! [`STRIP`] rows, which several threads may draw at once: each has its own
//! rows, and the triangles of a strip are always drawn in order.

use crate::format::{Kind, Pixels};
use crate::gl;
use crate::glsl::types::Base;
use crate::program::Program;
use crate::texture::{Image, Unit, encode};
use crate::vm::{LANES, Lane, Machine, Meter};

pub(crate) const STRIP: u32 = 16;
/// Steps of a position in a pixel.
const FINE: i64 = 256;
/// Samples of a pixel, in steps from its corner: those of Direct3D, which
/// browsers use too.
const SAMPLES: [(i64, i64); 4] = [(96, 224), (224, 160), (32, 96), (160, 32)];
const CENTER: [(i64, i64); 1] = [(128, 128)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StencilFace {
    pub(crate) test: u32,
    pub(crate) reference: i32,
    pub(crate) read_mask: u32,
    pub(crate) write_mask: u32,
    pub(crate) fail: u32,
    pub(crate) depth_fail: u32,
    pub(crate) pass: u32,
}

impl Default for StencilFace {
    fn default() -> Self {
        Self {
            test: gl::ALWAYS,
            reference: 0,
            read_mask: u32::MAX,
            write_mask: u32::MAX,
            fail: gl::KEEP,
            depth_fail: gl::KEEP,
            pass: gl::KEEP,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Blend {
    /// Equations of the color and of the opacity.
    pub(crate) equation: [u32; 2],
    pub(crate) source: [u32; 2],
    pub(crate) destination: [u32; 2],
    pub(crate) constant: [f32; 4],
}

/// Settings of the context that drawing depends on.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub(crate) viewport: [i32; 4],
    pub(crate) depth_range: [f32; 2],
    pub(crate) scissor: Option<[i32; 4]>,
    pub(crate) depth_test: Option<u32>,
    pub(crate) depth_mask: bool,
    /// Front and back.
    pub(crate) stencil: Option<[StencilFace; 2]>,
    pub(crate) blend: Option<Blend>,
    pub(crate) color_mask: [bool; 4],
    /// Faces that are not drawn: front, back.
    pub(crate) cull: [bool; 2],
    pub(crate) clockwise: bool,
    pub(crate) polygon_offset: Option<(f32, f32)>,
    pub(crate) alpha_to_coverage: bool,
    /// Samples kept by `sampleCoverage`.
    pub(crate) coverage: u8,
}

/// Images drawn to. They all have the same size and number of samples.
pub(crate) struct Targets<'a> {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) samples: u32,
    /// By rank of output of the shader.
    pub(crate) colors: Vec<Option<(&'a mut Image, usize)>>,
    /// Image and first sample of the layer.
    pub(crate) depth: Option<(&'a mut Image, usize)>,
    pub(crate) stencil: Option<(&'a mut Image, usize)>,
}

/// A vertex after its shader: position, then the varyings.
pub(crate) type Vertex<'a> = &'a [f32];

/// Plane `a x + b y + c`.
#[derive(Clone, Copy, Debug, Default)]
struct Plane([f32; 3]);

impl Plane {
    #[inline(always)]
    fn at(&self, x: f32, y: f32) -> f32 {
        self.0[0] * x + self.0[1] * y + self.0[2]
    }
}

/// `a x + b y + c`, positive inside.
#[derive(Clone, Copy, Debug)]
struct Edge {
    a: i64,
    b: i64,
    c: i64,
}

#[derive(Clone, Debug)]
struct Triangle {
    edges: [Edge; 3],
    /// Pixels it may touch: left, bottom, right, top (excluded).
    bounds: [i32; 4],
    /// Corner the planes are relative to.
    origin: (f32, f32),
    depth: Plane,
    /// Inverse of `w`.
    inverse: Plane,
    /// First of its planes among those of the varyings.
    varyings: usize,
    front: bool,
}

/// Triangles waiting to be drawn.
pub(crate) struct Queue {
    triangles: Vec<Triangle>,
    planes: Vec<Plane>,
    /// Number of smooth components, then of flat ones.
    smooth: usize,
    flat: usize,
    /// Sum of the areas of their bounds.
    area: u64,
}

/// Area where pixels may be written: left, bottom, right, top.
pub(crate) fn clip_area(state: &State, width: u32, height: u32) -> [i32; 4] {
    let (w, h) = (width.cast_signed(), height.cast_signed());
    let mut area = [0, 0, w, h];
    let mut cut = |[x, y, w, h]: [i32; 4]| {
        area[0] = area[0].max(x);
        area[1] = area[1].max(y);
        area[2] = area[2].min(x.saturating_add(w));
        area[3] = area[3].min(y.saturating_add(h));
    };
    if let Some(scissor) = state.scissor {
        cut(scissor);
    }
    area
}

/// Same, for primitives, which also stay in the viewport: clipping leaves
/// them a margin around it, and points may be larger than what is left.
pub(crate) fn draw_area(state: &State, width: u32, height: u32) -> [i32; 4] {
    let area = clip_area(state, width, height);
    let [x, y, w, h] = state.viewport;
    [
        area[0].max(x),
        area[1].max(y),
        area[2].min(x.saturating_add(w)),
        area[3].min(y.saturating_add(h)),
    ]
}

impl Queue {
    pub(crate) fn new(smooth: usize, flat: usize) -> Self {
        Self {
            triangles: Vec::new(),
            planes: Vec::new(),
            smooth,
            flat,
            area: 0,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.triangles.len()
    }

    pub(crate) fn clear(&mut self) {
        self.triangles.clear();
        self.planes.clear();
        self.area = 0;
    }

    /// Adds a triangle whose vertices are in front of the eye. `flat` is the
    /// vertex that gives the components that are not interpolated. `filled`:
    /// a real triangle, not a part of a line or of a point.
    pub(crate) fn push(
        &mut self,
        state: &State,
        area: [i32; 4],
        vertices: [Vertex<'_>; 3],
        flat: Vertex<'_>,
        filled: Option<bool>,
    ) {
        let [vx, vy, vw, vh] = state.viewport.map(|v| v as f32);
        let [near, far] = state.depth_range;
        let mut points = [(0i64, 0i64); 3];
        let mut window = [[0.0f32; 4]; 3];
        for ((v, point), window) in vertices.iter().zip(&mut points).zip(&mut window) {
            let inverse = 1.0 / v[3];
            let x = (v[0] * inverse * 0.5 + 0.5) * vw + vx;
            let y = (v[1] * inverse * 0.5 + 0.5) * vh + vy;
            let z = (v[2] * inverse) * (far - near) * 0.5 + (near + far) * 0.5;
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                return;
            }
            // Clipping keeps positions within a few times the viewport.
            let limit = 1.0e6;
            *point = (fine(x.clamp(-limit, limit)), fine(y.clamp(-limit, limit)));
            *window = [x, y, z, inverse];
        }
        let double_area = (points[1].0 - points[0].0) * (points[2].1 - points[0].1)
            - (points[2].0 - points[0].0) * (points[1].1 - points[0].1);
        if double_area == 0 {
            return;
        }
        let counterclockwise = double_area > 0;
        let front = filled.unwrap_or(counterclockwise != state.clockwise);
        if filled.is_none() && state.cull[usize::from(!front)] {
            return;
        }
        let order = if counterclockwise {
            [0, 1, 2]
        } else {
            [0, 2, 1]
        };
        let corners = order.map(|i| points[i]);

        let low = |f: fn(&(i64, i64)) -> i64| corners.iter().map(f).min().unwrap_or(0);
        let high = |f: fn(&(i64, i64)) -> i64| corners.iter().map(f).max().unwrap_or(0);
        let pixel = |v: i64| i32::try_from(v.div_euclid(FINE)).unwrap_or(0);
        let bounds = [
            pixel(low(|p| p.0)).max(area[0]),
            pixel(low(|p| p.1)).max(area[1]),
            (pixel(high(|p| p.0)) + 1).min(area[2]),
            (pixel(high(|p| p.1)) + 1).min(area[3]),
        ];
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return;
        }
        let edges = [0, 1, 2].map(|i| {
            let (p, q) = (corners[i], corners[(i + 1) % 3]);
            let (a, b) = (p.1 - q.1, q.0 - p.0);
            // A point on an edge belongs to the triangle on its right, or
            // below it.
            let inclusive = a > 0 || (a == 0 && b < 0);
            Edge {
                a,
                b,
                c: -(a * p.0 + b * p.1) - i64::from(!inclusive),
            }
        });

        // Planes, relative to the first corner for the sake of precision.
        let origin = (window[0][0], window[0][1]);
        let (x1, y1) = (window[1][0] - origin.0, window[1][1] - origin.1);
        let (x2, y2) = (window[2][0] - origin.0, window[2][1] - origin.1);
        let determinant = x1 * y2 - x2 * y1;
        let scale = if determinant == 0.0 {
            0.0
        } else {
            1.0 / determinant
        };
        let plane = |v: [f32; 3]| {
            let (d1, d2) = (v[1] - v[0], v[2] - v[0]);
            Plane([
                (d1 * y2 - d2 * y1) * scale,
                (d2 * x1 - d1 * x2) * scale,
                v[0],
            ])
        };
        let mut depth = plane([window[0][2], window[1][2], window[2][2]]);
        if let Some((factor, units)) = state.polygon_offset.filter(|_| filled.is_none()) {
            let slope = depth.0[0].abs().max(depth.0[1].abs());
            depth.0[2] += factor * slope + units * (1.0 / 16_777_216.0);
        }
        let inverse = plane([window[0][3], window[1][3], window[2][3]]);
        let varyings = self.planes.len();
        let smooth = 4..4 + self.smooth;
        let [a, b, c] = vertices.map(|v| &v[smooth.clone()]);
        for ((a, b), c) in a.iter().zip(b).zip(c) {
            self.planes.push(plane([
                a * window[0][3],
                b * window[1][3],
                c * window[2][3],
            ]));
        }
        let constant = &flat[smooth.end..smooth.end + self.flat];
        self.planes
            .extend(constant.iter().map(|v| Plane([0.0, 0.0, *v])));
        self.area += u64::from((bounds[2] - bounds[0]).cast_unsigned())
            * u64::from((bounds[3] - bounds[1]).cast_unsigned());
        self.triangles.push(Triangle {
            edges,
            bounds,
            origin,
            depth,
            inverse,
            varyings,
            front,
        });
    }
}

#[expect(clippy::cast_possible_truncation, reason = "bounded by the caller")]
fn fine(v: f32) -> i64 {
    (f64::from(v) * 256.0).round_ties_even() as i64
}

/// Rows of an image, from `first` samples on.
enum ColorRows<'a> {
    U8(&'a mut [[u8; 4]]),
    F32(&'a mut [[f32; 4]]),
    I32(&'a mut [[u32; 4]]),
}

struct ColorStrip<'a> {
    rows: ColorRows<'a>,
    /// Components that may be written.
    mask: [bool; 4],
    srgb: bool,
    unorm: bool,
}

/// Rows of the targets that one thread draws.
struct Strip<'a> {
    /// First row, and the next strip's.
    rows: (i32, i32),
    triangles: Vec<u32>,
    colors: Vec<Option<ColorStrip<'a>>>,
    depth: Option<&'a mut [f32]>,
    stencil: Option<&'a mut [u8]>,
}

/// What a draw needs besides its targets.
pub(crate) struct Job<'a> {
    pub(crate) program: &'a Program,
    pub(crate) uniforms: &'a [u32],
    pub(crate) units: &'a [Unit<'a>],
    pub(crate) state: &'a State,
    pub(crate) threads: usize,
    pub(crate) meter: &'a Meter,
}

fn strips<'a>(targets: &'a mut Targets<'_>, state: &State, queue: &Queue) -> Vec<Strip<'a>> {
    let row = targets.width as usize * targets.samples as usize;
    let size = row * targets.height as usize;
    let length = row * STRIP as usize;
    let count = targets.height.div_ceil(STRIP) as usize;
    let mut out: Vec<Strip<'_>> = (0..count)
        .map(|i| {
            let first = i32::try_from(i).unwrap_or(0) * STRIP.cast_signed();
            Strip {
                rows: (
                    first,
                    (first + STRIP.cast_signed()).min(targets.height.cast_signed()),
                ),
                triangles: Vec::new(),
                colors: Vec::new(),
                depth: None,
                stencil: None,
            }
        })
        .collect();
    for (rank, triangle) in queue.triangles.iter().enumerate() {
        let strip = |y: i32| (y.max(0) / STRIP.cast_signed()) as usize;
        for strip in &mut out[strip(triangle.bounds[1])..=strip(triangle.bounds[3] - 1)] {
            strip.triangles.push(u32::try_from(rank).unwrap_or(0));
        }
    }
    for target in &mut targets.colors {
        let Some((image, first)) = target else {
            out.iter_mut().for_each(|s| s.colors.push(None));
            continue;
        };
        let format = image.format;
        let mask = std::array::from_fn(|c| state.color_mask[c] && format.channels & (1 << c) != 0);
        let srgb = format.srgb;
        let unorm = matches!(format.kind, Kind::Unorm);
        let make = |rows| {
            Some(ColorStrip {
                rows,
                mask,
                srgb,
                unorm,
            })
        };
        let range = *first..*first + size;
        match &mut image.pixels {
            Pixels::U8(p) => p[range]
                .chunks_mut(length)
                .zip(&mut out)
                .for_each(|(p, s)| s.colors.push(make(ColorRows::U8(p)))),
            Pixels::F32(p) => p[range]
                .chunks_mut(length)
                .zip(&mut out)
                .for_each(|(p, s)| s.colors.push(make(ColorRows::F32(p)))),
            Pixels::I32(p) => p[range]
                .chunks_mut(length)
                .zip(&mut out)
                .for_each(|(p, s)| s.colors.push(make(ColorRows::I32(p)))),
            Pixels::Depth(..) => out.iter_mut().for_each(|s| s.colors.push(None)),
        }
    }
    // Depth and stencil often are the two halves of one image: the caller
    // then gives it as `depth` only.
    let mut both = |image: &'a mut Image, first: usize, depth: bool, stencil: bool| {
        if let Pixels::Depth(d, s) = &mut image.pixels {
            if depth && d.len() >= first + size {
                let parts = d[first..first + size].chunks_mut(length);
                parts.zip(&mut out).for_each(|(p, s)| s.depth = Some(p));
            }
            if stencil && s.len() >= first + size {
                let parts = s[first..first + size].chunks_mut(length);
                parts.zip(&mut out).for_each(|(p, s)| s.stencil = Some(p));
            }
        }
    };
    let alone = targets.stencil.is_none();
    if let Some((image, first)) = &mut targets.depth {
        both(image, *first, true, alone);
    }
    if let Some((image, first)) = &mut targets.stencil {
        both(image, *first, false, true);
    }
    out.retain(|s| !s.triangles.is_empty());
    out
}

/// Result of a draw.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Outcome {
    /// A sample passed every test.
    pub(crate) passed: bool,
    /// The budget ran out: the shader may never end.
    pub(crate) exhausted: bool,
}

/// Draws the triangles of `queue`.
pub(crate) fn draw(queue: &Queue, targets: &mut Targets<'_>, job: &Job<'_>) -> Outcome {
    if queue.triangles.is_empty() {
        return Outcome::default();
    }
    let (width, samples) = (targets.width, targets.samples);
    let strips = strips(targets, job.state, queue);
    // Instructions times fragments: below that, a thread costs more than it
    // saves.
    let cost = queue
        .area
        .saturating_mul(job.program.fragment.code.body.len() as u64 + 10)
        .saturating_add(queue.triangles.len() as u64 * 1000);
    let threads = if cost < 2_000_000 {
        1
    } else {
        job.threads.min(strips.len()).max(1)
    };
    let waiting = std::sync::Mutex::new(strips.into_iter());
    let work = || {
        let mut painter = Painter::new(queue, job, width, samples);
        loop {
            let next = waiting.lock().ok().and_then(|mut w| w.next());
            let Some(strip) = next else { break };
            painter.strip(strip);
            if painter.outcome.exhausted {
                break;
            }
        }
        painter.outcome
    };
    if threads == 1 {
        return work();
    }
    std::thread::scope(|scope| {
        let others: Vec<_> = (1..threads)
            // Without a thread, the others do its part.
            .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        let mut outcome = work();
        for other in others {
            let Ok(other) = other.join() else {
                outcome.exhausted = true;
                continue;
            };
            outcome.passed |= other.passed;
            outcome.exhausted |= other.exhausted;
        }
        outcome
    })
}

/// Four pixels side by side, part of a triangle.
#[derive(Clone, Copy, Default)]
struct Quad {
    x: i32,
    y: i32,
    triangle: u32,
    /// Samples covered in each pixel.
    coverage: [u8; 4],
}

const QUADS: usize = LANES / 4;

struct Painter<'a> {
    queue: &'a Queue,
    job: &'a Job<'a>,
    machine: Machine<'a>,
    width: i32,
    samples: usize,
    positions: &'static [(i64, i64)],
    quads: [Quad; QUADS],
    count: usize,
    /// Tests are made before the shader, which cannot change their result.
    early: bool,
    outcome: Outcome,
}

/// Values of the quad `(x, y)`, in the order of the lanes.
const CORNERS: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];

impl<'a> Painter<'a> {
    fn new(queue: &'a Queue, job: &'a Job<'a>, width: u32, samples: u32) -> Self {
        let shader = &job.program.fragment;
        Self {
            queue,
            job,
            machine: Machine::new(&shader.code, job.uniforms, job.meter),
            width: width.cast_signed(),
            samples: samples as usize,
            positions: if samples == 1 { &CENTER } else { &SAMPLES },
            quads: [Quad::default(); QUADS],
            count: 0,
            early: !shader.discards
                && shader.special.frag_depth.is_none()
                && !(job.state.alpha_to_coverage && samples > 1),
            outcome: Outcome::default(),
        }
    }

    fn strip(&mut self, mut strip: Strip<'_>) {
        for rank in std::mem::take(&mut strip.triangles) {
            self.triangle(rank, &mut strip);
            if self.outcome.exhausted {
                return;
            }
        }
        self.flush(&mut strip);
    }

    fn triangle(&mut self, rank: u32, strip: &mut Strip<'_>) {
        // Blocks of 8 × 2 pixels: most are entirely in or out.
        const BLOCK: i32 = 8;
        let triangle = &self.queue.triangles[rank as usize];
        let [left, bottom, right, top] = triangle.bounds;
        let (bottom, top) = (bottom.max(strip.rows.0), top.min(strip.rows.1));
        let edges = triangle.edges;
        // A block takes about 5 ns, and a strip has few rows of them.
        let blocks = (right - left) / BLOCK + 1;
        if !self
            .machine
            .spend(u64::from(blocks.cast_unsigned()) * 2 + 4)
        {
            self.outcome.exhausted = true;
            return;
        }
        let all = (1u8 << self.samples) - 1;
        // What each sample adds to the value of an edge at the corner of its
        // pixel.
        let mut shifts = [[0i64; 3]; 4];
        for (shift, (sx, sy)) in shifts.iter_mut().zip(self.positions) {
            *shift = edges.map(|e| e.a * sx + e.b * sy);
        }
        let shifts = &shifts[..self.samples];
        let mut y = bottom & !1;
        while y < top {
            let mut x = left & !(BLOCK - 1);
            while x < right {
                let (fx, fy) = (i64::from(x) * FINE, i64::from(y) * FINE);
                let (w, h) = (i64::from(BLOCK) * FINE, 2 * FINE);
                let mut inside = true;
                let mut outside = false;
                for e in &edges {
                    let corner = e.a * fx + e.b * fy + e.c;
                    let high = corner + e.a.max(0) * w + e.b.max(0) * h;
                    let low = corner + e.a.min(0) * w + e.b.min(0) * h;
                    outside |= high < 0;
                    inside &= low >= 0;
                }
                if outside {
                    x += BLOCK;
                    continue;
                }
                inside &= x >= left && x + BLOCK <= right && y >= bottom && y + 2 <= top;
                let first = x.max(left & !1);
                for qx in (first..right.min(x + BLOCK)).step_by(2) {
                    let coverage = if inside {
                        [all; 4]
                    } else {
                        CORNERS.map(|(dx, dy)| {
                            let (px, py) = (qx + dx, y + dy);
                            if px < left || px >= right || py < bottom || py >= top {
                                return 0;
                            }
                            let (px, py) = (i64::from(px) * FINE, i64::from(py) * FINE);
                            let [a, b, c] = edges.map(|e| e.a * px + e.b * py + e.c);
                            let mut mask = 0;
                            for (i, shift) in shifts.iter().enumerate() {
                                // Negative as soon as one of them is.
                                let out = (a + shift[0]) | (b + shift[1]) | (c + shift[2]);
                                mask |= u8::from(out >= 0) << i;
                            }
                            mask
                        })
                    };
                    if coverage != [0; 4] {
                        if !self.machine.spend(self.samples as u64) {
                            self.outcome.exhausted = true;
                            return;
                        }
                        self.quad(
                            Quad {
                                x: qx,
                                y,
                                triangle: rank,
                                coverage,
                            },
                            strip,
                        );
                    }
                }
                x += BLOCK;
            }
            y += 2;
        }
    }

    fn quad(&mut self, mut quad: Quad, strip: &mut Strip<'_>) {
        if self.samples > 1 {
            quad.coverage = quad.coverage.map(|c| c & self.job.state.coverage);
        }
        if self.early {
            let triangle = &self.queue.triangles[quad.triangle as usize];
            let mut any = 0;
            for (lane, (dx, dy)) in CORNERS.iter().enumerate() {
                if quad.coverage[lane] != 0 {
                    let at = (quad.x + dx, quad.y + dy);
                    quad.coverage[lane] = self.test(strip, triangle, at, quad.coverage[lane], None);
                    any |= quad.coverage[lane];
                }
            }
            if any == 0 {
                return;
            }
            self.outcome.passed = true;
        }
        self.quads[self.count] = quad;
        self.count += 1;
        if self.count == QUADS {
            self.flush(strip);
        }
    }

    /// Rank of the first sample of a pixel in the strip.
    fn rank(&self, strip: &Strip<'_>, (x, y): (i32, i32)) -> usize {
        ((y - strip.rows.0) as usize * self.width as usize + x as usize) * self.samples
    }

    /// Stencil and depth tests: the samples that pass.
    fn test(
        &self,
        strip: &mut Strip<'_>,
        triangle: &Triangle,
        (x, y): (i32, i32),
        coverage: u8,
        written: Option<f32>,
    ) -> u8 {
        let state = self.job.state;
        let depth_test = state.depth_test.filter(|_| strip.depth.is_some());
        let stencil = state.stencil.filter(|_| strip.stencil.is_some());
        if depth_test.is_none() && stencil.is_none() {
            return coverage;
        }
        let first = self.rank(strip, (x, y));
        let mut out = 0;
        let [near, far] = state.depth_range;
        for (i, (sx, sy)) in self.positions.iter().enumerate() {
            if coverage & (1 << i) == 0 {
                continue;
            }
            let at = first + i;
            let face = stencil.map(|s| s[usize::from(!triangle.front)]);
            let current = strip.stencil.as_ref().map_or(0, |s| s[at]);
            let stencil_passes = face.is_none_or(|f| {
                let reference = f.reference.clamp(0, 255).cast_unsigned() & f.read_mask;
                let value = u32::from(current) & f.read_mask;
                #[expect(clippy::cast_precision_loss, reason = "two bytes")]
                let (reference, value) = ((reference & 255) as f32, value as f32);
                compares(f.test, reference, value)
            });
            let z = written.unwrap_or_else(|| {
                let dx = x as f32 + *sx as f32 / 256.0 - triangle.origin.0;
                let dy = y as f32 + *sy as f32 / 256.0 - triangle.origin.1;
                triangle.depth.at(dx, dy)
            });
            let z = z.clamp(near.min(far), near.max(far));
            let depth_passes = match (depth_test, &strip.depth) {
                (Some(test), Some(depth)) => compares(test, z, depth[at]),
                _ => true,
            };
            if let (Some(f), Some(s)) = (face, &mut strip.stencil) {
                let action = if !stencil_passes {
                    f.fail
                } else if !depth_passes {
                    f.depth_fail
                } else {
                    f.pass
                };
                let new = match action {
                    gl::REPLACE => u8::try_from(f.reference.clamp(0, 255)).unwrap_or(255),
                    gl::INCR => current.saturating_add(1),
                    gl::DECR => current.saturating_sub(1),
                    gl::INVERT => !current,
                    gl::INCR_WRAP => current.wrapping_add(1),
                    gl::DECR_WRAP => current.wrapping_sub(1),
                    0 => 0,
                    _ => current,
                };
                let mask = (f.write_mask & 255) as u8;
                s[at] = (new & mask) | (current & !mask);
            }
            if stencil_passes && depth_passes {
                out |= 1 << i;
                if let Some(depth) = strip
                    .depth
                    .as_mut()
                    .filter(|_| depth_test.is_some() && state.depth_mask)
                {
                    depth[at] = z;
                }
            }
        }
        out
    }

    /// Runs the shader for the waiting pixels.
    fn flush(&mut self, strip: &mut Strip<'_>) {
        let count = std::mem::take(&mut self.count);
        if count == 0 {
            return;
        }
        let program = self.job.program;
        let shader = &program.fragment;
        // What is read before the shader and written after it.
        let writes = program.outputs.iter().flatten().count() * self.samples;
        if !self
            .machine
            .spend((10 + program.varyings.len() * 2 + writes * 15) as u64)
        {
            self.outcome.exhausted = true;
            return;
        }
        let mut px = [0.0f32; LANES];
        let mut py = [0.0f32; LANES];
        for (q, quad) in self.quads[..count].iter().enumerate() {
            for (i, (dx, dy)) in CORNERS.iter().enumerate() {
                px[q * 4 + i] = (quad.x + dx) as f32 + 0.5;
                py[q * 4 + i] = (quad.y + dy) as f32 + 0.5;
            }
        }
        // Position relative to the corner of each triangle.
        let (mut rx, mut ry) = (px, py);
        let mut w = [0.0f32; LANES];
        let triangles: [&Triangle; QUADS] = std::array::from_fn(|q| {
            let rank = self.quads[q.min(count - 1)].triangle;
            &self.queue.triangles[rank as usize]
        });
        for (q, triangle) in triangles.iter().enumerate() {
            for lane in q * 4..q * 4 + 4 {
                rx[lane] -= triangle.origin.0;
                ry[lane] -= triangle.origin.1;
                w[lane] = 1.0 / triangle.inverse.at(rx[lane], ry[lane]);
            }
        }
        for (rank, register) in program.varyings.iter().enumerate() {
            let out = &mut self.machine.registers[*register as usize];
            let flat = rank >= self.queue.smooth;
            for (q, triangle) in triangles.iter().enumerate() {
                let plane = self.queue.planes[triangle.varyings + rank];
                for lane in q * 4..q * 4 + 4 {
                    out[lane] = if flat {
                        plane.0[2].to_bits()
                    } else {
                        (plane.at(rx[lane], ry[lane]) * w[lane]).to_bits()
                    };
                }
            }
        }
        if let Some(first) = shader.special.frag_coord {
            let first = first as usize;
            let registers = &mut self.machine.registers;
            registers[first] = px.map(f32::to_bits);
            registers[first + 1] = py.map(f32::to_bits);
            for lane in 0..LANES {
                let triangle = triangles[lane / 4];
                registers[first + 2][lane] = triangle
                    .depth
                    .at(rx[lane], ry[lane])
                    .clamp(0.0, 1.0)
                    .to_bits();
                registers[first + 3][lane] = (1.0 / w[lane]).to_bits();
            }
        }
        if let Some(register) = shader.special.front_facing {
            for (lane, out) in self.machine.registers[register as usize]
                .iter_mut()
                .enumerate()
            {
                *out = if triangles[lane / 4].front {
                    u32::MAX
                } else {
                    0
                };
            }
        }
        let active = std::array::from_fn(|lane| if lane < count * 4 { u32::MAX } else { 0 });
        let finished = self
            .machine
            .run(&shader.code, active, self.job.uniforms, self.job.units);
        if !finished {
            self.outcome.exhausted = true;
            return;
        }

        let mut coverage = [0u8; LANES];
        for (q, quad) in self.quads[..count].iter().enumerate() {
            coverage[q * 4..q * 4 + 4].copy_from_slice(&quad.coverage);
        }
        if shader.discards {
            for (c, k) in coverage.iter_mut().zip(self.machine.killed()) {
                *c &= !(*k as u8);
            }
        }
        if self.job.state.alpha_to_coverage
            && self.samples > 1
            && let Some(Some(output)) = program.outputs.first()
            && let Some(alpha) = output.registers[3]
        {
            for (c, alpha) in coverage
                .iter_mut()
                .zip(&self.machine.registers[alpha as usize])
            {
                let alpha = f32::from_bits(*alpha);
                *c &= match alpha {
                    a if a >= 0.875 => 0b1111,
                    a if a >= 0.625 => 0b0111,
                    a if a >= 0.375 => 0b0101,
                    a if a >= 0.125 => 0b0001,
                    _ => 0,
                };
            }
        }
        if !self.early {
            for lane in 0..count * 4 {
                if coverage[lane] == 0 {
                    continue;
                }
                let quad = self.quads[lane / 4];
                let (dx, dy) = CORNERS[lane % 4];
                let depth = shader
                    .special
                    .frag_depth
                    .map(|r| f32::from_bits(self.machine.registers[r as usize][lane]));
                let at = (quad.x + dx, quad.y + dy);
                coverage[lane] = self.test(strip, triangles[lane / 4], at, coverage[lane], depth);
                self.outcome.passed |= coverage[lane] != 0;
            }
        }
        self.write(strip, count, &coverage);
    }

    /// Writes the colors of the shader to the covered samples.
    fn write(&self, strip: &mut Strip<'_>, count: usize, coverage: &[u8; LANES]) {
        let program = self.job.program;
        let all = (1u8 << self.samples) - 1;
        let zero = [0; LANES];
        for (rank, output) in program.outputs.iter().enumerate() {
            let Some(output) = output else { continue };
            let ranks: [usize; LANES] = std::array::from_fn(|lane| {
                if lane >= count * 4 || coverage[lane] == 0 {
                    return 0;
                }
                let quad = self.quads[lane / 4];
                let (dx, dy) = CORNERS[lane % 4];
                self.rank(strip, (quad.x + dx, quad.y + dy))
            });
            let Some(Some(target)) = strip.colors.get_mut(rank) else {
                continue;
            };
            let c: [&Lane; 4] = output
                .registers
                .map(|r| r.map_or(&zero, |r| &self.machine.registers[r as usize]));
            let lanes = (0..count * 4).filter(|lane| coverage[*lane] != 0);
            let blend = self.job.state.blend.filter(|_| output.base == Base::Float);
            let full = target.mask == [true; 4];
            let floats = |lane: usize| c.map(|c| f32::from_bits(c[lane]));
            match &mut target.rows {
                ColorRows::U8(rows) => {
                    for lane in lanes {
                        let at = ranks[lane];
                        let color = floats(lane);
                        if let Some(blend) = &blend {
                            let color = color.map(|c| c.clamp(0.0, 1.0));
                            for s in 0..self.samples {
                                if coverage[lane] & (1 << s) == 0 {
                                    continue;
                                }
                                let pixel = &mut rows[at + s];
                                let under = if target.srgb {
                                    let mut under = pixel.map(|c| f32::from(c) / 255.0);
                                    under[..3].iter_mut().for_each(|c| *c = linear(*c));
                                    under
                                } else {
                                    pixel.map(|c| f32::from(c) * (1.0 / 255.0))
                                };
                                let mixed = encode(mixed(blend, color, under), target.srgb);
                                put(pixel, mixed, &target.mask);
                            }
                            continue;
                        }
                        let color = encode(color, target.srgb);
                        if full && coverage[lane] == all {
                            rows[at..at + self.samples].fill(color);
                            continue;
                        }
                        for s in (0..self.samples).filter(|s| coverage[lane] & (1 << s) != 0) {
                            put(&mut rows[at + s], color, &target.mask);
                        }
                    }
                }
                ColorRows::F32(rows) => {
                    for lane in lanes {
                        let mut color = floats(lane);
                        if target.unorm {
                            color = color.map(|c| c.clamp(0.0, 1.0));
                        }
                        for s in (0..self.samples).filter(|s| coverage[lane] & (1 << s) != 0) {
                            let pixel = &mut rows[ranks[lane] + s];
                            let color = match &blend {
                                Some(blend) => mixed(blend, color, *pixel),
                                None => color,
                            };
                            put(pixel, color, &target.mask);
                        }
                    }
                }
                ColorRows::I32(rows) => {
                    for lane in lanes {
                        let color = c.map(|c| c[lane]);
                        for s in (0..self.samples).filter(|s| coverage[lane] & (1 << s) != 0) {
                            put(&mut rows[ranks[lane] + s], color, &target.mask);
                        }
                    }
                }
            }
        }
    }
}

fn put<T: Copy>(pixel: &mut [T; 4], color: [T; 4], mask: &[bool; 4]) {
    for ((p, c), m) in pixel.iter_mut().zip(color).zip(mask) {
        if *m {
            *p = c;
        }
    }
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn compares(test: u32, value: f32, stored: f32) -> bool {
    match test {
        gl::LESS => value < stored,
        gl::LEQUAL => value <= stored,
        gl::GREATER => value > stored,
        gl::GEQUAL => value >= stored,
        gl::EQUAL => value == stored,
        gl::NOTEQUAL => value != stored,
        gl::ALWAYS => true,
        _ => false,
    }
}

/// Factor of component `i` of a color.
fn factor(name: u32, i: usize, over: &[f32; 4], under: &[f32; 4], constant: &[f32; 4]) -> f32 {
    match name {
        gl::ONE => 1.0,
        gl::SRC_COLOR => over[i],
        gl::ONE_MINUS_SRC_COLOR => 1.0 - over[i],
        gl::SRC_ALPHA => over[3],
        gl::ONE_MINUS_SRC_ALPHA => 1.0 - over[3],
        gl::DST_COLOR => under[i],
        gl::ONE_MINUS_DST_COLOR => 1.0 - under[i],
        gl::DST_ALPHA => under[3],
        gl::ONE_MINUS_DST_ALPHA => 1.0 - under[3],
        gl::CONSTANT_COLOR => constant[i],
        gl::ONE_MINUS_CONSTANT_COLOR => 1.0 - constant[i],
        gl::CONSTANT_ALPHA => constant[3],
        gl::ONE_MINUS_CONSTANT_ALPHA => 1.0 - constant[3],
        gl::SRC_ALPHA_SATURATE if i == 3 => 1.0,
        gl::SRC_ALPHA_SATURATE => over[3].min(1.0 - under[3]),
        _ => 0.0,
    }
}

fn mixed(blend: &Blend, over: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let part = usize::from(i == 3);
        let s = over[i] * factor(blend.source[part], i, &over, &under, &blend.constant);
        let d = under[i] * factor(blend.destination[part], i, &over, &under, &blend.constant);
        match blend.equation[part] {
            gl::FUNC_SUBTRACT => s - d,
            gl::FUNC_REVERSE_SUBTRACT => d - s,
            gl::MIN => over[i].min(under[i]),
            gl::MAX => over[i].max(under[i]),
            _ => s + d,
        }
    })
}
