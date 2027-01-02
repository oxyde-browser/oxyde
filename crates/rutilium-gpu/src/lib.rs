//! Rastérisation GPU de Rutilium.
//!
//! Convertit une [`DisplayList`] en scène Vello et la rend sur une surface
//! wgpu. C'est le pendant de la chaîne Skia → Dawn/ANGLE de Chromium ; sous
//! Windows, wgpu s'appuie sur Direct3D 12.

mod culling;

use std::sync::{Arc, Mutex, PoisonError};

use brookite::Color;
use culling::{Culling, SHAPE};
use rutilium_paint::{DisplayItem, DisplayList, Radii, outline};
use vello::kurbo::{Affine, Cap, Join, Rect, Shape as _, Stroke, Vec2};
use vello::peniko::{self, Fill};
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu::{self, CurrentSurfaceTexture, SurfaceTarget};
use vello::{AaConfig, RenderParams, Renderer, RendererOptions, Scene};

/// Erreur du rendu GPU.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    /// Aucune carte graphique compatible, ou échec de création de la surface.
    #[error("initialisation du rendu GPU impossible : {0}")]
    Init(String),
    /// Échec du rendu d'une image.
    #[error("échec du rendu : {0}")]
    Render(String),
}

/// Surface de rendu associée à une fenêtre.
pub struct Surface {
    inner: RenderSurface<'static>,
}

impl Surface {
    /// Taille actuelle en pixels physiques.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.inner.config.width, self.inner.config.height)
    }
}

impl std::fmt::Debug for Surface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Surface")
            .field("size", &self.size())
            .finish()
    }
}

/// Contexte GPU : instance wgpu, périphériques et moteur de rendu Vello.
pub struct Gpu {
    context: RenderContext,
    /// Un moteur de rendu par périphérique (même index que `context.devices`).
    renderers: Vec<Option<Renderer>>,
    /// Étapes de calcul de Vello faites par le processeur : voir
    /// [`Gpu::reproducible`].
    cpu_stages: bool,
    /// Last error of the graphics card that no call returned.
    fault: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gpu")
            .field("devices", &self.context.devices.len())
            .finish()
    }
}

/// Options du moteur Vello : seul l'anticrénelage par aire est compilé, car
/// c'est le seul employé ; les variantes MSAA doubleraient le temps de
/// compilation des shaders au démarrage.
fn renderer_options(cpu_stages: bool) -> RendererOptions {
    RendererOptions {
        use_cpu: cpu_stages,
        antialiasing_support: vello::AaSupport::area_only(),
        ..RendererOptions::default()
    }
}

impl Default for Gpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Gpu {
    /// Crée l'instance wgpu (aucun périphérique n'est encore ouvert).
    #[must_use]
    pub fn new() -> Self {
        Self {
            context: RenderContext::new(),
            renderers: Vec::new(),
            cpu_stages: false,
            fault: Arc::default(),
        }
    }

    /// Comme [`Gpu::new`], les étapes de calcul de Vello (aplatissement des
    /// tracés, répartition en tuiles) étant faites par le processeur. C'est
    /// plus lent, mais la même scène donne alors la même image d'un rendu à
    /// l'autre : sur la carte graphique, l'ordre de ces calculs varie et
    /// déplace quelques points d'un niveau. Sert aux tests de référence.
    #[must_use]
    pub fn reproducible() -> Self {
        Self {
            cpu_stages: true,
            ..Self::new()
        }
    }

