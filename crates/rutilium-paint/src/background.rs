//! Fond d'une boîte : ombres portées, couleur, puis couches d'images
//! (CSS Backgrounds and Borders 3).
//!
//! LIMITES CONNUES : une image de fond se dessine à un pixel d'image par
//! pixel CSS, quelle que soit sa densité ; les ombres `inset` ne sont pas
//! dessinées ; un dégradé dont des arrêts sortent de sa droite est
//! approché.

use brookite::{
    BgBox, BgImage, BgLayer, BgPosition, BgRepeat, BgSize, Color, ColorStop, Gradient,
    GradientShape, LineDirection, ObjectFit, RadialExtent, Size,
};
use rutilium_layout::BoxFragment;

use crate::corners::inside;
use crate::{DisplayItem, DisplayList, Radii, Rect, content_rect, outline};

/// Nombre maximal de tuiles dessinées pour une couche répétée.
const MAX_TILES: usize = 4096;

/// Dégradé prêt à peindre, en coordonnées de page.
#[derive(Clone, Debug, PartialEq)]
pub struct GradientFill {
    /// Vrai pour un dégradé radial.
    pub radial: bool,
    /// Linéaire : le point de départ. Radial : le centre.
    pub start: (f32, f32),
    /// Linéaire : le point d'arrivée. Radial : les rayons horizontal et
    /// vertical.
    pub end: (f32, f32),
    /// Arrêts : position croissante entre 0 et 1, et couleur.
    pub stops: Vec<(f32, Color)>,
    /// Vrai si le motif se répète au-delà du dernier arrêt.
    pub repeating: bool,
}

impl GradientFill {
    /// Le même dégradé, déplacé de (`dx`, `dy`).
    fn shifted(&self, dx: f32, dy: f32) -> Self {
        let mut moved = self.clone();
        moved.start = (self.start.0 + dx, self.start.1 + dy);
        if !self.radial {
            moved.end = (self.end.0 + dx, self.end.1 + dy);
        }
        moved
    }
}

/// Ce qu'un dégradé donne pour une image de taille connue.
enum Resolved {
    /// Une couleur unie (forme dégénérée).
    Solid(Color),
    Gradient(GradientFill),
}

/// Boîte de référence `which` de `b`, et le rayon de ses coins.
pub(crate) fn box_rect(b: &BoxFragment, which: BgBox) -> (Rect, Radii) {
    let (r, style) = (b.border_box, &b.style);
    let bw = style.border_widths();
    let radii = Radii::of(&style.border_radius, r);
    match which {
        BgBox::Border => (r, radii),
        BgBox::Padding => (
            Rect {
                x: r.x + bw.left,
                y: r.y + bw.top,
                w: (r.w - bw.left - bw.right).max(0.0),
                h: (r.h - bw.top - bw.bottom).max(0.0),
            },
            radii.inset([bw.top, bw.right, bw.bottom, bw.left]),
        ),
        BgBox::Content => {
            let content = content_rect(b);
            let (dx, dy) = (content.x - r.x, content.y - r.y);
            let edges = [dy, r.w - content.w - dx, r.h - content.h - dy, dx];
            (content, radii.inset(edges))
        }
    }
}

/// Décalage que donne `position` quand il reste `free` de place (la zone
/// moins l'image, ou la zone entière pour le centre d'un dégradé radial).
fn offset(position: BgPosition<Size>, free: f32) -> f32 {
    let shift = position
        .offset
        .and_then(|length| length.resolve(free))
        .unwrap_or(0.0);
    let base = free * position.percent / 100.0;
    if position.from_end {
        base - shift
    } else {
        base + shift
    }
}

