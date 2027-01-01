//! Rounded corners: the radii of a box and the outlines drawn from them.

use brookite::{Color, Size};
use kurbo::{BezPath, Point};
use rutilium_layout::Rect;

use crate::{DisplayItem, DisplayList};

/// Distance of the control points of a cubic curve that stands for a
/// quarter of a circle, as a part of its radius.
const KAPPA: f64 = 0.552_284_749_8;

/// Longest radius kept: far more than any box needs, and far from the
/// greatest `f32`, so that the sum of two of them stays finite.
const LONGEST: f32 = 1.0e9;

/// Horizontal and vertical radius of each corner of a rectangle, in this
/// order: top left, top right, bottom right, bottom left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii(pub [[f32; 2]; 4]);

impl From<f32> for Radii {
    fn from(radius: f32) -> Self {
        Self([[radius; 2]; 4])
    }
}

impl Radii {
    /// Radii that `border-radius` gives to the border box `rect`: a
    /// percentage is relative to its width, then to its height.
    pub(crate) fn of(corners: &brookite::Corners, rect: Rect) -> Self {
        let px = |size: Size, base: f32| size.resolve(base).unwrap_or(0.0);
        Self(corners.map(|(x, y)| [px(x, rect.w), px(y, rect.h)])).fitted(rect)
    }

    /// Whether a corner is round.
    #[must_use]
    pub fn is_round(&self) -> bool {
        self.0.iter().any(|[x, y]| *x > 0.0 && *y > 0.0)
    }

    /// The same radii, reduced together until neighbours do not overlap on
    /// a side of `rect`. A value that is not a length counts as zero, and an
    /// endless one (`3.4e38px`, `calc(infinity * 1px)`) as a very long one.
    #[must_use]
    pub fn fitted(self, rect: Rect) -> Self {
        let mut corners = self.0.map(|[x, y]| {
            if x > 0.0 && y > 0.0 {
                [x.min(LONGEST), y.min(LONGEST)]
            } else {
                [0.0; 2]
            }
        });
        let [tl, tr, br, bl] = corners;
        let mut scale = 1.0_f32;
        for (side, sum) in [
            (rect.w, tl[0] + tr[0]),
            (rect.h, tr[1] + br[1]),
            (rect.w, br[0] + bl[0]),
            (rect.h, bl[1] + tl[1]),
        ] {
            if sum > side {
                scale = scale.min(side.max(0.0) / sum);
            }
        }
        for corner in &mut corners {
            *corner = corner.map(|radius| radius * scale);
        }
        Self(corners)
    }

    /// Radii of the edge found inside this one at the given distances of
    /// the top, right, bottom and left sides.
    #[must_use]
    pub fn inset(self, [top, right, bottom, left]: [f32; 4]) -> Self {
        let [tl, tr, br, bl] = self.0;
        let less = |[x, y]: [f32; 2], dx: f32, dy: f32| [(x - dx).max(0.0), (y - dy).max(0.0)];
        Self([
            less(tl, left, top),
            less(tr, right, top),
            less(br, right, bottom),
            less(bl, left, bottom),
        ])
    }

    /// Radii of the edge found `spread` outside this one, that of `rect`: a
    /// square corner stays square, and a corner sharper than the spread
    /// grows less, unless it rounds most of its sides (“outset-adjusted
    /// border radius” of the standard).
    pub(crate) fn outset(self, spread: f32, rect: Rect) -> Self {
        Self(self.0.map(|[x, y]| {
            if !(x > 0.0 && y > 0.0) {
                return [0.0; 2];
            }
            let coverage = 2.0 * (x / rect.w).min(y / rect.h);
            [x, y].map(|radius| {
                if radius >= spread || coverage >= 1.0 {
                    return (radius + spread).max(0.0);
                }
                let sharp = (1.0 - radius / spread).powi(3) * (1.0 - coverage.powi(3));
                radius + spread * (1.0 - sharp)
            })
        }))
    }
}

/// A corner of an outline: a quarter of an ellipse, run clockwise.
struct Arc {
    start: Point,
    controls: [Point; 2],
    end: Point,
}

impl Arc {
    /// Part of the arc between `from` and `to`, two fractions of it.
    fn part(&self, from: f64, to: f64) -> kurbo::CubicBez {
        use kurbo::ParamCurve as _;
        kurbo::CubicBez::new(self.start, self.controls[0], self.controls[1], self.end)
            .subsegment(from..to)
    }
}

