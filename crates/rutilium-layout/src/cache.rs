//! Boxes kept from one layout of a document to the next.
//!
//! A page that reads its geometry between two changes has its document laid
//! out again each time, though most of it is the same. What a box becomes
//! depends on its subtree (nodes, styles, sizes of its images) and on the
//! space it is given: when neither has changed, the fragment of the last
//! layout is taken as it is, with everything inside.
//!
//! [`LayoutCache::prepare`] compares the document with what it was, and
//! forgets the boxes that hold something that changed: the box of the
//! element and those of all its ancestors in the flat tree. The others stay,
//! under the exact space they were laid out in, position included: a box
//! that moves is laid out again, so that a kept fragment is the very one a
//! full layout gives, down to the rounding.
//!
//! The same memory serves within one layout, where flex, grid and
//! shrink-to-fit containers lay their content out several times.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use brookite::{ComputedStyle, Display, Overflow, PseudoElement, StyleMap, Viewport};
use rutilium_dom::{Change, Document, NodeId};
use rutilium_text::TextContext;

use crate::margins::Margins;
use crate::window::{body_of, window_overflow};
use crate::{
    BoxFragment, Engine, Fragment, GridTracks, IntrinsicSize, LayoutTree, MAX_DEPTH,
    MAX_SHRINK_DEPTH, OutOfFlow, Space, Width,
};

/// Most fragments kept for one node, unless the current layout made them.
const KEPT_PER_NODE: usize = 6;

/// Most fragments kept for one node in any case: more than the spaces a box
/// can get in one layout, at each depth of shrink-to-fit passes. Below that,
/// nested flex containers take twice the time at each level.
const MAX_PER_NODE: usize = 256;

/// Depth left below a box for a fragment made at another depth to be used:
/// far from [`MAX_DEPTH`], the depth has no effect.
const DEPTH_MARGIN: usize = 128;

/// The space a box was laid out in, to the bit.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SpaceKey {
    cb_w: u32,
    x: u32,
    y: u32,
    mode: (u8, u32),
    cb_h: Option<u32>,
    fixed_h: Option<u32>,
    soft_h: bool,
    through: bool,
    /// Whether the box has a block formatting context of its own, which
    /// its parent also decides.
    bfc: bool,
}

/// A box laid out, with what its layout left in the engine.
struct Kept {
    space: SpaceKey,
    style: Arc<ComputedStyle>,
    depth: usize,
    /// Depth of shrink-to-fit passes it was laid out at, and how much
    /// deeper it went.
    shrink: usize,
    reach: usize,
    /// How much deeper the boxes inside are.
    below: usize,
    fragment: BoxFragment,
    out_of_flow: Vec<OutOfFlow>,
    grids: Vec<(NodeId, GridTracks)>,
    tables: Vec<(NodeId, (f32, f32))>,
    inline_origin: (f32, f32),
    awaits_height: bool,
    escaping: Margins,
    /// Layout that made or used it last.
    pass: u64,
}

/// What a document was when the boxes were kept.
struct Known {
    document: u64,
    version: u64,
    viewport: (u32, u32),
    fonts: u64,
    /// Whether the document had shadow trees.
    flat: bool,
    styles: StyleMap,
    /// Sizes of the images and other replaced elements.
    sizes: HashMap<NodeId, (f32, f32)>,
}

/// Boxes of the last layouts of a document. Each cache goes with one
/// [`TextContext`].
#[derive(Default)]
pub struct LayoutCache {
    known: Option<Known>,
    boxes: Vec<Vec<Kept>>,
    pass: u64,
    /// Nodes that stand for the generated content (`::before`, `::after`)
    /// in the copy of the document that is laid out: each one keeps its
    /// index, from `generated_base` on, from one copy to the next.
    generated: HashMap<(NodeId, PseudoElement), usize>,
    generated_base: usize,
    /// The last layout, and whether the document still gives the very same.
    last: Option<LayoutTree>,
    unchanged: bool,
    /// The last answer of [`window_overflow`]: what it was asked for, and
    /// the styles and the `overflow` it gave.
    window: Option<Window>,
    settled: Settled,
}

