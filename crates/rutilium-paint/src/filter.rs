//! `filter` on a painted group.
//!
//! The renderer has no filters. Those that change colours are applied to each
//! item of the group: for opaque items the result is the same. Blurs are
//! drawn by other means: a rectangle becomes a blurred shadow, pictures,
//! gradients, borders and shapes that touch one another are blurred
//! beforehand, and a text is drawn several times around its place.
//!
//! LIMITS: the edge of a scrolled or hidden area is not blurred; `url()` has
//! no effect; the letters of a very long blurred page stay sharp beyond a few
//! thousand; the content of a frame drawn by another process is left as it
//! is.

use std::cell::RefCell;

use brookite::{Color, Filter, FilterKind};
use rutilium_layout::Rect;

use crate::background::GradientFill;
use crate::{DisplayItem, Image, Radii};

/// Most pixels a blurred picture is computed on.
const BLUR_PIXELS: f32 = 1.0e6;

/// Longest standard deviation.
const LONGEST: f32 = 1.0e4;

/// Most pictures kept with their filter, and most bytes they take.
const KEPT: usize = 64;
const KEPT_BYTES: usize = 64 << 20;

/// What the filters of one painting may still add to it. Shadows within
/// shadows double what is drawn each time, and a blurred text is drawn many
/// times: a page would fill the memory otherwise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    /// Copies of items, a text counting for each of its glyphs,
    /// a path for its length.
    copies: usize,
    /// Pixels of pictures made by filters.
    pixels: usize,
}

impl Default for Budget {
    fn default() -> Self {
        // The renderer draws nothing at all beyond some 150,000 letters.
        Self {
            copies: 60_000,
            pixels: 100_000_000,
        }
    }
}

/// Takes `wanted` from what is `left`, or nothing if there is not enough.
fn take(left: &mut usize, wanted: usize) -> bool {
    match left.checked_sub(wanted) {
        Some(rest) => {
            *left = rest;
            true
        }
        None => false,
    }
}

/// What a copy of `item` counts for.
fn weight(item: &DisplayItem) -> usize {
    match item {
        DisplayItem::Glyphs(run) => 1 + run.glyphs.len(),
        // A letter has about this many segments.
        DisplayItem::Path { path, .. } => 1 + path.elements().len() / 16,
        _ => 1,
    }
}

/// What a filter does to one item.
#[derive(Clone, Copy, Debug)]
enum Effect {
    /// Changes the colours.
    Colors(brookite::ColorMatrix),
    /// Paints everything in one colour, keeping the opacity.
    Tint(Color),
}

/// Opacity the filters give to the whole group.
pub(crate) fn opacity(filters: &[Filter<f32>]) -> f32 {
    filters
        .iter()
        .map(|filter| match filter {
            Filter::Amount(FilterKind::Opacity, amount) => *amount,
            _ => 1.0,
        })
        .product()
}

/// Applies `filters` to the items of a group, in order; `text` is the colour
/// of a `drop-shadow()` that gives none. A filter that `budget` does not
/// allow has no effect.
pub(crate) fn apply(
    filters: &[Filter<f32>],
    text: Color,
    items: &mut Vec<DisplayItem>,
    budget: &mut Budget,
) {
    for filter in filters {
        match *filter {
            Filter::Blur(deviation) if deviation > 0.0 => {
                let deviation = deviation.min(LONGEST);
                *items = blur_all(std::mem::take(items), deviation, budget);
            }
            Filter::DropShadow {
                dx,
                dy,
                blur,
                color,
            } => {
                let (tint, blur) = (color.unwrap_or(text), blur.min(LONGEST));
                if tint.a == 0
                    || !take(
                        &mut budget.copies,
                        2 + items.iter().map(weight).sum::<usize>(),
                    )
                {
                    continue;
                }
                let mut shadow = Vec::new();
                for item in items.iter() {
                    if matches!(
                        item,
                        DisplayItem::Frame { .. } | DisplayItem::Scrollbar { .. }
                    ) {
                        continue;
                    }
                    let mut item = item.clone();
                    change(&mut item, Effect::Tint(tint), budget);
                    shadow.push(item);
                }
                if blur > 0.0 {
                    shadow = blur_all(shadow, blur, budget);
                }
                let mut group = vec![DisplayItem::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, dx, dy],
                }];
                group.append(&mut shadow);
                group.push(DisplayItem::PopTransform);
                group.append(items);
                *items = group;
            }
            _ => {
                if let Some(matrix) = filter.color_matrix() {
                    for item in items.iter_mut() {
                        change(item, Effect::Colors(matrix), budget);
                    }
                }
            }
        }
    }
}

fn change(item: &mut DisplayItem, effect: Effect, budget: &mut Budget) {
    let recolor = |color: &mut Color| *color = colored(*color, effect);
    match item {
        DisplayItem::Rect { color, .. }
        | DisplayItem::StrokeRect { color, .. }
        | DisplayItem::Path { color, .. }
        | DisplayItem::Shadow { color, .. }
        | DisplayItem::InsetShadow { color, .. } => recolor(color),
        DisplayItem::Glyphs(run) => recolor(&mut run.color),
        DisplayItem::Gradient { fill, .. } => {
            // A colour that reaches its limit changes the slope between two
            // stops.
            if matches!(effect, Effect::Colors(_)) {
                fill.stops = with_steps(&fill.stops);
            }
            for (_, color) in &mut fill.stops {
                recolor(color);
            }
        }
        DisplayItem::Pattern { image, .. } | DisplayItem::Image { image, .. } => {
            let key = (image.data().data.id(), format!("{effect:?}"));
            let pixels = image.width() as usize * image.height() as usize;
            if take(&mut budget.pixels, pixels)
                && let Some(changed) = kept(key, || Some(recolored(image, effect)))
            {
                *image = changed;
            }
        }
        _ => {}
    }
}