/// Arrêts d'un dégradé de longueur `length`, positions complétées (CSS
/// Images 3 §3.4.3) : fractions croissantes de la longueur.
fn resolve_stops(stops: &[ColorStop<Size>], length: f32, current: Color) -> Vec<(f32, Color)> {
    let mut positions: Vec<Option<f32>> = stops
        .iter()
        .map(|stop| {
            let px = stop.position?.resolve(length)?;
            Some(if length > 0.0 { px / length } else { 0.0 })
        })
        .collect();
    let count = positions.len();
    if count == 0 {
        return Vec::new();
    }
    if positions[0].is_none() {
        positions[0] = Some(0.0);
    }
    if positions[count - 1].is_none() {
        positions[count - 1] = Some(1.0);
    }
    // Une position ne recule jamais.
    let mut highest = f32::NEG_INFINITY;
    for position in positions.iter_mut().flatten() {
        if *position < highest {
            *position = highest;
        }
        highest = *position;
    }
    // Les positions manquantes se répartissent entre leurs voisines.
    let mut at = 1;
    while at < count {
        if positions[at].is_some() {
            at += 1;
            continue;
        }
        let before = at - 1;
        let after = (at..count)
            .find(|index| positions[*index].is_some())
            .unwrap_or(count - 1);
        let (from, to) = (
            positions[before].unwrap_or(0.0),
            positions[after].unwrap_or(1.0),
        );
        #[expect(clippy::cast_precision_loss, reason = "quelques arrêts")]
        for (index, slot) in positions.iter_mut().enumerate().take(after).skip(at) {
            let share = (index - before) as f32 / (after - before) as f32;
            *slot = Some(from + (to - from) * share);
        }
        at = after;
    }
    stops
        .iter()
        .zip(positions)
        .map(|(stop, position)| (position.unwrap_or(0.0), stop.color.unwrap_or(current)))
        .collect()
}

/// Dégradé `gradient` pour une image de `w` × `h`, dans le repère de son
/// coin supérieur gauche. `None` s'il ne dessine rien.
fn resolve(gradient: &Gradient<Size>, w: f32, h: f32, current: Color) -> Option<Resolved> {
    let last_color = gradient.stops.last()?.color.unwrap_or(current);
    let (mut fill, length) = match &gradient.shape {
        GradientShape::Linear(direction) => {
            let corner = h.atan2(w);
            let pi = std::f32::consts::PI;
            let angle = match *direction {
                LineDirection::Angle(angle) => angle,
                LineDirection::Corner {
                    horizontal,
                    vertical,
                } => match (horizontal, vertical) {
                    (0, -1) => 0.0,
                    (1, 0) => pi / 2.0,
                    (-1, 0) => -pi / 2.0,
                    (1, -1) => corner,
                    (1, 1) => pi - corner,
                    (-1, 1) => pi + corner,
                    (-1, -1) => -corner,
                    _ => pi,
                },
            };
            // Vers un côté, les valeurs exactes : un sinus presque nul
            // décalerait la droite d'un rien.
            let (sin, cos) = match *direction {
                LineDirection::Corner {
                    horizontal: 0,
                    vertical,
                } => (0.0, -f32::from(vertical.signum())),
                LineDirection::Corner {
                    horizontal,
                    vertical: 0,
                } => (f32::from(horizontal.signum()), 0.0),
                _ => angle.sin_cos(),
            };
            let length = (w * sin).abs() + (h * cos).abs();
            let (cx, cy) = (w / 2.0, h / 2.0);
            let (dx, dy) = (sin * length / 2.0, -cos * length / 2.0);
            (
                GradientFill {
                    radial: false,
                    start: (cx - dx, cy - dy),
                    end: (cx + dx, cy + dy),
                    stops: Vec::new(),
                    repeating: gradient.repeating,
                },
                length,
            )
        }
        GradientShape::Radial {
            circle,
            extent,
            center,
        } => {
            let (cx, cy) = (offset(center.0, w), offset(center.1, h));
            let (left, right) = (cx.abs(), (w - cx).abs());
            let (top, bottom) = (cy.abs(), (h - cy).abs());
            let sides = |closest: bool| {
                if closest {
                    (left.min(right), top.min(bottom))
                } else {
                    (left.max(right), top.max(bottom))
                }
            };
            let (rx, ry) = match *extent {
                RadialExtent::Explicit(rx, ry) => {
                    let rx = rx.resolve(w).unwrap_or(0.0);
                    (rx, ry.and_then(|ry| ry.resolve(h)).unwrap_or(rx))
                }
                RadialExtent::ClosestSide | RadialExtent::FarthestSide => {
                    let (dx, dy) = sides(*extent == RadialExtent::ClosestSide);
                    if !*circle {
                        (dx, dy)
                    } else if *extent == RadialExtent::ClosestSide {
                        (dx.min(dy), dx.min(dy))
                    } else {
                        (dx.max(dy), dx.max(dy))
                    }
                }
                RadialExtent::ClosestCorner | RadialExtent::FarthestCorner => {
                    let (dx, dy) = sides(*extent == RadialExtent::ClosestCorner);
                    if *circle {
                        (dx.hypot(dy), dx.hypot(dy))
                    } else {
                        (dx * std::f32::consts::SQRT_2, dy * std::f32::consts::SQRT_2)
                    }
                }
            };
            if !(rx > 0.0 && ry > 0.0) {
                return Some(Resolved::Solid(last_color));
            }
            (
                GradientFill {
                    radial: true,
                    start: (cx, cy),
                    end: (rx, ry),
                    stops: Vec::new(),
                    repeating: gradient.repeating,
                },
                rx,
            )
        }
    };
    if !(length > 0.0 && length.is_finite()) {
        return Some(Resolved::Solid(last_color));
    }
    let mut stops = resolve_stops(&gradient.stops, length, current);
    let (first, last) = (stops.first()?.0, stops.last()?.0);
    let span = last - first;
    if span > 0.0 {
        // Les arrêts sont ramenés entre 0 et 1 : la droite du dégradé (ou
        // son rayon) est recalée sur le premier et le dernier.
        if fill.radial {
            if last != 1.0 {
                fill.end = (fill.end.0 * last, fill.end.1 * last);
                for stop in &mut stops {
                    stop.0 = (stop.0 / last).clamp(0.0, 1.0);
                }
            }
        } else if first != 0.0 || last != 1.0 {
            let (sx, sy) = fill.start;
            let (dx, dy) = (fill.end.0 - sx, fill.end.1 - sy);
            fill.start = (sx + dx * first, sy + dy * first);
            fill.end = (sx + dx * last, sy + dy * last);
            for stop in &mut stops {
                stop.0 = ((stop.0 - first) / span).clamp(0.0, 1.0);
            }
        }
    } else if gradient.repeating {
        // Motif de longueur nulle : la couleur du dernier arrêt.
        return Some(Resolved::Solid(last_color));
    } else {
        for stop in &mut stops {
            stop.0 = stop.0.clamp(0.0, 1.0);
        }
    }
    fill.stops = spaced(stops);
    Some(Resolved::Gradient(fill))
}

