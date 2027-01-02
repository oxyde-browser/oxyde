//! What of a page is worth drawing: nothing that the window does not show,
//! and never more than the graphics card takes.
//!
//! A display list holds the whole page, whatever its length, and Vello
//! works in buffers of a fixed size, for what is seen or not. Without a
//! choice made here, half a megabyte of text left the whole window black,
//! and a megabyte stopped the browser.
//!
//! KNOWN LIMITS: once a list has used the room there is, the items that
//! follow, which are those on top, are not drawn.

use std::collections::HashMap;

use rutilium_paint::{GlyphPos, GlyphRun};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use vello::Glyph;
use vello::kurbo::{Affine, Rect, Vec2};

/// Most path elements drawn for one list. Vello cuts them into lines, two
/// million at most; text of 16 pixels makes one line and a half of each.
const MAX_ELEMENTS: usize = 1_100_000;

/// Most tiles that the items of one list cover, each counted as many times
/// as it is covered: Vello has room for 2²¹.
const MAX_TILES: usize = 1_900_000;

/// Side of a tile, in device pixels.
const TILE: f64 = 16.0;

/// Size of the glyphs, in device pixels, past which their curves make more
/// lines.
const PLAIN_SIZE: f64 = 24.0;

/// Elements counted for a shape made of a rectangle, with its colour and its
/// transform.
pub(crate) const SHAPE: usize = 24;

/// Elements counted for a glyph without an outline: a colour glyph has
/// layers, or an image.
const COLOUR_GLYPH: usize = 256;

/// Device pixels kept around the visible area: a shape that only covers a
/// part of a pixel shows too.
const MARGIN: f64 = 2.0;

/// What is known of a font.
struct Font {
    /// Room that a glyph takes around its origin, for a size of 1, `y` down.
    room: Rect,
    /// Elements in the outline of each glyph.
    glyphs: HashMap<u32, usize>,
}

/// The visible area while a list is drawn.
pub(crate) struct Culling {
    /// Device area that the open layers leave.
    clip: Rect,
    /// The same in the coordinates of the current items.
    local: Rect,
    transform: Affine,
    /// Area around each open layer, and whether the layer is in the scene.
    layers: Vec<(Rect, bool)>,
    /// Elements that can still be drawn.
    left: usize,
    /// Tiles that can still be covered.
    tiles: usize,
    fonts: HashMap<(u64, u32), Font>,
}

impl Culling {
    /// Nothing is drawn outside `window`, in device pixels.
    pub(crate) fn new(window: Rect, transform: Affine) -> Self {
        let mut culling = Self {
            clip: window,
            local: window,
            transform,
            layers: Vec::new(),
            left: MAX_ELEMENTS,
            tiles: MAX_TILES,
            fonts: HashMap::new(),
        };
        culling.locate();
        culling
    }

    /// Finds the visible area in the coordinates of the items.
    fn locate(&mut self) {
        let size = self.transform.determinant();
        // A transform that flattens everything cannot be undone: nothing is
        // known to be out of sight.
        self.local = if size.is_finite() && size.abs() > 1e-9 {
            let area = self.clip.inflate(MARGIN, MARGIN);
            self.transform.inverse().transform_rect_bbox(area)
        } else {
            Rect::new(
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::INFINITY,
            )
        };
    }

    /// The items that follow are placed by `transform`.
    pub(crate) fn place(&mut self, transform: Affine) {
        self.transform = transform;
        self.locate();
    }

    fn hidden(&self) -> bool {
        self.clip.is_zero_area()
    }

    /// True if what stands in `area` is to be drawn. It counts as `elements`.
    pub(crate) fn shows(&mut self, area: Rect, elements: usize) -> bool {
        !self.hidden() && meets(self.local, area) && self.spend(area, elements)
    }

    /// Takes the room for an item that fills `area`, if there is enough left.
    fn spend(&mut self, area: Rect, elements: usize) -> bool {
        let area = self
            .transform
            .transform_rect_bbox(area)
            .intersect(self.clip);
        let side = |from: f64, to: f64| (to / TILE).floor() - (from / TILE).floor() + 1.0;
        // The clip bounds it; what is not a number counts for nothing.
        let tiles = (side(area.x0, area.x1) * side(area.y0, area.y1)) as usize;
        let left = self.left.checked_sub(elements);
        let Some((left, tiles)) = left.zip(self.tiles.checked_sub(tiles)) else {
            return false;
        };
        (self.left, self.tiles) = (left, tiles);
        true
    }