fn colored(color: Color, effect: Effect) -> Color {
    match effect {
        Effect::Colors(matrix) => {
            let [r, g, b] = matrix.apply([color.r, color.g, color.b]);
            Color {
                r,
                g,
                b,
                a: color.a,
            }
        }
        Effect::Tint(tint) => Color {
            a: byte(f32::from(tint.a) * f32::from(color.a) / 255.0),
            ..tint
        },
    }
}

/// The same stops, with others between them.
fn with_steps(stops: &[(f32, Color)]) -> Vec<(f32, Color)> {
    const STEPS: u8 = 8;
    let mut out: Vec<(f32, Color)> = Vec::new();
    for &(at, color) in stops {
        if let Some(&(before, from)) = out.last()
            && from != color
            && stops.len() <= 32
        {
            for step in 1..STEPS {
                let share = f32::from(step) / f32::from(STEPS);
                out.push((before + (at - before) * share, between(from, color, share)));
            }
        }
        out.push((at, color));
    }
    out
}

fn between(from: Color, to: Color, share: f32) -> Color {
    let mix = |a: u8, b: u8| byte(f32::from(a) + (f32::from(b) - f32::from(a)) * share);
    Color {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}

/// Most shapes blurred as one.
const TOGETHER: usize = 64;

/// A shape whose colour is known at each point, with the clip it is under.
struct Flat {
    item: DisplayItem,
    clip: Option<(Rect, Radii)>,
    /// What shows of it.
    place: Rect,
}

/// Shapes that touch one another, and what is written over them.
#[derive(Default)]
struct Together {
    shapes: Vec<Flat>,
    whole: Option<Rect>,
    over: Vec<DisplayItem>,
}

/// The items that stand for `items` blurred. Shapes that touch one another
/// are blurred as one: what is behind them would show through the seams
/// otherwise.
fn blur_all(items: Vec<DisplayItem>, deviation: f32, budget: &mut Budget) -> Vec<DisplayItem> {
    // All the texts of a group look alike, as long as the budget allows it.
    let written: usize = items
        .iter()
        .filter(|item| matches!(item, DisplayItem::Glyphs(_) | DisplayItem::Path { .. }))
        .map(weight)
        .sum();
    let places = PLACES
        .into_iter()
        .find(|places| places.len() * places.len() * written <= budget.copies)
        .unwrap_or(PLACES[1]);
    let mut blur = Blur {
        deviation,
        places,
        budget,
    };
    let mut out = Vec::new();
    let mut run = Together::default();
    let mut items = items.into_iter().peekable();
    let mut waiting = Vec::new();
    while let Some(item) = items.next() {
        match item {
            DisplayItem::PushClip { rect, radius } => {
                // A clip that holds shapes only is one more edge to blur.
                while let Some(next) = items.next_if(|next| flat_place(next).is_some()) {
                    waiting.push(next);
                }
                if matches!(items.peek(), Some(DisplayItem::PopClip)) {
                    items.next();
                    for item in waiting.drain(..) {
                        run.add(item, Some((rect, radius)), &mut blur, &mut out);
                    }
                } else {
                    run.finish(&mut blur, &mut out);
                    out.push(DisplayItem::PushClip { rect, radius });
                    for item in waiting.drain(..) {
                        run.add(item, None, &mut blur, &mut out);
                    }
                }
            }
            item if flat_place(&item).is_some() => run.add(item, None, &mut blur, &mut out),
            DisplayItem::Glyphs(_) | DisplayItem::Path { .. } if run.whole.is_some() => {
                run.over.push(item);
            }
            item => {
                run.finish(&mut blur, &mut out);
                out.extend(blur.item(item));
            }
        }
    }
    run.finish(&mut blur, &mut out);
    out
}

impl Together {
    fn add(
        &mut self,
        item: DisplayItem,
        clip: Option<(Rect, Radii)>,
        blur: &mut Blur<'_>,
        out: &mut Vec<DisplayItem>,
    ) {
        let Some(place) = flat_place(&item) else {
            return;
        };
        let place = clip.map_or(Some(place), |(clip, _)| common(place, clip));
        let Some(place) = place else {
            return;
        };
        let near = |whole: Rect| common(grown(whole, (1.0, 1.0)), place).is_some();
        if self.shapes.len() >= TOGETHER
            || !self.whole.is_some_and(near)
            || self.over.iter().any(|item| is_in(item, place))
        {
            self.finish(blur, out);
        }
        self.whole = Some(self.whole.map_or(place, |whole| {
            let (x, y) = (whole.x.min(place.x), whole.y.min(place.y));
            Rect {
                x,
                y,
                w: (whole.x + whole.w).max(place.x + place.w) - x,
                h: (whole.y + whole.h).max(place.y + place.h) - y,
            }
        }));
        self.shapes.push(Flat { item, clip, place });
    }

    /// Adds to `out` what stands for the shapes and what is over them.
    fn finish(&mut self, blur: &mut Blur<'_>, out: &mut Vec<DisplayItem>) {
        let Self {
            shapes,
            whole,
            over,
        } = std::mem::take(self);
        let Some(whole) = whole else {
            return;
        };
        // The shadow of a box stops at its edge, which is now blurred.
        if let Some(DisplayItem::Shadow {
            hole, hole_radius, ..
        }) = out.last_mut()
            && common(*hole, whole) == Some(*hole)
            && hides(&shapes, *hole)
        {
            *hole = Rect::default();
            *hole_radius = Radii::default();
        }
        if let [
            Flat {
                clip: None, item, ..
            },
        ] = &shapes[..]
            && !matches!(item, DisplayItem::Pattern { .. })
        {
            out.extend(shapes.into_iter().flat_map(|flat| blur.item(flat.item)));
        } else {
            // Seen from their corner: the same shapes elsewhere in the page
            // give the same picture.
            let shapes: Vec<Flat> = shapes
                .into_iter()
                .map(|flat| flat.moved(-whole.x, -whole.y))
                .collect();
            let key: Vec<String> = shapes.iter().map(Flat::key).collect();
            out.extend(blur.shape(whole, &key, |x, y| color_at(&shapes, x, y)));
        }
        out.extend(over.into_iter().flat_map(|item| blur.item(item)));
    }
}

/// True if nothing shows through `shapes` in `area`, its corners aside.
fn hides(shapes: &[Flat], area: Rect) -> bool {
    [
        (0.5, 0.5),
        (0.5, 0.02),
        (0.5, 0.98),
        (0.02, 0.5),
        (0.98, 0.5),
    ]
    .iter()
    .all(|(across, down)| {
        color_at(shapes, area.x + area.w * across, area.y + area.h * down)
            .is_some_and(|color| color.a >= 254)
    })
}

/// What `shapes` draw at a point of the page, the last one on top.
fn color_at(shapes: &[Flat], x: f32, y: f32) -> Option<Color> {
    let mut seen = [0.0_f32; 4];
    for color in shapes.iter().rev().filter_map(|flat| flat.color(x, y)) {
        let share = (1.0 - seen[3]) * f32::from(color.a) / 255.0;
        seen[0] += f32::from(color.r) * share;
        seen[1] += f32::from(color.g) * share;
        seen[2] += f32::from(color.b) * share;
        seen[3] += share;
        if seen[3] >= 0.999 {
            break;
        }
    }
    let [r, g, b, a] = seen;
    (a > 0.0).then(|| Color {
        r: byte(r / a),
        g: byte(g / a),
        b: byte(b / a),
        a: byte(a * 255.0),
    })
}

/// The part common to two rectangles, if any.
fn common(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = (
        (a.x + a.w).min(b.x + b.w) - x,
        (a.y + a.h).min(b.y + b.h) - y,
    );
    (w > 0.0 && h > 0.0).then_some(Rect { x, y, w, h })
}

/// True if the text or the path `item` may have ink in `place`.
fn is_in(item: &DisplayItem, place: Rect) -> bool {
    match item {
        DisplayItem::Glyphs(run) => {
            let place = grown(place, (run.size, run.size));
            run.glyphs
                .iter()
                .any(|glyph| place.contains(glyph.x, glyph.y))
        }
        _ => true,
    }
}

/// The place of an item whose colour is known at each point.
fn flat_place(item: &DisplayItem) -> Option<Rect> {
    match item {
        DisplayItem::Rect { rect, .. }
        | DisplayItem::StrokeRect { rect, .. }
        | DisplayItem::Gradient { rect, .. }
        | DisplayItem::Pattern { rect, .. }
        | DisplayItem::Image { rect, .. } => {
            (rect.w > 0.0 && rect.h > 0.0 && rect.w.max(rect.h) < LONGEST).then_some(*rect)
        }
        _ => None,
    }
}

/// `value` to the nearest 64th of a pixel: what stands at two places of the
/// page then gives the same numbers from its corner.
fn rounded(value: f32) -> f32 {
    (value * 64.0).round() / 64.0
}

/// `rect` moved by (`dx`, `dy`).
fn moved(rect: Rect, dx: f32, dy: f32) -> Rect {
    Rect {
        x: rounded(rect.x + dx),
        y: rounded(rect.y + dy),
        w: rounded(rect.w),
        h: rounded(rect.h),
    }
}

/// `fill` moved by (`dx`, `dy`).
fn moved_gradient(fill: &GradientFill, dx: f32, dy: f32) -> GradientFill {
    let to = |(x, y): (f32, f32)| (rounded(x + dx), rounded(y + dy));
    GradientFill {
        start: to(fill.start),
        // The radii of a round gradient are not a place.
        end: if fill.radial { fill.end } else { to(fill.end) },
        ..fill.clone()
    }
}

impl Flat {
    /// The same shape, moved by (`dx`, `dy`).
    fn moved(mut self, dx: f32, dy: f32) -> Self {
        self.place = moved(self.place, dx, dy);
        if let Some((clip, _)) = &mut self.clip {
            *clip = moved(*clip, dx, dy);
        }
        match &mut self.item {
            DisplayItem::Rect { rect, .. }
            | DisplayItem::StrokeRect { rect, .. }
            | DisplayItem::Image { rect, .. } => *rect = moved(*rect, dx, dy),
            DisplayItem::Gradient { rect, fill, .. } => {
                *rect = moved(*rect, dx, dy);
                *fill = moved_gradient(fill, dx, dy);
            }
            DisplayItem::Pattern { rect, origin, .. } => {
                *rect = moved(*rect, dx, dy);
                *origin = (rounded(origin.0 + dx), rounded(origin.1 + dy));
            }
            _ => {}
        }
        self
    }

    /// Tells it from another shape.
    fn key(&self) -> String {
        let shape = match &self.item {
            DisplayItem::Image { rect, image } => format!("{} {rect:?}", image.data().data.id()),
            DisplayItem::Pattern {
                rect,
                radius,
                image,
                origin,
                size,
            } => format!(
                "{} {rect:?} {radius:?} {origin:?} {size:?}",
                image.data().data.id()
            ),
            other => format!("{other:?}"),
        };
        format!("{shape} {:?}", self.clip)
    }

    /// What it draws at the point (`x`, `y`) of the page.
    fn color(&self, x: f32, y: f32) -> Option<Color> {
        if !self.place.contains(x, y)
            || self
                .clip
                .is_some_and(|(clip, radius)| !inside(x - clip.x, y - clip.y, clip, radius))
        {
            return None;
        }
        let rect = flat_place(&self.item)?;
        let (dx, dy) = (x - rect.x, y - rect.y);
        match &self.item {
            DisplayItem::Rect { color, radius, .. } => {
                inside(dx, dy, rect, *radius).then_some(*color)
            }
            DisplayItem::StrokeRect {
                color,
                width,
                radius,
                ..
            } => stroked(dx, dy, rect, *width, *radius).then_some(*color),
            DisplayItem::Gradient { radius, fill, .. } => {
                inside(dx, dy, rect, *radius).then(|| gradient_color(fill, x, y))
            }
            DisplayItem::Image { image, .. } => pixel_at(image, dx / rect.w, dy / rect.h),
            DisplayItem::Pattern {
                radius,
                image,
                origin,
                size,
                ..
            } => {
                let along = |at: f32, tile: f32| (at / tile.max(1.0e-3)).rem_euclid(1.0);
                inside(dx, dy, rect, *radius)
                    .then(|| {
                        pixel_at(
                            image,
                            along(x - origin.0, size.0),
                            along(y - origin.1, size.1),
                        )
                    })
                    .flatten()
            }
            _ => None,
        }
    }
}

/// Pixel of `image` at a place given from 0 to 1 on each side.
fn pixel_at(image: &Image, across: f32, down: f32) -> Option<Color> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let along = |at: f32, side: usize| count((at * real(side)).floor()).min(side.saturating_sub(1));
    let at = (along(down, h) * w + along(across, w)) * 4;
    let [r, g, b, a] = *image.data().data.data().get(at..at + 4)?.first_chunk()?;
    Some(Color { r, g, b, a })
}

