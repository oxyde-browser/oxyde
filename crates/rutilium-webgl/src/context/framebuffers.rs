//! Framebuffers: attachments, clearing, copies and reads.

use std::borrow::Cow;

use super::textures::{has_stencil, image_target, place_channels};
use super::{Attachment, COLORS, Context, Framebuffer};
use crate::format::{self, Kind, Pixels};
use crate::gl;
use crate::raster::{self, State, Targets};
use crate::texture::Image;

/// Where `readPixels` writes.
#[derive(Debug)]
pub enum ReadTarget<'a> {
    /// Bytes of the page.
    Bytes(&'a mut [u8]),
    /// From this byte of the buffer bound to `PIXEL_PACK_BUFFER`.
    Buffer(u32),
}

/// Values of `clearBufferfv`, `clearBufferiv`…
#[derive(Clone, Copy, Debug)]
pub enum ClearValue {
    /// Color or depth.
    Float([f32; 4]),
    /// Color, or stencil.
    Int([i32; 4]),
    /// Color.
    Uint([u32; 4]),
    /// Depth and stencil.
    DepthStencil(f32, i32),
}

impl Framebuffer {
    pub(super) fn attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.colors
            .iter()
            .chain([&self.depth, &self.stencil])
            .flatten()
    }

    pub(super) fn attachments_mut(&mut self) -> impl Iterator<Item = &mut Option<Attachment>> {
        self.colors
            .iter_mut()
            .chain([&mut self.depth, &mut self.stencil])
    }
}

/// Images taken from their objects while something is drawn to them.
pub(super) struct Taken {
    framebuffer: u32,
    list: Vec<(Attachment, Image)>,
}

impl Context {
    /// `bindFramebuffer`.
    pub fn bind_framebuffer(&mut self, target: u32, id: u32) {
        let (draw, read) = match target {
            gl::FRAMEBUFFER => (true, true),
            gl::DRAW_FRAMEBUFFER if self.options.version_2 => (true, false),
            gl::READ_FRAMEBUFFER if self.options.version_2 => (false, true),
            _ => return self.fail(gl::INVALID_ENUM),
        };
        if id != 0 && !self.framebuffers.contains_key(&id) {
            return self.fail(gl::INVALID_OPERATION);
        }
        if draw {
            self.draw_framebuffer = id;
        }
        if read {
            self.read_framebuffer = id;
        }
    }

    pub(super) fn framebuffer_for(&mut self, target: u32) -> Option<u32> {
        match target {
            gl::FRAMEBUFFER => Some(self.draw_framebuffer),
            gl::DRAW_FRAMEBUFFER if self.options.version_2 => Some(self.draw_framebuffer),
            gl::READ_FRAMEBUFFER if self.options.version_2 => Some(self.read_framebuffer),
            _ => {
                self.fail(gl::INVALID_ENUM);
                None
            }
        }
    }

    fn attach(&mut self, target: u32, point: u32, new: Option<Attachment>) {
        let Some(id) = self.framebuffer_for(target) else {
            return;
        };
        let several = self.options.version_2 || self.has("WEBGL_draw_buffers");
        let Some(framebuffer) = self.framebuffers.get_mut(&id) else {
            return self.fail(gl::INVALID_OPERATION);
        };
        match point {
            gl::DEPTH_ATTACHMENT => framebuffer.depth = new,
            gl::STENCIL_ATTACHMENT => framebuffer.stencil = new,
            gl::DEPTH_STENCIL_ATTACHMENT => {
                framebuffer.depth = new;
                framebuffer.stencil = new;
            }
            _ => {
                let rank = point.wrapping_sub(gl::COLOR_ATTACHMENT0) as usize;
                if rank >= COLORS || (rank > 0 && !several) {
                    return self.fail(gl::INVALID_ENUM);
                }
                framebuffer.colors[rank] = new;
            }
        }
        self.sweep();
    }

    /// `framebufferRenderbuffer`.
    pub fn attach_renderbuffer(&mut self, target: u32, point: u32, id: u32) {
        if id != 0 && !self.renderbuffers.contains_key(&id) {
            return self.fail(gl::INVALID_OPERATION);
        }
        let new = (id != 0).then_some(Attachment {
            texture: false,
            id,
            face: 0,
            level: 0,
            layer: 0,
        });
        self.attach(target, point, new);
    }