/// The four corners of `rect`, clockwise from the top left one.
fn arcs(rect: Rect, radii: Radii) -> [Arc; 4] {
    let (x, y) = (f64::from(rect.x), f64::from(rect.y));
    let (right, bottom) = (x + f64::from(rect.w), y + f64::from(rect.h));
    // `sx`, `sy`: way to the inside of the rectangle from the corner.
    let arc = |cx: f64, cy: f64, [rx, ry]: [f32; 2], sx: f64, sy: f64| {
        let (rx, ry) = (f64::from(rx) * sx, f64::from(ry) * sy);
        let on_vertical = Point::new(cx, cy + ry);
        let on_horizontal = Point::new(cx + rx, cy);
        let near_vertical = Point::new(cx, cy + ry * (1.0 - KAPPA));
        let near_horizontal = Point::new(cx + rx * (1.0 - KAPPA), cy);
        // Clockwise, the top left and bottom right corners go from the
        // vertical side to the horizontal one.
        if sx * sy > 0.0 {
            Arc {
                start: on_vertical,
                controls: [near_vertical, near_horizontal],
                end: on_horizontal,
            }
        } else {
            Arc {
                start: on_horizontal,
                controls: [near_horizontal, near_vertical],
                end: on_vertical,
            }
        }
    };
    let [tl, tr, br, bl] = radii.0;
    [
        arc(x, y, tl, 1.0, 1.0),
        arc(right, y, tr, -1.0, 1.0),
        arc(right, bottom, br, -1.0, -1.0),
        arc(x, bottom, bl, 1.0, -1.0),
    ]
}

/// Outline of `rect` with its corners rounded, clockwise. Radii that do not
/// fit are reduced, so that any value is safe.
#[must_use]
pub fn outline(rect: Rect, radii: Radii) -> BezPath {
    let radii = radii.fitted(rect);
    let mut path = BezPath::new();
    for (i, (arc, [rx, ry])) in arcs(rect, radii).iter().zip(radii.0).enumerate() {
        if i == 0 {
            path.move_to(arc.start);
        } else {
            path.line_to(arc.start);
        }
        if rx > 0.0 && ry > 0.0 {
            path.curve_to(arc.controls[0], arc.controls[1], arc.end);
        }
    }
    path.close_path();
    path
}

/// Outline of the area between the edges of a border whose sides (top,
/// right, bottom, left) have the given widths. To be filled with the
/// even-odd rule or the non-zero one: the inner edge runs backwards.
#[must_use]
pub fn ring(rect: Rect, radii: Radii, widths: [f32; 4]) -> BezPath {
    let radii = radii.fitted(rect);
    let mut path = outline(rect, radii);
    let inner = inside(rect, widths);
    if inner.w > 0.0 && inner.h > 0.0 {
        path.extend(outline(inner, radii.inset(widths)).reverse_subpaths());
    }
    path
}

pub(crate) fn inside(rect: Rect, [top, right, bottom, left]: [f32; 4]) -> Rect {
    Rect {
        x: rect.x + left,
        y: rect.y + top,
        w: rect.w - left - right,
        h: rect.h - top - bottom,
    }
}

/// Part of a border that belongs to its side `side` (0 for the top, then
/// clockwise). In a corner, two sides share the border by their widths.
fn side_of_ring(rect: Rect, radii: Radii, widths: [f32; 4], side: usize) -> BezPath {
    let radii = radii.fitted(rect);
    let mut inner = inside(rect, widths);
    // Borders wider than the box: the inner edge is a line or a point.
    if inner.w < 0.0 {
        inner.x += inner.w * widths[3] / (widths[1] + widths[3]);
        inner.w = 0.0;
    }
    if inner.h < 0.0 {
        inner.y += inner.h * widths[0] / (widths[0] + widths[2]);
        inner.h = 0.0;
    }
    let outer_arcs = arcs(rect, radii);
    let inner_arcs = arcs(inner, radii.inset(widths).fitted(inner));
    let (previous, next) = ((side + 3) % 4, (side + 1) % 4);
    let share = |a: usize, b: usize| f64::from(widths[a] / (widths[a] + widths[b]));
    // Where the side starts on its first corner, and ends on the second.
    let (from, to) = (share(previous, side), share(side, next));
    let mut path = BezPath::new();
    let mut add = |curve: kurbo::CubicBez, first: bool| {
        if first {
            path.move_to(curve.p0);
        } else {
            path.line_to(curve.p0);
        }
        path.curve_to(curve.p1, curve.p2, curve.p3);
    };
    add(outer_arcs[side].part(from, 1.0), true);
    add(outer_arcs[next].part(0.0, to), false);
    add(inner_arcs[next].part(to, 0.0), false);
    add(inner_arcs[side].part(1.0, from), false);
    path.close_path();
    path
}

