//! Stacking contexts (CSS 2, annex E): which boxes leave the flow when the
//! page is painted, and in which order they come back.

use std::collections::{BTreeMap, HashMap};
use std::ops::Deref;
use std::rc::Rc;

use brookite::{ComputedStyle, Display, Position, StyleMap};
use rutilium_dom::{Document, NodeId};

use crate::{BoxFragment, Fragment, Holder, clips_content};

/// Number of stacking contexts looked at around a box: beyond, it is painted
/// as if the furthest ones were not there.
const MAX_AROUND: usize = 256;

/// True if the box is painted in the layer of the positioned boxes of the
/// stacking context around it, and not at its place in the flow.
#[must_use]
pub fn stacks(style: &ComputedStyle) -> bool {
    style.is_positioned() || makes_context(style)
}

/// True if the box orders all its content by itself: no `z-index` inside
/// counts outside. A positioned box of `z-index: auto` does not.
///
/// LIMIT: `isolation`, `mix-blend-mode` and `will-change` are not known.
#[must_use]
pub fn makes_context(style: &ComputedStyle) -> bool {
    (style.is_positioned() && style.z_index.is_some())
        || matches!(style.position, Position::Fixed | Position::Sticky)
        || style.is_stacked_item()
        || style.opacity < 1.0
        || style.is_transformed()
        || style.preserves_depth
        || style.perspective.is_some()
        || style.hides_back
        || style.filter.is_some()
        || style.is_masked()
}

/// `z-index` of a box that [`stacks`], zero for `auto`.
fn level(style: &ComputedStyle) -> i32 {
    if style.is_positioned() || style.is_item {
        style.z_index.unwrap_or(0)
    } else {
        0
    }
}

/// A stacking context of the document.
#[derive(Clone, Copy, Debug)]
struct Context {
    node: NodeId,
    /// Its level and its rank in the document.
    place: (i32, u32),
    opacity: f32,
    /// The one around it, in the contexts of [`Order`].
    around: Option<u32>,
}

/// Order of the nodes of the document, and its stacking contexts.
#[derive(Clone, Debug, Default)]
pub struct Order {
    /// Rang de chaque nœud dans l'ordre du document, par index de nœud :
    /// l'arbre aplati, les enfants d'un conteneur flexible ou en grille étant
    /// pris dans l'ordre que leur donne `order`.
    ranks: Vec<u32>,
    contexts: Vec<Context>,
    /// Context around each element whose box stacks. The layout puts the
    /// absolute and fixed ones, with what they contain, in their containing
    /// block, which may be outside of it.
    around: HashMap<NodeId, u32>,
}

/// The ranks.
impl Deref for Order {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        &self.ranks
    }
}

/// Place of a box among those that a stacking context paints: levels and
/// ranks of the contexts between the two, outermost first, and its own.
#[derive(Clone, Debug)]
struct Place {
    between: Option<Rc<[(i32, u32)]>>,
    own: (i32, u32),
}

impl Place {
    fn parts(&self) -> impl Iterator<Item = &(i32, u32)> {
        self.between
            .iter()
            .flat_map(|all| all.iter())
            .chain([&self.own])
    }
}

/// A box that a stacking context paints over or under its flow.
#[derive(Clone)]
pub struct Layer<'a> {
    place: Place,
    /// The box.
    pub fragment: &'a BoxFragment,
    /// The boxes that clip it, or scroll it, in the one of the context,
    /// outermost first.
    pub clips: Vec<&'a BoxFragment>,
    /// What holds it in place.
    pub holder: Holder,
    /// Opacity of the contexts that hold its element and not its box.
    ///
    /// LIMIT: their masks and their filters do not apply to it.
    pub opacity: f32,
    /// True if the box of the context does not clip it, nor scrolls it.
    pub outside: bool,
    /// Boxes that belong in its content, from outside of it: to give to
    /// [`layers`] for that content.
    pub adopted: Vec<Adopted<'a>>,
}