/// Arrêts prêts pour le moteur de rendu : la suite couvre de 0 à 1, et deux
/// arrêts ne sont jamais confondus (une transition franche garde une
/// épaisseur infime), faute de quoi il les fond l'un dans l'autre.
fn spaced(stops: Vec<(f32, Color)>) -> Vec<(f32, Color)> {
    const STEP: f32 = 1.0e-4;
    let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
        return stops;
    };
    let mut out = Vec::with_capacity(stops.len() + 2);
    if first.0 > 0.0 {
        out.push((0.0, first.1));
    }
    out.extend(stops);
    if last.0 < 1.0 {
        out.push((1.0, last.1));
    }
    let mut previous = f32::NEG_INFINITY;
    for stop in &mut out {
        if stop.0 <= previous {
            stop.0 = (previous + STEP).min(1.0);
        }
        previous = stop.0;
    }
    out
}

/// Première tuile et nombre de tuiles d'un axe : l'image de côté `size`
/// posée en `start`, répétée ou non, pour couvrir de `low` à `high`.
fn tiles(start: f32, size: f32, low: f32, high: f32, repeat: BgRepeat) -> (f32, usize) {
    if repeat == BgRepeat::NoRepeat {
        return (start, 1);
    }
    let first = start - ((start - low) / size).ceil() * size;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "borné juste après"
    )]
    let count = ((high - first) / size).ceil().clamp(1.0, 1.0e6) as usize;
    (first, count)
}

