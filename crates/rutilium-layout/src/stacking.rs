//! Stacking contexts (CSS 2, annex E): which boxes leave the flow when the
//! page is painted, and in which order they come back.

use std::collections::HashMap;
use std::ops::Deref;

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
/// ranks of the contexts between the two, and its own at the end.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place(Vec<(i32, u32)>);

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
    pub opacity: f32,
    /// True if the box of the context does not clip it, nor scrolls it.
    pub outside: bool,
    /// Boxes that belong in its content, from outside of it: to give to
    /// [`layers`] for that content.
    pub adopted: Vec<Layer<'a>>,
}

impl Layer<'_> {
    /// True if the box goes under the content of the flow.
    #[must_use]
    pub fn is_below(&self) -> bool {
        let first = self.place.0.first();
        first.is_some_and(|(level, _)| *level < 0)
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
    adopted: &[Layer<'a>],
) -> Vec<Layer<'a>> {
    let mut found = Vec::new();
    collect(&context.children, &mut Vec::new(), inside, &mut found);
    found.extend_from_slice(adopted);
    // An absolute or a fixed box is in its containing block, but belongs in
    // the order of the contexts around its element.
    let mut homeless = Vec::new();
    let mut at_home = Vec::with_capacity(found.len());
    for mut layer in found {
        let b = layer.fragment;
        let between: Vec<&Context> = order.between(b, context).collect();
        layer.opacity = between.iter().map(|c| c.opacity).product();
        let own = (level(&b.style), b.rank(&order.ranks));
        layer.place = Place(between.iter().rev().map(|c| c.place).chain([own]).collect());
        match between.last() {
            Some(outermost) => homeless.push((outermost.node, layer)),
            None => at_home.push(layer),
        }
    }
    if !homeless.is_empty() {
        let homes: HashMap<NodeId, usize> = at_home
            .iter()
            .enumerate()
            .filter_map(|(at, layer)| Some((layer.fragment.node?, at)))
            .collect();
        for (node, mut layer) in homeless {
            let home = homes
                .get(&node)
                .and_then(|at| at_home.get_mut(*at))
                .filter(|home| {
                    // LIMIT: where the context is itself clipped or moved by
                    // what does not hold the box, this one comes just after.
                    home.clips.len() == layer.clips.len()
                        && home.outside == layer.outside
                        && home.fragment.style.position != Position::Sticky
                });
            match home {
                Some(home) => {
                    layer.clips.clear();
                    layer.outside = clips_content(&home.fragment.style);
                    if home.holder.is_fixed(home.fragment) {
                        layer.holder = layer.holder.anchored();
                    }
                    home.adopted.push(layer);
                }
                None => at_home.push(layer),
            }
        }
    }
    at_home.sort_by(|a, b| a.place.cmp(&b.place));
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
                        place: Place(Vec::new()),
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

    /// The stacking contexts that the element of `b` is in and its box is
    /// not, up to the box `holder`, closest first.
    fn between(&self, b: &BoxFragment, holder: &BoxFragment) -> impl Iterator<Item = &Context> {
        let holder = holder.node.or(holder.forgotten);
        let context = |at: u32| self.contexts.get(at as usize);
        let first = b
            .node
            .or(b.forgotten)
            .and_then(|node| self.around.get(&node).copied())
            .and_then(context);
        std::iter::successors(first, move |c| c.around.and_then(context))
            .take_while(move |context| Some(context.node) != holder)
            .take(MAX_AROUND)
    }
}