/// Whether the point (`x`, `y`), from the corner of `rect`, is in the border
/// of `width` drawn inside it.
fn stroked(x: f32, y: f32, rect: Rect, width: f32, radius: Radii) -> bool {
    let hole = Rect {
        w: rect.w - 2.0 * width,
        h: rect.h - 2.0 * width,
        ..rect
    };
    let (dx, dy) = (x - width, y - width);
    let hollow = dx > 0.0
        && dy > 0.0
        && dx < hole.w
        && dy < hole.h
        && inside(dx, dy, hole, radius.inset([width; 4]));
    !hollow && inside(x, y, rect, radius)
}

/// Offsets in standard deviations, and weights of a Gaussian.
type Places = &'static [(f32, f32)];

/// Places of the copies of a text across and down, the best first.
const PLACES: [Places; 2] = [
    &[
        (-1.6, 0.075),
        (-0.8, 0.235),
        (0.0, 0.38),
        (0.8, 0.235),
        (1.6, 0.075),
    ],
    &[(-1.2, 0.3), (0.0, 0.4), (1.2, 0.3)],
];

/// How the items of a group are blurred.
struct Blur<'a> {
    deviation: f32,
    /// Those of the copies of a text.
    places: Places,
    budget: &'a mut Budget,
}

impl Blur<'_> {
    /// The items that stand for `item` blurred.
    fn item(&mut self, mut item: DisplayItem) -> Vec<DisplayItem> {
        let deviation = self.deviation;
        // `box-shadow` counts twice the standard deviation.
        let added = 2.0 * deviation;
        match &mut item {
            DisplayItem::Rect {
                rect,
                color,
                radius,
            } => {
                return vec![DisplayItem::Shadow {
                    rect: *rect,
                    radius: *radius,
                    blur: added,
                    color: *color,
                    hole: Rect::default(),
                    hole_radius: Radii::default(),
                }];
            }
            DisplayItem::Shadow { blur, .. } | DisplayItem::InsetShadow { blur, .. } => {
                *blur = blur.hypot(added);
            }
            DisplayItem::Gradient { rect, radius, fill } => {
                let (rect, radius) = (*rect, *radius);
                let fill = moved_gradient(fill, -rect.x, -rect.y);
                return self.shape(rect, &(radius, &fill), |x, y| {
                    inside(x, y, rect, radius).then(|| gradient_color(&fill, x, y))
                });
            }
            DisplayItem::StrokeRect {
                rect,
                color,
                width,
                radius,
            } => {
                let (rect, radius, color, width) = (*rect, *radius, *color, *width);
                return self.shape(rect, &(radius, color, width), |x, y| {
                    stroked(x, y, rect, width, radius).then_some(color)
                });
            }
            DisplayItem::Glyphs(_) | DisplayItem::Path { .. } => {
                let copies = self.places.len().pow(2) * weight(&item);
                return if take(&mut self.budget.copies, copies) {
                    scattered(&item, deviation, self.places)
                } else {
                    vec![item]
                };
            }
            DisplayItem::Image { rect, image } => {
                if !(rect.w > 0.0 && rect.h > 0.0) {
                    return vec![item];
                }
                let place = *rect;
                let size = (place.w, place.h);
                let (grid, margin) = blur_grid(size, (image.width(), image.height()), deviation);
                let key = (image.data().data.id(), format!("blur {deviation} {size:?}"));
                if take(&mut self.budget.pixels, grid.0 * grid.1)
                    && let Some(blurred) = kept(key, || blurred_image(image, size, deviation))
                {
                    *image = blurred;
                    *rect = grown(place, margin);
                }
            }
            _ => {}
        }
        vec![item]
    }

    /// What `color` draws in `rect`, blurred; `key` tells it from another shape.
    /// Nothing if the budget does not allow it.
    fn shape(
        &mut self,
        rect: Rect,
        key: &impl std::fmt::Debug,
        color: impl Fn(f32, f32) -> Option<Color>,
    ) -> Vec<DisplayItem> {
        if !(rect.w > 0.0 && rect.h > 0.0) {
            return Vec::new();
        }
        let deviation = self.deviation;
        let size = (rect.w, rect.h);
        let (grid, margin) = blur_grid(size, (1024, 1024), deviation);
        if !take(&mut self.budget.pixels, grid.0 * grid.1) {
            return Vec::new();
        }
        // Several points in each pixel: a border may be thinner. A large picture
        // has small pixels.
        let points = if grid.0 * grid.1 > 1 << 17 { 2 } else { 4 };
        // No picture has the number zero.
        let key = (
            0,
            format!(
                "{} {} {deviation} {key:?}",
                rounded(rect.w),
                rounded(rect.h)
            ),
        );
        let image = kept(key, || {
            blurred(size, grid, deviation, |column, row| {
                let mut sum = [0.0_f32; 4];
                for point in 0..points * points {
                    let along = |index: usize, part: usize, side: usize, length: f32| {
                        (real(index) + (real(part) + 0.5) / real(points)) / real(side) * length
                    };
                    let x = along(column, point % points, grid.0, rect.w);
                    let y = along(row, point / points, grid.1, rect.h);
                    if let Some(Color { r, g, b, a }) = color(x, y) {
                        let alpha = f32::from(a) / 255.0;
                        sum[0] += f32::from(r) * alpha;
                        sum[1] += f32::from(g) * alpha;
                        sum[2] += f32::from(b) * alpha;
                        sum[3] += f32::from(a);
                    }
                }
                sum.map(|channel| channel / real(points * points))
            })
        });
        image
            .map(|image| DisplayItem::Image {
                rect: grown(rect, margin),
                image,
            })
            .into_iter()
            .collect()
    }
}