/// Where an image of `natural` size goes in the content box `area` of `b`
/// (`object-fit`, `object-position`).
pub(crate) fn fitted(b: &BoxFragment, area: Rect, natural: (f32, f32)) -> Rect {
    let (iw, ih) = natural;
    let (across, down) = (area.w / iw, area.h / ih);
    let scale = match b.style.object_fit {
        _ if !(iw > 0.0 && ih > 0.0) => None,
        ObjectFit::Fill => None,
        ObjectFit::None => Some(1.0),
        ObjectFit::Contain => Some(across.min(down)),
        ObjectFit::Cover => Some(across.max(down)),
        ObjectFit::ScaleDown => Some(across.min(down).min(1.0)),
    };
    let (w, h) = scale.map_or((area.w, area.h), |scale| (iw * scale, ih * scale));
    let (x, y) = b.style.object_position;
    Rect {
        x: area.x + offset(x, area.w - w),
        y: area.y + offset(y, area.h - h),
        w,
        h,
    }
}

/// Peint une couche de fond de `b`.
fn paint_layer(list: &mut DisplayList, b: &BoxFragment, layer: &BgLayer<'_>) {
    // Image chargée d'une couche `url(…)`, et sa taille propre.
    let picture = match layer.image {
        BgImage::None => return,
        BgImage::Gradient(_) => None,
        BgImage::Url(url) => match list.backgrounds.get(url) {
            Some(image) => Some(image.clone()),
            None => return,
        },
    };
    let (area, _) = box_rect(b, layer.origin);
    let (clip, clip_radius) = box_rect(b, layer.clip);
    if !(area.w > 0.0 && area.h > 0.0 && clip.w > 0.0 && clip.h > 0.0) {
        return;
    }
    #[expect(clippy::cast_precision_loss, reason = "côtés d'image bornés à 16 384")]
    let natural = picture
        .as_ref()
        .map(|image| (image.width() as f32, image.height() as f32));
    let (w, h) = match (layer.size, natural) {
        // Un dégradé n'a pas de taille propre : il prend celle de sa zone.
        (BgSize::Cover | BgSize::Contain, None) => (area.w, area.h),
        (BgSize::Explicit(w, h), None) => (
            w.and_then(|w| w.resolve(area.w)).unwrap_or(area.w),
            h.and_then(|h| h.resolve(area.h)).unwrap_or(area.h),
        ),
        (_, Some((iw, ih))) if !(iw > 0.0 && ih > 0.0) => return,
        (BgSize::Cover, Some((iw, ih))) => {
            let scale = (area.w / iw).max(area.h / ih);
            (iw * scale, ih * scale)
        }
        (BgSize::Contain, Some((iw, ih))) => {
            let scale = (area.w / iw).min(area.h / ih);
            (iw * scale, ih * scale)
        }
        // Une seule dimension donnée : l'autre garde les proportions.
        (BgSize::Explicit(w, h), Some((iw, ih))) => {
            let w = w.and_then(|w| w.resolve(area.w));
            let h = h.and_then(|h| h.resolve(area.h));
            match (w, h) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, ih * w / iw),
                (None, Some(h)) => (iw * h / ih, h),
                (None, None) => (iw, ih),
            }
        }
    };
    if !(w > 0.0 && h > 0.0) {
        return;
    }
    let x = area.x + offset(layer.position.0, area.w - w);
    let y = area.y + offset(layer.position.1, area.h - h);
    if let Some(image) = picture {
        // Une image se répète d'elle-même au rendu : la zone remplie se
        // borne à une tuile sur un axe sans répétition.
        let span = |start: f32, size: f32, low: f32, high: f32, repeat: BgRepeat| {
            if repeat == BgRepeat::Repeat {
                (low, high)
            } else {
                (low.max(start), high.min(start + size))
            }
        };
        let (left, right) = span(x, w, clip.x, clip.x + clip.w, layer.repeat.0);
        let (top, bottom) = span(y, h, clip.y, clip.y + clip.h, layer.repeat.1);
        if !(right > left && bottom > top) {
            return;
        }
        let rect = Rect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        };
        let pattern = |rect: Rect, radius: Radii| DisplayItem::Pattern {
            rect,
            radius,
            image: image.clone(),
            origin: (x, y),
            size: (w, h),
        };
        if rect == clip || !clip_radius.is_round() {
            let radius = if rect == clip {
                clip_radius
            } else {
                Radii::default()
            };
            list.items.push(pattern(rect, radius));
        } else {
            // Les coins arrondis de la boîte découpent l'image.
            list.items.push(DisplayItem::PushClip {
                rect: clip,
                radius: clip_radius,
            });
            list.items.push(pattern(rect, Radii::default()));
            list.items.push(DisplayItem::PopClip);
        }
        return;
    }
    let BgImage::Gradient(gradient) = layer.image else {
        return;
    };
    let (first_x, columns) = tiles(x, w, clip.x, clip.x + clip.w, layer.repeat.0);
    let (first_y, rows) = tiles(y, h, clip.y, clip.y + clip.h, layer.repeat.1);
    if columns.saturating_mul(rows) > MAX_TILES {
        return;
    }
    let Some(resolved) = resolve(gradient, w, h, b.style.color) else {
        return;
    };
    let item = |rect: Rect, radius: Radii, tile_x: f32, tile_y: f32| match &resolved {
        Resolved::Solid(color) => DisplayItem::Rect {
            rect,
            color: *color,
            radius,
        },
        Resolved::Gradient(fill) => DisplayItem::Gradient {
            rect,
            radius,
            fill: fill.shifted(tile_x, tile_y),
        },
    };
    // Une seule tuile qui couvre la zone visible : pas besoin de découpe.
    let covers = first_x <= clip.x
        && first_y <= clip.y
        && first_x + w >= clip.x + clip.w
        && first_y + h >= clip.y + clip.h;
    if columns == 1 && rows == 1 && covers {
        list.items.push(item(clip, clip_radius, first_x, first_y));
        return;
    }
    list.items.push(DisplayItem::PushClip {
        rect: clip,
        radius: clip_radius,
    });
    #[expect(clippy::cast_precision_loss, reason = "au plus MAX_TILES tuiles")]
    for row in 0..rows {
        for column in 0..columns {
            let (tile_x, tile_y) = (first_x + column as f32 * w, first_y + row as f32 * h);
            let rect = Rect {
                x: tile_x,
                y: tile_y,
                w,
                h,
            };
            list.items
                .push(item(rect, Radii::default(), tile_x, tile_y));
        }
    }
    list.items.push(DisplayItem::PopClip);
}