impl Layer<'_> {
    /// True if the box goes under the content of the flow.
    #[must_use]
    pub fn is_below(&self) -> bool {
        let first = self.place.parts().next();
        first.is_some_and(|(level, _)| *level < 0)
    }
}

/// Boxes on their way to the stacking context around their elements, from
/// their containing block. They go down together, one context at a time: each
/// step costs the same whatever their number.
#[derive(Clone)]
pub struct Adopted<'a> {
    boxes: Rc<Vec<Layer<'a>>>,
    /// The contexts to go through, outermost first, in those of [`Order`].
    path: Rc<[u32]>,
    /// The next one in `path`.
    next: usize,
    /// Number of boxes that clip them in the context they are in.
    clips: usize,
    /// See [`Layer::outside`].
    outside: bool,
    /// True if one of the contexts they went through is fixed.
    anchored: bool,
}

impl<'a> Adopted<'a> {
    /// The boxes, painted by the context they have come to.
    fn land(&self, order: &Order, out: &mut Vec<Layer<'a>>) {
        let ahead = || {
            let ahead = self.path.get(self.next..).unwrap_or_default();
            ahead
                .iter()
                .filter_map(|at| order.contexts.get(*at as usize))
        };
        let between: Option<Rc<[_]>> =
            (self.next < self.path.len()).then(|| ahead().map(|c| c.place).collect());
        let opacity: f32 = ahead().map(|c| c.opacity).product();
        out.extend(self.boxes.iter().map(|layer| Layer {
            place: Place {
                between: between.clone(),
                own: layer.place.own,
            },
            fragment: layer.fragment,
            clips: if self.next == 0 {
                layer.clips.clone()
            } else {
                Vec::new()
            },
            holder: if self.anchored {
                layer.holder.anchored()
            } else {
                layer.holder
            },
            opacity,
            outside: self.outside,
            adopted: Vec::new(),
        }));
    }
}

/// The boxes that the stacking context of the box `context` paints out of the
/// flow, in order: the negative `z-index` first, and at equal index the order
/// of the document. `inside` holds the content of the box, and `adopted` comes
/// from the layer of the box itself.
#[must_use]
pub fn layers<'a>(
    order: &Order,
    context: &'a BoxFragment,
    inside: Holder,
    adopted: &[Adopted<'a>],
) -> Vec<Layer<'a>> {
    let mut found = Vec::new();
    collect(&context.children, &mut Vec::new(), inside, &mut found);
    // An absolute or a fixed box is in its containing block, but belongs in
    // the order of the contexts around its element.
    let mut groups: BTreeMap<(u32, usize), Vec<Layer<'a>>> = BTreeMap::new();
    let mut at_home = Vec::with_capacity(found.len());
    for mut layer in found {
        let b = layer.fragment;
        layer.place.own = (level(&b.style), b.rank(&order.ranks));
        match order.closest(b, context) {
            Some(around) => {
                let group = groups.entry((around, layer.clips.len())).or_default();
                group.push(layer);
            }
            None => at_home.push(layer),
        }
    }
    let mut away: Vec<Adopted<'a>> = groups
        .into_iter()
        .map(|((around, clips), boxes)| Adopted {
            boxes: Rc::new(boxes),
            path: order.path(around, context),
            next: 0,
            clips,
            outside: false,
            anchored: false,
        })
        .collect();
    for group in adopted {
        if group.next < group.path.len() {
            away.push(group.clone());
        } else {
            group.land(order, &mut at_home);
        }
    }
    if !away.is_empty() {
        let homes: HashMap<NodeId, usize> = at_home
            .iter()
            .enumerate()
            .filter_map(|(at, layer)| Some((layer.fragment.node?, at)))
            .collect();
        for mut group in away {
            let home = group
                .path
                .get(group.next)
                .and_then(|at| order.contexts.get(*at as usize))
                .and_then(|next| homes.get(&next.node))
                .and_then(|at| at_home.get_mut(*at))
                .filter(|home| {
                    // LIMIT: where the context is itself clipped or moved by
                    // what does not hold the boxes, they come just after.
                    home.clips.len() == group.clips
                        && home.outside == group.outside
                        && home.fragment.style.position != Position::Sticky
                });
            match home {
                Some(home) => {
                    group.next += 1;
                    group.clips = 0;
                    group.outside = clips_content(&home.fragment.style);
                    group.anchored |= home.holder.is_fixed(home.fragment);
                    home.adopted.push(group);
                }
                None => group.land(order, &mut at_home),
            }
        }
    }
    at_home.sort_by(|a, b| a.place.parts().cmp(b.place.parts()));
    at_home
}

