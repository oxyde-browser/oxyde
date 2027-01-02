//! Textures, samplers and renderbuffers.

use super::{Context, LAYOUT, Layout, MAX_SIDE, UNITS};
use crate::format::{self, Format, Kind, Pixels};
use crate::gl;
use crate::texture::{Image, Sampling, Texture};

/// Rank of a kind of texture among the bindings of a unit.
pub(super) fn target_rank(target: u32) -> Option<usize> {
    Some(match target {
        gl::TEXTURE_2D => 0,
        gl::TEXTURE_CUBE_MAP => 1,
        gl::TEXTURE_3D => 2,
        gl::TEXTURE_2D_ARRAY => 3,
        _ => return None,
    })
}

/// Kind of texture and face that an image target names.
pub(super) fn image_target(target: u32) -> Option<(u32, usize)> {
    match target {
        gl::TEXTURE_2D | gl::TEXTURE_3D | gl::TEXTURE_2D_ARRAY => Some((target, 0)),
        _ => {
            let face = target.checked_sub(gl::TEXTURE_CUBE_MAP_POSITIVE_X)?;
            (face < 6).then_some((gl::TEXTURE_CUBE_MAP, face as usize))
        }
    }
}

/// A rectangle (or a box) of texels.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    /// First texel: column, row, layer.
    pub at: [i32; 3],
    /// Width, height, depth.
    pub size: [i32; 3],
}