    /// `framebufferTexture2D`.
    pub fn attach_texture(&mut self, target: u32, point: u32, image: u32, id: u32, level: i32) {
        if id == 0 {
            return self.attach(target, point, None);
        }
        let Some((kind, face)) = image_target(image) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let Ok(level) = u32::try_from(level) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let known = self.textures.get(&id).and_then(|t| t.texture.as_ref());
        if level > 13 || known.is_none_or(|t| t.target != kind) {
            return self.fail(gl::INVALID_OPERATION);
        }
        let new = Attachment {
            texture: true,
            id,
            face,
            level,
            layer: 0,
        };
        self.attach(target, point, Some(new));
    }

    /// `framebufferTextureLayer`.
    pub fn attach_layer(&mut self, target: u32, point: u32, id: u32, level: i32, layer: i32) {
        if id == 0 {
            return self.attach(target, point, None);
        }
        let (Ok(level), Ok(layer)) = (u32::try_from(level), u32::try_from(layer)) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let known = self.textures.get(&id).and_then(|t| t.texture.as_ref());
        let pile = |t: u32| matches!(t, gl::TEXTURE_3D | gl::TEXTURE_2D_ARRAY);
        if level > 13 || known.is_none_or(|t| !pile(t.target)) {
            return self.fail(gl::INVALID_OPERATION);
        }
        let new = Attachment {
            texture: true,
            id,
            face: 0,
            level,
            layer,
        };
        self.attach(target, point, Some(new));
    }

    pub(super) fn attached_image(&self, a: &Attachment) -> Option<&Image> {
        if a.texture {
            let texture = self.textures.get(&a.id)?.texture.as_ref()?;
            texture.image(a.face, a.level)
        } else {
            self.renderbuffers.get(&a.id)?.image.as_ref()
        }
    }

    /// Takes an attached image out of its object, or puts it back.
    fn exchange(&mut self, a: &Attachment, image: &mut Option<Image>) {
        let place = if a.texture {
            self.textures
                .get_mut(&a.id)
                .and_then(|t| t.texture.as_mut())
                .and_then(|t| t.faces.get_mut(a.face)?.get_mut(a.level as usize))
        } else {
            self.renderbuffers.get_mut(&a.id).map(|r| &mut r.image)
        };
        if let Some(place) = place {
            std::mem::swap(place, image);
        }
    }

    /// State of a framebuffer: `checkFramebufferStatus`.
    pub(super) fn status(&self, id: u32) -> u32 {
        let Some(framebuffer) = self.framebuffers.get(&id) else {
            return gl::FRAMEBUFFER_COMPLETE;
        };
        let mut common = None;
        for (rank, a) in framebuffer.attachments_ranked() {
            let Some(image) = self.attached_image(a) else {
                return gl::FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
            };
            let kind = image.format.kind;
            let fits = match rank {
                0 => {
                    !matches!(kind, Kind::Depth | Kind::DepthStencil | Kind::Stencil)
                        && self.renderable(image.format)
                }
                1 => matches!(kind, Kind::Depth | Kind::DepthStencil),
                _ => matches!(kind, Kind::Stencil | Kind::DepthStencil),
            };
            if !fits || image.width == 0 || image.height == 0 || a.layer >= image.depth {
                return gl::FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
            }
            match common {
                None => common = Some((image.width, image.height, image.samples)),
                Some((w, h, _)) if (w, h) != (image.width, image.height) => {
                    return gl::FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
                }
                Some((.., samples)) if samples != image.samples => {
                    return gl::FRAMEBUFFER_INCOMPLETE_MULTISAMPLE;
                }
                Some(_) => {}
            }
        }
        if common.is_none() {
            return gl::FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT;
        }
        // An image is lent to one place at a time.
        let same = |a: &Attachment, b: &Attachment| {
            (a.texture, a.id, a.face, a.level) == (b.texture, b.id, b.face, b.level)
        };
        let colors: Vec<_> = framebuffer.colors.iter().flatten().collect();
        let twice = colors
            .iter()
            .enumerate()
            .any(|(i, a)| colors[..i].iter().any(|b| same(a, b)));
        let split = match (&framebuffer.depth, &framebuffer.stencil) {
            (Some(depth), Some(stencil)) => same(depth, stencil) && depth != stencil,
            _ => false,
        };
        if twice || split {
            return gl::FRAMEBUFFER_UNSUPPORTED;
        }
        gl::FRAMEBUFFER_COMPLETE
    }

    /// `checkFramebufferStatus`.
    pub fn framebuffer_status(&mut self, target: u32) -> u32 {
        if self.lost {
            return gl::FRAMEBUFFER_UNSUPPORTED;
        }
        match self.framebuffer_for(target) {
            Some(id) => self.status(id),
            None => 0,
        }
    }