/// Paints borders whose sides differ, on a box with round corners.
pub(crate) fn paint_uneven_borders(
    list: &mut DisplayList,
    rect: Rect,
    radii: Radii,
    widths: [f32; 4],
    colors: [Color; 4],
) {
    let mut fill = |path: BezPath, color: Color| {
        if color.a > 0 {
            list.items.push(DisplayItem::Path {
                path,
                x: 0.0,
                y: 0.0,
                color,
                stroke: None,
            });
        }
    };
    let drawn: Vec<usize> = (0..4).filter(|side| widths[*side] > 0.0).collect();
    let Some(first) = drawn.first() else {
        return;
    };
    if drawn.iter().all(|side| colors[*side] == colors[*first]) {
        fill(ring(rect, radii, widths), colors[*first]);
        return;
    }
    for side in drawn {
        fill(side_of_ring(rect, radii, widths, side), colors[side]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape as _;

    const BOX: Rect = Rect {
        x: 10.0,
        y: 20.0,
        w: 100.0,
        h: 40.0,
    };

    fn holds(path: &BezPath, x: f64, y: f64) -> bool {
        path.winding(Point::new(x, y)) != 0
    }

    #[test]
    fn each_corner_has_its_own_radius() {
        let radii = Radii([[20.0; 2], [0.0; 2], [0.0; 2], [20.0; 2]]);
        let path = outline(BOX, radii);
        assert!(!holds(&path, 11.0, 21.0) && !holds(&path, 11.0, 59.0));
        assert!(holds(&path, 109.0, 21.0) && holds(&path, 109.0, 59.0));
        // Two quarters of a disc are missing from two squares.
        let missing = 2.0 * 400.0 * (1.0 - std::f64::consts::FRAC_PI_4);
        assert!((path.area() - (4000.0 - missing)).abs() < 1.0);
    }

    #[test]
    fn half_of_each_side_makes_an_ellipse() {
        let half = (Size::Percent(50.0), Size::Percent(50.0));
        let radii = Radii::of(&[half; 4], BOX);
        assert_eq!(radii.0, [[50.0, 20.0]; 4]);
        let area = std::f64::consts::PI * 50.0 * 20.0;
        assert!((outline(BOX, radii).area() - area).abs() < 2.0);
    }

    #[test]
    fn a_shadow_keeps_the_shape_of_its_box() {
        let spread = |radius: f32| Radii::from(radius).outset(10.0, BOX).0[0][1];
        assert_eq!((spread(0.0), spread(12.0), spread(20.0)), (0.0, 22.0, 30.0));
        // A slightly round corner stays slightly round.
        assert!(spread(1.0) > 1.0 && spread(1.0) < 5.0);
        assert_eq!(Radii::from(8.0).outset(-10.0, BOX), Radii::default());
    }

    #[test]
    fn radii_that_overlap_are_reduced_together() {
        // `3.40282e38px` is what tools write for a pill.
        for long in [999.0, 3.0e7, 3.402_82e38, f32::INFINITY] {
            let radii = Radii::from(long).fitted(BOX).0;
            assert!(
                radii.iter().flatten().all(|r| (r - 20.0).abs() < 0.001),
                "{radii:?}"
            );
        }
        let radii = Radii([[40.0; 2], [0.0; 2], [0.0; 2], [40.0; 2]]);
        assert_eq!(
            radii.fitted(BOX).0,
            [[20.0; 2], [0.0; 2], [0.0; 2], [20.0; 2]]
        );
    }

    #[test]
    fn values_that_are_not_lengths_give_finite_outlines() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, f32::MAX] {
            for path in [
                outline(BOX, bad.into()),
                ring(BOX, bad.into(), [1.0; 4]),
                side_of_ring(BOX, bad.into(), [90.0, 1.0, 90.0, 90.0], 0),
            ] {
                assert!(path.is_finite(), "{bad}");
            }
        }
    }

    #[test]
    fn a_border_open_on_one_side_follows_the_corners() {
        let radii = Radii([[20.0; 2], [0.0; 2], [0.0; 2], [20.0; 2]]);
        let path = ring(BOX, radii, [1.0, 0.0, 1.0, 1.0]);
        assert!(holds(&path, 10.5, 40.0) && holds(&path, 60.0, 20.5));
        assert!(!holds(&path, 11.0, 21.0) && !holds(&path, 60.0, 40.0));
        assert!(!holds(&path, 109.5, 40.0));
    }

    #[test]
    fn sides_of_different_colours_share_the_border() {
        let (radii, widths) = (Radii::from(12.0), [4.0, 0.0, 8.0, 4.0]);
        let sides: f64 = [0, 2, 3]
            .map(|side| side_of_ring(BOX, radii, widths, side).area())
            .iter()
            .sum();
        assert!((sides - ring(BOX, radii, widths).area()).abs() < 0.5);
        // A side without width leaves its corners to its neighbours.
        let top = side_of_ring(BOX, radii, widths, 0);
        assert!(holds(&top, 108.0, 26.0) && !holds(&top, 10.5, 40.0));
    }
}
