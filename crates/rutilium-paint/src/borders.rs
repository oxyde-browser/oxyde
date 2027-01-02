//! Borders whose sides are not one plain frame: other colours or widths, and
//! the styles of CSS Backgrounds and Borders 3 that are not `solid`.
//!
//! What the specification leaves open (length of the dashes, shades of the
//! carved borders) follows what browsers do.

use brookite::{BorderStyle, Color};
use kurbo::{BezPath, Cap, Circle, PathEl, Point, Shape as _, Stroke, StrokeOpts};
use rutilium_layout::Rect;

use crate::corners::{Radii, center_line, inside, ring, side_of_ring};
use crate::{DisplayItem, DisplayList};

/// Dashes of one side, beyond which it is painted solid.
const MAX_DASHES: f64 = 4096.0;

/// Colour of a carved border without any.
pub(crate) const LIGHT_GRAY: Color = Color {
    r: 238,
    g: 238,
    b: 238,
    a: 255,
};

/// The four sides of a border, clockwise from the top.
#[derive(Clone, Copy)]
pub(crate) struct Border {
    pub widths: [f32; 4],
    pub colors: [Color; 4],
    pub styles: [BorderStyle; 4],
}

impl Border {
    /// Replaces by `solid` the styles that look the same at their width.
    fn simplified(mut self) -> Self {
        for side in 0..4 {
            let width = self.widths[side];
            let (style, color) = (&mut self.styles[side], &mut self.colors[side]);
            match *style {
                BorderStyle::Double if width < 3.0 => *style = BorderStyle::Solid,
                BorderStyle::Groove | BorderStyle::Ridge if width < 2.0 => {
                    *style = BorderStyle::Solid;
                }
                BorderStyle::Inset | BorderStyle::Outset => {
                    *color = shade(*color, side, *style == BorderStyle::Inset);
                    *style = BorderStyle::Solid;
                }
                _ => {}
            }
        }
        self
    }

    /// Sides that show; a transparent one still has its part of the corners.
    fn drawn(&self) -> impl Iterator<Item = usize> + '_ {
        (0..4).filter(|side| self.widths[*side] > 0.0)
    }

    /// True if the sides `a` and `b` look the same.
    fn alike(&self, a: usize, b: usize) -> bool {
        self.colors[a] == self.colors[b] && self.styles[a] == self.styles[b]
    }

    /// Parts of the width of a side, from the outside: where each starts and
    /// ends, and whether it is the shaded part of a border that seems carved.
    fn bands(style: BorderStyle, width: f32) -> Vec<(f32, f32, Option<bool>)> {
        match style {
            BorderStyle::Double => {
                let line = (width / 3.0).round();
                vec![(0.0, line, None), (width - line, width, None)]
            }
            BorderStyle::Groove | BorderStyle::Ridge => {
                let half = (width / 2.0).ceil();
                let sunk = style == BorderStyle::Groove;
                vec![(0.0, half, Some(sunk)), (half, width, Some(!sunk))]
            }
            _ => vec![(0.0, width, None)],
        }
    }
}

/// Colour of a side that is in the shade or in the light; `sunk` if what the
/// border surrounds seems to be under the page.
fn shade(color: Color, side: usize, sunk: bool) -> Color {
    let channels = [color.r, color.g, color.b].map(|c| f32::from(c) / 255.0);
    let top = channels.into_iter().fold(0.0, f32::max);
    let scaled = |channels: [f32; 3], to: f32| {
        let top = channels.into_iter().fold(0.0, f32::max);
        channels.map(|c| if top > 0.0 { c * to / top } else { to })
    };
    let linear = channels.map(|c| c.powf(2.2));
    let luminance = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
    // Nothing is darker than black: a dark colour is made lighter first.
    let (dark, base) = if luminance < 0.014 {
        let lifted = scaled(channels, top + 0.33);
        (lifted, lifted)
    } else {
        (scaled(channels, (top - 0.33).max(0.0)), channels)
    };
    let top = base.into_iter().fold(0.0, f32::max);
    let [r, g, b] = if (side == 0 || side == 3) == sunk {
        dark
    } else if color == LIGHT_GRAY {
        base
    } else {
        scaled(base, (top + 0.33).min(1.0))
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 255"
    )]
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0) as u8;
    Color {
        r: byte(r),
        g: byte(g),
        b: byte(b),
        a: color.a,
    }
}

