//! Whole draws, from the shader text to the pixels.

use crate::{Context, Object, Options, Pool, ReadTarget, Texels, UniformData, Vertices, gl};

const OPTIONS: Options = Options {
    version_2: false,
    alpha: true,
    depth: true,
    stencil: true,
    antialias: false,
    premultiplied: true,
    preserve: false,
};
const NEW: Options = Options {
    version_2: true,
    ..OPTIONS
};
const FLAT_VERTEX: &str = "attribute vec4 p; void main() { gl_Position = p; }";

fn context(options: Options, side: u32) -> Context {
    Context::new(options, side, side, &Pool::default()).expect("context")
}

fn bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn program(c: &mut Context, vertex: &str, fragment: &str) -> u32 {
    let id = c.create(Object::Program);
    for (kind, source) in [(gl::VERTEX_SHADER, vertex), (gl::FRAGMENT_SHADER, fragment)] {
        let shader = c.create_shader(kind);
        c.shader_source(shader, source.to_owned());
        c.compile_shader(shader);
        assert_eq!(c.shader_log(shader), Some(""), "{source}");
        c.attach_shader(id, shader);
    }
    c.link_program(id);
    assert_eq!(c.program_log(id), Some(""));
    c.use_program(id);
    id
}

fn attribute(c: &mut Context, location: u32, size: u32, values: &[f32]) {
    let buffer = c.create(Object::Buffer);
    c.bind_buffer(gl::ARRAY_BUFFER, buffer);
    let data = bytes(values);
    c.buffer_data(gl::ARRAY_BUFFER, data.len(), &data, 0x88E4);
    c.attribute_pointer(location, size, gl::FLOAT, false, false, 0, 0);
    c.enable_attribute(location, true);
}

/// Two triangles that cover everything.
fn quad(c: &mut Context) {
    attribute(
        c,
        0,
        2,
        &[-1., -1., 1., -1., 1., 1., -1., -1., 1., 1., -1., 1.],
    );
}

fn pixel(c: &mut Context, x: i32, y: i32) -> [u8; 4] {
    let mut out = [9; 4];
    let target = ReadTarget::Bytes(&mut out);
    c.read_pixels([x, y, 1, 1], gl::RGBA, gl::UNSIGNED_BYTE, target);
    assert_eq!(c.take_error(), 0);
    out
}

/// Color that a fragment shader gives to the pixel (1, 2) of 8 × 8.
fn run(options: Options, fragment: &str) -> [u8; 4] {
    let mut c = context(options, 8);
    let vertex = if options.version_2 {
        "#version 300 es\nin vec4 p; out vec2 v; void main() { v = p.xy; gl_Position = p; }"
    } else {
        "attribute vec4 p; varying vec2 v; void main() { v = p.xy; gl_Position = p; }"
    };
    program(&mut c, vertex, fragment);
    quad(&mut c);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(c.take_error(), 0);
    pixel(&mut c, 1, 2)
}

fn old(body: &str) -> [u8; 4] {
    run(
        OPTIONS,
        &format!("precision highp float; varying vec2 v;\n{body}"),
    )
}

fn new(body: &str) -> [u8; 4] {
    run(
        NEW,
        &format!("#version 300 es\nprecision highp float; in vec2 v; out vec4 o; {body}"),
    )
}

#[test]
fn a_triangle_covers_its_pixels() {
    let mut c = context(OPTIONS, 8);
    program(
        &mut c,
        FLAT_VERTEX,
        "precision mediump float; uniform vec4 c; void main() { gl_FragColor = c; }",
    );
    let (location, link) = c.uniform_location(c_program(&c), "c").expect("location");
    c.uniform(
        (c_program(&c), link, location),
        UniformData::Float(4),
        &[1.0f32, 0.5, 0.0, 1.0].map(f32::to_bits),
    );
    attribute(&mut c, 0, 2, &[-1., -1., 1., -1., -1., 1.]);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 3), 1);
    assert_eq!(c.take_error(), 0);
    assert_eq!(pixel(&mut c, 0, 0), [255, 128, 0, 255]);
    assert_eq!(pixel(&mut c, 7, 7), [0; 4]);
    // Rows of the frame start from the top.
    let frame = c.take_frame().expect("frame");
    assert_eq!(frame.pixels[7 * 8 * 4..][..4], [255, 128, 0, 255]);
    assert_eq!(frame.pixels[7 * 4..8 * 4], [0; 4]);
    assert!(c.take_frame().is_none());
    // Once shown, the image is gone.
    assert_eq!(pixel(&mut c, 0, 0), [0; 4]);
}