/// Contents of boxes of the last layout at their final place, by the address
/// of what they come from and how far it moved: a box that did not change, nor
/// move, keeps the same.
#[derive(Default)]
struct Settled {
    before: HashMap<Place, Moved>,
    now: HashMap<Place, Moved>,
}

/// Address of the content of a box, and how far it moves, to the bit.
type Place = (usize, u32, u32);

/// A content, which has to live as long as its address is used, and the same
/// at its place.
struct Moved {
    _from: Arc<Vec<Fragment>>,
    to: Arc<Vec<Fragment>>,
}

impl Settled {
    /// `children`, moved by (`dx`, `dy`), with all they lead to at its place.
    fn content(&mut self, children: &Arc<Vec<Fragment>>, dx: f32, dy: f32) -> Arc<Vec<Fragment>> {
        if children.is_empty() {
            return Arc::clone(children);
        }
        let place = (Arc::as_ptr(children).addr(), dx.to_bits(), dy.to_bits());
        if let Some(known) = self.now.get(&place) {
            return Arc::clone(&known.to);
        }
        let to = if let Some(known) = self.before.remove(&place) {
            known.to
        } else {
            self.fragments(children, dx, dy)
                .map_or_else(|| Arc::clone(children), Arc::new)
        };
        let moved = Moved {
            _from: Arc::clone(children),
            to: Arc::clone(&to),
        };
        self.now.insert(place, moved);
        to
    }

    /// The same for a list; `None` if it stays as it is.
    fn fragments(&mut self, list: &[Fragment], dx: f32, dy: f32) -> Option<Vec<Fragment>> {
        let mut new: Option<Vec<Fragment>> = None;
        for (at, fragment) in list.iter().enumerate() {
            let changed = match fragment {
                Fragment::Box(b) => {
                    let (x, y) = (b.moved.0 + dx, b.moved.1 + dy);
                    let children = self.content(&b.children, x, y);
                    let still = (x, y, dx, dy) == (0.0, 0.0, 0.0, 0.0);
                    (!still || !Arc::ptr_eq(&children, &b.children)).then(|| {
                        let mut copy = b.clone();
                        copy.translate(dx, dy);
                        copy.moved = (0.0, 0.0);
                        copy.children = children;
                        Fragment::Box(copy)
                    })
                }
                Fragment::Text(t) => {
                    let boxes = self.fragments(&t.boxes, dx, dy);
                    (boxes.is_some() || (dx, dy) != (0.0, 0.0)).then(|| {
                        let mut copy = t.clone();
                        copy.boxes.clear();
                        let mut copy = Fragment::Text(copy);
                        copy.translate(dx, dy);
                        if let Fragment::Text(text) = &mut copy {
                            text.boxes = boxes.unwrap_or_default();
                        }
                        copy
                    })
                }
            };
            if let Some(changed) = changed
                && let Some(slot) = new.get_or_insert_with(|| list.to_vec()).get_mut(at)
            {
                *slot = changed;
            }
        }
        new
    }
}

/// See [`LayoutCache::window_overflow`].
struct Window {
    asked: (StyleMap, Option<NodeId>),
    styles: StyleMap,
    overflow: (Overflow, Overflow),
}

impl std::fmt::Debug for LayoutCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutCache")
            .field("boxes", &self.boxes.iter().map(Vec::len).sum::<usize>())
            .finish_non_exhaustive()
    }
}

impl LayoutCache {
    /// Forgets every box.
    pub fn clear(&mut self) {
        self.known = None;
        self.boxes.clear();
        self.generated.clear();
        self.generated_base = 0;
        self.last = None;
        self.unchanged = false;
        self.settled = Settled::default();
    }

    /// Puts all that the box leads to at its place.
    pub(crate) fn settle(&mut self, root: &mut BoxFragment) {
        let (dx, dy) = std::mem::take(&mut root.moved);
        root.children = self.settled.content(&root.children, dx, dy);
    }