    /// Checks that the current framebuffer can be drawn to.
    pub(super) fn ready_to_draw(&mut self) -> bool {
        if self.status(self.draw_framebuffer) != gl::FRAMEBUFFER_COMPLETE {
            self.fail(gl::INVALID_FRAMEBUFFER_OPERATION);
            return false;
        }
        if self.draw_framebuffer == 0 {
            self.start();
            self.dirty = true;
        }
        true
    }

    /// Takes the images of the current framebuffer.
    pub(super) fn take_targets(&mut self) -> Taken {
        let id = self.draw_framebuffer;
        let mut list = Vec::new();
        let attachments: Vec<Attachment> = match self.framebuffers.get(&id) {
            Some(framebuffer) => framebuffer.attachments().copied().collect(),
            None => Vec::new(),
        };
        for a in attachments {
            let mut image = None;
            self.exchange(&a, &mut image);
            if let Some(image) = image {
                list.push((a, image));
            }
        }
        Taken {
            framebuffer: id,
            list,
        }
    }

    pub(super) fn put_back(&mut self, taken: Taken) {
        for (a, image) in taken.list {
            self.exchange(&a, &mut Some(image));
        }
    }

    /// `drawBuffers`.
    pub fn draw_buffers(&mut self, list: &[u32]) {
        let limit = COLORS;
        let Some(framebuffer) = self.framebuffers.get_mut(&self.draw_framebuffer) else {
            return match list {
                [one @ (gl::BACK | gl::NONE)] => self.back = *one,
                _ => self.fail(gl::INVALID_OPERATION),
            };
        };
        if list.len() > limit {
            return self.fail(gl::INVALID_VALUE);
        }
        let known = list
            .iter()
            .zip(gl::COLOR_ATTACHMENT0..)
            .all(|(b, own)| *b == gl::NONE || *b == own);
        if !known {
            return self.fail(gl::INVALID_OPERATION);
        }
        framebuffer.draw_buffers = [gl::NONE; COLORS];
        framebuffer.draw_buffers[..list.len()].copy_from_slice(list);
    }

    /// `readBuffer`.
    pub fn read_buffer(&mut self, source: u32) {
        let attachment = source
            .checked_sub(gl::COLOR_ATTACHMENT0)
            .is_some_and(|r| (r as usize) < COLORS);
        if !attachment && !matches!(source, gl::BACK | gl::NONE) {
            return self.fail(gl::INVALID_ENUM);
        }
        match self.framebuffers.get_mut(&self.read_framebuffer) {
            Some(framebuffer) if source != gl::BACK => framebuffer.read_buffer = source,
            None if !attachment => self.back_read = source,
            _ => self.fail(gl::INVALID_OPERATION),
        }
    }

    // ---- Clearing ----------------------------------------------------------

    fn clear_area(&self, (width, height): (u32, u32)) -> [u32; 4] {
        let scissor = self.enabled.contains(&gl::SCISSOR_TEST);
        let state = State {
            scissor: scissor.then_some(self.scissor),
            ..self.raster_state(1)
        };
        raster::clip_area(&state, width, height).map(|v| v.max(0).cast_unsigned())
    }