/// A text or a path drawn faintly at several places around its own.
fn scattered(item: &DisplayItem, deviation: f32, places: Places) -> Vec<DisplayItem> {
    // Nothing is left of letters smaller than the blur.
    if matches!(item, DisplayItem::Glyphs(run) if run.size < deviation) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &(column, across) in places {
        for &(row, down) in places {
            let (dx, dy) = (column * deviation, row * deviation);
            let mut copy = item.clone();
            let color = match &mut copy {
                DisplayItem::Glyphs(run) => {
                    for glyph in &mut run.glyphs {
                        glyph.x += dx;
                        glyph.y += dy;
                    }
                    &mut run.color
                }
                DisplayItem::Path { x, y, color, .. } => {
                    *x += dx;
                    *y += dy;
                    color
                }
                _ => continue,
            };
            color.a = byte(f32::from(color.a) * across * down);
            if color.a > 0 {
                out.push(copy);
            }
        }
    }
    out
}

fn grown(rect: Rect, margin: (f32, f32)) -> Rect {
    Rect {
        x: rect.x - margin.0,
        y: rect.y - margin.1,
        w: rect.w + 2.0 * margin.0,
        h: rect.h + 2.0 * margin.1,
    }
}

/// A filtered picture, kept from one painting to the next: its identity does
/// not change, and the renderer need not read it again.
fn kept(key: (u64, String), make: impl FnOnce() -> Option<Image>) -> Option<Image> {
    thread_local! {
        static CACHE: RefCell<Vec<((u64, String), Image)>> = const { RefCell::new(Vec::new()) };
    }
    let found = CACHE.with_borrow_mut(|cache| {
        let at = cache.iter().position(|(other, _)| *other == key)?;
        let entry = cache.remove(at);
        let image = entry.1.clone();
        cache.push(entry);
        Some(image)
    });
    if found.is_some() {
        return found;
    }
    let made = make()?;
    CACHE.with_borrow_mut(|cache| {
        cache.push((key, made.clone()));
        let bytes = |image: &Image| image.data().data.data().len();
        let mut total: usize = cache.iter().map(|(_, image)| bytes(image)).sum();
        while cache.len() > KEPT || (total > KEPT_BYTES && cache.len() > 1) {
            total -= bytes(&cache.remove(0).1);
        }
    });
    Some(made)
}