    /// Ends a layout: gives back what only the one before led to.
    pub(crate) fn end(&mut self) {
        self.settled.before = HashMap::new();
    }

    /// [`window_overflow`], kept as long as the styles are the same ones: they
    /// are copied when the page gives its `overflow` to the window, and the
    /// copy would pass for a change.
    pub fn window_overflow<'a>(
        &mut self,
        doc: &Document,
        styles: &'a StyleMap,
    ) -> ((Overflow, Overflow), Cow<'a, StyleMap>) {
        let body = body_of(doc);
        if let Some(known) = &self.window
            && known.asked.1 == body
            && known.asked.0.is_same(styles)
        {
            return (known.overflow, Cow::Owned(known.styles.clone()));
        }
        let (overflow, found) = window_overflow(doc, styles);
        self.window = match &found {
            Cow::Owned(copied) => Some(Window {
                asked: (styles.clone(), body),
                styles: copied.clone(),
                overflow,
            }),
            Cow::Borrowed(_) => None,
        };
        (overflow, found)
    }

    /// Index of the first node of generated content in the copy of a
    /// document of `len` nodes. It leaves room for the document to grow.
    pub fn generated_base(&mut self, len: usize) -> usize {
        if len > self.generated_base || self.generated_base == 0 {
            self.clear();
            self.generated_base = len + len / 8 + 64;
        }
        self.generated_base
    }

    /// Rank of the content that `which` generates for `host`.
    pub fn generated_rank(&mut self, host: NodeId, which: PseudoElement) -> usize {
        let next = self.generated.len();
        *self.generated.entry((host, which)).or_insert(next)
    }

    /// Number of generated contents that have a rank.
    #[must_use]
    pub fn generated_count(&self) -> usize {
        self.generated.len()
    }

    fn forget(&mut self, index: usize) {
        if let Some(kept) = self.boxes.get_mut(index) {
            kept.clear();
        }
    }

    /// Forgets the box of the content that `which` generates for `host`.
    fn forget_generated(&mut self, host: NodeId, which: PseudoElement) {
        if let Some(rank) = self.generated.get(&(host, which)) {
            self.forget(self.generated_base + 2 * rank);
        }
    }

    /// The last layout, if nothing that it shows has changed since:
    /// [`LayoutCache::prepare`] has just told so.
    #[must_use]
    pub fn same_layout(&self) -> Option<LayoutTree> {
        self.last.clone().filter(|_| self.unchanged)
    }

    /// Keeps `tree`, the layout of the document given to
    /// [`LayoutCache::prepare`].
    pub fn keep_layout(&mut self, tree: &LayoutTree) {
        self.last = Some(tree.clone());
    }

    /// Forgets the boxes that are not what `doc`, with these styles and
    /// sizes, gives any more. To call before each layout; `doc` is the
    /// document itself, without its generated content.
    pub fn prepare(
        &mut self,
        doc: &Document,
        styles: &StyleMap,
        text: &TextContext,
        viewport: Viewport,
        intrinsic: IntrinsicSize<'_>,
    ) {
        // Only what has a style is shown: a document may hold many more
        // nodes than its tree.
        let sizes: HashMap<NodeId, (f32, f32)> = (0..doc.len())
            .filter_map(|i| doc.id_from_index(i))
            .filter(|node| styles.get(*node).is_some())
            .filter_map(|node| Some((node, intrinsic(node)?)))
            .collect();
        let window = (viewport.width.to_bits(), viewport.height.to_bits());
        let fonts = text.fonts_version();
        let known = self.known.take().filter(|known| {
            known.document == doc.identity() && known.viewport == window && known.fonts == fonts
        });
        let changed = known.and_then(|known| self.forget_changes(doc, styles, &sizes, &known));
        if changed.is_none() {
            self.boxes.clear();
        }
        self.unchanged = changed == Some(false);
        if !self.unchanged {
            self.last = None;
        }
        self.known = Some(Known {
            document: doc.identity(),
            version: doc.version(),
            viewport: window,
            fonts,
            flat: doc.has_shadow_roots(),
            styles: styles.clone(),
            sizes,
        });
    }

    /// Whether something that is shown changed. `None`: what changed is not
    /// known, or touches too much.
    fn forget_changes(
        &mut self,
        doc: &Document,
        styles: &StyleMap,
        sizes: &HashMap<NodeId, (f32, f32)>,
        known: &Known,
    ) -> Option<bool> {
        let flat = doc.has_shadow_roots();
        let mut marked = Marks {
            seen: vec![false; doc.len()],
            shown: false,
        };
        let mut slots = false;
        for change in doc.changes_since(known.version)? {
            match change {
                Change::Attribute { node, name, .. } => {
                    let generates = [PseudoElement::Before, PseudoElement::After]
                        .into_iter()
                        .filter(|which| styles.pseudo(*node, *which).is_some());
                    let mut plain = true;
                    for which in generates {
                        // `content: attr(…)`.
                        self.forget_generated(*node, which);
                        marked.shown = true;
                        plain = false;
                    }
                    // Those two only act through the styles, compared below.
                    if !(plain && only_styles(name)) {
                        marked.mark(self, doc, *node);
                    }
                    slots |= matches!(name.as_str(), "slot" | "name");
                }
                Change::Text(node) => marked.mark(self, doc, *node),
                Change::Children { parent, .. } => {
                    marked.mark(self, doc, *parent);
                    slots = true;
                    // The number of a list item counts those before it.
                    for child in doc.children(*parent) {
                        if styles
                            .get(child)
                            .is_some_and(|style| style.display == Display::ListItem)
                        {
                            self.forget(child.index());
                        }
                    }
                }
                // Those only act through the styles, compared below.
                Change::StyleState(..) => {}
                // The caret, the list of a control.
                Change::State(node) => marked.mark(self, doc, *node),
                // With its first shadow tree, a document is read otherwise.
                Change::Shadow(_) if !known.flat => return None,
                Change::Shadow(host) => {
                    marked.mark(self, doc, *host);
                    for child in doc.children(*host) {
                        marked.mark(self, doc, child);
                    }
                    slots = true;
                }
            }
        }
        styles.each_difference(&known.styles, |node, which| {
            let Some(node) = doc.id_from_index(node) else {
                return;
            };
            if let Some(which) = which {
                self.forget_generated(node, which);
            }
            marked.mark(self, doc, node);
            // The texts of a host are shown elsewhere, with its style.
            if doc.shadow_root(node).is_some() {
                for child in doc.children(node) {
                    marked.mark(self, doc, child);
                }
            }
        });
        for node in sizes.keys().chain(known.sizes.keys()) {
            if sizes.get(node) != known.sizes.get(node) {
                marked.mark(self, doc, *node);
            }
        }
        // What a slot shows depends on the children of the host and on the
        // other slots.
        if flat && slots {
            for index in 0..doc.len() {
                if let Some(node) = doc.id_from_index(index)
                    && doc.element(node).is_some_and(|e| e.is_html("slot"))
                {
                    marked.mark(self, doc, node);
                }
            }
        }
        Some(marked.shown)
    }

    /// Starts a layout of a document of `len` nodes.
    pub(crate) fn begin(&mut self, len: usize) {
        self.pass += 1;
        self.settled.before = std::mem::take(&mut self.settled.now);
        self.boxes.resize_with(len, Vec::new);
    }

    fn keep(&mut self, node: NodeId, kept: Kept) {
        let pass = self.pass;
        let Some(list) = self.boxes.get_mut(node.index()) else {
            return;
        };
        if list.len() >= KEPT_PER_NODE {
            // The one that has not served for the longest time.
            let oldest = list.iter().enumerate().min_by_key(|(_, k)| k.pass);
            if let Some((index, old)) = oldest
                && (old.pass != pass || list.len() >= MAX_PER_NODE)
            {
                list.swap_remove(index);
            }
        }
        list.push(kept);
    }
}

