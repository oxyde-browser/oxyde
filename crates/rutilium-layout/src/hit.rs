//! The element under a point of the page: the last one painted there, in the
//! order of the painting (CSS 2, annex E, simplified).
//!
//! LIMITS: rounded corners and masks do not count; `pointer-events` only
//! knows `none`, and every other value is `auto`.

use std::cell::RefCell;
use std::collections::HashSet;

use brookite::Float;
use rutilium_dom::{Document, NodeId};
use rutilium_text::parley::PositionedLayoutItem;

use crate::{
    BoxFragment, Fragment, Holder, LayoutTree, Rect, TextFragment, box_transform, clip_rect,
    clips_content,
};

/// Décalage de défilement d'un élément ; `None` désigne la fenêtre.
pub type ScrollOffsets<'a> = &'a dyn Fn(Option<NodeId>) -> (f32, f32);

/// Nœud du document situé au point (`x`, `y`) de la page, le plus profond.
#[must_use]
pub fn hit_test(doc: &Document, tree: &LayoutTree, x: f32, y: f32) -> Option<NodeId> {
    hit_test_scrolled(doc, tree, x, y, &|_| (0.0, 0.0))
}

/// Comme [`hit_test`], le contenu des boîtes défilantes étant décalé de
/// `scroll` ; (`x`, `y`) est un point de la page, défilement de la fenêtre
/// compris.
#[must_use]
pub fn hit_test_scrolled(
    doc: &Document,
    tree: &LayoutTree,
    x: f32,
    y: f32,
    scroll: ScrollOffsets<'_>,
) -> Option<NodeId> {
    let search = Search {
        doc,
        tree,
        scroll,
        all: None,
    };
    search.run(x, y)
}

/// Every element painted at the point (`x`, `y`), the last one first: see
/// [`hit_test_scrolled`].
#[must_use]
pub fn hits(
    doc: &Document,
    tree: &LayoutTree,
    x: f32,
    y: f32,
    scroll: ScrollOffsets<'_>,
) -> Vec<NodeId> {
    let search = Search {
        doc,
        tree,
        scroll,
        all: Some(RefCell::default()),
    };
    search.run(x, y);
    let mut seen = HashSet::new();
    let mut all = search.all.map(RefCell::into_inner).unwrap_or_default();
    all.retain(|node| seen.insert(*node));
    all
}

/// True if the box is painted in the layer of the positioned boxes of the
/// stacking context around it, and not at its place in the flow: it is
/// positioned, filtered or transformed (even if nothing moves), or it is an item of a
/// flex or grid container with a `z-index`.
#[must_use]
pub fn stacks(b: &BoxFragment) -> bool {
    let transformed = || {
        b.style
            .transform_matrix(b.border_box.w, b.border_box.h)
            .is_some()
    };
    b.style.is_positioned()
        || b.style.is_stacked_item()
        || b.style.filter.is_some()
        || transformed()
}

/// What is painted at its place in the flow, in one order for the whole
/// content of a stacking context.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Blocks,
    Floats,
    Text,
}

/// A box found in a stacking context, away from its place in the tree.
struct Layered<'a> {
    /// `z-index` and rank in the document.
    rank: (i32, u32),
    fragment: &'a BoxFragment,
    /// The zones that clip it, each with its scrolling, outermost first.
    clips: Vec<Clip>,
    holder: Holder,
}

/// What a box that clips does to its content: visible part and scrolling.
type Clip = (Rect, (f32, f32));

struct Search<'a> {
    doc: &'a Document,
    tree: &'a LayoutTree,
    scroll: ScrollOffsets<'a>,
    /// What is found, if the search goes on after the first element; an
    /// element of several boxes comes as many times.
    all: Option<RefCell<Vec<NodeId>>>,
}