fn recolored(image: &Image, effect: Effect) -> Image {
    let mut pixels = image.data().data.data().to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let Color { r, g, b, a } = colored(Color { r, g, b, a }, effect);
        *pixel = [r, g, b, a];
    }
    Image::from_rgba(image.width(), image.height(), pixels)
        .map_or_else(|| image.clone(), |changed| changed.with_density(image.1))
}

/// Size in pixels of the picture a blur is computed on, without its margins,
/// and margins in CSS pixels, for a box of `size` showing `natural` pixels.
fn blur_grid(
    size: (f32, f32),
    natural: (u32, u32),
    deviation: f32,
) -> ((usize, usize), (f32, f32)) {
    // A blur hides what is smaller than it: about four pixels for each
    // deviation are enough.
    let scale = (4.0 / deviation).min(2.0);
    let side = |length: f32, pixels: u32| {
        #[expect(clippy::cast_precision_loss, reason = "sides of at most 16,384 pixels")]
        let pixels = pixels as f32;
        (length * scale).min(pixels.max(length.min(64.0))).max(1.0)
    };
    let (mut w, mut h) = (side(size.0, natural.0), side(size.1, natural.1));
    let excess = (w * h / BLUR_PIXELS).sqrt();
    if excess > 1.0 {
        w = (w / excess).max(1.0);
        h = (h / excess).max(1.0);
    }
    let grid = (count(w), count(h));
    let margin = |side: usize, length: f32| {
        let pixel = length / real(side);
        real(margin_pixels(deviation / pixel)) * pixel
    };
    (grid, (margin(grid.0, size.0), margin(grid.1, size.1)))
}