    /// Calls `clear` with the images of the current framebuffer.
    fn with_targets(&mut self, clear: impl FnOnce(&Self, &mut Targets<'_>)) {
        if self.lost || !self.ready_to_draw() {
            return;
        }
        let mut taken = self.take_targets();
        let (mut color, mut depth) = self.take_back(&taken);
        if let Some(mut targets) = self.targets(&mut taken, color.as_mut(), depth.as_mut()) {
            clear(self, &mut targets);
        }
        self.return_back(color, depth);
        self.put_back(taken);
    }

    /// The images of the canvas, if they are those drawn to.
    pub(super) fn take_back(&mut self, taken: &Taken) -> (Option<Image>, Option<Image>) {
        if taken.framebuffer != 0 {
            return (None, None);
        }
        let empty = Image::new(self.color.format, (0, 0, 0), 1);
        let color = std::mem::replace(&mut self.color, empty);
        (Some(color), self.depth.take())
    }

    pub(super) fn return_back(&mut self, color: Option<Image>, depth: Option<Image>) {
        if let Some(color) = color {
            self.color = color;
            self.depth = depth;
        }
    }

    pub(super) fn targets<'a>(
        &self,
        taken: &'a mut Taken,
        color: Option<&'a mut Image>,
        depth: Option<&'a mut Image>,
    ) -> Option<Targets<'a>> {
        if let Some(color) = color {
            return Some(Targets {
                width: color.width,
                height: color.height,
                samples: color.samples,
                colors: vec![(self.back == gl::BACK).then_some((color, 0))],
                depth: depth.map(|d| (d, 0)),
                stencil: None,
            });
        }
        let framebuffer = self.framebuffers.get(&taken.framebuffer)?;
        let (_, first) = taken.list.first()?;
        let mut targets = Targets {
            width: first.width,
            height: first.height,
            samples: first.samples,
            colors: std::iter::repeat_with(|| None).take(COLORS).collect(),
            depth: None,
            stencil: None,
        };
        let layer = (first.width * first.height * first.samples) as usize;
        for (a, image) in &mut taken.list {
            let at = a.layer as usize * layer;
            let rank = framebuffer
                .colors
                .iter()
                .position(|c| c.as_ref() == Some(a));
            if let Some(rank) = rank {
                if framebuffer.draw_buffers[rank] != gl::NONE {
                    targets.colors[rank] = Some((image, at));
                }
            } else if framebuffer.depth.as_ref() == Some(a) {
                targets.depth = Some((image, at));
            } else {
                targets.stencil = Some((image, at));
            }
        }
        Some(targets)
    }

    /// `clear`.
    pub fn clear(&mut self, mask: u32) {
        const ALL: u32 = gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT | gl::STENCIL_BUFFER_BIT;
        if mask & !ALL != 0 {
            return self.fail(gl::INVALID_VALUE);
        }
        if self.options.version_2 && mask & gl::COLOR_BUFFER_BIT != 0 {
            let integer = self
                .framebuffers
                .get(&self.draw_framebuffer)
                .is_some_and(|f| {
                    f.colors.iter().zip(f.draw_buffers).any(|(a, b)| {
                        b != gl::NONE
                            && a.and_then(|a| self.attached_image(&a))
                                .is_some_and(|i| matches!(i.format.kind, Kind::Int | Kind::Uint))
                    })
                });
            if integer {
                return self.fail(gl::INVALID_OPERATION);
            }
        }
        if self.enabled.contains(&gl::RASTERIZER_DISCARD) {
            return;
        }
        self.with_targets(|this, targets| {
            let area = this.clear_area((targets.width, targets.height));
            if mask & gl::COLOR_BUFFER_BIT != 0 {
                for (image, first) in targets.colors.iter_mut().flatten() {
                    clear_color(image, *first, area, this.color_mask, this.clear_color);
                }
            }
            let depth = mask & gl::DEPTH_BUFFER_BIT != 0 && this.depth_mask;
            let stencil = mask & gl::STENCIL_BUFFER_BIT != 0;
            clear_depth(
                targets,
                area,
                depth.then_some(this.clear_depth),
                stencil.then_some((this.clear_stencil, this.faces[0].write_mask)),
            );
        });
    }

    /// `clearBufferfv`, `clearBufferiv`, `clearBufferuiv`, `clearBufferfi`.
    pub fn clear_buffer(&mut self, buffer: u32, rank: i32, value: ClearValue) {
        let known = match value {
            ClearValue::Float(_) => matches!(buffer, gl::COLOR | gl::DEPTH),
            ClearValue::Int(_) => matches!(buffer, gl::COLOR | gl::STENCIL),
            ClearValue::Uint(_) => buffer == gl::COLOR,
            ClearValue::DepthStencil(..) => buffer == gl::DEPTH_STENCIL,
        };
        if !known {
            return self.fail(gl::INVALID_ENUM);
        }
        let limit = if buffer == gl::COLOR { COLORS } else { 1 };
        let Some(rank) = usize::try_from(rank).ok().filter(|r| *r < limit) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let mut wrong = false;
        self.with_targets(|this, targets| {
            let area = this.clear_area((targets.width, targets.height));
            let mut color = |value: [f32; 4], kinds: &[Kind]| {
                if let Some(Some((image, first))) = targets.colors.get_mut(rank) {
                    if kinds.contains(&image.format.kind) {
                        clear_color(image, *first, area, this.color_mask, value);
                    } else {
                        wrong = true;
                    }
                }
            };
            match value {
                ClearValue::Float(v) if buffer == gl::COLOR => {
                    color(v, &[Kind::Unorm, Kind::Snorm, Kind::Float]);
                }
                ClearValue::Int(v) if buffer == gl::COLOR => {
                    color(v.map(|v| f32::from_bits(v.cast_unsigned())), &[Kind::Int]);
                }
                ClearValue::Uint(v) => color(v.map(f32::from_bits), &[Kind::Uint]),
                ClearValue::Float([depth, ..]) => {
                    let depth = this.depth_mask.then_some(depth.clamp(0.0, 1.0));
                    clear_depth(targets, area, depth, None);
                }
                ClearValue::Int([stencil, ..]) => {
                    let stencil = Some((stencil, this.faces[0].write_mask));
                    clear_depth(targets, area, None, stencil);
                }
                ClearValue::DepthStencil(depth, stencil) => {
                    let depth = this.depth_mask.then_some(depth.clamp(0.0, 1.0));
                    let stencil = Some((stencil, this.faces[0].write_mask));
                    clear_depth(targets, area, depth, stencil);
                }
            }
        });
        if wrong {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    // ---- Reading -----------------------------------------------------------

    /// Image that reads take their colors from, one sample per pixel and one
    /// layer. An error if there is none.
    pub(super) fn read_image(&mut self) -> Option<Image> {
        self.check_read(false)
            .then(|| self.source_image().map(Cow::into_owned))
            .flatten()
    }

    /// Whether the framebuffer can be read.
    fn check_read(&mut self, blit: bool) -> bool {
        let id = self.read_framebuffer;
        if self.status(id) != gl::FRAMEBUFFER_COMPLETE {
            self.fail(gl::INVALID_FRAMEBUFFER_OPERATION);
            return false;
        }
        if id == 0 {
            self.start();
            if self.back_read == gl::NONE {
                self.fail(gl::INVALID_OPERATION);
                return false;
            }
            return true;
        }
        let samples = self.read_attachment().map(|i| i.0.samples);
        if samples.is_none() || (!blit && samples != Some(1)) {
            self.fail(gl::INVALID_OPERATION);
            return false;
        }
        true
    }

    /// Attached image that colors are read from, and its layer.
    fn read_attachment(&self) -> Option<(&Image, u32)> {
        let framebuffer = self.framebuffers.get(&self.read_framebuffer)?;
        let rank = framebuffer.read_buffer.checked_sub(gl::COLOR_ATTACHMENT0)?;
        let a = framebuffer.colors.get(rank as usize)?.as_ref()?;
        Some((self.attached_image(a)?, a.layer))
    }

    fn source_image(&self) -> Option<Cow<'_, Image>> {
        let (image, layer) = if self.read_framebuffer == 0 {
            (&self.color, 0)
        } else {
            self.read_attachment()?
        };
        Some(flat(image, layer))
    }

    /// Format and type that `readPixels` takes besides the usual ones.
    pub(super) fn read_format(&self) -> (u32, u32) {
        let format = match self.read_attachment() {
            Some((image, _)) => image.format,
            None => self.color.format,
        };
        match format.kind {
            Kind::Float => (gl::RGBA, gl::FLOAT),
            Kind::Int => (gl::RGBA_INTEGER, gl::INT),
            Kind::Uint => (gl::RGBA_INTEGER, gl::UNSIGNED_INT),
            _ => (gl::RGBA, gl::UNSIGNED_BYTE),
        }
    }

    /// `readPixels`.
    pub fn read_pixels(
        &mut self,
        [x, y, w, h]: [i32; 4],
        external: u32,
        ty: u32,
        out: ReadTarget<'_>,
    ) {
        let (Ok(w), Ok(h)) = (u32::try_from(w), u32::try_from(h)) else {
            return self.fail(gl::INVALID_VALUE);
        };
        if !self.check_read(false) {
            return;
        }
        let Some(texel) = format::texel_bytes(external, ty) else {
            return self.fail(gl::INVALID_ENUM);
        };
        let kind = match self.source_format() {
            Some(format) => format.kind,
            None => return self.fail(gl::INVALID_OPERATION),
        };
        let float_type = matches!(ty, gl::FLOAT | gl::HALF_FLOAT | gl::HALF_FLOAT_OES);
        let integer = matches!(
            external,
            gl::RGBA_INTEGER | gl::RED_INTEGER | gl::RG_INTEGER | gl::RGB_INTEGER
        );
        let fits = match kind {
            Kind::Int => integer && matches!(ty, gl::INT | gl::SHORT | gl::BYTE),
            Kind::Uint => {
                integer
                    && matches!(
                        ty,
                        gl::UNSIGNED_INT
                            | gl::UNSIGNED_SHORT
                            | gl::UNSIGNED_BYTE
                            | gl::UNSIGNED_INT_2_10_10_10_REV
                    )
            }
            Kind::Float => !integer && float_type,
            _ => !integer && !float_type,
        };
        if !fits {
            return self.fail(gl::INVALID_OPERATION);
        }
        let layout = self.pack;
        let measure = layout.measure([w, h, 1], texel);
        let Some([first, row, _, needed]) = measure else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let pack = self.others[3];
        let mut buffer = None;
        let out: &mut [u8] = match out {
            ReadTarget::Bytes(bytes) => {
                if pack != 0 {
                    return self.fail(gl::INVALID_OPERATION);
                }
                bytes
            }
            ReadTarget::Buffer(offset) => {
                let Some(target) = self.buffers.get_mut(&pack) else {
                    return self.fail(gl::INVALID_OPERATION);
                };
                let data = buffer.insert(std::mem::take(&mut target.data));
                data.get_mut(offset as usize..).unwrap_or(&mut [])
            }
        };
        let enough = needed <= out.len();
        if enough && let Some(image) = self.source_image() {
            for line in 0..h {
                let from = y
                    .checked_add_unsigned(line)
                    .and_then(|y| u32::try_from(y).ok());
                let Some(from) = from.filter(|y| *y < image.height) else {
                    continue;
                };
                let start = first + line as usize * row;
                let cells = out[start..].chunks_exact_mut(texel).take(w as usize);
                for (column, cell) in (0..w).zip(cells) {
                    let at = x
                        .checked_add_unsigned(column)
                        .and_then(|x| u32::try_from(x).ok());
                    let Some(at) = at.filter(|x| *x < image.width) else {
                        continue;
                    };
                    let rank = image.rank(at, from, 0);
                    match &image.pixels {
                        Pixels::U8(p) if (external, ty) == (gl::RGBA, gl::UNSIGNED_BYTE) => {
                            cell.copy_from_slice(&p[rank]);
                        }
                        Pixels::U8(p) => {
                            let color = p[rank].map(|c| f32::from(c) / 255.0);
                            format::write_floats(cell, external, ty, color);
                        }
                        Pixels::I32(p) => format::write_integers(cell, external, ty, p[rank]),
                        _ => format::write_floats(cell, external, ty, image.linear(rank)),
                    }
                }
            }
        }
        if let (Some(data), Some(target)) = (buffer, self.buffers.get_mut(&pack)) {
            target.data = data;
        }
        if !enough {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    fn source_format(&self) -> Option<&'static format::Format> {
        if self.read_framebuffer == 0 {
            Some(self.color.format)
        } else {
            self.read_attachment().map(|i| i.0.format)
        }
    }

    /// `blitFramebuffer`.
    pub fn blit(&mut self, source: [i32; 4], target: [i32; 4], mask: u32, filter: u32) {
        const DEPTHS: u32 = gl::DEPTH_BUFFER_BIT | gl::STENCIL_BUFFER_BIT;
        if mask & !(gl::COLOR_BUFFER_BIT | DEPTHS) != 0 {
            return self.fail(gl::INVALID_VALUE);
        }
        if !matches!(filter, gl::NEAREST | gl::LINEAR) {
            return self.fail(gl::INVALID_ENUM);
        }
        if mask & DEPTHS != 0 && filter == gl::LINEAR {
            return self.fail(gl::INVALID_OPERATION);
        }
        let read = self.read_framebuffer;
        if self.status(read) != gl::FRAMEBUFFER_COMPLETE {
            return self.fail(gl::INVALID_FRAMEBUFFER_OPERATION);
        }
        if read == self.draw_framebuffer {
            return self.fail(gl::INVALID_OPERATION);
        }
        if read == 0 {
            self.start();
        }
        let color = (mask & gl::COLOR_BUFFER_BIT != 0)
            .then(|| self.source_image().map(Cow::into_owned))
            .flatten();
        let depths = |stencil: bool| -> Option<Image> {
            let Some(framebuffer) = self.framebuffers.get(&read) else {
                return self.depth.as_ref().map(|d| flat(d, 0).into_owned());
            };
            let a = if stencil {
                framebuffer.stencil
            } else {
                framebuffer.depth
            }?;
            Some(flat(self.attached_image(&a)?, a.layer).into_owned())
        };
        let depth = (mask & gl::DEPTH_BUFFER_BIT != 0)
            .then(|| depths(false))
            .flatten();
        let stencil = (mask & gl::STENCIL_BUFFER_BIT != 0)
            .then(|| depths(true))
            .flatten();
        let mut wrong = false;
        self.with_targets(|this, targets| {
            let area = this.clear_area((targets.width, targets.height));
            let linear = filter == gl::LINEAR;
            if let Some(from) = &color {
                for (image, first) in targets.colors.iter_mut().flatten() {
                    let class = |k: Kind| match k {
                        Kind::Int => 1,
                        Kind::Uint => 2,
                        _ => 0,
                    };
                    let kinds = (class(from.format.kind), class(image.format.kind));
                    if kinds.0 != kinds.1 || (kinds.0 != 0 && linear) {
                        wrong = true;
                        continue;
                    }
                    let samples = image.samples as usize;
                    map_pixels(
                        source,
                        target,
                        area,
                        (from.width, from.height),
                        |to, x, y| {
                            let color = if linear {
                                bilinear(from, x, y)
                            } else {
                                from.linear(from.rank(floor(x), floor(y), 0))
                            };
                            let color = place_channels(image.format, color);
                            let at = *first + image.rank(to.0, to.1, 0);
                            for s in 0..samples {
                                image.store_linear(at + s, color);
                            }
                        },
                    );
                }
            }
            for (from, stencil) in [(&depth, false), (&stencil, true)] {
                let Some(from) = from else { continue };
                let own = targets.stencil.is_some();
                let place = if stencil && own {
                    &mut targets.stencil
                } else {
                    &mut targets.depth
                };
                let Some((image, first)) = place else {
                    continue;
                };
                if image.format != from.format {
                    wrong = true;
                    continue;
                }
                let samples = image.samples as usize;
                map_pixels(
                    source,
                    target,
                    area,
                    (from.width, from.height),
                    |to, x, y| {
                        let at = *first + image.rank(to.0, to.1, 0);
                        let rank = from.rank(floor(x), floor(y), 0);
                        let (Pixels::Depth(d, s), Pixels::Depth(from_d, from_s)) =
                            (&mut image.pixels, &from.pixels)
                        else {
                            return;
                        };
                        if stencil {
                            s[at..at + samples].fill(from_s[rank]);
                        } else {
                            d[at..at + samples].fill(from_d[rank]);
                        }
                    },
                );
            }
        });
        if wrong {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    /// `invalidateFramebuffer`: the contents may be kept.
    pub fn invalidate(&mut self, target: u32) {
        self.framebuffer_for(target);
    }
}

impl Framebuffer {
    /// Attachments, with 0 for a color, 1 for the depth, 2 for the stencil.
    fn attachments_ranked(&self) -> impl Iterator<Item = (u32, &Attachment)> {
        self.colors
            .iter()
            .flatten()
            .map(|a| (0, a))
            .chain(self.depth.iter().map(|a| (1, a)))
            .chain(self.stencil.iter().map(|a| (2, a)))
    }
}

/// One layer of an image, one sample per pixel.
fn flat(image: &Image, layer: u32) -> Cow<'_, Image> {
    if image.depth == 1 {
        return if image.samples == 1 {
            Cow::Borrowed(image)
        } else {
            Cow::Owned(image.resolved())
        };
    }
    let size = image.width as usize * image.height as usize;
    let from = layer as usize * size;
    let range = from..from + size;
    let pixels = match &image.pixels {
        Pixels::U8(p) => Pixels::U8(p[range].to_vec()),
        Pixels::F32(p) => Pixels::F32(p[range].to_vec()),
        Pixels::I32(p) => Pixels::I32(p[range].to_vec()),
        Pixels::Depth(d, s) => Pixels::Depth(
            d.get(range.clone()).unwrap_or(&[]).to_vec(),
            s.get(range).unwrap_or(&[]).to_vec(),
        ),
    };
    Cow::Owned(Image {
        depth: 1,
        pixels,
        ..*image
    })
}

fn fill<T: Copy>(pixels: &mut [[T; 4]], mask: [bool; 4], value: [T; 4]) {
    if mask == [true; 4] {
        pixels.fill(value);
        return;
    }
    for pixel in pixels {
        for ((p, v), m) in pixel.iter_mut().zip(value).zip(mask) {
            if m {
                *p = v;
            }
        }
    }
}

/// Fills an area of an image. Integers are given as the bits of `value`.
fn clear_color(
    image: &mut Image,
    first: usize,
    [left, bottom, right, top]: [u32; 4],
    mask: [bool; 4],
    value: [f32; 4],
) {
    if left >= right || bottom >= top {
        return;
    }
    let format = image.format;
    let mask = std::array::from_fn(|i| mask[i] && format.channels & (1 << i) != 0);
    let length = ((right - left) * image.samples) as usize;
    let whole = image.channels_written(mask);
    for y in bottom..top {
        let at = first + image.rank(left, y, 0);
        match &mut image.pixels {
            Pixels::U8(p) => {
                let mut value = crate::texture::encode(value, format.srgb);
                if whole && format.channels & 8 == 0 {
                    value[3] = 255;
                }
                fill(
                    &mut p[at..at + length],
                    if whole { [true; 4] } else { mask },
                    value,
                );
            }
            Pixels::F32(p) => {
                let value = match format.kind {
                    Kind::Unorm => value.map(|v| v.clamp(0.0, 1.0)),
                    Kind::Snorm => value.map(|v| v.clamp(-1.0, 1.0)),
                    _ => value,
                };
                fill(&mut p[at..at + length], mask, value);
            }
            Pixels::I32(p) => fill(&mut p[at..at + length], mask, value.map(f32::to_bits)),
            Pixels::Depth(..) => {}
        }
    }
}

impl Image {
    /// Every component that exists is written.
    fn channels_written(&self, mask: [bool; 4]) -> bool {
        (0..4).all(|i| mask[i] || self.format.channels & (1 << i) == 0)
    }
}

fn clear_depth(
    targets: &mut Targets<'_>,
    [left, bottom, right, top]: [u32; 4],
    depth: Option<f32>,
    stencil: Option<(i32, u32)>,
) {
    if left >= right || bottom >= top {
        return;
    }
    for (image, first) in [&mut targets.depth, &mut targets.stencil]
        .into_iter()
        .flatten()
    {
        let length = ((right - left) * image.samples) as usize;
        for y in bottom..top {
            let at = *first + image.rank(left, y, 0);
            let stencils = has_stencil(&image.pixels);
            let Pixels::Depth(d, s) = &mut image.pixels else {
                continue;
            };
            if let Some(value) = depth.filter(|_| !d.is_empty()) {
                d[at..at + length].fill(value);
            }
            if let Some((value, mask)) = stencil.filter(|_| stencils) {
                let [value, ..] = value.to_le_bytes();
                let [mask, ..] = mask.to_le_bytes();
                for s in &mut s[at..at + length] {
                    *s = (*s & !mask) | (value & mask);
                }
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "inside of an image"
)]
fn floor(v: f32) -> u32 {
    v as u32
}

fn bilinear(image: &Image, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = ((x - 0.5).max(0.0), (y - 0.5).max(0.0));
    let (x0, y0) = (floor(x), floor(y));
    let (x1, y1) = (
        (x0 + 1).min(image.width - 1),
        (y0 + 1).min(image.height - 1),
    );
    let (fx, fy) = (x.fract(), y.fract());
    let at = |x, y| image.linear(image.rank(x, y, 0));
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    std::array::from_fn(|i| {
        let low = a[i] + (b[i] - a[i]) * fx;
        let high = c[i] + (d[i] - c[i]) * fx;
        low + (high - low) * fy
    })
}

/// Calls `write` for each pixel of `area` in the rectangle `target`, with
/// the position it has in `source`, when it is in an image of this size.
#[expect(clippy::cast_precision_loss, reason = "positions in an image")]
fn map_pixels(
    source: [i32; 4],
    target: [i32; 4],
    area: [u32; 4],
    (width, height): (u32, u32),
    mut write: impl FnMut((u32, u32), f32, f32),
) {
    let span = |a: i32, b: i32, low: u32, high: u32| {
        let first = a.min(b).max(low.cast_signed()).cast_unsigned();
        let last = a.max(b).min(high.cast_signed()).max(0).cast_unsigned();
        first..last
    };
    let axis = |to: u32, t0: i32, t1: i32, s0: i32, s1: i32| {
        let part = (f64::from(to) + 0.5 - f64::from(t0)) / (f64::from(t1) - f64::from(t0));
        #[expect(clippy::cast_possible_truncation, reason = "position in an image")]
        let position = (f64::from(s0) + part * (f64::from(s1) - f64::from(s0))) as f32;
        position
    };
    for y in span(target[1], target[3], area[1], area[3]) {
        let sy = axis(y, target[1], target[3], source[1], source[3]);
        if !(0.0..height as f32).contains(&sy) {
            continue;
        }
        for x in span(target[0], target[2], area[0], area[2]) {
            let sx = axis(x, target[0], target[2], source[0], source[2]);
            if (0.0..width as f32).contains(&sx) {
                write((x, y), sx, sy);
            }
        }
    }
}