    /// Opens a layer that only shows `area`. False if it is not worth being
    /// in the scene: nothing of it would be seen.
    pub(crate) fn open(&mut self, area: Rect) -> bool {
        let around = self.clip;
        self.clip = around.intersect(self.transform.transform_rect_bbox(area));
        let drawn = !self.hidden() && self.spend(area, SHAPE);
        if !drawn {
            self.clip = Rect::ZERO;
        }
        self.layers.push((around, drawn));
        self.locate();
        drawn
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.layers.is_empty()
    }

    /// Closes the last layer. True if it is in the scene. A list that is
    /// not well formed closes none that it has not opened.
    pub(crate) fn close(&mut self) -> bool {
        let Some((around, drawn)) = self.layers.pop() else {
            return false;
        };
        self.clip = around;
        self.locate();
        drawn
    }

    /// The glyphs of `run` to draw.
    pub(crate) fn glyphs(&mut self, run: &GlyphRun) -> Vec<Glyph> {
        if self.hidden() {
            return Vec::new();
        }
        let size = f64::from(run.size);
        let font = self
            .fonts
            .entry((run.font.data.id(), run.font.index))
            .or_insert_with(|| Font {
                room: font(run).map_or(EM, |font| room(&font)),
                glyphs: HashMap::new(),
            });
        let room = Rect::new(
            font.room.x0 * size,
            font.room.y0 * size,
            font.room.x1 * size,
            font.room.y1 * size,
        );
        let local = self.local;
        let seen = |glyph: &&GlyphPos| {
            meets(
                local,
                room + Vec2::new(f64::from(glyph.x), f64::from(glyph.y)),
            )
        };
        let scale = self.transform.determinant().abs().sqrt();
        let pixels = size * scale;
        let curves = if pixels > PLAIN_SIZE {
            (pixels / PLAIN_SIZE).sqrt()
        } else {
            1.0
        };
        let mut source = None;
        let mut line: Option<Rect> = None;
        let mut found = Vec::new();
        for glyph in run.glyphs.iter().filter(seen) {
            let elements = *font.glyphs.entry(glyph.id).or_insert_with(|| {
                let source = source.get_or_insert_with(|| self::font(run));
                source
                    .as_ref()
                    .map_or(COLOUR_GLYPH, |font| elements(font, glyph.id))
            });
            let elements = (elements as f64 * curves) as usize;
            let Some(left) = self.left.checked_sub(elements) else {
                break;
            };
            self.left = left;
            let place = Vec2::new(f64::from(glyph.x), f64::from(glyph.y));
            let ink = Rect::new(0.0, -size, size, 0.0) + place;
            line = Some(line.map_or(ink, |line| line.union(ink)));
            found.push(Glyph {
                id: glyph.id,
                x: glyph.x,
                y: glyph.y,
            });
        }
        match line {
            Some(line) if self.spend(line, 0) => found,
            _ => Vec::new(),
        }
    }
}

/// True unless `area` is known to be outside `visible`: a coordinate that is
/// not a number tells nothing.
fn meets(visible: Rect, area: Rect) -> bool {
    !(area.x1 < visible.x0 || area.x0 > visible.x1 || area.y1 < visible.y0 || area.y0 > visible.y1)
}

fn font(run: &GlyphRun) -> Option<FontRef<'_>> {
    FontRef::from_index(run.font.data.as_ref(), run.font.index).ok()
}

/// What a glyph takes at least, with one em around it: a slant, a variation
/// or a colour glyph goes beyond what the font says.
const EM: Rect = Rect::new(-1.0, -2.0, 2.0, 1.0);

fn room(font: &FontRef<'_>) -> Rect {
    let bounds = font.metrics(Size::new(1.0), LocationRef::default()).bounds;
    match bounds {
        Some(b) => EM.union(
            Rect::new(
                f64::from(b.x_min),
                -f64::from(b.y_max),
                f64::from(b.x_max),
                -f64::from(b.y_min),
            )
            .inflate(1.0, 1.0),
        ),
        None => EM,
    }
}

/// Number of elements in the outline of a glyph.
fn elements(font: &FontRef<'_>, glyph: u32) -> usize {
    struct Count(usize);
    impl OutlinePen for Count {
        fn move_to(&mut self, _: f32, _: f32) {
            self.0 += 1;
        }
        fn line_to(&mut self, _: f32, _: f32) {
            self.0 += 1;
        }
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
            self.0 += 1;
        }
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
            self.0 += 1;
        }
        fn close(&mut self) {
            self.0 += 1;
        }
    }
    let Some(outline) = font.outline_glyphs().get(GlyphId::new(glyph)) else {
        return COLOUR_GLYPH;
    };
    // What a glyph costs besides its outline.
    let mut count = Count(2);
    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    // A broken outline draws nothing.
    let _ = outline.draw(settings, &mut count);
    count.0
}