fn c_program(c: &Context) -> u32 {
    (1..100)
        .find(|i| c.is(Object::Program, *i))
        .expect("program")
}

#[test]
fn shaders_compute() {
    // v is (-0.625, -0.375) there.
    assert_eq!(
        old("void main() { gl_FragColor = vec4(v * -1.0, 0.0, 1.0); }"),
        [159, 96, 0, 255]
    );
    let loops = "void main() { float s = 0.0; for (int i = 0; i < 10; i++) { if (i == 3) continue; \
        if (i > 5) break; s += float(i); } gl_FragColor = vec4(s / 255.0); }";
    assert_eq!(old(loops), [12; 4]);
    let calls = "float f(in float a, out float b) { b = a * 2.0; if (a > 1.0) return 7.0; return a; } \
        void main() { float b; float r = f(3.0, b); gl_FragColor = vec4(r, b, f(1.0, b), b) / 255.0; }";
    assert_eq!(old(calls), [7, 6, 1, 2]);
    let matrices = "void main() { mat3 m = mat3(1.0); m[2] = vec3(4.0, 5.0, 6.0); vec3 r = m * vec3(1.0, 2.0, 3.0); \
        gl_FragColor = vec4(r, m[2][1]) / 255.0; }";
    assert_eq!(old(matrices), [13, 17, 18, 5]);
    let structures = "struct S { vec2 a; float b[3]; }; void main() { S s; s.b[1] = 4.0; s.a = vec2(1.0, 2.0); \
        S t = s; int i = int(v.x * 0.0) + 1; gl_FragColor = vec4(t.a, t.b[i], 3.0) / 255.0; }";
    assert_eq!(old(structures), [1, 2, 4, 3]);
    let swizzle = "void main() { vec4 a = vec4(1.0, 2.0, 3.0, 4.0); a.zx = a.yw; a.y *= 2.0; gl_FragColor = a / 255.0; }";
    assert_eq!(old(swizzle), [4, 4, 2, 4]);
    let macros = "#define A(x, y) ((x) + y)\n#if defined(GL_ES) && A(1, 1) == 2\n#define C 9.0\n#else\n#error no\n#endif\n\
        void main() { gl_FragColor = vec4(C, A(1.0, 2.0), __VERSION__, __LINE__) / 255.0; }";
    assert_eq!(old(macros)[..3], [9, 3, 100]);
    assert_eq!(
        old("void main() { gl_FragColor = vec4(1.0); if (v.x < 0.0) discard; }"),
        [0; 4]
    );
    assert_eq!(
        old("void main() { gl_FragColor = gl_FragCoord / 255.0 * 2.0; }")[..2],
        [3, 5]
    );
    assert_eq!(
        old(
            "#extension GL_OES_standard_derivatives : enable\nvoid main() { gl_FragColor = vec4(dFdx(v.x), dFdy(v.y), fwidth(v.x), 1.0); }"
        ),
        [64, 64, 64, 255]
    );
}

#[test]
fn new_shaders_compute() {
    let integers = "void main() { uint a = 0xF0u; int b = -7; o = vec4(float((a >> 4u) ^ 3u), float(b / 2 + 10), \
        float(b % 4 + 10), float(bitCount_(7))) / 255.0; }";
    let source = format!(
        "int bitCount_(int n) {{ int c = 0; while (n != 0) {{ c += n & 1; n >>= 1; }} return c; }} {integers}"
    );
    assert_eq!(new(&source), [12, 7, 7, 3]);
    let switch = "void main() { int k = int(v.x * 0.0) + 2; float r = 0.0; switch (k) { case 1: r = 1.0; break; \
        case 2: r = 5.0; case 3: r += 1.0; break; default: r = 9.0; } o = vec4(r / 255.0); }";
    assert_eq!(new(switch), [6; 4]);
    let arrays = "const float t[4] = float[4](1.0, 2.0, 3.0, 4.0); void main() { int i = int(gl_FragCoord.x); \
        o = vec4(t[i], t.length(), t[3 - i], 0.0) / 255.0; }";
    assert_eq!(new(arrays), [2, 4, 3, 0]);
    let packing = "void main() { uint p = packHalf2x16(vec2(1.0, 0.5)); vec2 u = unpackHalf2x16(p); \
        o = vec4(u, intBitsToFloat(floatBitsToInt(0.25)), 1.0); }";
    assert_eq!(new(packing), [255, 128, 64, 255]);
}