#[cfg(test)]
thread_local! {
    /// Boxes laid out and not taken from the cache.
    pub(crate) static LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Elements whose boxes are already forgotten, with those around them.
struct Marks {
    seen: Vec<bool>,
    /// One of them is in the tree of the document.
    shown: bool,
}

/// True for an attribute that a layout never reads itself.
fn only_styles(name: &str) -> bool {
    matches!(name, "class" | "style" | "id" | "role" | "tabindex")
        || name.starts_with("data-")
        || name.starts_with("aria-")
}

impl Marks {
    fn mark(&mut self, cache: &mut LayoutCache, doc: &Document, node: NodeId) {
        let flat = doc.has_shadow_roots();
        let mut next = Some(node);
        while let Some(node) = next {
            match self.seen.get_mut(node.index()) {
                Some(seen) if !*seen => *seen = true,
                _ => return,
            }
            cache.forget(node.index());
            self.shown |= node == doc.root();
            next = if flat {
                // The children of a shadow root are shown by its host.
                doc.shadow_host(node).or_else(|| doc.flat_parent(node))
            } else {
                doc.node(node).parent
            };
        }
    }
}

impl Engine<'_> {
    /// Lays out a box in the space `space`, or takes the fragment that the
    /// same layout gave before.
    pub(crate) fn layout_box(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        space: Space,
        depth: usize,
    ) -> BoxFragment {
        self.depth_peak = self.depth_peak.max(depth);
        let bfc = self.establishes_bfc(node, style, space.mode);
        // Floats around the box shape what is inside, unless it has a
        // context of its own.
        // So does a clamp on the lines of the context.
        if !bfc && (!self.floats.is_empty() || self.clamp.is_some()) {
            return self.layout_box_anew(node, style, space, depth);
        }
        let key = SpaceKey {
            cb_w: space.cb_w.to_bits(),
            x: space.cb_x.to_bits(),
            y: space.y.to_bits(),
            mode: match space.mode {
                Width::Stretch => (0, 0),
                Width::ShrinkToFit => (1, 0),
                Width::Fixed(w) => (2, w.to_bits()),
            },
            cb_h: space.cb_h.map(f32::to_bits),
            fixed_h: space.fixed_h.map(f32::to_bits),
            soft_h: space.soft_h,
            through: space.through,
            bfc,
        };
        if let Some(fragment) = self.kept_box(node, style, key, depth) {
            return fragment;
        }
        let shrink = self.shrink_depth;
        let waiting = self.out_of_flow.len();
        let (grids, tables) = (self.grid_log.len(), self.table_log.len());
        let overlays = self.overlays.len();
        let outer_shrink = std::mem::replace(&mut self.shrink_peak, shrink);
        let outer_depth = std::mem::replace(&mut self.depth_peak, depth);

        let outer_awaits = std::mem::take(&mut self.awaits_height);

        #[cfg(test)]
        LAID_OUT.with(|count| count.set(count.get() + 1));
        let outer_clamp = self.clamp.take();
        let fragment = self.layout_box_anew(node, style, space, depth);
        self.clamp = outer_clamp;

        let awaits_height = self.awaits_height;
        self.awaits_height |= outer_awaits;
        let reach = self.shrink_peak - shrink;
        self.shrink_peak = self.shrink_peak.max(outer_shrink);
        let below = self.depth_peak - depth;
        self.depth_peak = self.depth_peak.max(outer_depth);
        let grids = own_log(&mut self.grid_log, grids);
        let tables = own_log(&mut self.table_log, tables);
        // Floats that leave the box, or a list drawn over the page: not
        // held by the fragment.
        if (!bfc && !self.floats.is_empty()) || self.overlays.len() != overlays {
            return fragment;
        }
        let kept = Kept {
            space: key,
            style: Arc::clone(style),
            depth,
            shrink,
            reach,
            below,
            fragment: fragment.clone(),
            out_of_flow: self.out_of_flow.get(waiting..).unwrap_or_default().to_vec(),
            grids: grids
                .into_iter()
                .filter_map(|grid| Some((grid, self.grids.get(&grid)?.clone())))
                .collect(),
            tables: tables
                .into_iter()
                .filter_map(|table| Some((table, *self.table_sizes.get(&table)?)))
                .collect(),
            inline_origin: self.inline_origin,
            awaits_height,
            escaping: self.escaping,
            pass: self.cache.pass,
        };
        self.cache.keep(node, kept);
        fragment
    }

    fn kept_box(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        key: SpaceKey,
        depth: usize,
    ) -> Option<BoxFragment> {
        let shrink = self.shrink_depth;
        let pass = self.cache.pass;
        let kept = self
            .cache
            .boxes
            .get_mut(node.index())?
            .iter_mut()
            .find(|kept| {
                kept.space == key
                // The depth of shrink-to-fit passes only matters through its
                // limit: nested boxes of this kind lay their content out
                // twice, one pass deeper the second time.
                && (kept.shrink == shrink
                    || kept.shrink.max(shrink) + kept.reach < MAX_SHRINK_DEPTH)
                && (kept.depth == depth
                    || kept.depth.max(depth) + kept.below + DEPTH_MARGIN < MAX_DEPTH)
                && (Arc::ptr_eq(&kept.style, style) || kept.style == *style)
            })?;
        kept.pass = pass;
        self.shrink_peak = self.shrink_peak.max(shrink + kept.reach);
        self.depth_peak = self.depth_peak.max(depth + kept.below);
        self.inline_origin = kept.inline_origin;
        self.awaits_height |= kept.awaits_height;
        self.escaping = kept.escaping;
        self.out_of_flow
            .extend(kept.out_of_flow.iter().map(|item| OutOfFlow {
                depth: (item.depth + depth).saturating_sub(kept.depth),
                ..item.clone()
            }));
        for (grid, tracks) in &kept.grids {
            self.grids.insert(*grid, tracks.clone());
            self.grid_log.push(*grid);
        }
        for (table, sizes) in &kept.tables {
            self.table_sizes.insert(*table, *sizes);
            self.table_log.push(*table);
        }
        Some(kept.fragment.clone())
    }
}