/// Where the texels come from.
#[derive(Clone, Copy, Debug)]
pub enum Texels<'a> {
    /// Nothing: texels at zero.
    Empty,
    /// Bytes of the page, laid out as `pixelStorei` says.
    Bytes(&'a [u8]),
    /// From this byte of the buffer bound to `PIXEL_UNPACK_BUFFER`.
    Buffer(u32),
    /// A picture: four bytes per pixel, rows from the top, colors not
    /// multiplied by the opacity.
    Picture(&'a [u8]),
}

impl Layout {
    /// First byte, bytes from a row to the next, from a layer to the next,
    /// and number of bytes needed.
    pub(super) fn measure(&self, [w, h, d]: [u32; 3], texel: usize) -> Option<[usize; 4]> {
        let texel = texel as u64;
        let pick = |own: u32, other: u32| u64::from(if own == 0 { other } else { own });
        let alignment = u64::from(self.alignment);
        let row = (pick(self.row_length, w) * texel).next_multiple_of(alignment);
        let layer = row.checked_mul(pick(self.image_height, h))?;
        let first = u64::from(self.skip_images)
            .checked_mul(layer)?
            .checked_add(u64::from(self.skip_rows) * row)?
            .checked_add(u64::from(self.skip_pixels) * texel)?;
        let needed = if w == 0 || h == 0 || d == 0 {
            0
        } else {
            layer
                .checked_mul(u64::from(d) - 1)?
                .checked_add(row * (u64::from(h) - 1))?
                .checked_add(u64::from(w) * texel)?
                .checked_add(first)?
        };
        let mut out = [0; 4];
        for (out, value) in out.iter_mut().zip([first, row, layer, needed]) {
            *out = usize::try_from(value).ok()?;
        }
        Some(out)
    }
}

/// Writes texels in an image; the area is inside of it, and there are enough
/// bytes.
fn write(
    image: &mut Image,
    at: [u32; 3],
    size: [u32; 3],
    (external, ty): (u32, u32),
    layout: &Layout,
    bytes: &[u8],
) {
    let Some(texel) = format::texel_bytes(external, ty) else {
        return;
    };
    let Some([first, row, layer, _]) = layout.measure(size, texel) else {
        return;
    };
    let integer = matches!(image.format.kind, Kind::Int | Kind::Uint);
    let premultiply =
        layout.premultiply && !integer && matches!(external, gl::RGBA | gl::LUMINANCE_ALPHA);
    for z in 0..size[2] {
        for y in 0..size[1] {
            let from = first + z as usize * layer + y as usize * row;
            let Some(row) = bytes.get(from..from + size[0] as usize * texel) else {
                return;
            };
            let target = if layout.flip { size[1] - 1 - y } else { y };
            let rank = image.rank(at[0], at[1] + target, at[2] + z);
            format::read_texels(&mut image.pixels, rank, external, ty, row, premultiply);
        }
    }
}

/// Writes a picture as bytes of `external` and `ty`.
fn convert(picture: &[u8], external: u32, ty: u32) -> Option<Vec<u8>> {
    let texel = format::texel_bytes(external, ty)?;
    let (pixels, _) = picture.as_chunks::<4>();
    let mut out = vec![0; pixels.len() * texel];
    let integer = matches!(
        external,
        gl::RED_INTEGER | gl::RG_INTEGER | gl::RGB_INTEGER | gl::RGBA_INTEGER
    );
    for (pixel, out) in pixels.iter().zip(out.chunks_exact_mut(texel)) {
        if integer {
            format::write_integers(out, external, ty, pixel.map(u32::from));
        } else {
            let mut color = pixel.map(|c| f32::from(c) / 255.0);
            if external == gl::LUMINANCE_ALPHA {
                color[1] = color[3];
            }
            format::write_floats(out, external, ty, color);
        }
    }
    Some(out)
}

fn positive([w, h, d]: [i32; 3]) -> Option<[u32; 3]> {
    Some([
        u32::try_from(w).ok()?,
        u32::try_from(h).ok()?,
        u32::try_from(d).ok()?,
    ])
}

impl Context {
    /// `activeTexture`.
    pub fn active_texture(&mut self, unit: u32) {
        match unit.checked_sub(gl::TEXTURE0) {
            Some(unit) if (unit as usize) < UNITS => self.unit = unit as usize,
            _ => self.fail(gl::INVALID_ENUM),
        }
    }

    fn known_target(&self, target: u32) -> Option<usize> {
        target_rank(target).filter(|rank| *rank < 2 || self.options.version_2)
    }

    /// `bindTexture`.
    pub fn bind_texture(&mut self, target: u32, id: u32) {
        let Some(rank) = self.known_target(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        if id != 0 {
            let Some(object) = self.textures.get_mut(&id).filter(|t| !t.deleted) else {
                return self.fail(gl::INVALID_OPERATION);
            };
            let texture = object.texture.get_or_insert_with(|| Texture::new(target));
            if texture.target != target {
                return self.fail(gl::INVALID_OPERATION);
            }
        }
        self.units[self.unit][rank] = id;
    }

    /// Texture bound to `target` in the current unit, or an error.
    pub(super) fn bound_texture(&mut self, target: u32) -> Option<&mut Texture> {
        let Some(rank) = self.known_target(target) else {
            self.fail(gl::INVALID_ENUM);
            return None;
        };
        let id = self.units[self.unit][rank];
        if id == 0 {
            self.fail(gl::INVALID_OPERATION);
        }
        self.textures.get_mut(&id)?.texture.as_mut()
    }

    fn sampling_parameter(&mut self, sampler: bool, name: u32, value: f32) -> Option<Change> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a name: others become an unknown one"
        )]
        let word = value as u32;
        let new = self.options.version_2;
        let filter = |w| (gl::NEAREST_MIPMAP_NEAREST..=gl::LINEAR_MIPMAP_LINEAR).contains(&w);
        let simple = matches!(word, gl::NEAREST | gl::LINEAR);
        let wrap = matches!(word, gl::REPEAT | gl::CLAMP_TO_EDGE | gl::MIRRORED_REPEAT);
        let (known, change) = match name {
            gl::TEXTURE_MIN_FILTER => (simple || filter(word), Change::Min(word)),
            gl::TEXTURE_MAG_FILTER => (simple, Change::Mag(word)),
            gl::TEXTURE_WRAP_S => (wrap, Change::Wrap(0, word)),
            gl::TEXTURE_WRAP_T => (wrap, Change::Wrap(1, word)),
            gl::TEXTURE_WRAP_R if new => (wrap, Change::Wrap(2, word)),
            gl::TEXTURE_MIN_LOD if new => (true, Change::MinLod(value)),
            gl::TEXTURE_MAX_LOD if new => (true, Change::MaxLod(value)),
            gl::TEXTURE_COMPARE_MODE if new => (
                matches!(word, gl::NONE | gl::COMPARE_REF_TO_TEXTURE),
                Change::CompareMode(word),
            ),
            gl::TEXTURE_COMPARE_FUNC if new => (
                (gl::NEVER..=gl::ALWAYS).contains(&word),
                Change::Compare(word),
            ),
            gl::TEXTURE_BASE_LEVEL | gl::TEXTURE_MAX_LEVEL if new && !sampler => {
                if value < 0.0 {
                    self.fail(gl::INVALID_VALUE);
                    return None;
                }
                let base = name == gl::TEXTURE_BASE_LEVEL;
                (
                    true,
                    if base {
                        Change::Base(word)
                    } else {
                        Change::Last(word)
                    },
                )
            }
            _ => (false, Change::Min(0)),
        };
        if !known {
            self.fail(gl::INVALID_ENUM);
            return None;
        }
        Some(change)
    }

    /// `texParameterf` and `texParameteri`.
    pub fn texture_parameter(&mut self, target: u32, name: u32, value: f32) {
        if self.bound_texture(target).is_none() {
            return;
        }
        let Some(change) = self.sampling_parameter(false, name, value) else {
            return;
        };
        if let Some(texture) = self.bound_texture(target) {
            match change {
                Change::Base(level) => texture.base_level = level,
                Change::Last(level) => texture.max_level = level,
                change => change.apply(&mut texture.sampling),
            }
        }
    }

    /// `samplerParameterf` and `samplerParameteri`.
    pub fn sampler_parameter(&mut self, id: u32, name: u32, value: f32) {
        if !self.samplers.contains_key(&id) {
            return self.fail(gl::INVALID_OPERATION);
        }
        if let Some(change) = self.sampling_parameter(true, name, value)
            && let Some(sampling) = self.samplers.get_mut(&id)
        {
            change.apply(sampling);
        }
    }

    /// `bindSampler`.
    pub fn bind_sampler(&mut self, unit: u32, id: u32) {
        if id != 0 && !self.samplers.contains_key(&id) {
            return self.fail(gl::INVALID_OPERATION);
        }
        match self.unit_samplers.get_mut(unit as usize) {
            Some(bound) => *bound = id,
            None => self.fail(gl::INVALID_VALUE),
        }
    }

    /// Checks the format of texels; says which one the image takes.
    fn check_format(&mut self, internal: u32, external: u32, ty: u32) -> Option<&'static Format> {
        let new = self.options.version_2;
        let known_type = match ty {
            gl::FLOAT => new || self.has("OES_texture_float"),
            gl::HALF_FLOAT_OES => !new && self.has("OES_texture_half_float"),
            gl::UNSIGNED_BYTE
            | gl::UNSIGNED_SHORT_4_4_4_4
            | gl::UNSIGNED_SHORT_5_5_5_1
            | gl::UNSIGNED_SHORT_5_6_5 => true,
            gl::UNSIGNED_SHORT | gl::UNSIGNED_INT | gl::UNSIGNED_INT_24_8 => {
                new || self.has("WEBGL_depth_texture")
            }
            gl::BYTE
            | gl::SHORT
            | gl::INT
            | gl::HALF_FLOAT
            | gl::UNSIGNED_INT_2_10_10_10_REV
            | gl::UNSIGNED_INT_10F_11F_11F_REV
            | gl::UNSIGNED_INT_5_9_9_9_REV
            | gl::FLOAT_32_UNSIGNED_INT_24_8_REV => new,
            _ => false,
        };
        let known_format = match external {
            gl::ALPHA | gl::RGB | gl::RGBA | gl::LUMINANCE | gl::LUMINANCE_ALPHA => true,
            gl::DEPTH_COMPONENT | gl::DEPTH_STENCIL => new || self.has("WEBGL_depth_texture"),
            _ => new && format::components(external).is_some(),
        };
        if !known_type || !known_format {
            self.fail(gl::INVALID_ENUM);
            return None;
        }
        let found = format::resolve(internal, external, ty).filter(|_| new || internal == external);
        if found.is_none() {
            self.fail(gl::INVALID_OPERATION);
        }
        found
    }

    /// Checks the size of a level.
    fn check_level(&mut self, target: u32, level: i32, size: [i32; 3]) -> Option<(u32, [u32; 3])> {
        let sizes = positive(size);
        let (Ok(level), Some([w, h, d])) = (u32::try_from(level), sizes) else {
            self.fail(gl::INVALID_VALUE);
            return None;
        };
        let most = if level > 13 { 0 } else { MAX_SIDE >> level };
        let deepest = match target {
            gl::TEXTURE_3D => 2048 >> level.min(13),
            gl::TEXTURE_2D_ARRAY => 2048,
            _ => 1,
        };
        let side = if target == gl::TEXTURE_3D {
            deepest
        } else {
            most
        };
        let old = !self.options.version_2
            && level > 0
            && !(w == 0 || h == 0 || (w.is_power_of_two() && h.is_power_of_two()));
        let cube = target == gl::TEXTURE_CUBE_MAP && w != h;
        if most == 0 || w > side || h > side || d > deepest || old || cube {
            self.fail(gl::INVALID_VALUE);
            return None;
        }
        Some((level, [w, h, d]))
    }

    /// Writes `texels` in the area of an image, or fails.
    fn upload(
        &mut self,
        (target, face, level): (u32, usize, u32),
        at: [u32; 3],
        size: [u32; 3],
        (external, ty): (u32, u32),
        texels: Texels<'_>,
    ) {
        let mut layout = self.unpack;
        let owned;
        let bytes = match texels {
            Texels::Empty => return,
            Texels::Bytes(bytes) => bytes,
            Texels::Picture(picture) => {
                layout = Layout {
                    alignment: 1,
                    flip: layout.flip,
                    premultiply: layout.premultiply,
                    ..LAYOUT
                };
                if (external, ty) == (gl::RGBA, gl::UNSIGNED_BYTE) {
                    picture
                } else if let Some(converted) = (!layout.premultiply)
                    .then(|| convert(picture, external, ty))
                    .flatten()
                {
                    owned = converted;
                    &owned
                } else {
                    // Multiplied here: the format may have no opacity.
                    layout.premultiply = false;
                    let mut picture = picture.to_vec();
                    for pixel in picture.as_chunks_mut::<4>().0 {
                        let a = u16::from(pixel[3]);
                        for c in &mut pixel[..3] {
                            *c = u8::try_from((u16::from(*c) * a + 127) / 255).unwrap_or(255);
                        }
                    }
                    owned = convert(&picture, external, ty).unwrap_or_default();
                    &owned
                }
            }
            Texels::Buffer(offset) => {
                let bytes = self
                    .buffers
                    .get(&self.others[4])
                    .and_then(|b| b.data.get(offset as usize..));
                let Some(bytes) = bytes else {
                    return self.fail(gl::INVALID_OPERATION);
                };
                owned = bytes.to_vec();
                &owned
            }
        };
        let needed = format::texel_bytes(external, ty).and_then(|t| layout.measure(size, t));
        if needed.is_none_or(|n| n[3] > bytes.len()) {
            return self.fail(gl::INVALID_OPERATION);
        }
        let image = self
            .bound_texture(target)
            .and_then(|t| t.image_mut(face, level));
        if let Some(image) = image {
            write(image, at, size, (external, ty), &layout, bytes);
        }
    }

    /// Gives a level an image at zero. False, with an error, if it cannot.
    fn allocate(
        &mut self,
        (target, face, level): (u32, usize, u32),
        format: &'static Format,
        [w, h, d]: [u32; 3],
    ) -> bool {
        let Some(texture) = self.bound_texture(target) else {
            return false;
        };
        if texture.immutable.is_some() {
            self.fail(gl::INVALID_OPERATION);
            return false;
        }
        let old = texture
            .image(face, level)
            .map_or(0, |i| Image::cost(i.format, i.size(), i.samples));
        if !self.reserve(Image::cost(format, (w, h, d), 1), old) {
            return false;
        }
        let Some(texture) = self.bound_texture(target) else {
            return false;
        };
        let levels = &mut texture.faces[face];
        if levels.len() <= level as usize {
            levels.resize(level as usize + 1, None);
        }
        levels[level as usize] = Some(Image::new(format, (w, h, d), 1));
        true
    }

    /// `texImage2D` and `texImage3D`.
    pub fn texture_image(
        &mut self,
        target: u32,
        level: i32,
        internal: u32,
        size: [i32; 3],
        (external, ty): (u32, u32),
        texels: Texels<'_>,
    ) {
        let Some((target, face)) = image_target(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        if self.bound_texture(target).is_none() {
            return;
        }
        let Some(format) = self.check_format(internal, external, ty) else {
            return;
        };
        let Some((level, size)) = self.check_level(target, level, size) else {
            return;
        };
        // Enough bytes? The image must not change otherwise.
        if let Texels::Bytes(bytes) = texels {
            let needed =
                format::texel_bytes(external, ty).and_then(|t| self.unpack.measure(size, t));
            if needed.is_none_or(|n| n[3] > bytes.len()) {
                return self.fail(gl::INVALID_OPERATION);
            }
        }
        if self.allocate((target, face, level), format, size) {
            self.upload((target, face, level), [0; 3], size, (external, ty), texels);
        }
    }

    /// Area of an existing level, or an error.
    fn check_area(
        &mut self,
        (target, face, level): (u32, usize, i32),
        area: Area,
    ) -> Option<(u32, [u32; 3], [u32; 3], &'static Format)> {
        let (at, size) = (positive(area.at), positive(area.size));
        let (Some(at), Some(size), Ok(level)) = (at, size, u32::try_from(level)) else {
            self.fail(gl::INVALID_VALUE);
            return None;
        };
        let found = self
            .bound_texture(target)?
            .image(face, level)
            .map(|i| (i.size(), i.format));
        let Some(((w, h, d), format)) = found else {
            self.fail(gl::INVALID_OPERATION);
            return None;
        };
        let inside = [w, h, d]
            .iter()
            .zip(at.iter().zip(size))
            .all(|(side, (at, size))| at.checked_add(size).is_some_and(|end| end <= *side));
        if !inside {
            self.fail(gl::INVALID_VALUE);
            return None;
        }
        Some((level, at, size, format))
    }

    /// `texSubImage2D` and `texSubImage3D`.
    pub fn texture_sub_image(
        &mut self,
        target: u32,
        level: i32,
        area: Area,
        (external, ty): (u32, u32),
        texels: Texels<'_>,
    ) {
        let Some((target, face)) = image_target(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let Some((level, at, size, format)) = self.check_area((target, face, level), area) else {
            return;
        };
        if format.external != external || !format.types.contains(&ty) {
            let known = format::texel_bytes(external, ty).is_some();
            return self.fail(if known {
                gl::INVALID_OPERATION
            } else {
                gl::INVALID_ENUM
            });
        }
        if matches!(texels, Texels::Empty) {
            return self.fail(gl::INVALID_VALUE);
        }
        self.upload((target, face, level), at, size, (external, ty), texels);
    }

    /// `texStorage2D` and `texStorage3D`.
    pub fn texture_storage(&mut self, target: u32, levels: i32, internal: u32, size: [i32; 3]) {
        if self.bound_texture(target).is_none() {
            return;
        }
        let sized = internal > 0x2000;
        let Some(format) = format::find(internal).filter(|_| sized) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let Some((_, [w, h, d])) = self.check_level(target, 0, size) else {
            return;
        };
        let side = w.max(h).max(if target == gl::TEXTURE_3D { d } else { 1 });
        let Some(levels) = u32::try_from(levels).ok().filter(|l| *l > 0 && side > 0) else {
            return self.fail(gl::INVALID_VALUE);
        };
        if levels > side.ilog2() + 1 {
            return self.fail(gl::INVALID_OPERATION);
        }
        let faces = if target == gl::TEXTURE_CUBE_MAP { 6 } else { 1 };
        for face in 0..faces {
            for level in 0..levels {
                let half = |side: u32| (side >> level).max(1);
                let depth = if target == gl::TEXTURE_3D { half(d) } else { d };
                let size = [half(w), half(h), depth];
                if !self.allocate((target, face, level), format, size) {
                    return;
                }
            }
        }
        if let Some(texture) = self.bound_texture(target) {
            texture.immutable = Some(levels);
        }
    }

    /// `generateMipmap`.
    pub fn generate_mipmap(&mut self, target: u32) {
        let old = !self.options.version_2;
        let Some(texture) = self.bound_texture(target) else {
            return;
        };
        let volume = target == gl::TEXTURE_3D;
        let sizes: Vec<_> = (0..texture.faces.len())
            .map(|face| {
                let base = texture.image(face, texture.base_level)?;
                Some((base.size(), base.format))
            })
            .collect();
        let Some(Some(((w, h, d), format))) = sizes.first().copied() else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let power = w.is_power_of_two() && h.is_power_of_two();
        let depth = matches!(format.kind, Kind::Depth | Kind::DepthStencil);
        if sizes.iter().any(|s| *s != Some(((w, h, d), format)))
            || w == 0
            || h == 0
            || (old && !power)
            || !format.filterable
            || (depth && !old)
        {
            return self.fail(gl::INVALID_OPERATION);
        }
        let before = texture.cost();
        // All the levels take less than the first one again.
        let base = Image::cost(format, (w, h, if volume { d } else { d.max(1) }), 1);
        let most = base.saturating_mul(sizes.len() as u64);
        if !self.reserve(most, 0) {
            return;
        }
        let mut after = before;
        if let Some(texture) = self.bound_texture(target) {
            texture.generate_mipmap();
            after = texture.cost();
        }
        self.account(self.memory.saturating_sub(most + before) + after);
    }

    /// `copyTexImage2D`.
    pub fn copy_texture_image(
        &mut self,
        target: u32,
        level: i32,
        internal: u32,
        [x, y, w, h]: [i32; 4],
    ) {
        let Some((target, face)) = image_target(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let Some(source) = self.read_image() else {
            return;
        };
        let sized = match internal {
            gl::RGBA => gl::RGBA8,
            gl::RGB => gl::RGB8,
            other => other,
        };
        let sized = if source.format.kind == Kind::Float && sized != internal {
            // A float image copied without a size keeps its precision.
            if internal == gl::RGBA {
                gl::RGBA16F
            } else {
                gl::RGB16F
            }
        } else {
            sized
        };
        let Some(format) = format::find(sized) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let class = |k: Kind| match k {
            Kind::Int => 1,
            Kind::Uint => 2,
            Kind::Depth | Kind::DepthStencil | Kind::Stencil => 3,
            _ => 0,
        };
        let missing = format.channels & !source.format.channels != 0 && format.kind != Kind::Float;
        if class(format.kind) != class(source.format.kind) || class(format.kind) == 3 || missing {
            return self.fail(gl::INVALID_OPERATION);
        }
        let Some((level, size)) = self.check_level(target, level, [w, h, 1]) else {
            return;
        };
        if self.allocate((target, face, level), format, size) {
            self.copy_texels(
                (target, face, level),
                [0; 3],
                [size[0], size[1]],
                (x, y),
                &source,
            );
        }
    }

    /// `copyTexSubImage2D` and `copyTexSubImage3D`.
    pub fn copy_texture_sub_image(
        &mut self,
        target: u32,
        level: i32,
        at: [i32; 3],
        [x, y, w, h]: [i32; 4],
    ) {
        let Some((target, face)) = image_target(target) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let area = Area {
            at,
            size: [w, h, 1],
        };
        let Some((level, at, size, format)) = self.check_area((target, face, level), area) else {
            return;
        };
        let Some(source) = self.read_image() else {
            return;
        };
        let integer = |k: Kind| matches!(k, Kind::Int | Kind::Uint);
        if integer(format.kind) != integer(source.format.kind) {
            return self.fail(gl::INVALID_OPERATION);
        }
        self.copy_texels(
            (target, face, level),
            at,
            [size[0], size[1]],
            (x, y),
            &source,
        );
    }

    fn copy_texels(
        &mut self,
        (target, face, level): (u32, usize, u32),
        at: [u32; 3],
        [w, h]: [u32; 2],
        (x, y): (i32, i32),
        source: &Image,
    ) {
        let image = self
            .bound_texture(target)
            .and_then(|t| t.image_mut(face, level));
        let Some(image) = image else {
            return;
        };
        for row in 0..h {
            for column in 0..w {
                let from = (
                    x.checked_add_unsigned(column)
                        .and_then(|x| u32::try_from(x).ok()),
                    y.checked_add_unsigned(row)
                        .and_then(|y| u32::try_from(y).ok()),
                );
                // Pixels out of the framebuffer are left alone.
                let (Some(x), Some(y)) = from else { continue };
                if x >= source.width || y >= source.height {
                    continue;
                }
                let color = source.linear(source.rank(x, y, 0));
                let to = image.rank(at[0] + column, at[1] + row, at[2]);
                let color = place_channels(image.format, color);
                image.store_linear(to, color);
            }
        }
    }

    // ---- Renderbuffers -----------------------------------------------------

    /// `bindRenderbuffer`.
    pub fn bind_renderbuffer(&mut self, id: u32) {
        if id == 0 || self.renderbuffers.get(&id).is_some_and(|r| !r.deleted) {
            self.renderbuffer = id;
        } else {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    /// Whether an image of this format may be drawn to.
    pub(super) fn renderable(&self, format: &Format) -> bool {
        if format.kind == Kind::Float {
            let new = self.options.version_2;
            let full = self.has("EXT_color_buffer_float") || self.has("WEBGL_color_buffer_float");
            let half = self.has("EXT_color_buffer_half_float");
            return match format.internal {
                gl::RGBA16F | gl::RGB16F | gl::R16F | gl::RG16F => {
                    (full && format.internal != gl::RGB16F) || half
                }
                gl::R32F | gl::RG32F | gl::RGBA32F | gl::R11F_G11F_B10F => full,
                // Those of WebGL 1, named without a size.
                _ if !new => {
                    format.renderable
                        && (full
                            || half
                            || self.has("OES_texture_float")
                            || self.has("OES_texture_half_float"))
                }
                _ => false,
            };
        }
        format.renderable
    }

    /// `renderbufferStorageMultisample`.
    pub fn renderbuffer_storage(&mut self, samples: i32, internal: u32, width: i32, height: i32) {
        let new = self.options.version_2;
        let internal = if internal == gl::DEPTH_STENCIL {
            gl::DEPTH24_STENCIL8
        } else {
            internal
        };
        let old = matches!(
            internal,
            gl::RGBA4
                | gl::RGB565
                | gl::RGB5_A1
                | gl::DEPTH_COMPONENT16
                | gl::STENCIL_INDEX8
                | gl::DEPTH24_STENCIL8
        ) || format::find(internal).is_some_and(|f| f.kind == Kind::Float);
        let found = format::find(internal)
            .filter(|f| internal > 0x2000 && self.renderable(f) && (new || old));
        let Some(format) = found else {
            return self.fail(gl::INVALID_ENUM);
        };
        let most = MAX_SIDE.cast_signed();
        let size = (0..=most).contains(&width) && (0..=most).contains(&height);
        if !size || samples < 0 {
            return self.fail(gl::INVALID_VALUE);
        }
        let integer = matches!(format.kind, Kind::Int | Kind::Uint);
        if samples > 4 || (integer && samples > 0) {
            return self.fail(gl::INVALID_OPERATION);
        }
        let samples = if samples > 0 { 4 } else { 1 };
        let size = (width.cast_unsigned(), height.cast_unsigned(), 1);
        let id = self.renderbuffer;
        let Some(renderbuffer) = self.renderbuffers.get(&id) else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let old = renderbuffer
            .image
            .as_ref()
            .map_or(0, |i| Image::cost(i.format, i.size(), i.samples));
        if !self.reserve(Image::cost(format, size, samples), old) {
            return;
        }
        if let Some(renderbuffer) = self.renderbuffers.get_mut(&id) {
            renderbuffer.image = Some(Image::new(format, size, samples));
        }
    }
}

/// Color of a copied pixel in an image of another format.
pub(super) fn place_channels(format: &Format, c: [f32; 4]) -> [f32; 4] {
    match format.external {
        gl::LUMINANCE => [c[0], c[0], c[0], 1.0],
        gl::LUMINANCE_ALPHA => [c[0], c[0], c[0], c[3]],
        gl::ALPHA => [0.0, 0.0, 0.0, c[3]],
        _ if matches!(format.kind, Kind::Int | Kind::Uint) => c,
        _ => std::array::from_fn(|i| {
            if format.channels & (1 << i) != 0 {
                c[i]
            } else if i == 3 {
                1.0
            } else {
                0.0
            }
        }),
    }
}

/// A change of the way a texture is read.
#[derive(Clone, Copy)]
enum Change {
    Min(u32),
    Mag(u32),
    Wrap(usize, u32),
    MinLod(f32),
    MaxLod(f32),
    CompareMode(u32),
    Compare(u32),
    Base(u32),
    Last(u32),
}

impl Change {
    fn apply(self, sampling: &mut Sampling) {
        match self {
            Self::Min(filter) => sampling.min = filter,
            Self::Mag(filter) => sampling.mag = filter,
            Self::Wrap(axis, mode) => sampling.wrap[axis] = mode,
            Self::MinLod(lod) => sampling.min_lod = lod,
            Self::MaxLod(lod) => sampling.max_lod = lod,
            Self::CompareMode(mode) => sampling.compare_mode = mode,
            Self::Compare(test) => sampling.compare = test,
            Self::Base(_) | Self::Last(_) => {}
        }
    }
}

/// Whether an image holds something that a clear of this kind can set.
pub(super) fn has_stencil(pixels: &Pixels) -> bool {
    matches!(pixels, Pixels::Depth(_, s) if !s.is_empty())
}