/// Forty functions: the first one, then others that each have `body`, where
/// `@` stands for the one before.
fn tree(first: &str, body: &str, value: &str) -> String {
    let kind = first.split(' ').next().unwrap_or("");
    let mut source = format!("precision highp float; {first}\n");
    for i in 1..40 {
        let body = body.replace('@', &(i - 1).to_string());
        source += &format!("{kind} f{i}(float x) {{ {body} }}\n");
    }
    source + &format!("void main() {{ float r = {value}; gl_FragColor = vec4(r); }}")
}

#[test]
fn indexes_out_of_range_are_clamped_unless_they_are_constant() {
    for (index, expected) in [
        ("int m = -2147483647 - 1; i = m;", 1),
        ("int m = 7; i = m;", 3),
        ("int m = int(v.x * 0.0) - 5; i = m;", 1),
        ("int m = int(v.x * 0.0) + 5; i = m;", 3),
    ] {
        let source = format!(
            "void main() {{ float a[3]; a[0] = 1.0; a[1] = 2.0; a[2] = 3.0; int i; {index} \
             gl_FragColor = vec4(a[i] / 255.0); }}"
        );
        assert_eq!(old(&source), [expected; 4], "{index}");
        // Same, with a variable that is written only once.
        let source = source
            .replace("int i; ", "")
            .replace(" i = m", " int i = m");
        assert_eq!(old(&source), [expected; 4], "{index}");
    }
    let mut c = context(OPTIONS, 4);
    for index in ["3", "-1", "n", "1 + n / 2 * 2"] {
        let shader = c.create_shader(gl::FRAGMENT_SHADER);
        c.shader_source(
            shader,
            format!(
                "precision highp float; const int n = 3; \
                 void main() {{ float a[3]; a[0] = 1.0; gl_FragColor = vec4(a[{index}]); }}"
            ),
        );
        c.compile_shader(shader);
        assert_ne!(c.shader_log(shader), Some(""), "{index}");
    }
}

#[test]
fn primitives_stay_in_the_viewport() {
    let white = "void main() { gl_FragColor = vec4(1.0); }";
    let lit = |c: &mut Context| -> Vec<(i32, i32)> {
        let all = (0..64).map(|i| (i % 8, i / 8));
        all.filter(|(x, y)| pixel(c, *x, *y) == [255; 4]).collect()
    };
    let inside: Vec<_> = (0..64)
        .map(|i| (i % 8, i / 8))
        .filter(|(x, y)| (2..6).contains(x) && (1..4).contains(y))
        .collect();
    // A triangle much larger than the view, in a viewport of 4 × 3.
    let mut c = context(OPTIONS, 8);
    program(&mut c, FLAT_VERTEX, white);
    attribute(&mut c, 0, 2, &[-3., -3., 9., -3., -3., 9.]);
    c.set_area(false, [2, 1, 4, 3]);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 3), 1);
    assert_eq!(lit(&mut c), inside);
    // A point whose center is on the left of it: its right side shows.
    let mut c = context(OPTIONS, 8);
    program(
        &mut c,
        "void main() { gl_Position = vec4(-1.5, 0.0, 0.0, 1.0); gl_PointSize = 4.0; }",
        white,
    );
    c.set_area(false, [2, 0, 4, 8]);
    c.draw(gl::POINTS, Vertices::Arrays(0, 1), 1);
    assert_eq!(lit(&mut c), [(2, 2), (2, 3), (2, 4), (2, 5)]);
}

/// Each of these would take minutes or years.
#[test]
fn draws_too_long_lose_the_context() {
    let plain = "attribute vec4 p; void main() { gl_Position = p; }";
    let apart = "void main() { gl_Position = vec4(2.0); }";
    let point = "void main() { gl_Position = vec4(0.0, 0.0, 0.0, 1.0); gl_PointSize = 1.0; }";
    let white = "void main() { gl_FragColor = vec4(1.0); }";
    let most = i32::MAX;
    for (vertex, mode, count, instances) in [
        // Pixels, primitives, points, then vertices that draw nothing.
        (plain, gl::TRIANGLES, 6, 200_000),
        (plain, gl::TRIANGLES, 6, most),
        (point, gl::POINTS, most, 1),
        (apart, gl::POINTS, most, 1),
        (apart, gl::TRIANGLES, 3, most),
        (apart, gl::LINES, 36_249, 32_969),
    ] {
        let mut c = context(NEW, 64);
        program(&mut c, vertex, white);
        if vertex == plain {
            quad(&mut c);
        }
        c.draw(mode, Vertices::Arrays(0, count), instances);
        assert!(c.is_lost(), "{vertex} {mode} {count} {instances}");
    }
}