/// Finds the boxes that stack among `children`. The search stops at each
/// stacking context, which orders its own content.
fn collect<'a>(
    children: &'a [Fragment],
    clips: &mut Vec<&'a BoxFragment>,
    holder: Holder,
    out: &mut Vec<Layer<'a>>,
) {
    for child in children {
        match child {
            Fragment::Box(b) => {
                if stacks(&b.style) {
                    out.push(Layer {
                        place: Place {
                            between: None,
                            own: (0, 0),
                        },
                        fragment: b,
                        clips: clips.clone(),
                        holder,
                        opacity: 1.0,
                        outside: false,
                        adopted: Vec::new(),
                    });
                }
                if makes_context(&b.style) {
                    continue;
                }
                let open = clips.len();
                if clips_content(&b.style) {
                    clips.push(b);
                }
                collect(&b.children, clips, holder.inside(b), out);
                clips.truncate(open);
            }
            Fragment::Text(t) => collect(&t.boxes, clips, holder, out),
        }
    }
}

impl Order {
    pub(crate) fn of(doc: &Document, styles: &StyleMap) -> Self {
        let mut order = Self {
            ranks: vec![u32::MAX; doc.len()],
            ..Self::default()
        };
        let flat = doc.has_shadow_roots();
        let mut rank = 0u32;
        let mut pending = vec![(doc.root(), None)];
        while let Some((node, around)) = pending.pop() {
            if let Some(slot) = order.ranks.get_mut(node.index()) {
                *slot = rank;
            }
            let style = styles.get(node);
            let mut inside = around;
            if let Some(style) = style.filter(|style| style.display != Display::Contents) {
                if let Some(around) = around
                    && stacks(style)
                {
                    order.around.insert(node, around);
                }
                if makes_context(style) {
                    inside = u32::try_from(order.contexts.len()).ok();
                    order.contexts.push(Context {
                        node,
                        place: (level(style), rank),
                        opacity: style.opacity,
                        around,
                    });
                }
            }
            rank = rank.saturating_add(1);
            let mut children: Vec<NodeId> = if flat {
                doc.flat_children(node)
            } else {
                doc.children(node).collect()
            };
            let reorders =
                style.is_some_and(|style| matches!(style.display, Display::Flex | Display::Grid));
            if reorders {
                // Tri stable : à `order` égal, l'ordre du source.
                children.sort_by_key(|child| styles.get(*child).map_or(0, |style| style.order));
            }
            pending.extend(children.into_iter().rev().map(|child| (child, inside)));
        }
        order
    }

    /// The stacking context around the element of `b`, if it is not that of
    /// the box `holder`, which holds `b`.
    fn closest(&self, b: &BoxFragment, holder: &BoxFragment) -> Option<u32> {
        let around = *self.around.get(&b.node.or(b.forgotten)?)?;
        let context = self.contexts.get(around as usize)?;
        (Some(context.node) != holder.node.or(holder.forgotten)).then_some(around)
    }

    /// The stacking contexts from the one in the box `holder` to `around`.
    fn path(&self, around: u32, holder: &BoxFragment) -> Rc<[u32]> {
        let holder = holder.node.or(holder.forgotten);
        let context = |at: u32| self.contexts.get(at as usize);
        let mut path: Vec<u32> =
            std::iter::successors(Some(around), |at| context(*at).and_then(|c| c.around))
                .take_while(|at| context(*at).is_some_and(|c| Some(c.node) != holder))
                .take(MAX_AROUND)
                .collect();
        path.reverse();
        path.into()
    }
}