    /// Crée la surface de rendu d'une fenêtre de `width` × `height` pixels physiques.
    ///
    /// # Errors
    /// [`GpuError::Init`] si aucun périphérique compatible n'existe ou si la
    /// surface ne peut pas être créée.
    pub fn create_surface(
        &mut self,
        target: impl Into<SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Surface, GpuError> {
        let inner = pollster::block_on(self.context.create_surface(
            target,
            width.max(1),
            height.max(1),
            wgpu::PresentMode::AutoVsync,
        ))
        .map_err(|e| GpuError::Init(e.to_string()))?;
        self.ensure_renderer(inner.dev_id)?;
        Ok(Surface { inner })
    }

    /// Ouvre (ou retrouve) le périphérique `dev_id` et son moteur de rendu.
    fn ensure_renderer(&mut self, dev_id: usize) -> Result<(), GpuError> {
        if self.renderers.len() < self.context.devices.len() {
            self.renderers
                .resize_with(self.context.devices.len(), || None);
        }
        let unknown = || GpuError::Init("unknown device".to_owned());
        let slot = self.renderers.get_mut(dev_id).ok_or_else(unknown)?;
        if slot.is_none() {
            let device = &self.context.devices.get(dev_id).ok_or_else(unknown)?.device;
            // By default such an error stops the browser, though it only
            // spoils one picture: what a page asks for may cause it.
            let fault = Arc::clone(&self.fault);
            device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
                eprintln!("graphics card: {error}");
                let mut last = fault.lock().unwrap_or_else(PoisonError::into_inner);
                *last = Some(error.to_string());
            }));
            *slot = Some(
                Renderer::new(device, renderer_options(self.cpu_stages))
                    .map_err(|e| GpuError::Init(e.to_string()))?,
            );
        }
        Ok(())
    }

    /// Rend `scene` hors écran et renvoie les pixels RGBA8 (non prémultipliés
    /// tels que produits par Vello), ligne par ligne, sans marge.
    ///
    /// Sert aux captures d'écran et aux tests de référence.
    ///
    /// # Errors
    /// [`GpuError::Init`] sans carte graphique compatible ou si la taille est
    /// nulle ou supérieure à 8192 ; [`GpuError::Render`] si le rendu ou la
    /// relecture échoue.
    pub fn render_to_rgba(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        clear: Color,
    ) -> Result<Vec<u8>, GpuError> {
        const MAX_SIDE: u32 = 8192;
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(GpuError::Init(format!(
                "invalid render size: {width}×{height}"
            )));
        }
        let dev_id = pollster::block_on(self.context.device(None))
            .ok_or_else(|| GpuError::Init("aucune carte graphique compatible".to_owned()))?;
        self.ensure_renderer(dev_id)?;
        self.take_fault();
        let handle = self
            .context
            .devices
            .get(dev_id)
            .ok_or_else(|| GpuError::Init("unknown device".to_owned()))?;
        let renderer = self
            .renderers
            .get_mut(dev_id)
            .and_then(Option::as_mut)
            .ok_or_else(|| GpuError::Render("renderer not initialized".to_owned()))?;

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = handle.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rutilium capture"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        renderer
            .render_to_texture(
                &handle.device,
                &handle.queue,
                scene,
                &view,
                &RenderParams {
                    base_color: to_peniko(clear),
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|e| GpuError::Render(e.to_string()))?;
        if let Some(fault) = self.take_fault() {
            return Err(GpuError::Render(fault));
        }

        // wgpu impose un pas de ligne multiple de 256 octets pour les copies.
        // Pas de débordement : width <= 8192, donc row_bytes <= 32768.
        let row_bytes = width * 4;
        let padded = row_bytes.div_ceil(256) * 256;
        let buffer = handle.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rutilium capture"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = handle
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rutilium capture"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            extent,
        );
        handle.queue.submit([encoder.finish()]);

        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                // Le récepteur vit jusqu'à la fin de cette fonction ; un échec d'envoi est sans effet.
                let _ = sender.send(result);
            });
        handle
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Render(e.to_string()))?;
        receiver
            .recv()
            .map_err(|e| GpuError::Render(e.to_string()))?
            .map_err(|e| GpuError::Render(e.to_string()))?;

        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| GpuError::Render(e.to_string()))?;
        let mut pixels = Vec::with_capacity(row_bytes as usize * height as usize);
        for row in mapped.chunks(padded as usize) {
            pixels.extend_from_slice(row.get(..row_bytes as usize).unwrap_or(row));
        }
        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }

    fn take_fault(&self) -> Option<String> {
        let mut last = self.fault.lock().unwrap_or_else(PoisonError::into_inner);
        last.take()
    }

    /// Redimensionne la surface (sans effet si une dimension est nulle).
    pub fn resize(&self, surface: &mut Surface, width: u32, height: u32) {
        if width > 0 && height > 0 && surface.size() != (width, height) {
            self.context
                .resize_surface(&mut surface.inner, width, height);
        }
    }

    /// Rend `scene` sur la surface et présente l'image.
    ///
    /// # Errors
    /// [`GpuError::Render`] si Vello échoue. Une surface momentanément
    /// indisponible (fenêtre masquée, redimensionnement) n'est pas une erreur :
    /// l'image est simplement sautée.
    pub fn render(
        &mut self,
        surface: &mut Surface,
        scene: &Scene,
        clear: Color,
    ) -> Result<(), GpuError> {
        let (width, height) = surface.size();
        let handle = self
            .context
            .devices
            .get(surface.inner.dev_id)
            .ok_or_else(|| GpuError::Render("unknown device".to_owned()))?;
        let renderer = self
            .renderers
            .get_mut(surface.inner.dev_id)
            .and_then(Option::as_mut)
            .ok_or_else(|| GpuError::Render("renderer not initialized".to_owned()))?;
        renderer
            .render_to_texture(
                &handle.device,
                &handle.queue,
                scene,
                &surface.inner.target_view,
                &RenderParams {
                    base_color: to_peniko(clear),
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|e| GpuError::Render(e.to_string()))?;

        let frame = match surface.inner.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.context.configure_surface(&surface.inner);
                return Ok(());
            }
            _ => return Ok(()),
        };
        let mut encoder = handle
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rutilium blit"),
            });
        surface.inner.blitter.copy(
            &handle.device,
            &mut encoder,
            &surface.inner.target_view,
            &frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        handle.queue.submit([encoder.finish()]);
        handle.queue.present(frame);
        Ok(())
    }
}