/// Pixels a blur of `deviation` pixels reaches.
fn margin_pixels(deviation: f32) -> usize {
    count((deviation * 3.0).ceil().clamp(1.0, 512.0))
}

fn blurred_image(image: &Image, size: (f32, f32), deviation: f32) -> Option<Image> {
    let source = image.data().data.data();
    let (from_w, from_h) = (image.width() as usize, image.height() as usize);
    let ((w, h), _) = blur_grid(size, (image.width(), image.height()), deviation);
    // Each pixel of the small picture is the mean of those it covers.
    let span = |index: usize, side: usize, from: usize| {
        let start = index * from / side;
        start..((index + 1) * from).div_ceil(side).clamp(start + 1, from)
    };
    blurred(size, (w, h), deviation, |column, row| {
        let mut sum = [0.0_f32; 4];
        let mut seen = 0.0;
        for y in span(row, h, from_h) {
            for x in span(column, w, from_w) {
                let at = (y * from_w + x) * 4;
                let Some([r, g, b, a]) = source.get(at..at + 4).and_then(|p| p.first_chunk())
                else {
                    continue;
                };
                let alpha = f32::from(*a) / 255.0;
                sum[0] += f32::from(*r) * alpha;
                sum[1] += f32::from(*g) * alpha;
                sum[2] += f32::from(*b) * alpha;
                sum[3] += f32::from(*a);
                seen += 1.0;
            }
        }
        sum.map(|channel| channel / seen)
    })
}

/// Whether the point (`x`, `y`), from the corner of `rect`, is not cut off by
/// a round corner.
fn inside(x: f32, y: f32, rect: Rect, Radii([tl, tr, br, bl]): Radii) -> bool {
    let (right, bottom) = (rect.w - x, rect.h - y);
    [
        (tl, x, y),
        (tr, right, y),
        (br, right, bottom),
        (bl, x, bottom),
    ]
    .into_iter()
    .all(|([rx, ry], dx, dy)| dx >= rx || dy >= ry || ((rx - dx) / rx).hypot((ry - dy) / ry) <= 1.0)
}

fn gradient_color(fill: &GradientFill, x: f32, y: f32) -> Color {
    let (dx, dy) = (x - fill.start.0, y - fill.start.1);
    let t = if fill.radial {
        (dx / fill.end.0.max(1.0e-3)).hypot(dy / fill.end.1.max(1.0e-3))
    } else {
        let (ex, ey) = (fill.end.0 - fill.start.0, fill.end.1 - fill.start.1);
        (dx * ex + dy * ey) / (ex * ex + ey * ey).max(1.0e-6)
    };
    let t = if fill.repeating { t.rem_euclid(1.0) } else { t };
    let mut previous: Option<(f32, Color)> = None;
    for &(at, color) in &fill.stops {
        if t < at {
            return previous.map_or(color, |(before, from)| {
                between(from, color, (t - before) / (at - before))
            });
        }
        previous = Some((at, color));
    }
    previous.map_or(Color::TRANSPARENT, |(_, color)| color)
}