impl Search<'_> {
    fn run(&self, x: f32, y: f32) -> Option<NodeId> {
        let Some(Fragment::Box(root)) = &self.tree.root else {
            return None;
        };
        let holder = Holder::window(self.tree.viewport);
        self.in_box(root, &holder, true, (x, y))
    }

    /// Ends the search with `node`, or keeps it and goes on.
    fn found(&self, node: NodeId) -> Option<NodeId> {
        let Some(all) = &self.all else {
            return Some(node);
        };
        all.borrow_mut().push(node);
        None
    }

    /// What `b` clips its content with, if it does.
    fn clip(&self, b: &BoxFragment) -> Option<Clip> {
        clips_content(&b.style).then(|| {
            let offset = b.node.map_or((0.0, 0.0), |node| (self.scroll)(Some(node)));
            (clip_rect(b), offset)
        })
    }

    /// The element of the document that the node of index `index` stands
    /// for: itself, or the one that generates it.
    fn element(&self, index: usize) -> Option<NodeId> {
        // The document may have gained nodes since this layout: an index of
        // generated content is then also that of one of them.
        u32::try_from(index)
            .ok()
            .and_then(|index| self.tree.generated.get(&index).copied())
            .or_else(|| self.doc.id_from_index(index))
    }

    /// The element of `b`, if it takes the pointer.
    fn own(&self, b: &BoxFragment) -> Option<NodeId> {
        let node = b.node.or(b.forgotten)?;
        b.style
            .takes_pointer()
            .then(|| self.element(node.index()))
            .flatten()
            .and_then(|node| self.found(node))
    }

    /// The boxes of the layer above the flow among `children`, as the
    /// painting collects them: the search stops at each, which orders its
    /// own content.
    fn collect<'a>(
        &self,
        children: &'a [Fragment],
        clips: &mut Vec<Clip>,
        holder: Holder,
        out: &mut Vec<Layered<'a>>,
    ) {
        for child in children {
            match child {
                Fragment::Box(b) if stacks(b) => out.push(Layered {
                    rank: (b.style.z_index.unwrap_or(0), b.rank(&self.tree.order)),
                    fragment: b,
                    clips: clips.clone(),
                    holder,
                }),
                Fragment::Box(b) if b.style.opacity < 1.0 => {}
                Fragment::Box(b) => {
                    let open = clips.len();
                    clips.extend(self.clip(b));
                    self.collect(&b.children, clips, holder.inside(b), out);
                    clips.truncate(open);
                }
                Fragment::Text(t) => self.collect(&t.boxes, clips, holder, out),
            }
        }
    }

    /// Node at the point (`x`, `y`) in `b`, which `holder` holds if it is
    /// sticky; `first` for the root.
    fn in_box(
        &self,
        b: &BoxFragment,
        holder: &Holder,
        first: bool,
        (x, y): (f32, f32),
    ) -> Option<NodeId> {
        // Une boîte fixe ne suit pas le défilement de la fenêtre.
        let (x, y) = if b.style.position == brookite::Position::Fixed {
            let (sx, sy) = (self.scroll)(None);
            (x - sx, y - sy)
        } else {
            (x, y)
        };
        // A sticky box has moved from its place.
        let (sx, sy) = holder.shift(b, self.scroll);
        let (x, y) = (x - sx, y - sy);
        // Boîte transformée : le point est ramené dans son repère d'origine.
        let (x, y) = match box_transform(b) {
            Some(matrix) => matrix.inverse()?.apply(x, y),
            None => (x, y),
        };
        // Boîte qui découpe : son contenu n'est atteint qu'à travers elle,
        // décalé de son défilement. Others may be overflowed by theirs.
        // `overflow` on the root element is that of the window.
        let clip = self.clip(b).filter(|_| !first);
        let content = through(clip.as_slice(), (x, y)).and_then(|point| {
            let inner = holder.inside(b);
            let mut layers = Vec::new();
            if first || stacks(b) || b.style.opacity < 1.0 {
                self.collect(&b.children, &mut Vec::new(), inner, &mut layers);
                layers.sort_by_key(|layer| layer.rank);
            }
            let below = layers.partition_point(|layer| layer.rank.0 < 0);
            let layer = |layer: &Layered<'_>| {
                let point = through(&layer.clips, point)?;
                self.in_box(layer.fragment, &layer.holder, false, point)
            };
            layers[below..]
                .iter()
                .rev()
                .find_map(layer)
                .or_else(|| {
                    [Phase::Text, Phase::Floats, Phase::Blocks]
                        .into_iter()
                        .find_map(|phase| self.in_flow(&b.children, &inner, phase, point))
                })
                .or_else(|| layers[..below].iter().rev().find_map(layer))
        });
        content.or_else(|| b.border_box.contains(x, y).then(|| self.own(b)).flatten())
    }

    /// Node at `point` in what `phase` paints of `children`, at their place
    /// in the flow.
    fn in_flow(
        &self,
        children: &[Fragment],
        holder: &Holder,
        phase: Phase,
        point: (f32, f32),
    ) -> Option<NodeId> {
        children.iter().rev().find_map(|child| match child {
            Fragment::Box(b) if stacks(b) => None,
            // These order their own content, and count as a whole.
            Fragment::Box(b)
                if b.style.float != Float::None || b.style.is_item || b.style.opacity < 1.0 =>
            {
                let own = if b.style.float == Float::None {
                    Phase::Text
                } else {
                    Phase::Floats
                };
                (phase == own)
                    .then(|| self.in_box(b, holder, false, point))
                    .flatten()
            }
            Fragment::Box(b) => {
                let inside = through(self.clip(b).as_slice(), point)
                    .and_then(|point| self.in_flow(&b.children, &holder.inside(b), phase, point));
                inside.or_else(|| {
                    (phase == Phase::Blocks && b.border_box.contains(point.0, point.1))
                        .then(|| self.own(b))
                        .flatten()
                })
            }
            Fragment::Text(t) if phase == Phase::Text => t
                .boxes
                .iter()
                .rev()
                .find_map(|child| match child {
                    Fragment::Box(b) if !stacks(b) => self.in_box(b, holder, false, point),
                    _ => None,
                })
                .or_else(|| self.in_text(t, point)),
            Fragment::Text(_) => None,
        })
    }

    fn in_text(&self, t: &TextFragment, (x, y): (f32, f32)) -> Option<NodeId> {
        let (lx, ly) = (x - t.x, y - t.y);
        for line in t.layout.lines() {
            let m = line.metrics();
            if ly < m.block_min_coord || ly >= m.block_max_coord {
                continue;
            }
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item
                    && !run.style().brush.inert
                    && lx >= run.offset()
                    && lx < run.offset() + run.advance()
                    && let Some(node) = self.element(run.style().brush.node as usize)
                    && let Some(node) = self.found(node)
                {
                    return Some(node);
                }
            }
        }
        // The padding of an inline element, drawn around its text.
        t.decorations
            .iter()
            .rev()
            .filter(|b| b.border_box.contains(x, y))
            .find_map(|b| self.own(b))
    }
}

/// The point as the content of `clips` sees it, or `None` if one of them
/// hides it.
fn through(clips: &[Clip], point: (f32, f32)) -> Option<(f32, f32)> {
    clips.iter().try_fold(point, |(x, y), (port, (sx, sy))| {
        port.contains(x, y).then_some((x + sx, y + sy))
    })
}