fn to_peniko(c: Color) -> peniko::Color {
    peniko::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn plain(rect: rutilium_paint::Rect) -> Rect {
    let (x, y) = (f64::from(rect.x), f64::from(rect.y));
    Rect::new(x, y, x + f64::from(rect.w), y + f64::from(rect.h))
}

/// Ouvre une zone de découpe dans `scene` ; à refermer par [`pop_clip`].
pub fn push_clip(scene: &mut Scene, rect: rutilium_paint::Rect, radius: f32, transform: Affine) {
    let shape = outline(rect, radius.into());
    scene.push_clip_layer(Fill::NonZero, transform, &shape);
}

/// Referme la zone de découpe ouverte par le dernier [`push_clip`].
pub fn pop_clip(scene: &mut Scene) {
    scene.pop_layer();
}

/// Ajoute `list` à `scene`, transformée par `transform` (défilement, échelle
/// de l'écran, position dans la fenêtre).
pub fn append_display_list(scene: &mut Scene, list: &DisplayList, transform: Affine) {
    // The caller only gives what the window shows.
    let all = rutilium_paint::Rect {
        x: -1e9,
        y: -1e9,
        w: 2e9,
        h: 2e9,
    };
    append_scrolled(scene, list, transform, all, &|_| (0.0, 0.0));
}

/// Comme [`append_display_list`], le contenu de chaque zone défilante étant
/// décalé de `scroll(identifiant)` ; l'identifiant
/// [`rutilium_paint::ROOT_SCROLLER`] désigne le défilement de la fenêtre, dont
/// `transform` tient déjà compte. What falls outside `window`, in device
/// pixels, is left out, and so is what the graphics card could not hold.
pub fn append_scrolled(
    scene: &mut Scene,
    list: &DisplayList,
    transform: Affine,
    window: rutilium_paint::Rect,
    scroll: &dyn Fn(u32) -> (f32, f32),
) {
    // Transformations en cours : celle de la liste, puis les groupes ouverts.
    let mut transform = transform;
    let mut outer_transforms: Vec<Affine> = Vec::new();
    let mut view = Culling::new(plain(window), transform);
    for item in &list.items {
        match item {
            DisplayItem::PushTransform { matrix } => {
                outer_transforms.push(transform);
                transform *= Affine::new(matrix.map(f64::from));
                view.place(transform);
            }
            DisplayItem::PopTransform => {
                // Une liste mal formée ne ferme pas un groupe qu'elle n'a pas ouvert.
                if let Some(outer) = outer_transforms.pop() {
                    transform = outer;
                    view.place(transform);
                }
            }
            DisplayItem::PushScroll { id } => {
                let (x, y) = scroll(*id);
                outer_transforms.push(transform);
                transform *= Affine::translate((-f64::from(x), -f64::from(y)));
                view.place(transform);
            }
            DisplayItem::PushSticky(sticky) => {
                let (x, y) = sticky.offset(scroll(sticky.scroller));
                outer_transforms.push(transform);
                transform *= Affine::translate((f64::from(x), f64::from(y)));
                view.place(transform);
            }
            DisplayItem::PushFixed => {
                let (x, y) = scroll(rutilium_paint::ROOT_SCROLLER);
                outer_transforms.push(transform);
                transform *= Affine::translate((f64::from(x), f64::from(y)));
                view.place(transform);
            }
            // The place of a frame that nobody filled stays empty.
            DisplayItem::Frame { .. } => {}
            DisplayItem::Scrollbar {
                id,
                track,
                vertical,
                visible,
                total,
            } => {
                let (x, y) = scroll(*id);
                let offset = if *vertical { y } else { x };
                let length = if *vertical { track.h } else { track.w };
                let range = total - visible;
                if range > 0.0 && length > 0.0 {
                    // Curseur : sa taille dit la part visible, sa position
                    // l'avancement du défilement.
                    let thumb = (length * visible / total).clamp(length.min(16.0), length);
                    let start = (length - thumb) * (offset / range).clamp(0.0, 1.0);
                    let inset = 2.0_f32;
                    let rect = if *vertical {
                        rutilium_paint::Rect {
                            x: track.x + inset,
                            y: track.y + start,
                            w: (track.w - 2.0 * inset).max(1.0),
                            h: thumb,
                        }
                    } else {
                        rutilium_paint::Rect {
                            x: track.x + start,
                            y: track.y + inset,
                            w: thumb,
                            h: (track.h - 2.0 * inset).max(1.0),
                        }
                    };
                    let color = brookite::Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 110,
                    };
                    if view.shows(plain(rect), SHAPE) {
                        scene.fill(
                            Fill::NonZero,
                            transform,
                            to_peniko(color),
                            None,
                            &outline(rect, (rect.w.min(rect.h) / 2.0).into()),
                        );
                    }
                }
            }
            DisplayItem::Rect {
                rect,
                color,
                radius,
            } => {
                if !view.shows(plain(*rect), SHAPE) {
                    continue;
                }
                scene.fill(
                    Fill::NonZero,
                    transform,
                    to_peniko(*color),
                    None,
                    &outline(*rect, *radius),
                );
            }
            DisplayItem::StrokeRect {
                rect,
                color,
                width,
                radius,
            } => {
                if !view.shows(plain(*rect), 2 * SHAPE) {
                    continue;
                }
                // A ring filled between the outer edge and the inner edge:
                // a centred stroke would round the outer corners of a
                // border that has no radius.
                let ring = rutilium_paint::ring(*rect, *radius, [*width; 4]);
                scene.fill(Fill::EvenOdd, transform, to_peniko(*color), None, &ring);
            }
            DisplayItem::Glyphs(run) => {
                let glyphs = view.glyphs(run);
                if glyphs.is_empty() {
                    continue;
                }
                let glyph_transform = run
                    .skew
                    .map(|angle| Affine::skew(f64::from(angle.to_radians().tan()), 0.0));
                scene
                    .draw_glyphs(&run.font)
                    .brush(to_peniko(run.color))
                    .hint(false)
                    .transform(transform)
                    .glyph_transform(glyph_transform)
                    .font_size(run.size)
                    .normalized_coords(&run.coords)
                    .draw(Fill::NonZero, glyphs.into_iter());
            }
            DisplayItem::Path {
                path,
                x,
                y,
                color,
                stroke,
            } => {
                // Round joins and caps stay within half the width.
                let reach = stroke.map_or(0.0, f64::from);
                let area = path.control_box().inflate(reach, reach)
                    + Vec2::new(f64::from(*x), f64::from(*y));
                if !view.shows(area, SHAPE + path.elements().len()) {
                    continue;
                }
                let local = transform * Affine::translate((f64::from(*x), f64::from(*y)));
                match stroke {
                    Some(width) => scene.stroke(
                        &Stroke::new(f64::from(*width))
                            .with_caps(Cap::Round)
                            .with_join(Join::Round),
                        local,
                        to_peniko(*color),
                        None,
                        path,
                    ),
                    None => scene.fill(Fill::NonZero, local, to_peniko(*color), None, path),
                }
            }
            DisplayItem::PushClip { rect, radius } => {
                if view.open(plain(*rect)) {
                    scene.push_clip_layer(Fill::NonZero, transform, &outline(*rect, *radius));
                }
            }
            DisplayItem::PushOpacity { rect, alpha } => {
                if !view.open(plain(*rect)) {
                    continue;
                }
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::Mix::Normal,
                    *alpha,
                    transform,
                    &plain(*rect),
                );
            }
            DisplayItem::PushMask { rect } => {
                if !view.open(plain(*rect)) {
                    continue;
                }
                // « Destination dans source » : le calque ouvert autour ne
                // garde que ce que le masque couvre.
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::BlendMode::new(
                        vello::peniko::Mix::Normal,
                        vello::peniko::Compose::DestIn,
                    ),
                    1.0,
                    transform,
                    &plain(*rect),
                );
            }
            DisplayItem::Gradient { rect, radius, fill } => {
                if !view.shows(plain(*rect), SHAPE + fill.stops.len()) {
                    continue;
                }
                let point = |(x, y): (f32, f32)| (f64::from(x), f64::from(y));
                let stops: Vec<peniko::ColorStop> = fill
                    .stops
                    .iter()
                    .filter(|(position, _)| position.is_finite())
                    .map(|(position, color)| (position.clamp(0.0, 1.0), to_peniko(*color)).into())
                    .collect();
                // Un rayon vertical différent : le cercle est aplati autour de
                // son centre.
                let (gradient, squash) = if fill.radial {
                    let (rx, ry) = fill.end;
                    if !(rx > 0.0 && ry > 0.0) {
                        continue;
                    }
                    let (cx, cy) = point(fill.start);
                    let squash = Affine::translate((cx, cy))
                        * Affine::scale_non_uniform(1.0, f64::from(ry / rx))
                        * Affine::translate((-cx, -cy));
                    (peniko::Gradient::new_radial((cx, cy), rx), Some(squash))
                } else {
                    (
                        peniko::Gradient::new_linear(
                            point(fill.start),
                            gradient_end(transform, point(fill.start), point(fill.end)),
                        ),
                        None,
                    )
                };
                let mut gradient = gradient.with_stops(stops.as_slice());
                if fill.repeating {
                    gradient.extend = peniko::Extend::Repeat;
                }
                scene.fill(
                    Fill::NonZero,
                    transform,
                    &gradient,
                    squash,
                    &outline(*rect, *radius),
                );
            }
            DisplayItem::Pattern {
                rect,
                radius,
                image,
                origin,
                size,
            } => {
                let (w, h) = (f64::from(image.width()), f64::from(image.height()));
                let drawn = w > 0.0 && h > 0.0 && size.0 > 0.0 && size.1 > 0.0;
                if drawn && view.shows(plain(*rect), SHAPE) {
                    let brush = peniko::ImageBrush::new(image.data().clone())
                        .with_extend(peniko::Extend::Repeat);
                    // Une tuile : l'image posée en `origin`, à la taille `size`.
                    let tile = Affine::translate((f64::from(origin.0), f64::from(origin.1)))
                        * Affine::scale_non_uniform(f64::from(size.0) / w, f64::from(size.1) / h);
                    scene.fill(
                        Fill::NonZero,
                        transform,
                        &brush,
                        Some(tile),
                        &outline(*rect, *radius),
                    );
                }
            }
            DisplayItem::Shadow {
                rect,
                radius,
                blur,
                color,
                hole,
                hole_radius,
            } => {
                // Zone où l'ombre peut se voir : son rectangle élargi du flou,
                // la boîte de l'élément retranchée (un trou, de sens inverse).
                let reach = f64::from(*blur) * 1.5 + 1.0;
                let outer = plain(*rect).inflate(reach, reach);
                if !view.shows(outer, 4 * SHAPE) {
                    continue;
                }
                let mut visible = outer.to_path(0.1);
                visible.extend(outline(*hole, *hole_radius).reverse_subpaths());
                if *blur > 0.0 {
                    draw_blurred(scene, transform, &visible, *rect, *radius, *blur, *color);
                } else {
                    // Sans flou : le rectangle de l'ombre, moins la boîte.
                    let mut ring = outline(*rect, *radius);
                    ring.extend(outline(*hole, *hole_radius));
                    scene.fill(Fill::EvenOdd, transform, to_peniko(*color), None, &ring);
                }
            }
            DisplayItem::InsetShadow {
                rect,
                radius,
                blur,
                color,
                hole,
                hole_radius,
            } => {
                use vello::peniko::{BlendMode, Compose, Mix};
                if !view.shows(plain(*rect), 8 * SHAPE) {
                    continue;
                }
                let area = outline(*rect, *radius);
                // The colour of the shadow over the whole box, from which
                // the blurred hole is taken away.
                scene.push_clip_layer(Fill::NonZero, transform, &area);
                scene.push_layer(
                    Fill::NonZero,
                    BlendMode::new(Mix::Normal, Compose::SrcOver),
                    1.0,
                    transform,
                    &area,
                );
                scene.fill(Fill::NonZero, transform, to_peniko(*color), None, &area);
                if hole.w > 0.0 && hole.h > 0.0 {
                    scene.push_layer(
                        Fill::NonZero,
                        BlendMode::new(Mix::Normal, Compose::DestOut),
                        1.0,
                        transform,
                        &area,
                    );
                    let black = Color::rgb(0, 0, 0);
                    if *blur > 0.0 {
                        draw_blurred(scene, transform, &area, *hole, *hole_radius, *blur, black);
                    } else {
                        let shape = outline(*hole, *hole_radius);
                        scene.fill(Fill::NonZero, transform, to_peniko(black), None, &shape);
                    }
                    scene.pop_layer();
                }
                scene.pop_layer();
                scene.pop_layer();
            }
            DisplayItem::Image { rect, image } => {
                let (w, h) = (f64::from(image.width()), f64::from(image.height()));
                if w > 0.0 && h > 0.0 && view.shows(plain(*rect), SHAPE) {
                    let local = transform
                        * Affine::translate((f64::from(rect.x), f64::from(rect.y)))
                        * Affine::scale_non_uniform(f64::from(rect.w) / w, f64::from(rect.h) / h);
                    scene.draw_image(image.data(), local);
                }
            }
            DisplayItem::PopClip => {
                if view.close() {
                    scene.pop_layer();
                }
            }
        }
    }
    while view.is_open() {
        if view.close() {
            scene.pop_layer();
        }
    }
}