/// Picture of `grid` pixels, with margins around it, blurred; `pixel` gives
/// the colours multiplied by the opacity, from 0 to 255.
fn blurred(
    size: (f32, f32),
    grid: (usize, usize),
    deviation: f32,
    pixel: impl Fn(usize, usize) -> [f32; 4],
) -> Option<Image> {
    let across = deviation / (size.0 / real(grid.0));
    let down = deviation / (size.1 / real(grid.1));
    let (left, top) = (margin_pixels(across), margin_pixels(down));
    let (w, h) = (grid.0 + 2 * left, grid.1 + 2 * top);
    let mut pixels = vec![[0.0_f32; 4]; w * h];
    for row in 0..grid.1 {
        for column in 0..grid.0 {
            pixels[(row + top) * w + column + left] = pixel(column, row);
        }
    }
    // Three means in a row are close to a Gaussian, as the specification
    // suggests.
    let mut line = Vec::new();
    for width in box_widths(across) {
        for row in 0..h {
            mean(&mut pixels, row * w, 1, w, width, &mut line);
        }
    }
    for width in box_widths(down) {
        for column in 0..w {
            mean(&mut pixels, column, w, h, width, &mut line);
        }
    }
    let bytes = pixels
        .iter()
        .flat_map(|[r, g, b, a]| {
            let whole = |channel: f32| byte(if *a > 0.0 { channel * 255.0 / a } else { 0.0 });
            [whole(*r), whole(*g), whole(*b), byte(*a)]
        })
        .collect();
    Image::from_rgba(u32::try_from(w).ok()?, u32::try_from(h).ok()?, bytes)
}

/// Odd widths of three means whose succession has the given deviation.
fn box_widths(deviation: f32) -> [usize; 3] {
    let ideal = (4.0 * deviation * deviation + 1.0).sqrt();
    let small = {
        let whole = count(ideal.floor().clamp(1.0, 1025.0));
        if whole.is_multiple_of(2) {
            whole - 1
        } else {
            whole
        }
    };
    let n = real(small);
    let wanted = 12.0 * deviation * deviation;
    let narrow = (wanted - 3.0 * n * n - 12.0 * n - 9.0) / (-4.0 * n - 4.0);
    std::array::from_fn(|index| {
        if real(index) < narrow.round() {
            small
        } else {
            small + 2
        }
    })
}

/// Replaces each pixel of a line by the mean of the `width` ones around it.
fn mean(
    pixels: &mut [[f32; 4]],
    start: usize,
    step: usize,
    length: usize,
    width: usize,
    line: &mut Vec<[f32; 4]>,
) {
    line.clear();
    line.extend((0..length).map(|i| pixels[start + i * step]));
    let half = width / 2;
    let share = 1.0 / real(width);
    let mut sum = [0.0_f32; 4];
    for pixel in line.iter().take(half) {
        for (total, channel) in sum.iter_mut().zip(pixel) {
            *total += channel;
        }
    }
    for at in 0..length {
        if let Some(entering) = line.get(at + half) {
            for (total, channel) in sum.iter_mut().zip(entering) {
                *total += channel;
            }
        }
        if at > half {
            for (total, channel) in sum.iter_mut().zip(&line[at - half - 1]) {
                *total -= channel;
            }
        }
        pixels[start + at * step] = sum.map(|total| (total * share).max(0.0));
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped between 0 and 255"
)]
fn byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive and small"
)]
fn count(value: f32) -> usize {
    value.round() as usize
}