#[test]
fn bad_shaders_give_a_log() {
    let mut c = context(OPTIONS, 4);
    for (source, line) in [
        ("void main() {\n gl_FragColor = vec4(1.0)\n}", 3),
        (
            "precision mediump float;\nvoid main() { gl_FragColor = vec3(1.0); }",
            2,
        ),
        ("void main() { x = 1; }", 1),
        (
            "precision mediump float; float f(float a) { return f(a); }\nvoid main() { gl_FragColor = vec4(f(1.0)); }",
            1,
        ),
        ("#version 300 es\nvoid main() {}", 1),
        ("#define A A(\nvoid main() { A }", 2),
    ] {
        let shader = c.create_shader(gl::FRAGMENT_SHADER);
        c.shader_source(shader, source.to_owned());
        c.compile_shader(shader);
        let log = c.shader_log(shader).unwrap_or_default().to_owned();
        assert!(log.starts_with("ERROR: 0:"), "{source}: {log:?}");
        assert!(
            log.starts_with(&format!("ERROR: 0:{line}:")),
            "{source}: {log:?}"
        );
    }
    // Nesting without end.
    for source in [
        format!("void main() {{ float a = {}1.0; }}", "(".repeat(100_000)),
        format!("void main() {}", "{".repeat(100_000)),
        format!("void main() {{ float a = {}1.0; }}", "-".repeat(100_000)),
        "#define A B B B B\n#define B C C C C\n#define C D D D D\n#define D E E E E\n#define E F F F F\n\
         #define F G G G G\n#define G H H H H\n#define H I I I I\n#define I J J J J\n#define J K K K K\n\
         #define K L L L L\n#define L M M M M\n#define M N N N N\nA"
            .to_owned(),
        "precision highp float; void main() { float a[100000000]; a[0] = 1.0; }".to_owned(),
        // 2^39 calls, that leave no instruction.
        tree("float f0(float x) { return x; }", "return f@(x) + f@(x);", "f39(1.0)"),
        // The same, that do not even have a value.
        tree("void f0(float x) {}", "f@(x); f@(x);", "1.0; f39(1.0)"),
    ] {
        let shader = c.create_shader(gl::FRAGMENT_SHADER);
        c.shader_source(shader, source);
        c.compile_shader(shader);
        assert_ne!(c.shader_log(shader), Some(""));
    }
}

#[test]
fn a_shader_without_end_loses_the_context() {
    let mut c = context(NEW, 4);
    program(
        &mut c,
        "#version 300 es\nin vec4 p; void main() { gl_Position = p; }",
        "#version 300 es\nprecision highp float; out vec4 o; void main() { while (true) {} o = vec4(1.0); }",
    );
    quad(&mut c);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert!(c.is_lost());
    assert_eq!(c.take_error(), gl::CONTEXT_LOST_WEBGL);
}

#[test]
fn textures_are_read() {
    let mut c = context(OPTIONS, 4);
    program(
        &mut c,
        "attribute vec4 p; varying vec2 v; void main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }",
        "precision mediump float; varying vec2 v; uniform sampler2D t; void main() { gl_FragColor = texture2D(t, v); }",
    );
    quad(&mut c);
    let texture = c.create(Object::Texture);
    c.bind_texture(gl::TEXTURE_2D, texture);
    let picture = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255];
    let format = (gl::RGBA, gl::UNSIGNED_BYTE);
    c.pixel_store(gl::UNPACK_FLIP_Y_WEBGL, 1);
    c.texture_image(
        gl::TEXTURE_2D,
        0,
        gl::RGBA,
        [2, 2, 1],
        format,
        Texels::Picture(&picture),
    );
    // Incomplete: no levels for the default filter.
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(pixel(&mut c, 0, 0), [0, 0, 0, 255]);
    c.texture_parameter(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, 9728.0);
    c.texture_parameter(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, 9728.0);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(pixel(&mut c, 0, 3), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut c, 3, 3), [0, 255, 0, 255]);
    assert_eq!(pixel(&mut c, 0, 0), [0, 0, 255, 255]);
    c.generate_mipmap(gl::TEXTURE_2D);
    c.texture_parameter(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, 9987.0);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(c.take_error(), 0);
}