/// Paints the border of the box `rect`.
pub(crate) fn paint(list: &mut DisplayList, rect: Rect, radius: Radii, border: Border) {
    let border = border.simplified();
    let Some(first) = border.drawn().next() else {
        return;
    };
    if border.drawn().all(|side| border.colors[side].a == 0) {
        return;
    }
    let width = border.widths[first];
    let whole = border.drawn().count() == 4;
    let same = border.drawn().all(|side| border.alike(side, first));
    let even = border
        .widths
        .iter()
        .all(|w| (w - width).abs() < f32::EPSILON);
    match border.styles[first] {
        BorderStyle::Solid if same && whole && even => {
            list.items.push(DisplayItem::StrokeRect {
                rect,
                color: border.colors[first],
                width,
                radius,
            });
            return;
        }
        style @ (BorderStyle::Dashed | BorderStyle::Dotted)
            if same && whole && even && radius.is_round() =>
        {
            let line = center_line(rect, radius, border.widths, None);
            let path = dashed(line, f64::from(width), style, true);
            fill(list, path, border.colors[first]);
            return;
        }
        _ => {}
    }
    // Sides that touch and differ share the corner along a slanted line.
    let slanted = border
        .drawn()
        .any(|side| border.widths[(side + 1) % 4] > 0.0 && !border.alike(side, (side + 1) % 4));
    let translucent = border.drawn().any(|side| border.colors[side].a < 255);
    let crossed = border
        .drawn()
        .any(|side| border.widths[(side + 1) % 4] > 0.0);
    // The sides that are only rectangles.
    let plain = !slanted && !radius.is_round() && !(translucent && crossed);
    if plain {
        for side in border.drawn() {
            if border.styles[side] == BorderStyle::Solid {
                list.rect(strip(rect, border.widths, side), border.colors[side], 0.0);
            }
        }
    }
    let mut left: Vec<usize> = border
        .drawn()
        .filter(|side| border.colors[*side].a > 0)
        .filter(|side| !plain || border.styles[*side] != BorderStyle::Solid)
        .collect();
    while let Some(side) = left.first() {
        let style = border.styles[*side];
        let (sides, others) = left.into_iter().partition(|s| border.styles[*s] == style);
        left = others;
        if matches!(style, BorderStyle::Dashed | BorderStyle::Dotted) {
            paint_dashes(list, rect, radius, border, sides);
        } else {
            paint_bands(list, rect, radius, border, sides);
        }
    }
}

/// Paints the dashes of `sides`, whose style is the same.
fn paint_dashes(
    list: &mut DisplayList,
    rect: Rect,
    radius: Radii,
    border: Border,
    sides: Vec<usize>,
) {
    for (color, sides) in by_color(sides, |side| border.colors[side]) {
        // One shape for all the sides: a translucent colour does not add up
        // where they meet.
        // LIMIT: the dashes of two sides that differ cross in the corner.
        let mut path = BezPath::new();
        for side in sides {
            let line = if radius.is_round() {
                center_line(rect, radius, border.widths, Some(side))
            } else {
                middle_of(strip(rect, border.widths, side), side)
            };
            let width = f64::from(border.widths[side]);
            path.extend(dashed(line, width, border.styles[side], false));
        }
        fill(list, path, color);
    }
}

/// Paints `sides`, whose style is the same and without dashes.
fn paint_bands(
    list: &mut DisplayList,
    rect: Rect,
    radius: Radii,
    border: Border,
    sides: Vec<usize>,
) {
    let style = border.styles[sides[0]];
    let whole = sides.len() == border.drawn().count();
    let extended = !radius.is_round() && sides.iter().all(|side| border.colors[*side].a == 255);
    let bands = border.widths.map(|width| Border::bands(style, width));
    for i in 0..bands[0].len() {
        let before = [0, 1, 2, 3].map(|side: usize| bands[side][i].0);
        let widths = [0, 1, 2, 3].map(|side: usize| bands[side][i].1 - bands[side][i].0);
        let (outer, radii) = (inside(rect, before), radius.fitted(rect).inset(before));
        let mut groups = by_color(sides.clone(), |side| {
            let color = border.colors[side];
            bands[side][i]
                .2
                .map_or(color, |sunk| shade(color, side, sunk))
        });
        if extended {
            // Each colour goes on under the next ones, or what is behind the
            // border would show along the slanted lines of the corners.
            for at in (1..groups.len()).rev() {
                let after = groups[at].1.clone();
                groups[at - 1].1.extend(after);
            }
        }
        for (color, sides) in groups {
            if whole && sides.len() == border.drawn().count() {
                fill(list, ring(outer, radii, widths), color);
                continue;
            }
            let mut path = BezPath::new();
            for side in sides {
                path.extend(side_of_ring(outer, radii, widths, side));
            }
            fill(list, path, color);
        }
    }
}

