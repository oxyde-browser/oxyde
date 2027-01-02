//! The window as the zone that scrolls the page (CSS Overflow 3, §3.3).

use std::borrow::Cow;

use brookite::{Overflow, StyleMap};
use rutilium_dom::{Document, NodeId};

use crate::{BoxFragment, Fragment, Position, box_transform, clips_content};

/// `overflow` of the window, and the styles to lay the page out with: the
/// root element gives its `overflow` to the window, or the `<body>` if the
/// root has none, and the one that gives it no longer clips anything.
#[must_use]
pub fn window_overflow<'a>(
    doc: &Document,
    styles: &'a StyleMap,
) -> ((Overflow, Overflow), Cow<'a, StyleMap>) {
    let none = (Overflow::Visible, Overflow::Visible);
    let body = body_of(doc);
    let root = body.and_then(|body| doc.node(body).parent);
    let giver = [root, body]
        .into_iter()
        .flatten()
        .find_map(|node| Some((node, styles.get(node).filter(|style| clips_content(style))?)));
    let Some((node, style)) = giver else {
        return (none, Cow::Borrowed(styles));
    };
    let mut own = (**style).clone();
    let given = (own.overflow_x, own.overflow_y);
    (own.overflow_x, own.overflow_y) = none;
    let mut styles = styles.clone();
    styles.replace(node, own);
    (given, Cow::Owned(styles))
}

/// The `<body>` of `doc`, child of its root element.
pub(crate) fn body_of(doc: &Document) -> Option<NodeId> {
    let root = doc
        .children(doc.root())
        .find(|child| doc.element(*child).is_some_and(|e| e.is_html("html")))?;
    doc.children(root)
        .find(|child| doc.element(*child).is_some_and(|e| e.is_html("body")))
}

/// Right and bottom edges of what `root` holds, with what overflows from its
/// boxes: what the window can show by scrolling.
pub(crate) fn extent(root: &BoxFragment) -> (f32, f32) {
    let mut reach = (0.0, 0.0);
    reach_of_box(root, None, &mut reach);
    reach
}

fn reach_of_box(b: &BoxFragment, outer: Option<brookite::Affine>, reach: &mut (f32, f32)) {
    // A fixed box belongs to the window, not to what it scrolls.
    if b.style.position == Position::Fixed {
        return;
    }
    let matrix = match (outer, box_transform(b)) {
        (Some(outer), Some(own)) => Some(outer.then_inner(own)),
        (outer, own) => own.or(outer),
    };
    let mut add = |x: f32, y: f32, w: f32, h: f32| {
        let (x, y, w, h) = matrix.map_or((x, y, w, h), |matrix| matrix.bounds(x, y, w, h));
        // What is wholly out of reach, on the left or above, does not count.
        if x + w > 0.0 && y + h > 0.0 {
            reach.0 = reach.0.max(x + w);
            reach.1 = reach.1.max(y + h);
        }
    };
    let r = b.border_box;
    add(r.x, r.y, r.w, r.h);
    if clips_content(&b.style) {
        return;
    }
    for child in b.children.iter() {
        if let Fragment::Text(t) = child {
            add(t.x, t.y, t.layout.width(), t.layout.height());
        }
    }
    for child in b.children.iter() {
        match child {
            Fragment::Box(b) => reach_of_box(b, matrix, reach),
            Fragment::Text(t) => {
                for child in &t.boxes {
                    if let Fragment::Box(b) = child {
                        reach_of_box(b, matrix, reach);
                    }
                }
            }
        }
    }
}