#[test]
fn depth_stencil_and_blending() {
    for antialias in [false, true] {
        let mut c = context(
            Options {
                antialias,
                ..OPTIONS
            },
            8,
        );
        program(
            &mut c,
            "attribute vec3 p; attribute vec4 k; varying vec4 w; void main() { w = k; gl_Position = vec4(p, 1.0); }",
            "precision mediump float; varying vec4 w; void main() { gl_FragColor = w; }",
        );
        let full = |z: f32| {
            [[-1., -1.], [3., -1.], [-1., 3.]]
                .iter()
                .flat_map(|[x, y]| [*x, *y, z])
                .collect::<Vec<f32>>()
        };
        let mut positions = full(0.0);
        positions.extend(full(0.5));
        positions.extend(full(-0.5));
        attribute(&mut c, 0, 3, &positions);
        let colors = [[1., 0., 0., 1.], [0., 1., 0., 1.], [0., 0., 0.5, 0.5]];
        let colors: Vec<f32> = colors.iter().flat_map(|k| [*k; 3]).flatten().collect();
        attribute(&mut c, 1, 4, &colors);
        c.enable(gl::DEPTH_TEST, true);
        c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
        assert_eq!(pixel(&mut c, 3, 3), [255, 0, 0, 255]);
        c.enable(gl::BLEND, true);
        c.blend_func([1, 1], [gl::ONE_MINUS_SRC_ALPHA; 2]);
        c.draw(gl::TRIANGLES, Vertices::Arrays(6, 3), 1);
        let mixed = pixel(&mut c, 3, 3);
        assert!(
            mixed[0].abs_diff(128) <= 1 && mixed[2].abs_diff(128) <= 1,
            "{mixed:?}"
        );
        c.enable(gl::BLEND, false);
        c.enable(gl::DEPTH_TEST, false);
        c.enable(gl::STENCIL_TEST, true);
        c.enable(gl::SCISSOR_TEST, true);
        c.set_area(true, [0, 0, 4, 8]);
        c.clear_stencil(1);
        c.clear(gl::STENCIL_BUFFER_BIT | gl::COLOR_BUFFER_BIT);
        c.enable(gl::SCISSOR_TEST, false);
        c.stencil_func(gl::FRONT_AND_BACK, gl::EQUAL, 1, 255);
        c.draw(gl::TRIANGLES, Vertices::Arrays(3, 3), 1);
        assert_eq!(pixel(&mut c, 1, 1), [0, 255, 0, 255]);
        assert_eq!(pixel(&mut c, 6, 1), mixed);
    }
}

#[test]
fn a_texture_is_drawn_to_then_read() {
    let mut c = context(NEW, 4);
    let texture = c.create(Object::Texture);
    c.bind_texture(gl::TEXTURE_2D, texture);
    c.texture_storage(gl::TEXTURE_2D, 1, gl::RGBA8, [4, 4, 1]);
    let framebuffer = c.create(Object::Framebuffer);
    c.bind_framebuffer(gl::FRAMEBUFFER, framebuffer);
    c.attach_texture(
        gl::FRAMEBUFFER,
        gl::COLOR_ATTACHMENT0,
        gl::TEXTURE_2D,
        texture,
        0,
    );
    assert_eq!(
        c.framebuffer_status(gl::FRAMEBUFFER),
        gl::FRAMEBUFFER_COMPLETE
    );
    c.clear_color([0.0, 1.0, 0.0, 1.0]);
    c.clear(gl::COLOR_BUFFER_BIT);
    program(
        &mut c,
        "#version 300 es\nin vec4 p; void main() { gl_Position = p; }",
        "#version 300 es\nprecision highp float; uniform sampler2D t; out vec4 o; \
         void main() { o = texelFetch(t, ivec2(gl_FragCoord.xy), 0).yxzw; }",
    );
    quad(&mut c);
    // Read while it is drawn to.
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(c.take_error(), gl::INVALID_OPERATION);
    c.bind_framebuffer(gl::FRAMEBUFFER, 0);
    c.draw(gl::TRIANGLES, Vertices::Arrays(0, 6), 1);
    assert_eq!(pixel(&mut c, 2, 2), [255, 0, 0, 255]);
    // The texture lives as long as the framebuffer that holds it.
    c.delete(Object::Texture, texture);
    assert!(!c.is(Object::Texture, texture));
    c.bind_framebuffer(gl::FRAMEBUFFER, framebuffer);
    assert_eq!(pixel(&mut c, 2, 2), [0, 255, 0, 255]);
    let before = c.memory;
    c.delete(Object::Framebuffer, framebuffer);
    assert_eq!(before - c.memory, 64);
}

