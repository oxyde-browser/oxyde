//! Rastérisation GPU de Rutilium.
//!
//! Convertit une [`DisplayList`] en scène Vello et la rend sur une surface
//! wgpu. C'est le pendant de la chaîne Skia → Dawn/ANGLE de Chromium ; sous
//! Windows, wgpu s'appuie sur Direct3D 12.

use brookite::Color;
use rutilium_paint::{DisplayItem, DisplayList, Radii, outline};
use vello::kurbo::{Affine, Cap, Join, Rect, Stroke};
use vello::peniko::{self, Fill};
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu::{self, CurrentSurfaceTexture, SurfaceTarget};
use vello::{AaConfig, Glyph, RenderParams, Renderer, RendererOptions, Scene};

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
    append_scrolled(scene, list, transform, &|_| (0.0, 0.0));
}

/// Comme [`append_display_list`], le contenu de chaque zone défilante étant
/// décalé de `scroll(identifiant)` ; l'identifiant
/// [`rutilium_paint::ROOT_SCROLLER`] désigne le défilement de la fenêtre, dont
/// `transform` tient déjà compte.
pub fn append_scrolled(
    scene: &mut Scene,
    list: &DisplayList,
    transform: Affine,
    scroll: &dyn Fn(u32) -> (f32, f32),
) {
    let mut clip_depth = 0usize;
    // Transformations en cours : celle de la liste, puis les groupes ouverts.
    let mut transform = transform;
    let mut outer_transforms: Vec<Affine> = Vec::new();
    for item in &list.items {
        match item {
            DisplayItem::PushTransform { matrix } => {
                outer_transforms.push(transform);
                transform *= Affine::new(matrix.map(f64::from));
            }
            DisplayItem::PopTransform => {
                // Une liste mal formée ne ferme pas un groupe qu'elle n'a pas ouvert.
                if let Some(outer) = outer_transforms.pop() {
                    transform = outer;
                }
            }
            DisplayItem::PushScroll { id } => {
                let (x, y) = scroll(*id);
                outer_transforms.push(transform);
                transform *= Affine::translate((-f64::from(x), -f64::from(y)));
            }
            DisplayItem::PushSticky(sticky) => {
                let (x, y) = sticky.offset(scroll(sticky.scroller));
                outer_transforms.push(transform);
                transform *= Affine::translate((f64::from(x), f64::from(y)));
            }
            DisplayItem::PushFixed => {
                let (x, y) = scroll(rutilium_paint::ROOT_SCROLLER);
                outer_transforms.push(transform);
                transform *= Affine::translate((f64::from(x), f64::from(y)));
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
                    scene.fill(
                        Fill::NonZero,
                        transform,
                        to_peniko(color),
                        None,
                        &outline(rect, (rect.w.min(rect.h) / 2.0).into()),
                    );
                }
            }
            DisplayItem::Rect {
                rect,
                color,
                radius,
            } => {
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
                // A ring filled between the outer edge and the inner edge:
                // a centred stroke would round the outer corners of a
                // border that has no radius.
                let ring = rutilium_paint::ring(*rect, *radius, [*width; 4]);
                scene.fill(Fill::EvenOdd, transform, to_peniko(*color), None, &ring);
            }
            DisplayItem::Glyphs(run) => {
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
                    .draw(
                        Fill::NonZero,
                        run.glyphs.iter().map(|g| Glyph {
                            id: g.id,
                            x: g.x,
                            y: g.y,
                        }),
                    );
            }
            DisplayItem::Path {
                path,
                x,
                y,
                color,
                stroke,
            } => {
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
                scene.push_clip_layer(Fill::NonZero, transform, &outline(*rect, *radius));
                clip_depth += 1;
            }
            DisplayItem::PushOpacity { rect, alpha } => {
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::Mix::Normal,
                    *alpha,
                    transform,
                    &plain(*rect),
                );
                clip_depth += 1;
            }
            DisplayItem::PushMask { rect } => {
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
                clip_depth += 1;
            }
            DisplayItem::Gradient { rect, radius, fill } => {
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
                        peniko::Gradient::new_linear(point(fill.start), point(fill.end)),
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
                if w > 0.0 && h > 0.0 && size.0 > 0.0 && size.1 > 0.0 {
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
                use vello::kurbo::Shape as _;
                // Zone où l'ombre peut se voir : son rectangle élargi du flou,
                // la boîte de l'élément retranchée (un trou, de sens inverse).
                let reach = f64::from(*blur) * 1.5 + 1.0;
                let outer = plain(*rect).inflate(reach, reach);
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
                if w > 0.0 && h > 0.0 {
                    let local = transform
                        * Affine::translate((f64::from(rect.x), f64::from(rect.y)))
                        * Affine::scale_non_uniform(f64::from(rect.w) / w, f64::from(rect.h) / h);
                    scene.draw_image(image.data(), local);
                }
            }
            DisplayItem::PopClip => {
                // Une liste mal formée ne doit pas dépiler un calque qu'elle n'a pas ouvert.
                if clip_depth > 0 {
                    scene.pop_layer();
                    clip_depth -= 1;
                }
            }
        }
    }
    for _ in 0..clip_depth {
        scene.pop_layer();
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

pub use vello::Scene as GpuScene;
pub use vello::kurbo::Affine as Transform;
