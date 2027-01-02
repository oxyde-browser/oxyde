//! `position: sticky`: what holds a box in the visible part of the zone that
//! scrolls it. The painting, the search for the box under a point and the
//! geometry read by scripts share it.
//!
//! LIMITS: a sticky box inside another one is held as if the outer one had
//! not moved; an item of a grid is held in the whole grid, not in its area;
//! an inline element does not stick.

use brookite::{ComputedStyle, Display, Overflow, Position, Size};
use rutilium_dom::NodeId;

use crate::{BoxFragment, Rect, ScrollOffsets, clips_content, padding_box, scrollable_extent};

/// [`Sticky::scroller`] of what never scrolls.
pub const STILL: u32 = u32::MAX - 1;

/// What scrolls a sticky box.
#[derive(Clone, Copy, Debug)]
enum Zone {
    Window,
    Element(NodeId),
    /// Nothing, in a fixed box.
    Still,
}

/// What holds the sticky boxes met at one place of the tree of boxes.
#[derive(Clone, Copy, Debug)]
pub struct Holder {
    zone: Zone,
    /// Visible part of that zone.
    port: Rect,
    /// Width and height of the window.
    window: Rect,
    /// Content box of their containing block.
    block: Rect,
    /// True inside a fixed box, or one that is the containing block of its
    /// fixed descendants: these then move with it.
    anchored: bool,
    /// True for the root element itself.
    root: bool,
    /// How the boxes around that keep their children in space turn them.
    depth: Option<brookite::Solid>,
}

impl Holder {
    /// That of the root element, in a window of `viewport`.
    #[must_use]
    pub fn window(viewport: (f32, f32)) -> Self {
        let port = Rect {
            x: 0.0,
            y: 0.0,
            w: viewport.0,
            h: viewport.1,
        };
        Self {
            zone: Zone::Window,
            port,
            window: port,
            block: port,
            anchored: false,
            root: true,
            depth: None,
        }
    }

    /// That of the children of `b`, a box held by `self`.
    #[must_use]
    pub fn inside(&self, b: &BoxFragment) -> Self {
        let mut inner = *self;
        if b.style.position == Position::Fixed {
            (inner.zone, inner.port) = (Zone::Still, self.window);
        }
        let style = &b.style;
        // A filter on the root element applies to the whole window.
        let holds = style.is_transformed() || style.holds_out_of_flow() && !self.root;
        inner.anchored |= style.position == Position::Fixed || holds;
        inner.root = false;
        inner.depth = style.keeps_depth().then(|| self.in_space(b));
        // The containing block of a part of a table is the table.
        if !matches!(style.display, Display::TableRow | Display::TableRowGroup) {
            inner.block = content_box(b);
        }
        if let Some(node) = b.node.filter(|_| scrolls(style)) {
            let whole = padding_box(b);
            let content = content_box(b);
            let (width, height) = scrollable_extent(b);
            inner.zone = Zone::Element(node);
            inner.port = content;
            // All that can be scrolled, and not only what is visible.
            inner.block = Rect {
                w: content.w + width - whole.w,
                h: content.h + height - whole.h,
                ..content
            };
        }
        inner
    }

    /// Transformation of `b` with the boxes around that it turns with.
    ///
    /// LIMIT: only the way the box faces is right, and not its place.
    fn in_space(&self, b: &BoxFragment) -> brookite::Solid {
        let own = b
            .style
            .transform_solid(b.border_box.w, b.border_box.h)
            .unwrap_or(brookite::Solid::IDENTITY);
        self.depth.map_or(own, |around| around.then_inner(own))
    }

    /// False if `b` only shows its front (`backface-visibility: hidden`), and
    /// turns its back.
    #[must_use]
    pub fn shows(&self, b: &BoxFragment) -> bool {
        !b.style.hides_back || !self.in_space(b).faces_away()
    }

    /// The same, for a box painted inside a fixed one.
    pub(crate) fn anchored(self) -> Self {
        Self {
            anchored: true,
            ..self
        }
    }

    /// True if `b` stays in place when the window scrolls.
    #[must_use]
    pub fn is_fixed(&self, b: &BoxFragment) -> bool {
        b.style.position == Position::Fixed && !self.anchored
    }

    /// How far `b` moves from its place for the scrolling `scroll`: nowhere if
    /// it is not sticky.
    #[must_use]
    pub fn shift(&self, b: &BoxFragment, scroll: ScrollOffsets<'_>) -> (f32, f32) {
        self.sticky(b).map_or((0.0, 0.0), |sticky| {
            sticky.offset(match self.zone {
                Zone::Window => scroll(None),
                Zone::Element(node) => scroll(Some(node)),
                Zone::Still => (0.0, 0.0),
            })
        })
    }