#[test]
fn points_lines_indices_and_instances() {
    let mut c = context(NEW, 9);
    program(
        &mut c,
        "#version 300 es\nin vec2 p; void main() { gl_PointSize = 3.0; \
         gl_Position = vec4(p + vec2(float(gl_InstanceID) * 2.0 / 3.0, 0.0), 0.0, 1.0); }",
        "#version 300 es\nprecision highp float; out vec4 o; void main() { o = vec4(gl_PointCoord, 0.0, 1.0); }",
    );
    attribute(&mut c, 0, 2, &[-2. / 3., -2. / 3.]);
    c.draw(gl::POINTS, Vertices::Arrays(0, 1), 2);
    assert_eq!(c.take_error(), 0);
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
    assert!(near(pixel(&mut c, 0, 2), [43, 43, 0, 255]));
    assert!(near(pixel(&mut c, 5, 0), [213, 213, 0, 255]));
    assert_eq!(pixel(&mut c, 6, 0), [0; 4]);
    assert_eq!(pixel(&mut c, 0, 3), [0; 4]);
    c.clear(gl::COLOR_BUFFER_BIT);
    attribute(&mut c, 0, 2, &[-1., 0., 1., 0., 5., 5.]);
    let elements = c.create(Object::Buffer);
    c.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, elements);
    c.buffer_data(gl::ELEMENT_ARRAY_BUFFER, 4, &[0, 1, 255, 2], 0x88E4);
    c.draw(
        gl::LINE_STRIP,
        Vertices::Elements(4, gl::UNSIGNED_BYTE, 0),
        1,
    );
    assert_eq!(c.take_error(), 0);
    for x in 0..9 {
        assert_eq!(pixel(&mut c, x, 4)[3], 255, "{x}");
        assert_eq!(pixel(&mut c, x, 5)[3], 0);
    }
    // A vertex that does not exist.
    c.buffer_data(gl::ELEMENT_ARRAY_BUFFER, 2, &[0, 3], 0x88E4);
    c.draw(gl::LINES, Vertices::Elements(2, gl::UNSIGNED_BYTE, 0), 1);
    assert_eq!(c.take_error(), gl::INVALID_OPERATION);
}

#[test]
fn transform_feedback_and_uniform_blocks() {
    let mut c = context(NEW, 4);
    let id = c.create(Object::Program);
    let vertex = "#version 300 es\nlayout(std140) uniform B { float a; vec3 b; bool t; mat2 m; }; in float p; \
        flat out int n; out vec2 r; void main() { n = gl_VertexID * 3; r = vec2(p * a, b.z + m[1].y + float(t)); gl_Position = vec4(0.0); }";
    let fragment =
        "#version 300 es\nprecision highp float; out vec4 o; void main() { o = vec4(1.0); }";
    for (kind, source) in [(gl::VERTEX_SHADER, vertex), (gl::FRAGMENT_SHADER, fragment)] {
        let shader = c.create_shader(kind);
        c.shader_source(shader, source.to_owned());
        c.compile_shader(shader);
        assert_eq!(c.shader_log(shader), Some(""));
        c.attach_shader(id, shader);
    }
    c.feedback_varyings(
        id,
        vec!["r".to_owned(), "n".to_owned()],
        gl::INTERLEAVED_ATTRIBS,
    );
    c.link_program(id);
    assert_eq!(c.program_log(id), Some(""));
    c.use_program(id);
    let names = ["a", "b", "t", "m"].map(str::to_owned);
    let list = c.uniform_indices(id, &names).expect("indices");
    let offsets = c.active_uniforms(id, &list, gl::UNIFORM_OFFSET);
    assert_eq!(offsets, Some(vec![0, 16, 28, 32]));
    let mut block = bytes(&[
        2., 0., 0., 0., 0., 0., 10., 0., 0., 0., 0., 0., 0., 5., 0., 0.,
    ]);
    block[28] = 1;
    let uniforms = c.create(Object::Buffer);
    c.bind_buffer(gl::UNIFORM_BUFFER, uniforms);
    c.buffer_data(gl::UNIFORM_BUFFER, block.len(), &block, 0x88E4);
    c.bind_buffer_range(gl::UNIFORM_BUFFER, 3, uniforms, None);
    c.bind_block(id, 0, 3);
    attribute(&mut c, 0, 1, &[1., 2.]);
    let out = c.create(Object::Buffer);
    c.bind_buffer_range(gl::TRANSFORM_FEEDBACK_BUFFER, 0, out, None);
    c.buffer_data(gl::TRANSFORM_FEEDBACK_BUFFER, 24, &[], 0x88E4);
    c.enable(gl::RASTERIZER_DISCARD, true);
    c.begin_feedback(gl::POINTS);
    c.draw(gl::POINTS, Vertices::Arrays(0, 2), 1);
    c.draw(gl::POINTS, Vertices::Arrays(0, 1), 1);
    assert_eq!(c.take_error(), gl::INVALID_OPERATION);
    c.end_feedback();
    let mut result = [0; 24];
    c.get_buffer_sub_data(gl::TRANSFORM_FEEDBACK_BUFFER, 0, &mut result);
    assert_eq!(c.take_error(), 0);
    let mut expected = bytes(&[2., 16.]);
    expected.extend(0i32.to_le_bytes());
    expected.extend(bytes(&[4., 16.]));
    expected.extend(3i32.to_le_bytes());
    assert_eq!(result[..], expected);
}