/// Peint le fond de `b` : ses ombres portées, sa couleur, puis ses couches
/// d'images, la dernière d'abord.
/// Vrai si une couche de `mask-image` peut être dessinée. Une référence à
/// un élément `<mask>` de SVG (`url(#…)`) n'est pas gérée : elle ne masque
/// rien, plutôt que de tout cacher.
pub(crate) fn has_mask(style: &brookite::ComputedStyle) -> bool {
    style.mask.as_deref().is_some_and(|mask| {
        mask.images.iter().any(|image| match image {
            BgImage::None => false,
            BgImage::Gradient(_) => true,
            BgImage::Url(url) => !url.starts_with('#'),
        })
    })
}

/// Dessine les couches de `mask-image` de `b` dans un calque de masque : ce
/// que la boîte a peint jusque-là ne reste visible que là où elles sont
/// opaques. Une image pas encore chargée, ou qui a échoué, est transparente.
pub(crate) fn paint_mask(list: &mut DisplayList, b: &BoxFragment) {
    let Some(mask) = b.style.mask.as_deref() else {
        return;
    };
    let margin = 100_000.0;
    list.items.push(DisplayItem::PushMask {
        rect: Rect {
            x: b.border_box.x - margin,
            y: b.border_box.y - margin,
            w: b.border_box.w + 2.0 * margin,
            h: b.border_box.h + 2.0 * margin,
        },
    });
    // `mask-clip: border-box`: nothing of the box shows outside its border.
    list.items.push(DisplayItem::PushClip {
        rect: b.border_box,
        radius: Radii::of(&b.style.border_radius, b.border_box),
    });
    for layer in mask.layers().iter().rev() {
        paint_layer(list, b, layer);
    }
    list.items.push(DisplayItem::PopClip);
    list.items.push(DisplayItem::PopClip);
}