/// Draws the rectangle `rect` blurred, inside `visible` only.
fn draw_blurred(
    scene: &mut Scene,
    transform: Affine,
    visible: &vello::kurbo::BezPath,
    rect: rutilium_paint::Rect,
    radius: Radii,
    blur: f32,
    color: Color,
) {
    // The blur knows one circular radius: where corners differ, each
    // quarter is drawn with that of its corner.
    let corners = radius.fitted(rect).0.map(|[x, y]| f64::from((x + y) / 2.0));
    let area = plain(rect);
    let draw = |scene: &mut Scene, corner: f64| {
        scene.draw_blurred_rounded_rect_in(
            visible,
            transform,
            area,
            to_peniko(color),
            corner.min(area.width().min(area.height()) / 2.0),
            f64::from(blur) / 2.0,
        );
    };
    if corners.iter().all(|corner| *corner == corners[0]) {
        draw(scene, corners[0]);
        return;
    }
    // Whole pixels, so that no seam shows.
    let reach = f64::from(blur) * 1.5 + 1.0;
    let outer = area.inflate(reach, reach);
    let middle = area.center().round();
    let ends = [
        (outer.x0, outer.y0),
        (outer.x1, outer.y0),
        (outer.x1, outer.y1),
        (outer.x0, outer.y1),
    ];
    for (corner, end) in corners.into_iter().zip(ends) {
        let quarter = Rect::from_points(middle, end);
        scene.push_clip_layer(Fill::NonZero, transform, &quarter);
        draw(scene, corner);
        scene.pop_layer();
    }
}

