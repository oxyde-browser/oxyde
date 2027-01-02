// WebGL 1 and 2 (Khronos WebGL 1.0 and 2.0), the part that the page sees.
// This script makes the objects of the interfaces and turns the arguments of
// each call into numbers; the state and the drawing are in `rutilium-webgl`
// (see `webgl.rs` for the functions of `native`).
//
// Called once, when a page first needs WebGL, with the functions of the
// engine and the tools of `canvas.js`:
//   idOf(canvas)        -> number of the surface of a canvas;
//   sourceOf(image)     -> { kind, id, width, height } of a picture, or null;
//   ImageData, OffscreenCanvas.
// Gives { open(canvas, version, attributes), resize(canvas), sync(canvas),
// interfaces }.
//
// KNOWN LIMITS: a `<video>` uploads as one transparent pixel; no compressed
// textures; `drawingBufferColorSpace` and `unpackColorSpace` are kept without
// effect; objects are freed by `delete…` only, or with their context.
(function (native, tools) {
  "use strict";
  const global = globalThis;
  const define = Object.defineProperty;
  const { idOf, sourceOf, ImageData, OffscreenCanvas } = tools;
  const INVALID_ENUM = 0x500;
  const INVALID_VALUE = 0x501;
  const INVALID_OPERATION = 0x502;
  const illegal = () => {
    throw new TypeError("illegal constructor");
  };
  const KEY = {};
  const tag = (ctor, name) => {
    define(ctor.prototype, Symbol.toStringTag, { value: name, configurable: true });
  };

  // Name and value (in base 16) of each constant.
  const ONE = `
    DEPTH_BUFFER_BIT 100 STENCIL_BUFFER_BIT 400 COLOR_BUFFER_BIT 4000 POINTS 0 LINES 1 LINE_LOOP 2 LINE_STRIP 3
    TRIANGLES 4 TRIANGLE_STRIP 5 TRIANGLE_FAN 6 ZERO 0 ONE 1 SRC_COLOR 300 ONE_MINUS_SRC_COLOR 301 SRC_ALPHA 302
    ONE_MINUS_SRC_ALPHA 303 DST_ALPHA 304 ONE_MINUS_DST_ALPHA 305 DST_COLOR 306 ONE_MINUS_DST_COLOR 307
    SRC_ALPHA_SATURATE 308 FUNC_ADD 8006 BLEND_EQUATION 8009 BLEND_EQUATION_RGB 8009 BLEND_EQUATION_ALPHA 883d
    FUNC_SUBTRACT 800a FUNC_REVERSE_SUBTRACT 800b BLEND_DST_RGB 80c8 BLEND_SRC_RGB 80c9 BLEND_DST_ALPHA 80ca
    BLEND_SRC_ALPHA 80cb CONSTANT_COLOR 8001 ONE_MINUS_CONSTANT_COLOR 8002 CONSTANT_ALPHA 8003
    ONE_MINUS_CONSTANT_ALPHA 8004 BLEND_COLOR 8005 ARRAY_BUFFER 8892 ELEMENT_ARRAY_BUFFER 8893 ARRAY_BUFFER_BINDING
    8894 ELEMENT_ARRAY_BUFFER_BINDING 8895 STREAM_DRAW 88e0 STATIC_DRAW 88e4 DYNAMIC_DRAW 88e8 BUFFER_SIZE 8764
    BUFFER_USAGE 8765 CURRENT_VERTEX_ATTRIB 8626 FRONT 404 BACK 405 FRONT_AND_BACK 408 TEXTURE_2D de1 CULL_FACE b44
    BLEND be2 DITHER bd0 STENCIL_TEST b90 DEPTH_TEST b71 SCISSOR_TEST c11 POLYGON_OFFSET_FILL 8037
    SAMPLE_ALPHA_TO_COVERAGE 809e SAMPLE_COVERAGE 80a0 NO_ERROR 0 INVALID_ENUM 500 INVALID_VALUE 501
    INVALID_OPERATION 502 OUT_OF_MEMORY 505 CW 900 CCW 901 LINE_WIDTH b21 ALIASED_POINT_SIZE_RANGE 846d
    ALIASED_LINE_WIDTH_RANGE 846e CULL_FACE_MODE b45 FRONT_FACE b46 DEPTH_RANGE b70 DEPTH_WRITEMASK b72
    DEPTH_CLEAR_VALUE b73 DEPTH_FUNC b74 STENCIL_CLEAR_VALUE b91 STENCIL_FUNC b92 STENCIL_FAIL b94
    STENCIL_PASS_DEPTH_FAIL b95 STENCIL_PASS_DEPTH_PASS b96 STENCIL_REF b97 STENCIL_VALUE_MASK b93 STENCIL_WRITEMASK
    b98 STENCIL_BACK_FUNC 8800 STENCIL_BACK_FAIL 8801 STENCIL_BACK_PASS_DEPTH_FAIL 8802 STENCIL_BACK_PASS_DEPTH_PASS
    8803 STENCIL_BACK_REF 8ca3 STENCIL_BACK_VALUE_MASK 8ca4 STENCIL_BACK_WRITEMASK 8ca5 VIEWPORT ba2 SCISSOR_BOX c10
    COLOR_CLEAR_VALUE c22 COLOR_WRITEMASK c23 UNPACK_ALIGNMENT cf5 PACK_ALIGNMENT d05 MAX_TEXTURE_SIZE d33
    MAX_VIEWPORT_DIMS d3a SUBPIXEL_BITS d50 RED_BITS d52 GREEN_BITS d53 BLUE_BITS d54 ALPHA_BITS d55 DEPTH_BITS d56
    STENCIL_BITS d57 POLYGON_OFFSET_UNITS 2a00 POLYGON_OFFSET_FACTOR 8038 TEXTURE_BINDING_2D 8069 SAMPLE_BUFFERS
    80a8 SAMPLES 80a9 SAMPLE_COVERAGE_VALUE 80aa SAMPLE_COVERAGE_INVERT 80ab COMPRESSED_TEXTURE_FORMATS 86a3
    DONT_CARE 1100 FASTEST 1101 NICEST 1102 GENERATE_MIPMAP_HINT 8192 BYTE 1400 UNSIGNED_BYTE 1401 SHORT 1402
    UNSIGNED_SHORT 1403 INT 1404 UNSIGNED_INT 1405 FLOAT 1406 DEPTH_COMPONENT 1902 ALPHA 1906 RGB 1907 RGBA 1908
    LUMINANCE 1909 LUMINANCE_ALPHA 190a UNSIGNED_SHORT_4_4_4_4 8033 UNSIGNED_SHORT_5_5_5_1 8034 UNSIGNED_SHORT_5_6_5
    8363 FRAGMENT_SHADER 8b30 VERTEX_SHADER 8b31 MAX_VERTEX_ATTRIBS 8869 MAX_VERTEX_UNIFORM_VECTORS 8dfb
    MAX_VARYING_VECTORS 8dfc MAX_COMBINED_TEXTURE_IMAGE_UNITS 8b4d MAX_VERTEX_TEXTURE_IMAGE_UNITS 8b4c
    MAX_TEXTURE_IMAGE_UNITS 8872 MAX_FRAGMENT_UNIFORM_VECTORS 8dfd SHADER_TYPE 8b4f DELETE_STATUS 8b80 LINK_STATUS
    8b82 VALIDATE_STATUS 8b83 ATTACHED_SHADERS 8b85 ACTIVE_UNIFORMS 8b86 ACTIVE_ATTRIBUTES 8b89
    SHADING_LANGUAGE_VERSION 8b8c CURRENT_PROGRAM 8b8d NEVER 200 LESS 201 EQUAL 202 LEQUAL 203 GREATER 204 NOTEQUAL
    205 GEQUAL 206 ALWAYS 207 KEEP 1e00 REPLACE 1e01 INCR 1e02 DECR 1e03 INVERT 150a INCR_WRAP 8507 DECR_WRAP 8508
    VENDOR 1f00 RENDERER 1f01 VERSION 1f02 NEAREST 2600 LINEAR 2601 NEAREST_MIPMAP_NEAREST 2700
    LINEAR_MIPMAP_NEAREST 2701 NEAREST_MIPMAP_LINEAR 2702 LINEAR_MIPMAP_LINEAR 2703 TEXTURE_MAG_FILTER 2800
    TEXTURE_MIN_FILTER 2801 TEXTURE_WRAP_S 2802 TEXTURE_WRAP_T 2803 TEXTURE 1702 TEXTURE_CUBE_MAP 8513
    TEXTURE_BINDING_CUBE_MAP 8514 TEXTURE_CUBE_MAP_POSITIVE_X 8515 TEXTURE_CUBE_MAP_NEGATIVE_X 8516
    TEXTURE_CUBE_MAP_POSITIVE_Y 8517 TEXTURE_CUBE_MAP_NEGATIVE_Y 8518 TEXTURE_CUBE_MAP_POSITIVE_Z 8519
    TEXTURE_CUBE_MAP_NEGATIVE_Z 851a MAX_CUBE_MAP_TEXTURE_SIZE 851c TEXTURE0 84c0 TEXTURE1 84c1 TEXTURE2 84c2
    TEXTURE3 84c3 TEXTURE4 84c4 TEXTURE5 84c5 TEXTURE6 84c6 TEXTURE7 84c7 TEXTURE8 84c8 TEXTURE9 84c9 TEXTURE10 84ca
    TEXTURE11 84cb TEXTURE12 84cc TEXTURE13 84cd TEXTURE14 84ce TEXTURE15 84cf TEXTURE16 84d0 TEXTURE17 84d1
    TEXTURE18 84d2 TEXTURE19 84d3 TEXTURE20 84d4 TEXTURE21 84d5 TEXTURE22 84d6 TEXTURE23 84d7 TEXTURE24 84d8
    TEXTURE25 84d9 TEXTURE26 84da TEXTURE27 84db TEXTURE28 84dc TEXTURE29 84dd TEXTURE30 84de TEXTURE31 84df
    ACTIVE_TEXTURE 84e0 REPEAT 2901 CLAMP_TO_EDGE 812f MIRRORED_REPEAT 8370 FLOAT_VEC2 8b50 FLOAT_VEC3 8b51
    FLOAT_VEC4 8b52 INT_VEC2 8b53 INT_VEC3 8b54 INT_VEC4 8b55 BOOL 8b56 BOOL_VEC2 8b57 BOOL_VEC3 8b58 BOOL_VEC4 8b59
    FLOAT_MAT2 8b5a FLOAT_MAT3 8b5b FLOAT_MAT4 8b5c SAMPLER_2D 8b5e SAMPLER_CUBE 8b60 VERTEX_ATTRIB_ARRAY_ENABLED
    8622 VERTEX_ATTRIB_ARRAY_SIZE 8623 VERTEX_ATTRIB_ARRAY_STRIDE 8624 VERTEX_ATTRIB_ARRAY_TYPE 8625
    VERTEX_ATTRIB_ARRAY_NORMALIZED 886a VERTEX_ATTRIB_ARRAY_POINTER 8645 VERTEX_ATTRIB_ARRAY_BUFFER_BINDING 889f
    IMPLEMENTATION_COLOR_READ_TYPE 8b9a IMPLEMENTATION_COLOR_READ_FORMAT 8b9b COMPILE_STATUS 8b81 LOW_FLOAT 8df0
    MEDIUM_FLOAT 8df1 HIGH_FLOAT 8df2 LOW_INT 8df3 MEDIUM_INT 8df4 HIGH_INT 8df5 FRAMEBUFFER 8d40 RENDERBUFFER 8d41
    RGBA4 8056 RGB5_A1 8057 RGB565 8d62 DEPTH_COMPONENT16 81a5 STENCIL_INDEX8 8d48 DEPTH_STENCIL 84f9
    RENDERBUFFER_WIDTH 8d42 RENDERBUFFER_HEIGHT 8d43 RENDERBUFFER_INTERNAL_FORMAT 8d44 RENDERBUFFER_RED_SIZE 8d50
    RENDERBUFFER_GREEN_SIZE 8d51 RENDERBUFFER_BLUE_SIZE 8d52 RENDERBUFFER_ALPHA_SIZE 8d53 RENDERBUFFER_DEPTH_SIZE
    8d54 RENDERBUFFER_STENCIL_SIZE 8d55 FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE 8cd0 FRAMEBUFFER_ATTACHMENT_OBJECT_NAME
    8cd1 FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL 8cd2 FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE 8cd3
    COLOR_ATTACHMENT0 8ce0 DEPTH_ATTACHMENT 8d00 STENCIL_ATTACHMENT 8d20 DEPTH_STENCIL_ATTACHMENT 821a NONE 0
    FRAMEBUFFER_COMPLETE 8cd5 FRAMEBUFFER_INCOMPLETE_ATTACHMENT 8cd6 FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT 8cd7
    FRAMEBUFFER_INCOMPLETE_DIMENSIONS 8cd9 FRAMEBUFFER_UNSUPPORTED 8cdd FRAMEBUFFER_BINDING 8ca6
    RENDERBUFFER_BINDING 8ca7 MAX_RENDERBUFFER_SIZE 84e8 INVALID_FRAMEBUFFER_OPERATION 506 UNPACK_FLIP_Y_WEBGL 9240
    UNPACK_PREMULTIPLY_ALPHA_WEBGL 9241 CONTEXT_LOST_WEBGL 9242 UNPACK_COLORSPACE_CONVERSION_WEBGL 9243
    BROWSER_DEFAULT_WEBGL 9244 RGB8 8051 RGBA8 8058`;
  const TWO = `
    READ_BUFFER c02 UNPACK_ROW_LENGTH cf2 UNPACK_SKIP_ROWS cf3 UNPACK_SKIP_PIXELS cf4 PACK_ROW_LENGTH d02
    PACK_SKIP_ROWS d03 PACK_SKIP_PIXELS d04 COLOR 1800 DEPTH 1801 STENCIL 1802 RED 1903 RGB10_A2 8059
    TEXTURE_BINDING_3D 806a UNPACK_SKIP_IMAGES 806d UNPACK_IMAGE_HEIGHT 806e TEXTURE_3D 806f TEXTURE_WRAP_R 8072
    MAX_3D_TEXTURE_SIZE 8073 UNSIGNED_INT_2_10_10_10_REV 8368 MAX_ELEMENTS_VERTICES 80e8 MAX_ELEMENTS_INDICES 80e9
    TEXTURE_MIN_LOD 813a TEXTURE_MAX_LOD 813b TEXTURE_BASE_LEVEL 813c TEXTURE_MAX_LEVEL 813d MIN 8007 MAX 8008
    DEPTH_COMPONENT24 81a6 MAX_TEXTURE_LOD_BIAS 84fd TEXTURE_COMPARE_MODE 884c TEXTURE_COMPARE_FUNC 884d
    CURRENT_QUERY 8865 QUERY_RESULT 8866 QUERY_RESULT_AVAILABLE 8867 STREAM_READ 88e1 STREAM_COPY 88e2 STATIC_READ
    88e5 STATIC_COPY 88e6 DYNAMIC_READ 88e9 DYNAMIC_COPY 88ea MAX_DRAW_BUFFERS 8824 DRAW_BUFFER0 8825 DRAW_BUFFER1
    8826 DRAW_BUFFER2 8827 DRAW_BUFFER3 8828 DRAW_BUFFER4 8829 DRAW_BUFFER5 882a DRAW_BUFFER6 882b DRAW_BUFFER7 882c
    DRAW_BUFFER8 882d DRAW_BUFFER9 882e DRAW_BUFFER10 882f DRAW_BUFFER11 8830 DRAW_BUFFER12 8831 DRAW_BUFFER13 8832
    DRAW_BUFFER14 8833 DRAW_BUFFER15 8834 MAX_FRAGMENT_UNIFORM_COMPONENTS 8b49 MAX_VERTEX_UNIFORM_COMPONENTS 8b4a
    SAMPLER_3D 8b5f SAMPLER_2D_SHADOW 8b62 FRAGMENT_SHADER_DERIVATIVE_HINT 8b8b PIXEL_PACK_BUFFER 88eb
    PIXEL_UNPACK_BUFFER 88ec PIXEL_PACK_BUFFER_BINDING 88ed PIXEL_UNPACK_BUFFER_BINDING 88ef FLOAT_MAT2x3 8b65
    FLOAT_MAT2x4 8b66 FLOAT_MAT3x2 8b67 FLOAT_MAT3x4 8b68 FLOAT_MAT4x2 8b69 FLOAT_MAT4x3 8b6a SRGB 8c40 SRGB8 8c41
    SRGB8_ALPHA8 8c43 COMPARE_REF_TO_TEXTURE 884e RGBA32F 8814 RGB32F 8815 RGBA16F 881a RGB16F 881b
    VERTEX_ATTRIB_ARRAY_INTEGER 88fd MAX_ARRAY_TEXTURE_LAYERS 88ff MIN_PROGRAM_TEXEL_OFFSET 8904
    MAX_PROGRAM_TEXEL_OFFSET 8905 MAX_VARYING_COMPONENTS 8b4b TEXTURE_2D_ARRAY 8c1a TEXTURE_BINDING_2D_ARRAY 8c1d
    R11F_G11F_B10F 8c3a UNSIGNED_INT_10F_11F_11F_REV 8c3b RGB9_E5 8c3d UNSIGNED_INT_5_9_9_9_REV 8c3e
    TRANSFORM_FEEDBACK_BUFFER_MODE 8c7f MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS 8c80 TRANSFORM_FEEDBACK_VARYINGS
    8c83 TRANSFORM_FEEDBACK_BUFFER_START 8c84 TRANSFORM_FEEDBACK_BUFFER_SIZE 8c85
    TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN 8c88 RASTERIZER_DISCARD 8c89 MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS
    8c8a MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS 8c8b INTERLEAVED_ATTRIBS 8c8c SEPARATE_ATTRIBS 8c8d
    TRANSFORM_FEEDBACK_BUFFER 8c8e TRANSFORM_FEEDBACK_BUFFER_BINDING 8c8f RGBA32UI 8d70 RGB32UI 8d71 RGBA16UI 8d76
    RGB16UI 8d77 RGBA8UI 8d7c RGB8UI 8d7d RGBA32I 8d82 RGB32I 8d83 RGBA16I 8d88 RGB16I 8d89 RGBA8I 8d8e RGB8I 8d8f
    RED_INTEGER 8d94 RGB_INTEGER 8d98 RGBA_INTEGER 8d99 SAMPLER_2D_ARRAY 8dc1 SAMPLER_2D_ARRAY_SHADOW 8dc4
    SAMPLER_CUBE_SHADOW 8dc5 UNSIGNED_INT_VEC2 8dc6 UNSIGNED_INT_VEC3 8dc7 UNSIGNED_INT_VEC4 8dc8 INT_SAMPLER_2D
    8dca INT_SAMPLER_3D 8dcb INT_SAMPLER_CUBE 8dcc INT_SAMPLER_2D_ARRAY 8dcf UNSIGNED_INT_SAMPLER_2D 8dd2
    UNSIGNED_INT_SAMPLER_3D 8dd3 UNSIGNED_INT_SAMPLER_CUBE 8dd4 UNSIGNED_INT_SAMPLER_2D_ARRAY 8dd7
    DEPTH_COMPONENT32F 8cac DEPTH32F_STENCIL8 8cad FLOAT_32_UNSIGNED_INT_24_8_REV 8dad
    FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING 8210 FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE 8211
    FRAMEBUFFER_ATTACHMENT_RED_SIZE 8212 FRAMEBUFFER_ATTACHMENT_GREEN_SIZE 8213 FRAMEBUFFER_ATTACHMENT_BLUE_SIZE
    8214 FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE 8215 FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE 8216
    FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE 8217 FRAMEBUFFER_DEFAULT 8218 UNSIGNED_INT_24_8 84fa DEPTH24_STENCIL8 88f0
    UNSIGNED_NORMALIZED 8c17 DRAW_FRAMEBUFFER_BINDING 8ca6 READ_FRAMEBUFFER 8ca8 DRAW_FRAMEBUFFER 8ca9
    READ_FRAMEBUFFER_BINDING 8caa RENDERBUFFER_SAMPLES 8cab FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER 8cd4
    MAX_COLOR_ATTACHMENTS 8cdf COLOR_ATTACHMENT1 8ce1 COLOR_ATTACHMENT2 8ce2 COLOR_ATTACHMENT3 8ce3
    COLOR_ATTACHMENT4 8ce4 COLOR_ATTACHMENT5 8ce5 COLOR_ATTACHMENT6 8ce6 COLOR_ATTACHMENT7 8ce7 COLOR_ATTACHMENT8
    8ce8 COLOR_ATTACHMENT9 8ce9 COLOR_ATTACHMENT10 8cea COLOR_ATTACHMENT11 8ceb COLOR_ATTACHMENT12 8cec
    COLOR_ATTACHMENT13 8ced COLOR_ATTACHMENT14 8cee COLOR_ATTACHMENT15 8cef FRAMEBUFFER_INCOMPLETE_MULTISAMPLE 8d56
    MAX_SAMPLES 8d57 HALF_FLOAT 140b RG 8227 RG_INTEGER 8228 R8 8229 RG8 822b R16F 822d R32F 822e RG16F 822f RG32F
    8230 R8I 8231 R8UI 8232 R16I 8233 R16UI 8234 R32I 8235 R32UI 8236 RG8I 8237 RG8UI 8238 RG16I 8239 RG16UI 823a
    RG32I 823b RG32UI 823c VERTEX_ARRAY_BINDING 85b5 R8_SNORM 8f94 RG8_SNORM 8f95 RGB8_SNORM 8f96 RGBA8_SNORM 8f97
    SIGNED_NORMALIZED 8f9c COPY_READ_BUFFER 8f36 COPY_WRITE_BUFFER 8f37 COPY_READ_BUFFER_BINDING 8f36
    COPY_WRITE_BUFFER_BINDING 8f37 UNIFORM_BUFFER 8a11 UNIFORM_BUFFER_BINDING 8a28 UNIFORM_BUFFER_START 8a29
    UNIFORM_BUFFER_SIZE 8a2a MAX_VERTEX_UNIFORM_BLOCKS 8a2b MAX_FRAGMENT_UNIFORM_BLOCKS 8a2d
    MAX_COMBINED_UNIFORM_BLOCKS 8a2e MAX_UNIFORM_BUFFER_BINDINGS 8a2f MAX_UNIFORM_BLOCK_SIZE 8a30
    MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS 8a31 MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS 8a33
    UNIFORM_BUFFER_OFFSET_ALIGNMENT 8a34 ACTIVE_UNIFORM_BLOCKS 8a36 UNIFORM_TYPE 8a37 UNIFORM_SIZE 8a38
    UNIFORM_BLOCK_INDEX 8a3a UNIFORM_OFFSET 8a3b UNIFORM_ARRAY_STRIDE 8a3c UNIFORM_MATRIX_STRIDE 8a3d
    UNIFORM_IS_ROW_MAJOR 8a3e UNIFORM_BLOCK_BINDING 8a3f UNIFORM_BLOCK_DATA_SIZE 8a40 UNIFORM_BLOCK_ACTIVE_UNIFORMS
    8a42 UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES 8a43 UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER 8a44
    UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER 8a46 INVALID_INDEX ffffffff MAX_VERTEX_OUTPUT_COMPONENTS 9122
    MAX_FRAGMENT_INPUT_COMPONENTS 9125 MAX_SERVER_WAIT_TIMEOUT 9111 OBJECT_TYPE 9112 SYNC_CONDITION 9113 SYNC_STATUS
    9114 SYNC_FLAGS 9115 SYNC_FENCE 9116 SYNC_GPU_COMMANDS_COMPLETE 9117 UNSIGNALED 9118 SIGNALED 9119
    ALREADY_SIGNALED 911a TIMEOUT_EXPIRED 911b CONDITION_SATISFIED 911c WAIT_FAILED 911d SYNC_FLUSH_COMMANDS_BIT 1
    VERTEX_ATTRIB_ARRAY_DIVISOR 88fe ANY_SAMPLES_PASSED 8c2f ANY_SAMPLES_PASSED_CONSERVATIVE 8d6a SAMPLER_BINDING
    8919 RGB10_A2UI 906f INT_2_10_10_10_REV 8d9f TRANSFORM_FEEDBACK 8e22 TRANSFORM_FEEDBACK_PAUSED 8e23
    TRANSFORM_FEEDBACK_ACTIVE 8e24 TRANSFORM_FEEDBACK_BINDING 8e25 TEXTURE_IMMUTABLE_FORMAT 912f MAX_ELEMENT_INDEX
    8d6b TEXTURE_IMMUTABLE_LEVELS 82df TIMEOUT_IGNORED -1 MAX_CLIENT_WAIT_TIMEOUT_WEBGL 9247`;
  const constants = (ctor, ...lists) => {
    for (const list of lists) {
      const words = list.trim().split(/\s+/);
      for (let i = 0; i < words.length; i += 2) {
        const property = { value: parseInt(words[i + 1], 16), enumerable: true };
        define(ctor, words[i], property);
        define(ctor.prototype, words[i], property);
      }
    }
  };

  // ---- Objects ---------------------------------------------------------------------------
  class WebGLObject {
    #context;
    #id;
    constructor(key, context, id) {
      if (key !== KEY) illegal();
      this.#context = context;
      this.#id = id;
    }
    // Number of an object of this class for `context`: 0 for null, -1, with
    // an error, for an object of another context.
    static number(context, object, ctor) {
      if (object === null || object === undefined) return 0;
      if (!(#id in object) || !(object instanceof ctor)) throw new TypeError(ctor.name + " expected");
      if (object.#context === context) return object.#id;
      context.error(INVALID_OPERATION);
      return -1;
    }
  }
  const numberOf = WebGLObject.number;
  delete WebGLObject.number;
  tag(WebGLObject, "WebGLObject");
  const interfaces = { WebGLObject };
  // In the order of the numbers that `webgl.rs` gives to the kinds.
  const KINDS = ["Buffer", "Texture", "Renderbuffer", "Framebuffer", "Shader", "Program", "VertexArrayObject",
    "Sampler", "Query", "Sync", "TransformFeedback"].map((name) => {
    const ctor = { ["WebGL" + name]: class extends WebGLObject {} }["WebGL" + name];
    tag(ctor, "WebGL" + name);
    interfaces["WebGL" + name] = ctor;
    return ctor;
  });
  const [Buffer, Texture, Renderbuffer, Framebuffer, Shader, Program, VertexArray, Sampler, Query, Sync,
    Feedback] = KINDS;

  class WebGLUniformLocation {
    #context;
    #program;
    #link;
    #location;
    constructor(key, context, program, link, location) {
      if (key !== KEY) illegal();
      this.#context = context;
      this.#program = program;
      this.#link = link;
      this.#location = location;
    }
    // Calls `act` with what names the uniform; nothing for null.
    static use(context, place, act) {
      if (place === null || place === undefined) return undefined;
      if (!(#link in place)) throw new TypeError("WebGLUniformLocation expected");
      if (place.#context !== context) return context.error(INVALID_OPERATION);
      return act(place.#program, place.#link, place.#location);
    }
    static set(context, place, kind, count, a, b, c, d) {
      if (place === null || place === undefined) return;
      if (!(#link in place)) throw new TypeError("WebGLUniformLocation expected");
      if (place.#context !== context) context.error(INVALID_OPERATION);
      else native.uniform(context.surface, place.#program, place.#link, place.#location, kind, count, a, b, c, d);
    }
  }
  const useLocation = WebGLUniformLocation.use;
  const setUniform = WebGLUniformLocation.set;
  delete WebGLUniformLocation.use;
  delete WebGLUniformLocation.set;
  tag(WebGLUniformLocation, "WebGLUniformLocation");

  // Objects that only hold values.
  const record = (name, fields) => {
    const ctor = { [name]: class {
      #values;
      constructor(key, values) {
        if (key !== KEY) illegal();
        this.#values = values;
      }
      static read(object, rank) { return object.#values[rank]; }
    } }[name];
    const read = ctor.read;
    delete ctor.read;
    fields.forEach((field, rank) => {
      define(ctor.prototype, field, { get() { return read(this, rank); }, enumerable: true, configurable: true });
    });
    tag(ctor, name);
    interfaces[name] = ctor;
    return ctor;
  };
  const ActiveInfo = record("WebGLActiveInfo", ["name", "size", "type"]);
  const Precision = record("WebGLShaderPrecisionFormat", ["rangeMin", "rangeMax", "precision"]);
  interfaces.WebGLUniformLocation = WebGLUniformLocation;

  class WebGLContextEvent extends global.Event {
    #message;
    constructor(type, options = {}) {
      super(type, options);
      this.#message = String(options.statusMessage ?? "");
    }
    get statusMessage() { return this.#message; }
  }
  tag(WebGLContextEvent, "WebGLContextEvent");
  interfaces.WebGLContextEvent = WebGLContextEvent;

  // ---- Bytes -----------------------------------------------------------------------------
  const isView = ArrayBuffer.isView;
  const isBuffer = (data) => data instanceof ArrayBuffer
    || (global.SharedArrayBuffer !== undefined && data instanceof global.SharedArrayBuffer);
  const sizeOf = (view) => view.BYTES_PER_ELEMENT ?? 1;
  // Arrays that may hold texels of each type.
  const ARRAYS = new Map([
    [0x1400, [Int8Array]], [0x1401, [Uint8Array, Uint8ClampedArray]], [0x1402, [Int16Array]],
    [0x1403, [Uint16Array]], [0x1404, [Int32Array]], [0x1405, [Uint32Array]], [0x1406, [Float32Array]],
    [0x8033, [Uint16Array]], [0x8034, [Uint16Array]], [0x8363, [Uint16Array]], [0x140b, [Uint16Array]],
    [0x8d61, [Uint16Array]], [0x8368, [Uint32Array]], [0x8c3b, [Uint32Array]], [0x8c3e, [Uint32Array]],
    [0x84fa, [Uint32Array]],
  ]);
  const fits = (type, view) => ARRAYS.get(type)?.some((ctor) => view instanceof ctor) ?? true;
  const floats = (list) => (list instanceof Float32Array ? list : new Float32Array(list));
  const ints = (list) => (list instanceof Int32Array ? list : new Int32Array(list));
  const uints = (list) => (list instanceof Uint32Array ? list : new Uint32Array(list));
  const LISTS = [floats, ints, uints, floats];

  // ---- Extensions ------------------------------------------------------------------------
  // Constants (value in base 10) and methods that each one adds.
  const COMMON = {
    EXT_color_buffer_half_float: { RGBA16F_EXT: 34842, RGB16F_EXT: 34843,
      FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 33297, UNSIGNED_NORMALIZED_EXT: 35863 },
    EXT_float_blend: {},
    OES_texture_float_linear: {},
    WEBGL_debug_renderer_info: { UNMASKED_VENDOR_WEBGL: 37445, UNMASKED_RENDERER_WEBGL: 37446 },
    WEBGL_lose_context: {
      loseContext() { this.lose(true); },
      restoreContext() { this.restore(); },
    },
  };
  const numbered = (name, first, count) => {
    const out = {};
    for (let i = 0; i < count; i++) out[name + i + "_WEBGL"] = first + i;
    return out;
  };
  const EXTENSIONS = [
    {
      ANGLE_instanced_arrays: {
        VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE: 35070,
        drawArraysInstancedANGLE(mode, first, count, instances) {
          this.draw(native.drawArrays(this.surface, mode, first, count, instances));
        },
        drawElementsInstancedANGLE(mode, count, type, offset, instances) {
          this.draw(native.drawElements(this.surface, mode, count, type, offset, instances));
        },
        vertexAttribDivisorANGLE(index, divisor) { native.vertexAttribDivisor(this.surface, index, divisor); },
      },
      EXT_blend_minmax: { MIN_EXT: 32775, MAX_EXT: 32776 },
      EXT_frag_depth: {},
      EXT_shader_texture_lod: {},
      OES_element_index_uint: {},
      OES_standard_derivatives: { FRAGMENT_SHADER_DERIVATIVE_HINT_OES: 35723 },
      OES_texture_float: {},
      OES_texture_half_float: { HALF_FLOAT_OES: 36193 },
      OES_texture_half_float_linear: {},
      OES_vertex_array_object: {
        VERTEX_ARRAY_BINDING_OES: 34229,
        createVertexArrayOES() { return this.create(6); },
        deleteVertexArrayOES(array = null) { this.remove(6, array); },
        isVertexArrayOES(array = null) { return this.is(6, array); },
        bindVertexArrayOES(array = null) {
          const id = numberOf(this, array, VertexArray);
          if (id >= 0) native.bindVertexArray(this.surface, id);
        },
      },
      WEBGL_color_buffer_float: { RGBA32F_EXT: 34836, FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 33297,
        UNSIGNED_NORMALIZED_EXT: 35863 },
      WEBGL_depth_texture: { UNSIGNED_INT_24_8_WEBGL: 34042 },
      WEBGL_draw_buffers: {
        ...numbered("COLOR_ATTACHMENT", 36064, 16),
        ...numbered("DRAW_BUFFER", 34853, 16),
        MAX_COLOR_ATTACHMENTS_WEBGL: 36063,
        MAX_DRAW_BUFFERS_WEBGL: 34852,
        drawBuffersWEBGL(list) { native.drawBuffers(this.surface, uints(list)); },
      },
      ...COMMON,
    },
    { EXT_color_buffer_float: {}, ...COMMON },
  ];

  // ---- Contexts --------------------------------------------------------------------------
  // What a context holds; the page only sees its interface.
  class State {
    objects = new Map();
    extensions = new Map();
    // Lost on purpose: `restoreContext` may be called.
    onPurpose = false;
    restorable = false;
    constructor(canvas, surface, version, attributes) {
      this.canvas = canvas;
      this.surface = surface;
      this.version = version;
      this.attributes = attributes;
      this.colorSpace = "srgb";
      this.unpackColorSpace = "srgb";
    }
    error(code) { native.fail(this.surface, code); }
    get lost() { return native.isContextLost(this.surface); }
    // Object of this kind and number; the page always gets the same one.
    object(kind, id) { return this.objects.get(id) ?? null; }
    keep(kind, id) {
      if (id === 0) return null;
      const object = new KINDS[kind](KEY, this, id);
      this.objects.set(id, object);
      return object;
    }
    create(kind) { return this.keep(kind, native.create(this.surface, kind)); }
    remove(kind, object) {
      const id = numberOf(this, object, KINDS[kind]);
      if (id <= 0) return;
      native.delete(this.surface, kind, id);
      if (!native.is(this.surface, kind, id)) this.objects.delete(id);
    }
    is(kind, object) {
      if (object === null || object === undefined) return false;
      const id = numberOf(this, object, KINDS[kind]);
      return id > 0 && native.is(this.surface, kind, id);
    }
    // Value given by the engine.
    value(found) {
      if (found === null || typeof found !== "object") return found;
      const [kind, list] = found;
      switch (kind) {
        case "o": return this.object(list[0], list[1]);
        case "i": return new Int32Array(list);
        case "u": return new Uint32Array(list);
        case "f": return new Float32Array(list);
        default: return found;
      }
    }
    // After a drawing call: true if the engine gave up.
    draw(lost) {
      if (lost) this.lose(false);
    }
    lose(onPurpose) {
      if (onPurpose) {
        if (this.lost) return this.error(INVALID_OPERATION);
        native.lose(this.surface);
      }
      this.onPurpose = onPurpose;
      this.restorable = false;
      this.objects.clear();
      global.setTimeout(() => {
        const event = new WebGLContextEvent("webglcontextlost", { cancelable: true });
        this.canvas.dispatchEvent(event);
        this.restorable = event.defaultPrevented;
      }, 0);
    }
    restore() {
      if (!this.lost || !this.onPurpose || !this.restorable) return this.error(INVALID_OPERATION);
      global.setTimeout(() => {
        if (!this.lost || !native.restore(this.surface)) return;
        this.extensions.clear();
        this.canvas.dispatchEvent(new WebGLContextEvent("webglcontextrestored"));
      }, 0);
    }
  }

  let stateOf;
  class Base {
    #state;
    constructor(key, state) {
      if (key !== KEY) illegal();
      this.#state = state;
    }
    static {
      stateOf = (context) => context.#state;
    }
  }

  const methods = {};
  // Calls of numbers only, with the number of their arguments.
  const plain = "activeTexture 1 blendColor 4 blendEquationSeparate 2 blendFuncSeparate 4 clearColor 4 clearDepth 1 "
    + "clearStencil 1 colorMask 4 copyTexImage2D 8 cullFace 1 depthFunc 1 depthMask 1 depthRange 2 disable 1 "
    + "disableVertexAttribArray 1 enable 1 enableVertexAttribArray 1 frontFace 1 generateMipmap 1 hint 2 isEnabled 1 "
    + "lineWidth 1 pixelStorei 2 polygonOffset 2 sampleCoverage 2 scissor 4 stencilFuncSeparate 4 "
    + "stencilMaskSeparate 2 stencilOpSeparate 4 vertexAttribPointer 6 viewport 4 getError 0 isContextLost 0 "
    + "checkFramebufferStatus 1 getVertexAttribOffset 2";
  const plain2 = "beginTransformFeedback 1 copyBufferSubData 5 endQuery 1 endTransformFeedback 0 "
    + "pauseTransformFeedback 0 readBuffer 1 resumeTransformFeedback 0 vertexAttribDivisor 2 vertexAttribIPointer 5 "
    + "invalidateFramebuffer 1";
  const list = (into, text) => {
    const words = text.split(" ");
    for (let i = 0; i < words.length; i += 2) {
      const call = native[words[i]];
      const name = words[i];
      into[name] = [
        { [name]() { return call(stateOf(this).surface); } },
        { [name](a) { return call(stateOf(this).surface, a); } },
        { [name](a, b) { return call(stateOf(this).surface, a, b); } },
        { [name](a, b, c) { return call(stateOf(this).surface, a, b, c); } },
        { [name](a, b, c, d) { return call(stateOf(this).surface, a, b, c, d); } },
        { [name](a, b, c, d, e) { return call(stateOf(this).surface, a, b, c, d, e); } },
        { [name](a, b, c, d, e, f) { return call(stateOf(this).surface, a, b, c, d, e, f); } },
        null,
        { [name](a, b, c, d, e, f, g, h) { return call(stateOf(this).surface, a, b, c, d, e, f, g, h); } },
      ][Number(words[i + 1])][name];
    }
  };
  list(methods, plain);
  const methods2 = {};
  list(methods2, plain2);

  // Objects: `create…`, `delete…`, `is…`.
  const life = (into, names) => {
    for (const [name, kind] of names) {
      Object.assign(into, {
        ["create" + name]() { return stateOf(this).create(kind); },
        ["delete" + name](object) { stateOf(this).remove(kind, object); },
        ["is" + name](object) { return stateOf(this).is(kind, object); },
      });
    }
  };
  life(methods, [["Buffer", 0], ["Texture", 1], ["Renderbuffer", 2], ["Framebuffer", 3], ["Shader", 4],
    ["Program", 5]]);
  life(methods2, [["VertexArray", 6], ["Sampler", 7], ["Query", 8], ["Sync", 9], ["TransformFeedback", 10]]);
  delete methods2.createSync;

  // Questions whose answer may be an object or an array.
  const ask = (into, names) => {
    for (const name of names) {
      const call = native[name];
      into[name] = {
        [name](a, b, c) {
          const state = stateOf(this);
          return state.value(call(state.surface, a, b, c));
        },
      }[name];
    }
  };
  ask(methods, ["getParameter", "getBufferParameter", "getTexParameter", "getRenderbufferParameter",
    "getFramebufferAttachmentParameter", "getVertexAttrib"]);
  ask(methods2, ["getIndexedParameter", "getQuery"]);

  // Number of an object argument, or -1 when the call must stop.
  const program = (state, object) => numberOf(state, object, Program);
  const shader = (state, object) => numberOf(state, object, Shader);
  // Names longer than this, or with other characters, are refused.
  const named = (state, name) => {
    const text = String(name);
    if (text.length > (state.version === 2 ? 1024 : 256)) {
      state.error(INVALID_VALUE);
      return null;
    }
    return text;
  };

  const upload = (state, args, volume, sub) => {
    // target, level, [internal], [x, y, (z)], then width, height, (depth),
    // [border], format, type, source, [offset].
    const sizes = volume ? 3 : 2;
    const target = args[0];
    const level = args[1];
    let at = 2;
    const internal = sub ? 0 : Number(args[at++]);
    const place = [0, 0, 0];
    if (sub) for (let i = 0; i < sizes; i++) place[i] = args[at++];
    const size = [-1, -1, 1];
    const short = args.length <= at + 3;
    if (!short) {
      for (let i = 0; i < sizes; i++) size[i] = args[at++];
      if (!sub && Number(args[at++]) !== 0) return state.error(INVALID_VALUE);
    }
    const format = args[at++];
    const type = args[at++];
    const source = args[at++];
    const offset = Number(args[at] ?? 0);
    // An internal format of 0 means a partial upload to the engine.
    const code = sub ? 0 : internal || 1;
    const bytes = (start, view) => {
      native.texImage(state.surface, target, level, code, ...place, ...size, format, type, start, view);
    };
    if (!short && (source === null || source === undefined)) return bytes(-1, null);
    if (!short && typeof source === "number") return bytes(source, null);
    if (!short && isView(source)) {
      if (!fits(Number(type), source)) return state.error(INVALID_OPERATION);
      return bytes(offset * sizeOf(source), source);
    }
    const picture = (kind, width, height, from) => {
      const own = size[0] < 0 ? [width, height, 1] : size;
      native.texPicture(state.surface, target, level, code, ...place, ...own, format, type, kind, from);
    };
    if (source instanceof ImageData) return picture(2, source.width, source.height, source.data);
    if (global.HTMLVideoElement !== undefined && source instanceof global.HTMLVideoElement) {
      return picture(2, 1, 1, new Uint8ClampedArray(4));
    }
    const found = sourceOf(source);
    // An image that is not there yet: its texture is left empty.
    if (found === null) return state.error(INVALID_VALUE);
    return picture(found.kind === "c" ? 0 : 1, found.width, found.height, found.id);
  };

  const attribute = (state, index, a, b = 0, c = 0, d = 1) => {
    native.attributeFloat(state.surface, index, a, b, c, d);
  };
  const attributes = (state, index, values, count) => {
    if (values.length < count) return state.error(INVALID_VALUE);
    return attribute(state, index, values[0], ...Array.from({ length: count - 1 }, (_, i) => values[i + 1]));
  };
  const active = (state, what, object, index) => {
    const id = program(state, object);
    const found = id < 0 ? null : native.active(state.surface, what, id, index);
    return found === null ? null : new ActiveInfo(KEY, found);
  };
  const find = (state, what, object, name) => {
    const id = program(state, object);
    const text = named(state, name);
    return id < 0 || text === null ? -1 : native.find(state.surface, what, id, text);
  };

  Object.assign(methods, {
    getContextAttributes() {
      const state = stateOf(this);
      return state.lost ? null : { ...state.attributes };
    },
    getSupportedExtensions() {
      const state = stateOf(this);
      return state.lost ? null : Object.keys(EXTENSIONS[state.version - 1]);
    },
    getExtension(name) {
      const state = stateOf(this);
      const wanted = String(name).toLowerCase();
      const known = EXTENSIONS[state.version - 1];
      const found = Object.keys(known).find((key) => key.toLowerCase() === wanted);
      // `WEBGL_lose_context` also serves a lost context.
      if (found === undefined || (state.lost && found !== "WEBGL_lose_context")) return null;
      let extension = state.extensions.get(found);
      if (extension === undefined) {
        const proto = {};
        for (const [key, value] of Object.entries(known[found])) {
          define(proto, key, typeof value === "function"
            ? { value: { [key](...args) { return value.apply(state, args); } }[key], enumerable: true }
            : { value, enumerable: true });
        }
        tag({ prototype: proto }, found);
        extension = Object.create(proto);
        state.extensions.set(found, extension);
        native.enableExtension(state.surface, found);
      }
      return extension;
    },
    finish() { stateOf(this); },
    flush() { stateOf(this); },

    // State with a shorter form.
    blendEquation(mode) { native.blendEquationSeparate(stateOf(this).surface, mode, mode); },
    blendFunc(source, target) { native.blendFuncSeparate(stateOf(this).surface, source, target, source, target); },
    stencilFunc(test, reference, mask) {
      native.stencilFuncSeparate(stateOf(this).surface, 0x408, test, reference, mask);
    },
    stencilMask(mask) { native.stencilMaskSeparate(stateOf(this).surface, 0x408, mask); },
    stencilOp(fail, depthFail, pass) {
      native.stencilOpSeparate(stateOf(this).surface, 0x408, fail, depthFail, pass);
    },

    // Drawing.
    clear(mask) {
      const state = stateOf(this);
      state.draw(native.clear(state.surface, mask));
    },
    drawArrays(mode, first, count) {
      const state = stateOf(this);
      state.draw(native.drawArrays(state.surface, mode, first, count, 1));
    },
    drawElements(mode, count, type, offset) {
      const state = stateOf(this);
      state.draw(native.drawElements(state.surface, mode, count, type, offset, 1));
    },

    // Buffers.
    bindBuffer(target, buffer) {
      const state = stateOf(this);
      const id = numberOf(state, buffer, Buffer);
      if (id >= 0) native.bindBuffer(state.surface, target, id);
    },
    bufferData(target, data, usage, offset = 0, length = 0) {
      const { surface } = stateOf(this);
      if (data === null || data === undefined) native.fail(surface, INVALID_VALUE);
      else if (isView(data)) {
        const size = sizeOf(data);
        native.bufferData(surface, target, usage, 0, offset * size, length > 0 ? length * size : -1, data);
      } else if (isBuffer(data)) native.bufferData(surface, target, usage, 0, 0, -1, data);
      else native.bufferData(surface, target, usage, Number(data), 0, 0, null);
    },
    bufferSubData(target, place, data, offset = 0, length = 0) {
      const { surface } = stateOf(this);
      if (!isView(data) && !isBuffer(data)) throw new TypeError("bufferSubData: an ArrayBuffer or a view is expected");
      const size = sizeOf(data);
      native.bufferSubData(surface, target, place, offset * size, length > 0 ? length * size : -1, data);
    },

    // Shaders and programs.
    createShader(kind) {
      const state = stateOf(this);
      return state.keep(4, native.createShader(state.surface, kind));
    },
    shaderSource(object, source) {
      const state = stateOf(this);
      const id = shader(state, object);
      if (id >= 0) native.shaderSource(state.surface, id, String(source));
    },
    bindAttribLocation(object, location, name) {
      const state = stateOf(this);
      const id = program(state, object);
      const text = named(state, name);
      if (id >= 0 && text !== null) native.bindAttribLocation(state.surface, id, location, text);
    },
    getAttachedShaders(object) {
      const state = stateOf(this);
      const id = program(state, object);
      const found = id < 0 ? null : native.getAttachedShaders(state.surface, id);
      return found === null ? null : found[1].map((shader) => state.object(4, shader));
    },
    getActiveAttrib(object, index) { return active(stateOf(this), 0, object, index); },
    getActiveUniform(object, index) { return active(stateOf(this), 1, object, index); },
    getAttribLocation(object, name) { return find(stateOf(this), 0, object, name); },
    getUniformLocation(object, name) {
      const state = stateOf(this);
      const id = program(state, object);
      const text = named(state, name);
      const found = id < 0 || text === null ? null : native.getUniformLocation(state.surface, id, text);
      return found === null ? null : new WebGLUniformLocation(KEY, state, id, found[1], found[0]);
    },
    getUniform(object, place) {
      const state = stateOf(this);
      const id = program(state, object);
      if (id < 0) return null;
      return useLocation(state, place, (owner, link, location) => {
        if (owner === id) return state.value(native.getUniform(state.surface, id, link, location));
        state.error(INVALID_OPERATION);
        return null;
      }) ?? null;
    },
    getShaderPrecisionFormat(kind, precision) {
      const state = stateOf(this);
      if (![0x8b30, 0x8b31].includes(Number(kind)) || !(precision >= 0x8df0 && precision <= 0x8df5)) {
        state.error(INVALID_ENUM);
        return null;
      }
      return new Precision(KEY, precision <= 0x8df2 ? [127, 127, 23] : [31, 30, 0]);
    },

    // Attributes without an array.
    vertexAttrib1f(index, a) { attribute(stateOf(this), index, a); },
    vertexAttrib2f(index, a, b) { attribute(stateOf(this), index, a, b); },
    vertexAttrib3f(index, a, b, c) { attribute(stateOf(this), index, a, b, c); },
    vertexAttrib4f(index, a, b, c, d) { attribute(stateOf(this), index, a, b, c, d); },
    vertexAttrib1fv(index, values) { attributes(stateOf(this), index, values, 1); },
    vertexAttrib2fv(index, values) { attributes(stateOf(this), index, values, 2); },
    vertexAttrib3fv(index, values) { attributes(stateOf(this), index, values, 3); },
    vertexAttrib4fv(index, values) { attributes(stateOf(this), index, values, 4); },

    // Textures and framebuffers.
    bindTexture(target, texture) {
      const state = stateOf(this);
      const id = numberOf(state, texture, Texture);
      if (id >= 0) native.bindTexture(state.surface, target, id);
    },
    texParameterf(target, name, value) { native.texParameter(stateOf(this).surface, target, name, value); },
    texParameteri(target, name, value) {
      native.texParameter(stateOf(this).surface, target, name, Math.trunc(value));
    },
    texImage2D(...args) {
      if (args.length < 6) throw new TypeError("texImage2D: 6 arguments are expected, or 9");
      upload(stateOf(this), args, false, false);
    },
    texSubImage2D(...args) {
      if (args.length < 7) throw new TypeError("texSubImage2D: 7 arguments are expected, or 9");
      upload(stateOf(this), args, false, true);
    },
    copyTexSubImage2D(target, level, x, y, left, bottom, width, height) {
      native.copyTexSubImage(stateOf(this).surface, target, level, x, y, 0, left, bottom, width, height);
    },
    compressedTexImage2D() { stateOf(this).error(INVALID_ENUM); },
    compressedTexSubImage2D() { stateOf(this).error(INVALID_ENUM); },
    bindRenderbuffer(target, renderbuffer) {
      const state = stateOf(this);
      const id = numberOf(state, renderbuffer, Renderbuffer);
      if (id >= 0) native.bindRenderbuffer(state.surface, target, id);
    },
    renderbufferStorage(target, format, width, height) {
      native.renderbufferStorage(stateOf(this).surface, target, 0, format, width, height);
    },
    bindFramebuffer(target, framebuffer) {
      const state = stateOf(this);
      const id = numberOf(state, framebuffer, Framebuffer);
      if (id >= 0) native.bindFramebuffer(state.surface, target, id);
    },
    framebufferTexture2D(target, attachment, kind, texture, level) {
      const state = stateOf(this);
      const id = numberOf(state, texture, Texture);
      if (id >= 0) native.framebufferTexture2D(state.surface, target, attachment, kind, id, level);
    },
    framebufferRenderbuffer(target, attachment, kind, renderbuffer) {
      const state = stateOf(this);
      const id = numberOf(state, renderbuffer, Renderbuffer);
      if (id >= 0) native.framebufferRenderbuffer(state.surface, target, attachment, kind, id);
    },
    readPixels(x, y, width, height, format, type, out, offset = 0) {
      const state = stateOf(this);
      const read = (start, view) => {
        native.readPixels(state.surface, x, y, width, height, format, type, start, view);
      };
      if (typeof out === "number" && state.version === 2) read(out, null);
      else if (!isView(out)) state.error(INVALID_VALUE);
      else if (!fits(Number(type), out)) state.error(INVALID_OPERATION);
      else read(offset * sizeOf(out), out);
    },
  });

  // Calls on one program or one shader.
  for (const [names, ctor] of [
    [["compileShader", "getShaderParameter", "getShaderInfoLog", "getShaderSource"], Shader],
    [["linkProgram", "validateProgram", "useProgram", "getProgramParameter", "getProgramInfoLog"], Program],
  ]) {
    for (const name of names) {
      const call = native[name];
      methods[name] = {
        [name](object, parameter = 0) {
          const state = stateOf(this);
          const id = numberOf(state, object, ctor);
          return id < 0 ? null : call(state.surface, id, parameter);
        },
      }[name];
    }
  }
  for (const name of ["attachShader", "detachShader"]) {
    const call = native[name];
    methods[name] = {
      [name](object, part) {
        const state = stateOf(this);
        const [id, other] = [program(state, object), shader(state, part)];
        if (id >= 0 && other >= 0) call(state.surface, id, other);
      },
    }[name];
  }

  // `uniform1f`, `uniform2iv`, `uniformMatrix2x3fv`…
  const uniforms = (into, kind, letters) => {
    for (let n = 1; n <= 4; n++) {
      const one = "uniform" + n + letters;
      into[one] = [
        { [one](place, a) { setUniform(stateOf(this), place, kind, 1, a); } },
        { [one](place, a, b) { setUniform(stateOf(this), place, kind, 2, a, b); } },
        { [one](place, a, b, c) { setUniform(stateOf(this), place, kind, 3, a, b, c); } },
        { [one](place, a, b, c, d) { setUniform(stateOf(this), place, kind, 4, a, b, c, d); } },
      ][n - 1][one];
      const several = one + "v";
      into[several] = {
        [several](place, values, offset = 0, length = 0) {
          const state = stateOf(this);
          useLocation(state, place, (owner, link, location) => {
            native.uniforms(state.surface, owner, link, location, kind, n, 1, false, offset, length,
              LISTS[kind](values));
          });
        },
      }[several];
    }
  };
  uniforms(methods, 0, "f");
  uniforms(methods, 1, "i");
  uniforms(methods2, 2, "ui");
  for (let columns = 2; columns <= 4; columns++) {
    for (let rows = 2; rows <= 4; rows++) {
      const square = columns === rows;
      const name = "uniformMatrix" + columns + (square ? "" : "x" + rows) + "fv";
      (square ? methods : methods2)[name] = {
        [name](place, transpose, values, offset = 0, length = 0) {
          const state = stateOf(this);
          // WebGL 1 has no transposition.
          if (transpose && state.version === 1) return state.error(INVALID_VALUE);
          return useLocation(state, place, (owner, link, location) => {
            native.uniforms(state.surface, owner, link, location, 3, columns, rows, transpose, offset, length,
              floats(values));
          });
        },
      }[name];
    }
  }

  const sampler = (state, object) => numberOf(state, object, Sampler);
  Object.assign(methods2, {
    drawArraysInstanced(mode, first, count, instances) {
      const state = stateOf(this);
      state.draw(native.drawArrays(state.surface, mode, first, count, instances));
    },
    drawElementsInstanced(mode, count, type, offset, instances) {
      const state = stateOf(this);
      state.draw(native.drawElements(state.surface, mode, count, type, offset, instances));
    },
    drawRangeElements(mode, start, end, count, type, offset) {
      const state = stateOf(this);
      if (end < start) state.error(INVALID_VALUE);
      else state.draw(native.drawElements(state.surface, mode, count, type, offset, 1));
    },
    bindVertexArray(array) {
      const state = stateOf(this);
      const id = numberOf(state, array, VertexArray);
      if (id >= 0) native.bindVertexArray(state.surface, id);
    },
    bindBufferBase(target, index, buffer) {
      const state = stateOf(this);
      const id = numberOf(state, buffer, Buffer);
      if (id >= 0) native.bindBufferBase(state.surface, target, index, id);
    },
    bindBufferRange(target, index, buffer, offset, size) {
      const state = stateOf(this);
      const id = numberOf(state, buffer, Buffer);
      if (id >= 0) native.bindBufferRange(state.surface, target, index, id, offset, size);
    },
    getBufferSubData(target, place, out, offset = 0, length = 0) {
      const { surface } = stateOf(this);
      if (!isView(out)) throw new TypeError("getBufferSubData: a view is expected");
      const size = sizeOf(out);
      native.getBufferSubData(surface, target, place, offset * size, length > 0 ? length * size : -1, out);
    },
    bindTransformFeedback(target, object) {
      const state = stateOf(this);
      const id = numberOf(state, object, Feedback);
      if (id >= 0) native.bindTransformFeedback(state.surface, target, id);
    },
    transformFeedbackVaryings(object, names, mode) {
      const state = stateOf(this);
      const id = program(state, object);
      if (id >= 0) native.transformFeedbackVaryings(state.surface, id, mode, Array.from(names, String));
    },
    getTransformFeedbackVarying(object, index) { return active(stateOf(this), 2, object, index); },

    // Textures.
    texImage3D(...args) {
      if (args.length < 10) throw new TypeError("texImage3D: 10 arguments are expected");
      upload(stateOf(this), args, true, false);
    },
    texSubImage3D(...args) {
      if (args.length < 11) throw new TypeError("texSubImage3D: 11 arguments are expected");
      upload(stateOf(this), args, true, true);
    },
    texStorage2D(target, levels, format, width, height) {
      const state = stateOf(this);
      if (Number(target) !== 0xde1 && Number(target) !== 0x8513) state.error(INVALID_ENUM);
      else native.texStorage(state.surface, target, levels, format, width, height, 1);
    },
    texStorage3D(target, levels, format, width, height, depth) {
      const state = stateOf(this);
      if (Number(target) !== 0x806f && Number(target) !== 0x8c1a) state.error(INVALID_ENUM);
      else native.texStorage(state.surface, target, levels, format, width, height, depth);
    },
    copyTexSubImage3D(target, level, x, y, z, left, bottom, width, height) {
      native.copyTexSubImage(stateOf(this).surface, target, level, x, y, z, left, bottom, width, height);
    },
    compressedTexImage3D() { stateOf(this).error(INVALID_ENUM); },
    compressedTexSubImage3D() { stateOf(this).error(INVALID_ENUM); },
    bindSampler(unit, object) {
      const state = stateOf(this);
      const id = sampler(state, object);
      if (id >= 0) native.bindSampler(state.surface, unit, id);
    },
    samplerParameterf(object, name, value) {
      const state = stateOf(this);
      const id = sampler(state, object);
      if (id >= 0) native.samplerParameter(state.surface, id, name, value);
    },
    samplerParameteri(object, name, value) {
      const state = stateOf(this);
      const id = sampler(state, object);
      if (id >= 0) native.samplerParameter(state.surface, id, name, Math.trunc(value));
    },
    getSamplerParameter(object, name) {
      const state = stateOf(this);
      const id = sampler(state, object);
      return id < 0 ? null : native.getSamplerParameter(state.surface, id, name);
    },

    // Framebuffers.
    drawBuffers(buffers) { native.drawBuffers(stateOf(this).surface, uints(buffers)); },
    blitFramebuffer(a, b, c, d, e, f, g, h, mask, filter) {
      const state = stateOf(this);
      state.draw(native.blitFramebuffer(state.surface, a, b, c, d, e, f, g, h, mask, filter));
    },
    framebufferTextureLayer(target, attachment, texture, level, layer) {
      const state = stateOf(this);
      const id = numberOf(state, texture, Texture);
      if (id >= 0) native.framebufferTextureLayer(state.surface, target, attachment, id, level, layer);
    },
    invalidateSubFramebuffer(target) { native.invalidateFramebuffer(stateOf(this).surface, target); },
    renderbufferStorageMultisample(target, samples, format, width, height) {
      native.renderbufferStorage(stateOf(this).surface, target, samples, format, width, height);
    },
    getInternalformatParameter(target, format, name) {
      const state = stateOf(this);
      if (Number(name) !== 0x80a9) {
        state.error(INVALID_ENUM);
        return null;
      }
      return state.value(native.getInternalformatSamples(state.surface, target, format));
    },
    clearBufferfi(buffer, rank, depth, stencil) {
      const state = stateOf(this);
      state.draw(native.clearBufferfi(state.surface, buffer, rank, depth, stencil));
    },

    // Queries and fences: everything is done when a call returns.
    beginQuery(target, object) {
      const state = stateOf(this);
      const id = numberOf(state, object, Query);
      if (id >= 0) native.beginQuery(state.surface, target, id);
    },
    getQueryParameter(object, name) {
      const state = stateOf(this);
      const id = numberOf(state, object, Query);
      if (id < 0) return null;
      const result = native.queryResult(state.surface, id);
      if (Number(name) === 0x8867) return result !== null;
      if (Number(name) === 0x8866 && result !== null) return result;
      state.error(Number(name) === 0x8866 ? INVALID_OPERATION : INVALID_ENUM);
      return null;
    },
    fenceSync(condition, flags) {
      const state = stateOf(this);
      if (Number(condition) === 0x9117 && Number(flags) === 0) return state.create(9);
      state.error(Number(condition) === 0x9117 ? INVALID_VALUE : INVALID_ENUM);
      return null;
    },
    clientWaitSync(object) {
      const state = stateOf(this);
      const id = numberOf(state, object, Sync);
      if (id > 0 && native.is(state.surface, 9, id)) return 0x911a;
      state.error(INVALID_VALUE);
      return 0x911d;
    },
    waitSync(object) {
      const state = stateOf(this);
      if (!state.is(9, object)) state.error(INVALID_VALUE);
    },
    getSyncParameter(object, name) {
      const state = stateOf(this);
      const values = { 0x9112: 0x9116, 0x9113: 0x9117, 0x9114: 0x9119, 0x9115: 0 };
      const value = values[Number(name)];
      if (!state.is(9, object)) state.error(INVALID_VALUE);
      else if (value === undefined) state.error(INVALID_ENUM);
      else return value;
      return null;
    },

    // Programs.
    getFragDataLocation(object, name) { return find(stateOf(this), 1, object, name); },
    getUniformBlockIndex(object, name) { return find(stateOf(this), 2, object, name) >>> 0; },
    getActiveUniformBlockName(object, index) {
      const state = stateOf(this);
      const id = program(state, object);
      return id < 0 ? null : native.getActiveUniformBlockName(state.surface, id, index);
    },
    getActiveUniformBlockParameter(object, index, name) {
      const state = stateOf(this);
      const id = program(state, object);
      return id < 0 ? null : state.value(native.getActiveUniformBlockParameter(state.surface, id, index, name));
    },
    getUniformIndices(object, names) {
      const state = stateOf(this);
      const id = program(state, object);
      return id < 0 ? null : native.getUniformIndices(state.surface, id, Array.from(names, String));
    },
    getActiveUniforms(object, indices, name) {
      const state = stateOf(this);
      const id = program(state, object);
      const found = id < 0 ? null : native.getActiveUniforms(state.surface, id, name, uints(indices));
      // `UNIFORM_IS_ROW_MAJOR` is a boolean.
      return found !== null && Number(name) === 0x8a3e ? found.map(Boolean) : found;
    },
    uniformBlockBinding(object, index, binding) {
      const state = stateOf(this);
      const id = program(state, object);
      if (id >= 0) native.uniformBlockBinding(state.surface, id, index, binding);
    },
    vertexAttribI4i(index, a, b, c, d) { native.attributeInteger(stateOf(this).surface, index, a, b, c, d); },
    vertexAttribI4ui(index, a, b, c, d) { native.attributeInteger(stateOf(this).surface, index, a, b, c, d); },
    vertexAttribI4iv(index, values) { native.attributeInteger(stateOf(this).surface, index, ...ints(values)); },
    vertexAttribI4uiv(index, values) { native.attributeInteger(stateOf(this).surface, index, ...uints(values)); },
  });
  // `clearBufferfv`, `clearBufferiv`, `clearBufferuiv`.
  ["fv", "iv", "uiv"].forEach((letters, kind) => {
    const name = "clearBuffer" + letters;
    methods2[name] = {
      [name](buffer, rank, values, offset = 0) {
        const state = stateOf(this);
        const list = LISTS[kind](values);
        const needed = Number(buffer) === 0x1800 ? 4 : 1;
        if (list.length < offset + needed) return state.error(INVALID_VALUE);
        const [a, b = 0, c = 0, d = 0] = list.subarray(offset, offset + 4);
        return state.draw(native.clearBuffer(state.surface, kind, buffer, rank, a, b, c, d));
      },
    }[name];
  });

  const interfaceOf = (name, ...parts) => {
    const ctor = { [name]: class { constructor() { illegal(); } } }[name];
    for (const part of parts) {
      for (const [key, value] of Object.entries(part)) {
        define(ctor.prototype, key, { value, writable: true, enumerable: true, configurable: true });
      }
    }
    const getters = {
      canvas: (state) => state.canvas,
      drawingBufferWidth: (state) => Math.floor(native.size(state.surface) / 65536),
      drawingBufferHeight: (state) => native.size(state.surface) % 65536,
      drawingBufferFormat: (state) => (state.attributes.alpha ? 0x8058 : 0x8051),
    };
    for (const [key, read] of Object.entries(getters)) {
      define(ctor.prototype, key, { get() { return read(stateOf(this)); }, enumerable: true, configurable: true });
    }
    for (const [key, field] of [["drawingBufferColorSpace", "colorSpace"], ["unpackColorSpace", "unpackColorSpace"]]) {
      define(ctor.prototype, key, {
        get() { return stateOf(this)[field]; },
        set(value) {
          if (["srgb", "display-p3"].includes(String(value))) stateOf(this)[field] = String(value);
        },
        enumerable: true, configurable: true,
      });
    }
    tag(ctor, name);
    interfaces[name] = ctor;
    return ctor;
  };
  const Context1 = interfaceOf("WebGLRenderingContext", methods);
  const Context2 = interfaceOf("WebGL2RenderingContext", methods, methods2);
  constants(Context1, ONE);
  constants(Context2, ONE, TWO);

  // ---- Canvases --------------------------------------------------------------------------
  const contexts = new Map();
  const side = (value) => Math.max(1, Math.min(8192, value));
  return {
    interfaces,
    open(canvas, version, given) {
      const asked = given !== null && typeof given === "object" ? given : {};
      const flag = (name, usual) => (asked[name] === undefined ? usual : Boolean(asked[name]));
      const attributes = {
        alpha: flag("alpha", true), antialias: flag("antialias", true), depth: flag("depth", true),
        desynchronized: false, failIfMajorPerformanceCaveat: flag("failIfMajorPerformanceCaveat", false),
        powerPreference: ["low-power", "high-performance"].includes(asked.powerPreference)
          ? asked.powerPreference : "default",
        premultipliedAlpha: flag("premultipliedAlpha", true),
        preserveDrawingBuffer: flag("preserveDrawingBuffer", false), stencil: flag("stencil", false),
        xrCompatible: false,
      };
      const surface = idOf(canvas);
      const lost = attributes.failIfMajorPerformanceCaveat ? null : native.open(surface, side(canvas.width),
        side(canvas.height), version === 2, attributes.alpha, attributes.depth, attributes.stencil,
        attributes.antialias, attributes.premultipliedAlpha, attributes.preserveDrawingBuffer);
      if (lost === null) {
        // As the page may ask why.
        global.setTimeout(() => {
          canvas.dispatchEvent(new WebGLContextEvent("webglcontextcreationerror", {
            statusMessage: "WebGL is drawn by the processor, or there is no memory left for it" }));
        }, 0);
        return null;
      }
      contexts.get(lost)?.lose(false);
      const state = new State(canvas, surface, version, attributes);
      contexts.set(surface, state);
      const context = new Base(KEY, state);
      Object.setPrototypeOf(context, (version === 2 ? Context2 : Context1).prototype);
      return context;
    },
    resize(canvas) { native.resize(idOf(canvas), side(canvas.width), side(canvas.height)); },
    // Brings the image to the surface that the 2D canvas reads.
    sync(canvas) { native.snapshot(idOf(canvas)); },
  };
})