pub(crate) fn paint_background(list: &mut DisplayList, b: &BoxFragment) {
    let (r, style) = (b.border_box, &b.style);
    if let Some(shadows) = &style.box_shadow {
        let px = |length: Size| length.resolve(0.0).unwrap_or(0.0);
        for shadow in shadows.iter().rev().filter(|shadow| !shadow.inset) {
            let color = shadow.color.unwrap_or(style.color);
            let spread = px(shadow.spread);
            let rect = Rect {
                x: r.x + px(shadow.dx) - spread,
                y: r.y + px(shadow.dy) - spread,
                w: r.w + spread * 2.0,
                h: r.h + spread * 2.0,
            };
            if color.a == 0 || !(rect.w > 0.0 && rect.h > 0.0) {
                continue;
            }
            // Des coins droits le restent ; des coins ronds suivent l'étalement.
            let hole_radius = Radii::of(&style.border_radius, r);
            list.items.push(DisplayItem::Shadow {
                rect,
                radius: hole_radius.outset(spread, r),
                blur: px(shadow.blur).max(0.0),
                color,
                hole: r,
                hole_radius,
            });
        }
    }
    let background = style.background.as_deref();
    let (rect, radius) = box_rect(
        b,
        background.map_or(BgBox::Border, brookite::BackgroundStyle::color_clip),
    );
    list.rect(rect, style.background_color, radius);
    if let Some(background) = background {
        for layer in background.layers().iter().rev() {
            paint_layer(list, b, layer);
        }
    }
    paint_inset_shadows(list, b);
}