/// Groups `sides` by their colour.
fn by_color(sides: Vec<usize>, color: impl Fn(usize) -> Color) -> Vec<(Color, Vec<usize>)> {
    let mut groups: Vec<(Color, Vec<usize>)> = Vec::new();
    for side in sides {
        let color = color(side);
        match groups.iter_mut().find(|(other, _)| *other == color) {
            Some((_, sides)) => sides.push(side),
            None => groups.push((color, vec![side])),
        }
    }
    groups
}

fn fill(list: &mut DisplayList, path: BezPath, color: Color) {
    if color.a > 0 && !path.elements().is_empty() {
        list.items.push(DisplayItem::Path {
            path,
            x: 0.0,
            y: 0.0,
            color,
            stroke: None,
        });
    }
}

/// Rectangle of the side `side`, corners included.
fn strip(r: Rect, widths: [f32; 4], side: usize) -> Rect {
    let w = widths[side];
    match side {
        0 => Rect { h: w, ..r },
        1 => Rect {
            x: r.x + r.w - w,
            w,
            ..r
        },
        2 => Rect {
            y: r.y + r.h - w,
            h: w,
            ..r
        },
        _ => Rect { w, ..r },
    }
}

/// Line in the middle of a side that is the rectangle `strip`.
fn middle_of(strip: Rect, side: usize) -> BezPath {
    let (x, y) = (f64::from(strip.x), f64::from(strip.y));
    let (w, h) = (f64::from(strip.w), f64::from(strip.h));
    let mut path = BezPath::new();
    if side.is_multiple_of(2) {
        path.move_to((x, y + h / 2.0));
        path.line_to((x + w, y + h / 2.0));
    } else {
        path.move_to((x + w / 2.0, y));
        path.line_to((x + w / 2.0, y + h));
    }
    path
}

/// Length of the dashes along a line of `length`, and of the gaps: these are
/// stretched for the line to end with a dash, or to close on a gap.
fn rhythm(length: f64, width: f64, style: BorderStyle, closed: bool) -> (f64, f64) {
    let (dash, gap) = match style {
        BorderStyle::Dotted => (width, width),
        _ if width >= 3.0 => (width * 2.0, width),
        _ => (width * 3.0, width * 2.0),
    };
    let open = if closed { 0.0 } else { 1.0 };
    let few = ((length + gap * open) / (dash + gap)).floor().max(1.0);
    let gap_for = |dashes: f64| (length - dashes * dash) / (dashes - open);
    let (wide, narrow) = (gap_for(few), gap_for(few + 1.0));
    let best = if narrow <= 0.0 || (wide - gap).abs() < (narrow - gap).abs() {
        wide
    } else {
        narrow
    };
    (
        dash,
        if best.is_finite() {
            best.max(0.0)
        } else {
            length
        },
    )
}