pub use rutilium_paint::Rect as Area;
pub use vello::Scene as GpuScene;
pub use vello::kurbo::Affine as Transform;

/// End to give to a linear gradient so that it looks right once transformed.
///
/// Vello draws the lines of one color perpendicular to the axis *after* the
/// transform. A skew, or a scale that is not the same both ways, does not keep
/// right angles: the axis is changed to the one that gives the right lines.
fn gradient_end(transform: Affine, start: (f64, f64), end: (f64, f64)) -> (f64, f64) {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let (length, det) = (dx * dx + dy * dy, a * d - b * c);
    // What the gradient gains for a step to the right and a step down on the
    // screen, both multiplied by `length * det`.
    let (right, down) = (d * dx - b * dy, a * dy - c * dx);
    let steepness = right * right + down * down;
    if steepness == 0.0 || det == 0.0 || !steepness.is_finite() {
        return end;
    }
    // The shortest way on the screen from one end to the other, then back in
    // the space of the box.
    let (x, y) = (right * length / steepness, down * length / steepness);
    (start.0 + d * x - c * y, start.1 + a * y - b * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Area = Area {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 100.0,
    };

    fn square(x: f32, y: f32) -> DisplayItem {
        DisplayItem::Rect {
            rect: Area {
                x,
                y,
                w: 10.0,
                h: 10.0,
            },
            color: Color::rgb(0, 0, 0),
            radius: 0.0.into(),
        }
    }

    fn layer(y: f32) -> DisplayItem {
        DisplayItem::PushOpacity {
            rect: Area {
                x: 0.0,
                y,
                w: 50.0,
                h: 50.0,
            },
            alpha: 0.5,
        }
    }

    /// Number of shapes and layers that `items` put in a scene.
    fn drawn(items: Vec<DisplayItem>, scroll: f32) -> usize {
        let mut list = DisplayList::default();
        list.items = items;
        let mut scene = Scene::new();
        append_scrolled(&mut scene, &list, Affine::IDENTITY, WINDOW, &|_| {
            (0.0, scroll)
        });
        assert_eq!(scene.encoding().n_open_clips, 0, "every layer is closed");
        scene.encoding().n_paths as usize
    }

    #[test]
    fn a_gradient_keeps_its_lines_under_a_skew() {
        let (start, end) = ((10.0, 20.0), (40.0, 60.0));
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9;
        // Right angles are kept: nothing to change.
        let turned = Affine::rotate(0.7) * Affine::scale(3.0) * Affine::FLIP_Y;
        assert!(near(gradient_end(turned, start, end), end));
        for skewed in [
            Affine::new([2.0, 0.0, 0.0, 0.5, 7.0, 9.0]),
            Affine::new([0.7, 0.45, -0.7, 0.45, 0.0, 0.0]),
            Affine::new([1.0, 0.0, 1.5, 1.0, 0.0, 0.0]),
        ] {
            let moved = gradient_end(skewed, start, end);
            // The new end is on the line of the last color…
            let along = (moved.0 - start.0) * 30.0 + (moved.1 - start.1) * 40.0;
            assert!((along - 2500.0).abs() < 1e-6, "{along}");
            // … and that line is perpendicular to the axis on the screen.
            let axis = skewed * vello::kurbo::Point::new(moved.0, moved.1)
                - skewed * vello::kurbo::Point::new(start.0, start.1);
            let line = skewed * vello::kurbo::Point::new(-40.0, 30.0)
                - skewed * vello::kurbo::Point::ORIGIN;
            assert!(axis.dot(line).abs() < 1e-6);
        }
        let flat = Affine::scale_non_uniform(1.0, 0.0);
        assert!(near(gradient_end(flat, start, end), end));
    }

    #[test]
    fn what_the_window_does_not_show_is_left_out() {
        let one = drawn(vec![square(5.0, 5.0)], 0.0);
        assert!(one > 0);
        for (x, y) in [(-20.0, 5.0), (120.0, 5.0), (5.0, -20.0), (5.0, 120.0)] {
            assert_eq!(drawn(vec![square(x, y)], 0.0), 0);
        }
        // Half a pixel shows too.
        assert_eq!(drawn(vec![square(99.5, -9.5)], 0.0), one);
        let scrolled = |y| {
            vec![
                DisplayItem::PushScroll { id: 1 },
                square(5.0, y),
                DisplayItem::PopTransform,
                square(5.0, 5.0),
            ]
        };
        assert_eq!(drawn(scrolled(505.0), 500.0), 2 * one);
        assert_eq!(drawn(scrolled(5.0), 500.0), one);
        // A turn brings back what its own coordinates put outside.
        let turned = vec![
            DisplayItem::PushTransform {
                matrix: [0.0, 1.0, -1.0, 0.0, 0.0, 0.0],
            },
            square(5.0, -50.0),
            square(5.0, 50.0),
        ];
        assert_eq!(drawn(turned, 0.0), one);
        // Nothing is known of a place that is not a number.
        assert_eq!(drawn(vec![square(f32::NAN, 500.0)], 0.0), 0);
        assert_eq!(drawn(vec![square(f32::NAN, 5.0)], 0.0), one);
    }

    #[test]
    fn a_layer_out_of_sight_goes_with_what_it_holds() {
        let one = drawn(vec![square(5.0, 5.0)], 0.0);
        let both = drawn(vec![layer(0.0), square(5.0, 5.0)], 0.0);
        assert!(both > one);
        let inside = |y| {
            vec![
                layer(y),
                layer(0.0),
                square(5.0, 5.0),
                DisplayItem::PopClip,
                DisplayItem::PopClip,
                // One too many.
                DisplayItem::PopClip,
                square(5.0, 5.0),
            ]
        };
        assert_eq!(drawn(inside(200.0), 0.0), one);
        assert!(drawn(inside(10.0), 0.0) > both);
        // Past the edge of a layer that shows, nothing does.
        assert_eq!(drawn(vec![layer(0.0), square(5.0, 80.0)], 0.0), both - one);
    }

    #[test]
    fn a_page_cannot_ask_for_more_than_the_card_holds() {
        let many = 400_000;
        let shapes = drawn(vec![square(5.0, 5.0); many], 0.0);
        assert!(shapes > 10_000 && shapes < many);
        // Whole windows: fewer still.
        let window = DisplayItem::Rect {
            rect: WINDOW,
            color: Color::rgb(0, 0, 0),
            radius: 0.0.into(),
        };
        let windows = drawn(vec![window; many], 0.0);
        assert!(windows > 1_000 && windows < shapes);
        // Layers do not get past it either, and still close.
        let items = (0..many).flat_map(|_| [layer(0.0), square(5.0, 5.0)]);
        assert!(drawn(items.collect(), 0.0) < many);
    }
}