    /// What holds `b` itself. `None` if it is not sticky, or if none of its
    /// four offsets is set.
    #[must_use]
    pub fn sticky(&self, b: &BoxFragment) -> Option<Sticky> {
        if b.style.position != Position::Sticky {
            return None;
        }
        let port = self.port;
        let edges = &b.style.inset;
        let margin = |size: Size| size.resolve(self.block.w).unwrap_or(0.0);
        let margins = &b.style.margin;
        let (left, top) = (margin(margins.left), margin(margins.top));
        let sticky = Sticky {
            scroller: match self.zone {
                Zone::Window => u32::MAX,
                Zone::Element(node) => u32::try_from(node.index()).unwrap_or(STILL),
                Zone::Still => STILL,
            },
            rect: b.border_box,
            // The margins stay in the containing block too.
            limits: Rect {
                x: self.block.x + left,
                y: self.block.y + top,
                w: self.block.w - left - margin(margins.right),
                h: self.block.h - top - margin(margins.bottom),
            },
            port,
            top: edges.top.resolve(port.h),
            right: edges.right.resolve(port.w),
            bottom: edges.bottom.resolve(port.h),
            left: edges.left.resolve(port.w),
        };
        [sticky.top, sticky.right, sticky.bottom, sticky.left]
            .iter()
            .any(Option::is_some)
            .then_some(sticky)
    }
}

/// True if `overflow` makes a zone that scrolls, if only by script: `clip`
/// does not.
fn scrolls(style: &ComputedStyle) -> bool {
    let scrolls = |overflow| !matches!(overflow, Overflow::Visible | Overflow::Clip);
    clips_content(style) && (scrolls(style.overflow_x) || scrolls(style.overflow_y))
}

/// Boîte de contenu de `b` : bordures et marges internes en pixels retirées.
#[must_use]
pub fn content_box(b: &BoxFragment) -> Rect {
    let (r, style) = (b.border_box, &b.style);
    let bw = style.border_widths();
    let pad = |s: Size| match s {
        Size::Px(v) => v,
        _ => 0.0,
    };
    let (left, top) = (
        bw.left + pad(style.padding.left),
        bw.top + pad(style.padding.top),
    );
    Rect {
        x: r.x + left,
        y: r.y + top,
        w: (r.w - left - bw.right - pad(style.padding.right)).max(0.0),
        h: (r.h - top - bw.bottom - pad(style.padding.bottom)).max(0.0),
    }
}

/// Boîte collante (`position: sticky`) : de quoi calculer, à la composition,
/// le décalage qui la retient dans la partie visible de sa zone défilante.
/// Les rectangles sont en coordonnées de la page, défilement nul.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sticky {
    /// Zone défilante dont le défilement compte (`u32::MAX` pour la fenêtre).
    pub scroller: u32,
    /// Boîte de bordure de l'élément, à sa place dans le flux.
    pub rect: Rect,
    /// Boîte de contenu du bloc conteneur : l'élément n'en sort pas.
    pub limits: Rect,
    /// Partie visible de la zone défilante.
    pub port: Rect,
    /// Distance à tenir du bord haut de la partie visible (`top`) ; `None`
    /// pour `auto`.
    pub top: Option<f32>,
    /// De même pour `right`.
    pub right: Option<f32>,
    /// De même pour `bottom`.
    pub bottom: Option<f32>,
    /// De même pour `left`.
    pub left: Option<f32>,
}

impl Sticky {
    /// Décalage de la boîte quand sa zone défilante a défilé de `scroll`.
    #[must_use]
    pub fn offset(&self, scroll: (f32, f32)) -> (f32, f32) {
        /// Sur un axe : `start` et `end` sont les distances à tenir, `pos` et
        /// `len` la boîte, `limit` le bloc conteneur, `port` la partie
        /// visible une fois défilée. Le bord de départ l'emporte.
        fn axis(
            start: Option<f32>,
            end: Option<f32>,
            (pos, len): (f32, f32),
            limit: (f32, f32),
            port: (f32, f32),
        ) -> f32 {
            let mut offset = 0.0;
            if let Some(end) = end {
                let over = (pos + len) - (port.0 + port.1 - end);
                if over > 0.0 {
                    offset = -over.min((pos - limit.0).max(0.0));
                }
            }
            if let Some(start) = start {
                let under = (port.0 + start) - (pos + offset);
                if under > 0.0 {
                    let room = (limit.0 + limit.1) - (pos + offset + len);
                    offset += under.min(room.max(0.0));
                }
            }
            offset
        }
        (
            axis(
                self.left,
                self.right,
                (self.rect.x, self.rect.w),
                (self.limits.x, self.limits.w),
                (self.port.x + scroll.0, self.port.w),
            ),
            axis(
                self.top,
                self.bottom,
                (self.rect.y, self.rect.h),
                (self.limits.y, self.limits.h),
                (self.port.y + scroll.1, self.port.h),
            ),
        )
    }
}