#[test]
fn hostile_sizes_are_refused() {
    let mut c = context(NEW, 4);
    assert!(Context::new(NEW, 1 << 20, 4, &Pool::default()).is_none());
    let texture = c.create(Object::Texture);
    c.bind_texture(gl::TEXTURE_2D, texture);
    let format = (gl::RGBA, gl::UNSIGNED_BYTE);
    let full = Texels::Bytes(&[0; 64]);
    for size in [[i32::MAX, 1, 1], [-1, 4, 1], [4, i32::MAX, i32::MAX]] {
        c.texture_image(gl::TEXTURE_2D, 0, gl::RGBA, size, format, full);
        assert_eq!(c.take_error(), gl::INVALID_VALUE);
    }
    c.texture_image(gl::TEXTURE_2D, 0, gl::RGBA, [5, 5, 1], format, full);
    assert_eq!(c.take_error(), gl::INVALID_OPERATION);
    for name in [
        gl::UNPACK_ROW_LENGTH,
        gl::UNPACK_SKIP_ROWS,
        gl::UNPACK_SKIP_IMAGES,
    ] {
        c.pixel_store(name, i32::MAX);
        c.texture_image(gl::TEXTURE_2D, 0, gl::RGBA, [4, 4, 1], format, full);
        assert_eq!(c.take_error(), gl::INVALID_OPERATION);
        c.pixel_store(name, 0);
    }
    // Too much memory.
    for _ in 0..8 {
        let texture = c.create(Object::Texture);
        c.bind_texture(gl::TEXTURE_2D, texture);
        c.texture_storage(gl::TEXTURE_2D, 1, gl::RGBA32F, [4096, 2048, 1]);
    }
    assert_eq!(c.take_error(), gl::OUT_OF_MEMORY);
    let buffer = c.create(Object::Buffer);
    c.bind_buffer(gl::ARRAY_BUFFER, buffer);
    c.buffer_data(gl::ARRAY_BUFFER, usize::MAX, &[], 0x88E4);
    assert_eq!(c.take_error(), gl::OUT_OF_MEMORY);
    c.buffer_sub_data(gl::ARRAY_BUFFER, usize::MAX, &[1]);
    assert_eq!(c.take_error(), gl::INVALID_VALUE);
    c.read_pixels(
        [i32::MAX, i32::MIN, 4, 4],
        gl::RGBA,
        gl::UNSIGNED_BYTE,
        ReadTarget::Bytes(&mut [0; 64]),
    );
    assert_eq!(c.take_error(), 0);
    let huge = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];
    let other = c.create(Object::Framebuffer);
    c.bind_framebuffer(gl::READ_FRAMEBUFFER, other);
    c.blit(huge, huge, gl::COLOR_BUFFER_BIT, gl::LINEAR);
    c.set_area(false, [i32::MIN, i32::MAX, i32::MAX, i32::MAX]);
    c.clear(gl::COLOR_BUFFER_BIT);
}