#[expect(clippy::cast_precision_loss, reason = "numbers of pixels of a side")]
fn real(value: usize) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BezPath;

    const RED: Color = Color::rgb(255, 0, 0);

    fn square(color: Color) -> DisplayItem {
        DisplayItem::Rect {
            rect: Rect {
                x: 10.0,
                y: 10.0,
                w: 20.0,
                h: 20.0,
            },
            color,
            radius: Radii::default(),
        }
    }

    #[test]
    fn shapes_side_by_side_are_blurred_as_one() {
        let at = |x: f32| DisplayItem::Rect {
            rect: Rect {
                x,
                y: 0.0,
                w: 50.0,
                h: 100.0,
            },
            color: RED,
            radius: Radii::default(),
        };
        let mut items = vec![at(0.0), at(50.0), at(300.0)];
        apply(
            &[Filter::Blur(5.0)],
            RED,
            &mut items,
            &mut Budget::default(),
        );
        let [
            DisplayItem::Image { rect, image },
            DisplayItem::Shadow { .. },
        ] = &items[..]
        else {
            panic!("{items:?}");
        };
        // At the seam, nothing shows through.
        let (w, h) = (image.width() as usize, image.height() as usize);
        let pixels = image.data().data.data();
        assert_eq!((rect.x + rect.w / 2.0).round(), 50.0);
        assert!(pixels[(h / 2 * w + w / 2) * 4 + 3] >= 254);
        assert!(pixels[3] < 10);
    }

    #[test]
    fn the_same_shapes_elsewhere_share_their_picture() {
        let at = |x: f32, y: f32| DisplayItem::Gradient {
            rect: Rect {
                x,
                y,
                w: 50.0,
                h: 20.0,
            },
            radius: Radii::default(),
            fill: GradientFill {
                start: (x, y),
                end: (x + 50.0, y),
                radial: false,
                repeating: false,
                stops: vec![(0.0, RED), (1.0, Color::TRANSPARENT)],
            },
        };
        let mut items = vec![at(0.1, 0.0), at(300.7, 1234.3)];
        apply(
            &[Filter::Blur(3.0)],
            RED,
            &mut items,
            &mut Budget::default(),
        );
        let [
            DisplayItem::Image { image: first, .. },
            DisplayItem::Image { image: second, .. },
        ] = &items[..]
        else {
            panic!("{items:?}");
        };
        assert_eq!(first.data().data.id(), second.data().data.id());
    }

    #[test]
    fn a_clip_around_shapes_is_blurred_with_them() {
        let clip = Rect {
            x: 10.0,
            y: 10.0,
            w: 10.0,
            h: 20.0,
        };
        let mut items = vec![
            DisplayItem::PushClip {
                rect: clip,
                radius: Radii::default(),
            },
            square(RED),
            DisplayItem::PopClip,
        ];
        apply(
            &[Filter::Blur(2.0)],
            RED,
            &mut items,
            &mut Budget::default(),
        );
        let [DisplayItem::Image { rect, .. }] = &items[..] else {
            panic!("{items:?}");
        };
        assert!(rect.x < 10.0 && rect.x + rect.w > 20.0 && rect.w < 30.0);
    }

    #[test]
    fn a_shadow_is_painted_under_the_group() {
        let mut items = vec![square(RED)];
        let shadow = Filter::DropShadow {
            dx: 5.0,
            dy: 6.0,
            blur: 0.0,
            color: None,
        };
        apply(
            &[shadow],
            Color::rgb(1, 2, 3),
            &mut items,
            &mut Budget::default(),
        );
        let [
            DisplayItem::PushTransform { matrix },
            DisplayItem::Rect { color: under, .. },
            DisplayItem::PopTransform,
            DisplayItem::Rect { color: over, .. },
        ] = items.as_slice()
        else {
            panic!("{items:?}");
        };
        assert_eq!(*matrix, [1.0, 0.0, 0.0, 1.0, 5.0, 6.0]);
        assert_eq!((*under, *over), (Color::rgb(1, 2, 3), RED));
    }

    #[test]
    fn a_blurred_picture_spreads_and_keeps_its_color() {
        let pixels = [255, 0, 0, 255].repeat(20 * 20);
        let image = Image::from_rgba(20, 20, pixels).expect("image");
        let rect = Rect {
            x: 50.0,
            y: 50.0,
            w: 20.0,
            h: 20.0,
        };
        let draw = || {
            let mut items = vec![DisplayItem::Image {
                rect,
                image: image.clone(),
            }];
            apply(
                &[Filter::Blur(4.0)],
                Color::BLACK,
                &mut items,
                &mut Budget::default(),
            );
            match items.as_slice() {
                [DisplayItem::Image { rect, image }] => (*rect, image.clone()),
                other => panic!("{other:?}"),
            }
        };
        let (place, blurred) = draw();
        assert!(place.x < 42.0 && place.w > 36.0, "{place:?}");
        let data = blurred.data().data.data();
        let (w, h) = (blurred.width() as usize, blurred.height() as usize);
        let centre = (h / 2 * w + w / 2) * 4;
        assert_eq!(data[centre], 255);
        assert!(data[centre + 3] > 200, "{}", data[centre + 3]);
        assert!(data[3] < 5, "{}", data[3]);
        // The same picture the next time.
        assert_eq!(blurred.data().data.id(), draw().1.data().data.id());
    }

    #[test]
    fn hostile_sizes_are_drawn_within_bounds() {
        for deviation in [1.0e-3, 1.0, 1.0e9, f32::INFINITY] {
            for side in [1.0e-3, 1.0, 3.0e4, 1.0e9] {
                let rect = Rect {
                    x: 0.0,
                    y: 0.0,
                    w: side,
                    h: 1.0,
                };
                let mut items = vec![DisplayItem::StrokeRect {
                    rect,
                    color: RED,
                    width: 1.0,
                    radius: Radii::default(),
                }];
                apply(
                    &[Filter::Blur(deviation)],
                    RED,
                    &mut items,
                    &mut Budget::default(),
                );
                let [DisplayItem::Image { image, .. }] = items.as_slice() else {
                    panic!("{items:?}");
                };
                assert!(u64::from(image.width()) * u64::from(image.height()) < 8_000_000);
            }
        }
    }

    #[test]
    fn shadows_of_shadows_stay_within_the_budget() {
        let shadow = Filter::DropShadow {
            dx: 1.0,
            dy: 1.0,
            blur: 0.0,
            color: Some(RED),
        };
        let mut items = vec![square(RED)];
        let mut budget = Budget::default();
        apply(&vec![shadow; 40], RED, &mut items, &mut budget);
        assert!(items.len() > 1_000);
        assert!(items.len() <= Budget::default().copies + 1);
    }

    #[test]
    fn long_texts_are_blurred_within_the_budget() {
        let letter = DisplayItem::Path {
            path: BezPath::new(),
            x: 0.0,
            y: 0.0,
            color: Color::BLACK,
            stroke: None,
        };
        let drawn = |count: usize| {
            let mut items = vec![letter.clone(); count];
            let mut budget = Budget::default();
            apply(&[Filter::Blur(2.0)], RED, &mut items, &mut budget);
            items.len()
        };
        assert_eq!(drawn(4), 100);
        // Fewer copies of each, then none: the letters themselves stay.
        assert_eq!(drawn(5_000), 45_000);
        assert_eq!(drawn(50_000), 50_000 + Budget::default().copies / 9 * 8);
    }
}