/// The nodes logged from `start` on, each once: a kept box puts its own back
/// in the log, which would otherwise count them at each level.
fn own_log(log: &mut Vec<NodeId>, start: usize) -> Vec<NodeId> {
    let mut own = log.split_off(start.min(log.len()));
    own.sort_unstable();
    own.dedup();
    log.extend(own.iter().copied());
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boxes laid out for `depth` nested boxes of the styles `styles`, in
    /// turn, around one whose height is a percentage.
    fn work(styles: &[&str], depth: usize) -> usize {
        let open: String = styles
            .iter()
            .cycle()
            .take(depth)
            .map(|style| format!("<div style='{style}'>"))
            .collect();
        let doc = rutilium_html::parse_document(&format!(
            "{open}<i style='height:100%'>x</i><b>y</b>{}",
            "</div>".repeat(depth)
        ));
        let viewport = Viewport {
            width: 800.0,
            height: 600.0,
        };
        let styles = brookite::compute_styles(&doc, &[], viewport);
        let mut text = TextContext::new();
        LAID_OUT.with(|count| count.set(0));
        let _ = crate::layout_document(&doc, &styles, &mut text, viewport, &|_| None);
        LAID_OUT.with(std::cell::Cell::get)
    }

    #[test]
    fn nested_containers_do_not_double_the_work_at_each_level() {
        let column = "display:flex;flex-direction:column;min-height:40%";
        let grown = "display:flex;flex-direction:column;flex:1;min-height:5000px";
        let cases: [&[&str]; 6] = [
            &["display:flex"],
            &["display:flex;min-height:50px"],
            &["display:flex;padding:1px", column],
            &[grown, "display:flex;min-height:50%"],
            &["display:flex", grown, "display:grid;min-height:30px"],
            &[
                "display:flex;align-items:center;max-height:90px",
                "display:block",
            ],
        ];
        for styles in cases {
            let (some, more) = (work(styles, 30), work(styles, 60));
            assert!(more < some * 5, "{styles:?}: {some} then {more}");
        }
    }
}