/// Shape of the dashes or of the dots along `line`.
fn dashed(line: BezPath, width: f64, style: BorderStyle, closed: bool) -> BezPath {
    let length = line.perimeter(0.1);
    let (dash, gap) = rhythm(length, width, style, closed);
    let butt = Stroke::new(width).with_caps(Cap::Butt);
    let solid = || kurbo::stroke(line.clone(), &butt, &StrokeOpts::default(), 0.1);
    if length <= 0.0 {
        return BezPath::new();
    }
    if gap <= 0.0 || length / (dash + gap) > MAX_DASHES {
        return solid();
    }
    if style == BorderStyle::Dashed || width <= 3.0 {
        let pattern = [dash, gap];
        let dashes = kurbo::dash(line.iter(), 0.0, &pattern);
        return kurbo::stroke(dashes, &butt, &StrokeOpts::default(), 0.1);
    }
    // A round dot where each dash would be.
    let pattern = [dash, gap];
    let mut dots = BezPath::new();
    let (mut start, mut last) = (None, Point::ZERO);
    let mut dot = |from: Option<Point>, to: Point| {
        if let Some(from) = from
            && from.distance(to) > dash / 2.0
        {
            dots.extend(Circle::new(from.midpoint(to), width / 2.0).path_elements(0.05));
        }
    };
    for element in kurbo::dash(line.iter(), 0.0, &pattern) {
        match element {
            PathEl::MoveTo(point) => {
                dot(start, last);
                start = Some(point);
                last = point;
            }
            PathEl::LineTo(point) | PathEl::QuadTo(_, point) | PathEl::CurveTo(_, _, point) => {
                last = point;
            }
            PathEl::ClosePath => {}
        }
    }
    dot(start, last);
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    const CLEAR: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    const BOX: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 60.0,
        h: 40.0,
    };

    fn painted(rect: Rect, border: Border) -> Vec<DisplayItem> {
        let mut list = DisplayList::default();
        paint(&mut list, rect, Radii::default(), border);
        list.items
    }

    fn holds(items: &[DisplayItem], x: f64, y: f64) -> bool {
        items.iter().any(|item| match item {
            DisplayItem::Path { path, .. } => path.winding(Point::new(x, y)) != 0,
            _ => panic!("{item:?}"),
        })
    }

    #[test]
    fn transparent_sides_make_a_triangle() {
        let arrow = Rect {
            w: 20.0,
            h: 10.0,
            ..BOX
        };
        let border = Border {
            widths: [10.0, 10.0, 0.0, 10.0],
            colors: [RED, CLEAR, CLEAR, CLEAR],
            styles: [BorderStyle::Solid; 4],
        };
        let items = painted(arrow, border);
        assert_eq!(items.len(), 1);
        assert!(holds(&items, 10.0, 8.0) && holds(&items, 3.0, 1.0));
        assert!(!holds(&items, 1.0, 5.0) && !holds(&items, 19.0, 5.0));
    }

    #[test]
    fn a_double_border_has_two_lines() {
        let border = Border {
            widths: [6.0; 4],
            colors: [RED; 4],
            styles: [BorderStyle::Double; 4],
        };
        let items = painted(BOX, border);
        let across = [1.0, 3.0, 5.0, 7.0].map(|y| holds(&items, 30.0, y));
        assert_eq!(across, [true, false, true, false]);
        // Too thin for two lines.
        let thin = Border {
            widths: [2.0; 4],
            ..border
        };
        assert!(matches!(
            painted(BOX, thin)[..],
            [DisplayItem::StrokeRect { .. }]
        ));
    }

    #[test]
    fn a_line_starts_and_ends_with_a_dash() {
        let border = |style, width: f32| Border {
            widths: [width, 0.0, 0.0, 0.0],
            colors: [RED; 4],
            styles: [style; 4],
        };
        let runs = |style, width: f32| {
            let items = painted(BOX, border(style, width));
            let y = f64::from(width) / 2.0;
            let on: Vec<bool> = (0..600)
                .map(|x| holds(&items, f64::from(x) / 10.0 + 0.05, y))
                .collect();
            assert!(on[1] && on[598]);
            1 + on.windows(2).filter(|w| !w[0] && w[1]).count()
        };
        assert_eq!(runs(BorderStyle::Dashed, 3.0), 7);
        assert_eq!(runs(BorderStyle::Dashed, 5.0), 4);
        assert_eq!(runs(BorderStyle::Dotted, 4.0), 8);
        // Lengths that make no sense do not freeze the page.
        for w in [0.0, 1.0e9, f32::INFINITY, f32::NAN] {
            painted(Rect { w, ..BOX }, border(BorderStyle::Dotted, 1.0));
        }
    }

    #[test]
    fn a_carved_border_is_in_the_shade_on_two_sides() {
        let gray = Color {
            r: 128,
            g: 128,
            b: 128,
            a: 255,
        };
        let shades = [0, 1, 2, 3].map(|side| shade(gray, side, true).r);
        assert!(shades[0] < 50 && shades[1] > 200);
        assert_eq!((shades[0], shades[1]), (shades[3], shades[2]));
        // Black has a lighter side too.
        let black = Color { a: 255, ..CLEAR };
        assert!(shade(black, 0, true).r < shade(black, 1, true).r);
    }
}