/// Paints the inner shadows of `b`, over its background and under its
/// border and its content.
fn paint_inset_shadows(list: &mut DisplayList, b: &BoxFragment) {
    let style = &b.style;
    let Some(shadows) = &style.box_shadow else {
        return;
    };
    let px = |length: Size| length.resolve(0.0).unwrap_or(0.0);
    for shadow in shadows.iter().rev().filter(|shadow| shadow.inset) {
        let color = shadow.color.unwrap_or(style.color);
        let (rect, radius) = box_rect(b, BgBox::Padding);
        if color.a == 0 || !(rect.w > 0.0 && rect.h > 0.0) {
            continue;
        }
        let (spread, blur) = (px(shadow.spread), px(shadow.blur).max(0.0));
        let (dx, dy) = (px(shadow.dx), px(shadow.dy));
        let mut hole = inside(rect, [spread; 4]);
        hole.x += dx;
        hole.y += dy;
        let hole_radius = if spread < 0.0 {
            radius.outset(-spread, rect)
        } else {
            radius.inset([spread; 4])
        };
        // An outline of the box, the usual case, needs no layer.
        let within = spread >= dx.abs() && spread >= dy.abs();
        if blur == 0.0 && within {
            let edges = [spread + dy, spread - dx, spread - dy, spread + dx];
            let mut path = outline(rect, radius);
            if edges.iter().all(|edge| *edge == 0.0) {
                continue;
            }
            if hole.w > 0.0 && hole.h > 0.0 {
                path.extend(outline(hole, hole_radius).reverse_subpaths());
            }
            list.items.push(DisplayItem::Path {
                path,
                x: 0.0,
                y: 0.0,
                color,
                stroke: None,
            });
            continue;
        }
        list.items.push(DisplayItem::InsetShadow {
            rect,
            radius,
            blur,
            color,
            hole,
            hole_radius,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(color: Color, position: Option<Size>) -> ColorStop<Size> {
        ColorStop {
            color: Some(color),
            position,
        }
    }

    const RED: Color = Color::rgb(255, 0, 0);
    const BLUE: Color = Color::rgb(0, 0, 255);

    #[test]
    fn stop_positions_are_completed() {
        let stops = [
            stop(RED, None),
            stop(BLUE, Some(Size::Px(50.0))),
            stop(RED, None),
            stop(BLUE, None),
            stop(RED, Some(Size::Percent(20.0))),
            stop(BLUE, None),
        ];
        let positions: Vec<f32> = resolve_stops(&stops, 100.0, RED)
            .iter()
            .map(|stop| stop.0)
            .collect();
        // 20 % recule : il est ramené à 50 % ; les deux positions libres se
        // répartissent entre 50 % et 50 %.
        assert_eq!(positions, vec![0.0, 0.5, 0.5, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn linear_gradients_follow_their_direction() {
        let gradient = |direction: LineDirection, repeating: bool| Gradient {
            shape: GradientShape::Linear(direction),
            stops: vec![stop(RED, None), stop(BLUE, Some(Size::Px(20.0)))],
            repeating,
        };
        let to_right = LineDirection::Corner {
            horizontal: 1,
            vertical: 0,
        };
        let Some(Resolved::Gradient(fill)) = resolve(&gradient(to_right, true), 100.0, 50.0, RED)
        else {
            panic!("dégradé attendu")
        };
        // Le motif va de 0 à 20 px : la droite est recalée sur ses arrêts.
        assert!(
            fill.start.0.abs() < 1e-3 && (fill.end.0 - 20.0).abs() < 1e-3,
            "{fill:?}"
        );
        assert!((fill.start.1 - 25.0).abs() < 1e-3 && (fill.end.1 - 25.0).abs() < 1e-3);
        assert_eq!(fill.stops, vec![(0.0, RED), (1.0, BLUE)]);
        // Vers le coin : la droite est perpendiculaire à l'autre diagonale.
        let corner = LineDirection::Corner {
            horizontal: 1,
            vertical: 1,
        };
        let mut plain = gradient(corner, false);
        plain.stops[1].position = None;
        let Some(Resolved::Gradient(fill)) = resolve(&plain, 100.0, 100.0, RED) else {
            panic!("dégradé attendu")
        };
        assert!(
            fill.start.0.abs() < 1e-3 && fill.start.1.abs() < 1e-3,
            "{fill:?}"
        );
        assert!((fill.end.0 - 100.0).abs() < 1e-3 && (fill.end.1 - 100.0).abs() < 1e-3);
        // Une transition franche : deux arrêts au même endroit restent
        // distincts, et la suite couvre de 0 à 1.
        let mut hard = gradient(corner, false);
        hard.stops[0].position = Some(Size::Percent(50.0));
        hard.stops[1].position = Some(Size::Percent(50.0));
        let Some(Resolved::Gradient(fill)) = resolve(&hard, 100.0, 100.0, RED) else {
            panic!("dégradé attendu")
        };
        let positions: Vec<f32> = fill.stops.iter().map(|stop| stop.0).collect();
        assert_eq!(positions.len(), 4);
        assert_eq!((positions[0], positions[1], positions[3]), (0.0, 0.5, 1.0));
        assert!(positions[2] > 0.5 && positions[2] < 0.501);
    }

    #[test]
    fn radial_gradients_size_their_shape() {
        let gradient = |circle: bool, extent: RadialExtent<Size>| Gradient {
            shape: GradientShape::Radial {
                circle,
                extent,
                center: (BgPosition::percent(50.0), BgPosition::percent(50.0)),
            },
            stops: vec![stop(RED, None), stop(BLUE, None)],
            repeating: false,
        };
        let radii = |gradient: &Gradient<Size>| match resolve(gradient, 200.0, 100.0, RED) {
            Some(Resolved::Gradient(fill)) => (fill.start, fill.end),
            _ => panic!("dégradé attendu"),
        };
        assert_eq!(
            radii(&gradient(true, RadialExtent::ClosestSide)),
            ((100.0, 50.0), (50.0, 50.0))
        );
        assert_eq!(
            radii(&gradient(false, RadialExtent::FarthestSide)),
            ((100.0, 50.0), (100.0, 50.0))
        );
        let (_, (rx, ry)) = radii(&gradient(false, RadialExtent::FarthestCorner));
        assert!((rx - 141.42).abs() < 0.01 && (ry - 70.71).abs() < 0.01);
        // Rayon nul : la couleur du dernier arrêt.
        let flat = gradient(true, RadialExtent::Explicit(Size::Px(0.0), None));
        assert!(matches!(
            resolve(&flat, 200.0, 100.0, RED),
            Some(Resolved::Solid(BLUE))
        ));
    }

    #[test]
    fn tiles_cover_the_visible_area() {
        assert_eq!(tiles(5.0, 10.0, 0.0, 30.0, BgRepeat::NoRepeat), (5.0, 1));
        assert_eq!(tiles(5.0, 10.0, 0.0, 30.0, BgRepeat::Repeat), (-5.0, 4));
        assert_eq!(tiles(0.0, 10.0, 0.0, 30.0, BgRepeat::Repeat), (0.0, 3));
    }
}
