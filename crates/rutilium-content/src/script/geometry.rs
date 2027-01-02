//! Géométrie vue des scripts (CSSOM View) : `getBoundingClientRect`,
//! `offsetWidth`, `clientWidth`, `getComputedStyle`…
//!
//! Une lecture de géométrie exige une mise en page à jour : si le document a
//! changé depuis la dernière, le style et la mise en page sont recalculés sur
//! le champ, comme dans un navigateur (« mise en page forcée »). Le résultat
//! est gardé tant que le document et la fenêtre ne changent pas.
//!
//! Le défilement (`scrollTop`, `scrollTo`, `scrollIntoView`, `window.scrollY`…)
//! est tenu par l'arbre de défilement que la page partage avec son moteur
//! de script ; il déplace les rectangles sans redemander de mise en page.
//!
//! LIMITES CONNUES : seul le document de la page est mis en page (pas ceux
//! des cadres) ; le défilement est toujours immédiat (`behavior: "smooth"`
//! est ignoré) ; `getComputedStyle` ne connaît que
//! les propriétés du style calculé de Rutilium et ignore les pseudo-éléments ;
//! `getClientRects` rend un seul rectangle par élément.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anatase::{JsResult, Value, Vm};
use brookite::{
    BorderStyle, Color, ComputedStyle, Display, Float, LineHeight, Size, StyleMap, TextAlign,
};
use rutilium_dom::{Document, NodeId};
use rutilium_layout::{Fragment, Holder, LayoutTree, Rect};
use rutilium_text::TextContext;
use rutilium_text::parley::PositionedLayoutItem;

use super::{CLASS_COMPUTED, arg, css_name, host, node_arg, string, this_node, wrap, wrap_opt};

/// Géométrie relevée après une mise en page.
pub(super) struct Geometry {
    /// Version du document et fenêtre pour lesquelles elle vaut.
    version: u64,
    viewport: (f32, f32),
    /// [`Document::render_version`] at that version, and the attributes the
    /// style sheets read: a later change of a `data-*` or `aria-*`
    /// attribute that no sheet names leaves this geometry valid.
    render_version: u64,
    attributes: Arc<std::collections::HashSet<String>>,
    /// Instant du calcul, si une animation ou une transition y contribuait :
    /// la géométrie ne vaut alors que pour cet instant.
    time: Option<f64>,
    /// Elements whose animations changed since, which the version of the
    /// document does not tell.
    animated: HashSet<NodeId>,
    /// Boîte de bordure de chaque nœud mis en page, en coordonnées de page.
    boxes: HashMap<u32, Rect>,
    /// Rectangle englobant, tel qu'il apparaît dans la fenêtre, de chaque
    /// boîte déplacée par un `transform` ou par un défilement (les siens ou
    /// ceux d'un ancêtre).
    transformed: HashMap<u32, Rect>,
    /// Zones qui découpent leur contenu : largeur et hauteur du contenu,
    /// puis de la partie visible.
    extents: HashMap<u32, (f32, f32, f32, f32)>,
    /// Place in the flow of the sticky boxes that have moved from it.
    unstuck: HashMap<u32, Rect>,
    /// Version du défilement pour laquelle les rectangles ont été relevés.
    measured: Option<u64>,
    /// The layout, kept to read the rectangles again when the scrolling
    /// changes, and to find what is under a point.
    tree: LayoutTree,
    /// Styles calculés.
    styles: StyleMap,
}

fn index(node: NodeId) -> u32 {
    u32::try_from(node.index()).unwrap_or(u32::MAX)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}

/// Rectangles relevés dans l'arbre de fragments.
#[derive(Default)]
struct Collected {
    /// Boîtes de bloc, telles que mises en page.
    boxes: HashMap<u32, Rect>,
    /// Rectangles du texte des éléments en ligne.
    inline: HashMap<u32, Rect>,
    /// Les mêmes, tels qu'ils apparaissent dans la fenêtre.
    inline_visual: HashMap<u32, Rect>,
    /// Rectangles englobants des boîtes transformées ou défilées.
    transformed: HashMap<u32, Rect>,
    /// Étendue du contenu et de la partie visible des zones qui découpent.
    extents: HashMap<u32, (f32, f32, f32, f32)>,
    /// Place in the flow of the sticky boxes that have moved from it.
    unstuck: HashMap<u32, Rect>,
}

/// Compose `inner` après la transformation héritée `outer`.
fn compose(outer: Option<brookite::Affine>, inner: brookite::Affine) -> Option<brookite::Affine> {
    Some(match outer {
        Some(outer) => outer.then_inner(inner),
        None => inner,
    })
}

/// `rect` moved by `shift`.
fn moved(rect: Rect, shift: (f32, f32)) -> Rect {
    Rect {
        x: rect.x + shift.0,
        y: rect.y + shift.1,
        ..rect
    }
}

/// Relève les boîtes de `fragment` ; `matrix` est le déplacement hérité des
/// ancêtres (transformations et défilements), s'il y en a un, et `scroll`
/// donne le défilement de chaque zone. `holder` holds the sticky boxes, and
/// `shift` is how far those around the fragment have moved.
fn collect(
    fragment: &Fragment,
    matrix: Option<brookite::Affine>,
    holder: &Holder,
    shift: (f32, f32),
    scroll: &dyn Fn(u32) -> (f32, f32),
    out: &mut Collected,
) {
    use brookite::Affine;
    match fragment {
        Fragment::Box(b) => {
            let (mut matrix, mut shift) = (matrix, shift);
            // Une boîte fixe ne suit pas le défilement de la fenêtre.
            if holder.is_fixed(b) {
                let (x, y) = scroll(rutilium_compositor::ROOT_SCROLLER);
                if x != 0.0 || y != 0.0 {
                    matrix = compose(matrix, Affine::translate(x, y));
                }
            }
            let (x, y) = holder.shift(b, &|zone| {
                scroll(zone.map_or(rutilium_compositor::ROOT_SCROLLER, crate::scroll_id))
            });
            if x != 0.0 || y != 0.0 {
                if let Some(node) = b.node {
                    out.unstuck.insert(index(node), moved(b.border_box, shift));
                }
                matrix = compose(matrix, Affine::translate(x, y));
                shift = (shift.0 + x, shift.1 + y);
            }
            if let Some(own) = holder.transform(b) {
                matrix = compose(matrix, own);
            }
            let mut inner = matrix;
            if let Some(node) = b.node {
                let place = moved(b.border_box, shift);
                out.boxes
                    .entry(index(node))
                    .and_modify(|rect| *rect = union(*rect, place))
                    .or_insert(place);
                if let Some(matrix) = matrix {
                    let r = b.border_box;
                    let (x, y, w, h) = matrix.bounds(r.x, r.y, r.w, r.h);
                    // Turned one way then back, a box keeps its size.
                    let whole = |v: f32| {
                        let near = (v * 64.0).round() / 64.0;
                        if (v - near).abs() < 1e-4 { near } else { v }
                    };
                    let (x, y, w, h) = (whole(x), whole(y), whole(w), whole(h));
                    let bounds = Rect { x, y, w, h };
                    out.transformed
                        .entry(index(node))
                        .and_modify(|rect| *rect = union(*rect, bounds))
                        .or_insert(bounds);
                }
                if rutilium_layout::clips_content(&b.style) {
                    let port = rutilium_layout::padding_box(b);
                    let (width, height) = rutilium_layout::scrollable_extent(b);
                    out.extents
                        .insert(index(node), (width, height, port.w, port.h));
                    let (x, y) = scroll(crate::scroll_id(node));
                    if x != 0.0 || y != 0.0 {
                        inner = compose(matrix, Affine::translate(-x, -y));
                    }
                }
            }
            let holder = holder.inside(b);
            for child in b.children.iter() {
                collect(child, inner, &holder, shift, scroll, out);
            }
        }
        Fragment::Text(t) => {
            for child in &t.boxes {
                collect(child, matrix, holder, shift, scroll, out);
            }
            for line in t.layout.lines() {
                let metrics = line.metrics();
                for item in line.items() {
                    if let PositionedLayoutItem::GlyphRun(run) = item {
                        let (dx, dy) = t.shifts.of(run.style().brush.node);
                        let rect = Rect {
                            x: t.x + run.offset() + dx,
                            y: t.y + metrics.block_min_coord + dy,
                            w: run.advance(),
                            h: metrics.block_max_coord - metrics.block_min_coord,
                        };
                        let place = moved(rect, shift);
                        let node = run.style().brush.node;
                        out.inline
                            .entry(node)
                            .and_modify(|known| *known = union(*known, place))
                            .or_insert(place);
                        if let Some(matrix) = matrix {
                            let (x, y, w, h) = matrix.bounds(rect.x, rect.y, rect.w, rect.h);
                            let bounds = Rect { x, y, w, h };
                            out.inline_visual
                                .entry(node)
                                .and_modify(|known| *known = union(*known, bounds))
                                .or_insert(bounds);
                        }
                    }
                }
            }
        }
    }
}

/// Relève les rectangles de la mise en page `root` pour le défilement
/// `scroll` et les range dans `geometry`.
fn measure(doc: &Document, geometry: &mut Geometry, scroll: &dyn Fn(u32) -> (f32, f32)) {
    let mut collected = Collected::default();
    if let Some(root) = &geometry.tree.root {
        // Le défilement de la fenêtre déplace toute la page.
        let (x, y) = scroll(rutilium_compositor::ROOT_SCROLLER);
        let matrix = (x != 0.0 || y != 0.0).then(|| brookite::Affine::translate(-x, -y));
        let holder = Holder::window(geometry.viewport);
        collect(root, matrix, &holder, (0.0, 0.0), scroll, &mut collected);
    }
    let Collected {
        mut boxes,
        inline,
        inline_visual,
        mut transformed,
        extents,
        unstuck,
    } = collected;
    // Un élément en ligne n'a pas de boîte : son rectangle est celui de
    // son texte, et celui d'un ancêtre en ligne englobe ses descendants.
    let styles = &geometry.styles;
    let generated = &geometry.tree.generated;
    let spread =
        |from: HashMap<u32, Rect>, into: &mut HashMap<u32, Rect>, blocks: &HashMap<u32, Rect>| {
            for (node, rect) in from {
                // Generated content, whose index may since be that of a node.
                if generated.contains_key(&node) {
                    continue;
                }
                let mut current = doc.id_from_index(node as usize);
                while let Some(id) = current {
                    let key = index(id);
                    if blocks.contains_key(&key) && !inline_only(styles, id) {
                        break;
                    }
                    into.entry(key)
                        .and_modify(|known| *known = union(*known, rect))
                        .or_insert(rect);
                    current = doc.node(id).parent;
                }
            }
        };
    let blocks = boxes.clone();
    spread(inline, &mut boxes, &blocks);
    spread(inline_visual, &mut transformed, &blocks);
    geometry.boxes = boxes;
    geometry.transformed = transformed;
    geometry.extents = extents;
    geometry.unstuck = unstuck;
}

/// True if every change of `doc` since `geometry` was computed is one of a
/// `data-*` or `aria-*` attribute that no style sheet reads: neither the
/// styles nor the layout can differ.
fn unchanged_for_rendering(doc: &rutilium_dom::Document, geometry: &Geometry) -> bool {
    doc.render_version() == geometry.render_version
        && doc
            .quiet_attributes_since(geometry.version)
            .is_some_and(|mut names| names.all(|name| !geometry.attributes.contains(name)))
}

/// True if `new` is `old` itself, and not a layout that looks like it.
fn same_layout(old: Option<&Fragment>, new: Option<&Fragment>) -> bool {
    match (old, new) {
        (Some(Fragment::Box(old)), Some(Fragment::Box(new))) => {
            Arc::ptr_eq(&old.children, &new.children) && old.border_box == new.border_box
        }
        _ => false,
    }
}

/// Géométrie à jour du document de la page, recalculée si besoin.
fn ensure(vm: &mut Vm) -> Option<&Geometry> {
    let h = host(vm)?;
    let version = h.doc.version();
    let viewport = h.viewport;
    let now = h.layout_env.as_ref().map(|env| env.animations.now());
    let doc = &h.doc;
    let fresh = h.geometry.as_mut().is_some_and(|g| {
        if g.version != version && unchanged_for_rendering(doc, g) {
            g.version = version;
        }
        g.version == version
            && g.viewport == viewport
            && (g.time.is_none() || g.time == now)
            && g.animated.is_empty()
    });
    if !fresh {
        let env = h.layout_env.as_ref()?;
        let text = h.text.get_or_insert_with(TextContext::new);
        let (styles, tree, time, attributes) =
            crate::layout_snapshot(&h.doc, env, viewport, text, &mut h.layout_cache);
        // The same layout: what was measured in it still holds.
        let measured = h
            .geometry
            .take()
            .filter(|old| same_layout(old.tree.root.as_ref(), tree.root.as_ref()));
        let (boxes, transformed, extents, unstuck, measured) = match measured {
            Some(old) => (
                old.boxes,
                old.transformed,
                old.extents,
                old.unstuck,
                old.measured,
            ),
            None => Default::default(),
        };
        h.geometry = Some(Geometry {
            version,
            render_version: h.doc.render_version(),
            attributes,
            viewport,
            time,
            animated: HashSet::new(),
            boxes,
            transformed,
            extents,
            unstuck,
            measured,
            tree,
            styles,
        });
    }
    // Les rectangles dépendent du défilement : ils sont relevés de nouveau
    // quand il change, sans refaire la mise en page.
    let scrolling = std::sync::Arc::clone(&h.layout_env.as_ref()?.scrolling);
    let tree = scrolling.lock();
    let scroll_version = tree.version();
    let geometry = h.geometry.as_mut()?;
    if geometry.measured != Some(scroll_version) {
        measure(&h.doc, geometry, &|id| tree.offset(id));
        geometry.measured = Some(scroll_version);
    }
    drop(tree);
    host(vm)?.geometry.as_ref()
}

/// The document of a frame, laid out for the scripts.
pub(super) struct FrameGeometry {
    /// Copy that was laid out: a document of its own.
    copy: Document,
    /// Node of the page behind each node of the copy, by index, and back.
    origin: Vec<Option<NodeId>>,
    copies: HashMap<NodeId, NodeId>,
    /// What the copy looks like, to lay out again only when it changes.
    fingerprint: u64,
    geometry: Geometry,
}

/// A node where it is laid out: in the page, or in the copy of the document
/// of its frame.
struct Seen<'a> {
    doc: &'a Document,
    geometry: &'a Geometry,
    /// The node in `doc`.
    node: NodeId,
    /// See [`FrameGeometry::origin`]; `None` in the page.
    origin: Option<&'a [Option<NodeId>]>,
}

impl Seen<'_> {
    /// The node of the page that `node`, a node of `doc`, stands for.
    fn in_page(&self, node: NodeId) -> Option<NodeId> {
        match self.origin {
            Some(origin) => origin.get(node.index()).copied().flatten(),
            None => Some(node),
        }
    }

    fn border_box(&self) -> Option<Rect> {
        self.geometry.boxes.get(&index(self.node)).copied()
    }

    fn style(&self) -> Option<&Arc<ComputedStyle>> {
        self.geometry.styles.get(self.node)
    }
}

/// The document that `node` is in, if it is that of a frame.
fn frame_document(vm: &mut Vm, node: NodeId) -> Option<NodeId> {
    let h = host(vm)?;
    if h.frames.is_empty() {
        return None;
    }
    let mut root = node;
    loop {
        root = h.doc.ancestors(root).last().unwrap_or(root);
        // Out of a shadow tree, to its host.
        match h.doc.shadow_host(root) {
            Some(host) => root = host,
            None => break,
        }
    }
    h.frames
        .values()
        .any(|frame| frame.document == root)
        .then_some(root)
}

/// Up-to-date geometry of the document `node` is in, the page or a frame.
fn seen(vm: &mut Vm, node: NodeId) -> Option<Seen<'_>> {
    let Some(document) = frame_document(vm, node) else {
        ensure(vm)?;
        let h = host(vm)?;
        return Some(Seen {
            doc: &h.doc,
            geometry: h.geometry.as_ref()?,
            node,
            origin: None,
        });
    };
    ensure_frame(vm, document)?;
    let frame = host(vm)?.frame_geometry.get(&document)?;
    Some(Seen {
        doc: &frame.copy,
        geometry: &frame.geometry,
        node: *frame.copies.get(&node)?,
        origin: Some(&frame.origin),
    })
}

/// Width and height of the window of the frame that shows `document`: none
/// if it has no box.
fn frame_size(vm: &mut Vm, document: NodeId) -> Option<(f32, f32)> {
    let h = host(vm)?;
    let (key, _) = h.frames.iter().find(|(_, f)| f.document == document)?;
    let element = h.doc.id_from_index(*key as usize)?;
    let seen = seen(vm, element)?;
    let (rect, style) = (seen.border_box()?, seen.style()?);
    let borders = style.border_widths();
    let pad = |edge: Size| edge.resolve(rect.w).unwrap_or(0.0);
    let inside = |size: f32, edges: [f32; 4]| (size - edges.iter().sum::<f32>()).max(0.0);
    let padding = style.padding;
    let width = [
        borders.left,
        borders.right,
        pad(padding.left),
        pad(padding.right),
    ];
    let height = [
        borders.top,
        borders.bottom,
        pad(padding.top),
        pad(padding.bottom),
    ];
    Some((inside(rect.w, width), inside(rect.h, height)))
}

/// Width and height of the current window, that of the page or of a frame.
pub(super) fn window_size(vm: &mut Vm) -> (f32, f32) {
    match root_element(vm).and_then(|root| frame_document(vm, root)) {
        // A frame that is no longer shown keeps its last size.
        Some(document) => frame_size(vm, document).unwrap_or_else(|| {
            host(vm)
                .and_then(|h| h.frame_geometry.get(&document))
                .map_or((0.0, 0.0), |frame| frame.geometry.viewport)
        }),
        None => host(vm).map_or((0.0, 0.0), |h| h.viewport),
    }
}

/// Lays out the document of a frame again if it has changed.
///
/// LIMIT: its animations and its transitions do not count.
fn ensure_frame(vm: &mut Vm, document: NodeId) -> Option<()> {
    let viewport = frame_size(vm, document).filter(|(w, h)| *w > 0.0 && *h > 0.0)?;
    let h = host(vm)?;
    let (frame, _) = h.frames.iter().find(|(_, f)| f.document == document)?;
    let frame = *frame;
    let element = h.doc.id_from_index(frame as usize)?;
    let env = h.layout_env.as_ref()?;
    let version = h.doc.version();
    let same = h
        .frame_geometry
        .get(&document)
        .is_some_and(|f| f.geometry.version == version && f.geometry.viewport == viewport);
    if !same {
        let (copy, origin) = h.doc.copy_of_document(document);
        let size = brookite::Viewport {
            width: viewport.0,
            height: viewport.1,
        };
        let fingerprint = crate::fingerprint(&copy, size);
        if let Some(known) = h
            .frame_geometry
            .get_mut(&document)
            .filter(|f| f.fingerprint == fingerprint && f.origin == origin)
        {
            known.geometry.version = version;
        } else {
            let text = h.text.get_or_insert_with(TextContext::new);
            let (styles, tree) = crate::frame_snapshot(&copy, element, env, viewport, text);
            let copies = origin
                .iter()
                .enumerate()
                .filter_map(|(at, node)| Some(((*node)?, copy.id_from_index(at)?)))
                .collect();
            let geometry = Geometry {
                version,
                render_version: 0,
                attributes: Arc::default(),
                viewport,
                animated: HashSet::new(),
                time: None,
                boxes: HashMap::new(),
                transformed: HashMap::new(),
                extents: HashMap::new(),
                unstuck: HashMap::new(),
                measured: None,
                tree,
                styles,
            };
            // Those of the frames that are gone go too.
            let shown: Vec<NodeId> = h.frames.values().map(|f| f.document).collect();
            h.frame_geometry
                .retain(|document, _| shown.contains(document));
            h.frame_geometry.insert(
                document,
                FrameGeometry {
                    copy,
                    origin,
                    copies,
                    fingerprint,
                    geometry,
                },
            );
        }
    }
    let scrolling = env.scrolling.lock();
    let known = h.frame_geometry.get_mut(&document)?;
    if known.geometry.measured != Some(scrolling.version()) {
        let origin = &known.origin;
        measure(&known.copy, &mut known.geometry, &|id| {
            if id == rutilium_compositor::ROOT_SCROLLER {
                return scrolling.offset(frame);
            }
            let node = origin.get(id as usize).copied().flatten();
            node.map_or((0.0, 0.0), |node| scrolling.offset(crate::scroll_id(node)))
        });
        known.geometry.measured = Some(scrolling.version());
    }
    Some(())
}

/// Vrai si `node` est un élément en ligne (sans boîte de bloc à lui).
///
/// One that floats or is out of the flow is a block, and has its own box.
fn inline_only(styles: &StyleMap, node: NodeId) -> bool {
    styles.get(node).is_some_and(|style| {
        style.display == Display::Inline && !style.is_out_of_flow() && style.float == Float::None
    })
}

/// Boîte de bordure de `node`, s'il est mis en page.
fn border_box(vm: &mut Vm, node: NodeId) -> Option<Rect> {
    seen(vm, node)?.border_box()
}

fn style_of(vm: &mut Vm, node: NodeId) -> Option<Arc<ComputedStyle>> {
    seen(vm, node)?.style().cloned()
}

fn number(value: f32) -> Value {
    Value::Number(f64::from(value))
}

/// Objet `DOMRect` de rectangle `rect`.
fn dom_rect(vm: &mut Vm, rect: Rect) -> JsResult {
    let object = Value::Object(vm.new_object());
    for (key, value) in [
        ("x", rect.x),
        ("y", rect.y),
        ("width", rect.w),
        ("height", rect.h),
        ("top", rect.y),
        ("left", rect.x),
        ("right", rect.x + rect.w),
        ("bottom", rect.y + rect.h),
    ] {
        vm.set(&object, key, number(value))?;
    }
    Ok(object)
}

/// Rectangle de `node` tel qu'il apparaît à l'écran, transformations
/// comprises.
fn visual_box(vm: &mut Vm, node: NodeId) -> Option<Rect> {
    let seen = seen(vm, node)?;
    let (geometry, key) = (seen.geometry, index(seen.node));
    geometry
        .transformed
        .get(&key)
        .or_else(|| geometry.boxes.get(&key))
        .copied()
}

/// `elementsUnder(x, y, all)`: the elements of the page painted at a point of
/// the window, the last one first, or that one alone.
pub(super) fn elements_under(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    #[expect(clippy::cast_possible_truncation, reason = "pixels of the window")]
    let (x, y) = (
        vm.to_number(&arg(args, 0))? as f32,
        vm.to_number(&arg(args, 1))? as f32,
    );
    let all = matches!(arg(args, 2), Value::Bool(true));
    ensure(vm);
    let mut nodes = Vec::new();
    if let Some(h) = host(vm)
        && let (Some(geometry), Some(env)) = (&h.geometry, &h.layout_env)
    {
        let scrolling = env.scrolling.lock();
        let offset = |node: Option<NodeId>| {
            scrolling.offset(node.map_or(rutilium_compositor::ROOT_SCROLLER, crate::scroll_id))
        };
        let (left, top) = offset(None);
        let (x, y) = (x + left, y + top);
        let found = if all {
            rutilium_layout::hits(&h.doc, &geometry.tree, x, y, &offset)
        } else {
            nodes.extend(rutilium_layout::hit_test_scrolled(
                &h.doc,
                &geometry.tree,
                x,
                y,
                &offset,
            ));
            Vec::new()
        };
        let mut seen = HashSet::new();
        for node in found {
            if seen.insert(node) {
                nodes.push(node);
            }
            // An inline element has no box: it is under its content.
            for outer in std::iter::successors(Some(node), |node| h.doc.node(*node).parent)
                .take_while(|node| inline_only(&geometry.styles, *node))
            {
                let reached = geometry
                    .styles
                    .get(outer)
                    .is_some_and(|style| style.takes_pointer());
                if reached && seen.insert(outer) {
                    nodes.push(outer);
                }
            }
        }
    }
    let nodes = nodes.into_iter().map(|node| wrap(vm, node)).collect();
    Ok(vm.new_array(nodes))
}

pub(super) fn get_bounding_client_rect(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let rect = visual_box(vm, node).unwrap_or_default();
    dom_rect(vm, rect)
}

pub(super) fn get_client_rects(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let rects = match visual_box(vm, node) {
        Some(rect) => vec![dom_rect(vm, rect)?],
        None => Vec::new(),
    };
    Ok(vm.new_array(rects))
}

/// Identifiant de défilement de `node` : celui de la fenêtre pour l'élément
/// racine.
fn scroller_of(vm: &mut Vm, node: NodeId) -> Option<u32> {
    let h = host(vm)?;
    h.doc.element(node)?;
    let parent = h.doc.node(node).parent;
    if parent == Some(h.doc.root()) {
        return Some(rutilium_compositor::ROOT_SCROLLER);
    }
    // The root of the document of a frame scrolls the frame.
    let frame = h.frames.iter().find(|(_, f)| Some(f.document) == parent);
    Some(frame.map_or_else(|| crate::scroll_id(node), |(element, _)| *element))
}

/// Défilement de `node`.
fn scroll_offset(vm: &mut Vm, node: NodeId) -> (f32, f32) {
    let Some(id) = scroller_of(vm, node) else {
        return (0.0, 0.0);
    };
    host(vm)
        .and_then(|h| h.layout_env.as_ref())
        .map_or((0.0, 0.0), |env| env.scrolling.lock().offset(id))
}

/// Plus grand défilement de `node` d'après la mise en page courante ;
/// `None` s'il ne défile pas.
fn scroll_limit(vm: &mut Vm, node: NodeId) -> Option<(f32, f32)> {
    let id = scroller_of(vm, node)?;
    let window = id == rutilium_compositor::ROOT_SCROLLER || id != crate::scroll_id(node);
    let seen = seen(vm, node)?;
    let (geometry, node) = (seen.geometry, seen.node);
    if window {
        return Some((
            (geometry.tree.width - geometry.viewport.0).max(0.0),
            (geometry.tree.height - geometry.viewport.1).max(0.0),
        ));
    }
    let (width, height, port_w, port_h) = *geometry.extents.get(&index(node))?;
    // `overflow: clip` découpe sans défiler.
    let style = geometry.styles.get(node)?;
    let scrollable = |overflow: brookite::Overflow| {
        !matches!(
            overflow,
            brookite::Overflow::Visible | brookite::Overflow::Clip
        )
    };
    (scrollable(style.overflow_x) || scrollable(style.overflow_y))
        .then_some(((width - port_w).max(0.0), (height - port_h).max(0.0)))
}

/// Fait défiler `node` jusqu'à (`x`, `y`) ; une coordonnée absente garde sa
/// valeur, et `relative` les ajoute au défilement courant.
fn scroll_node(vm: &mut Vm, node: NodeId, x: Option<f64>, y: Option<f64>, relative: bool) {
    let (Some(id), Some(max)) = (scroller_of(vm, node), scroll_limit(vm, node)) else {
        return;
    };
    let (old_x, old_y) = scroll_offset(vm, node);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "décalage en pixels : f32 suffit"
    )]
    let target = |wanted: Option<f64>, old: f32| match wanted {
        Some(value) if value.is_finite() && relative => old + value as f32,
        Some(value) if value.is_finite() => value as f32,
        Some(_) => 0.0,
        None => old,
    };
    let (x, y) = (target(x, old_x), target(y, old_y));
    if let Some(env) = host(vm).and_then(|h| h.layout_env.as_ref()) {
        env.scrolling.lock().scroll_to(id, x, y, max);
    }
}

/// Arguments de `scrollTo` et `scrollBy` : `(x, y)` ou `{ left, top }`.
fn scroll_arguments(vm: &mut Vm, args: &[Value]) -> JsResult<(Option<f64>, Option<f64>)> {
    match args {
        [] => Ok((None, None)),
        [options @ Value::Object(_)] => {
            let mut read = |name: &str| -> JsResult<Option<f64>> {
                let value = vm.get(options, name)?;
                if matches!(value, Value::Undefined) {
                    Ok(None)
                } else {
                    vm.to_number(&value).map(Some)
                }
            };
            Ok((read("left")?, read("top")?))
        }
        [x] => Ok((Some(vm.to_number(x)?), None)),
        [x, y, ..] => Ok((Some(vm.to_number(x)?), Some(vm.to_number(y)?))),
    }
}

/// Élément racine du document de la fenêtre courante, celle de la page ou
/// d'un cadre : il porte son défilement.
fn root_element(vm: &mut Vm) -> Option<NodeId> {
    let h = host(vm)?;
    let document = if h.realm == 0 {
        h.doc.root()
    } else {
        h.frames.values().find(|f| f.realm == h.realm)?.document
    };
    h.doc
        .children(document)
        .find(|n| h.doc.element(*n).is_some())
}

pub(super) fn set_scroll_property(
    vm: &mut Vm,
    node: NodeId,
    key: &str,
    value: &Value,
) -> JsResult<()> {
    let value = vm.to_number(value)?;
    if key == "scrollTop" {
        scroll_node(vm, node, None, Some(value), false);
    } else {
        scroll_node(vm, node, Some(value), None, false);
    }
    Ok(())
}

pub(super) fn element_scroll_to(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let (x, y) = scroll_arguments(vm, args)?;
    scroll_node(vm, node, x, y, false);
    Ok(Value::Undefined)
}

pub(super) fn element_scroll_by(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let (x, y) = scroll_arguments(vm, args)?;
    scroll_node(vm, node, x, y, true);
    Ok(Value::Undefined)
}

pub(super) fn window_scroll_to(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let (x, y) = scroll_arguments(vm, args)?;
    if let Some(root) = root_element(vm) {
        scroll_node(vm, root, x, y, false);
    }
    Ok(Value::Undefined)
}

pub(super) fn window_scroll_by(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let (x, y) = scroll_arguments(vm, args)?;
    if let Some(root) = root_element(vm) {
        scroll_node(vm, root, x, y, true);
    }
    Ok(Value::Undefined)
}

pub(super) fn window_scroll_x(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let x = root_element(vm).map_or(0.0, |root| scroll_offset(vm, root).0);
    Ok(Value::Number(f64::from(x)))
}

pub(super) fn window_scroll_y(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let y = root_element(vm).map_or(0.0, |root| scroll_offset(vm, root).1);
    Ok(Value::Number(f64::from(y)))
}

/// `scrollToFragment()`: brings into view the element that the fragment of the
/// address names, by its `id` or as the `name` of a link; the top of the page
/// for an empty fragment or `#top`. `true` if there is such a place.
pub(super) fn scroll_to_fragment(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let (Some(root), Some(h)) = (root_element(vm), host(vm)) else {
        return Ok(Value::Bool(false));
    };
    let fragment = h.url.fragment().unwrap_or_default().to_owned();
    let decoded = percent_encoding::percent_decode_str(&fragment)
        .decode_utf8_lossy()
        .into_owned();
    let doc = &h.doc;
    let named = |name: &str| {
        let all = || std::iter::once(root).chain(doc.descendants(root));
        let attribute = |node: &NodeId, key: &str| {
            doc.element(*node).and_then(|element| element.attr(key)) == Some(name)
        };
        all().find(|node| attribute(node, "id")).or_else(|| {
            all().find(|node| {
                doc.element(*node).is_some_and(|e| e.is_html("a")) && attribute(node, "name")
            })
        })
    };
    let found = (!fragment.is_empty())
        .then(|| named(&fragment).or_else(|| named(&decoded)))
        .flatten();
    if h.target != found {
        for (node, on) in h
            .target
            .map(|n| (n, false))
            .into_iter()
            .chain(found.map(|n| (n, true)))
        {
            h.doc.set_state(node, rutilium_dom::STATE_TARGET, on);
        }
        h.target = found;
        h.dirty = true;
    }
    if let Some(node) = found {
        let element = wrap(vm, node);
        scroll_into_view(vm, &element, &[])?;
        return Ok(Value::Bool(true));
    }
    let top = fragment.is_empty() || decoded.eq_ignore_ascii_case("top");
    if top {
        scroll_node(vm, root, Some(0.0), Some(0.0), false);
    }
    Ok(Value::Bool(top))
}

/// `scrollIntoView` : chaque zone défilante qui contient l'élément, puis la
/// fenêtre, défile pour l'amener en vue — en haut par défaut, en bas avec
/// `false` ou `{ block: "end" }`, au milieu avec `{ block: "center" }`, et
/// le moins possible avec `{ block: "nearest" }`.
///
/// LIMITE : l'axe horizontal ne défile que si l'élément est hors de vue.
pub(super) fn scroll_into_view(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let block = match args.first() {
        Some(Value::Bool(false)) => "end".to_owned(),
        Some(options @ Value::Object(_)) => {
            let value = vm.get(options, "block")?;
            if matches!(value, Value::Undefined) {
                "start".to_owned()
            } else {
                vm.to_string(&value)?.to_string()
            }
        }
        _ => "start".to_owned(),
    };
    let Some(mut rect) = border_box(vm, node) else {
        return Ok(Value::Undefined);
    };
    // A sticky box is brought into view where the flow puts it.
    if let Some(place) = seen(vm, node).and_then(|seen| {
        let place = seen.geometry.unstuck.get(&index(seen.node));
        place.copied()
    }) {
        rect = place;
    }
    // Position à donner au défilement pour qu'un segment [start, start + size[
    // du contenu soit en vue dans une fenêtre de longueur `port` déjà
    // défilée de `offset`.
    let along = |start: f32, size: f32, port: f32, offset: f32, mode: &str| match mode {
        "end" => start + size - port,
        "center" => start + size / 2.0 - port / 2.0,
        "nearest" => {
            if start < offset {
                start
            } else if start + size > offset + port {
                start + size - port
            } else {
                offset
            }
        }
        _ => start,
    };
    let ancestors: Vec<NodeId> = match host(vm) {
        Some(h) => h.doc.ancestors(node).collect(),
        None => return Ok(Value::Undefined),
    };
    for ancestor in ancestors {
        let is_root = scroller_of(vm, ancestor).is_some_and(|id| id != crate::scroll_id(ancestor));
        let Some(max) = scroll_limit(vm, ancestor) else {
            continue;
        };
        // Origine et taille de la partie visible de la zone.
        let (origin, port) = if is_root {
            let viewport = seen(vm, ancestor).map(|seen| seen.geometry.viewport);
            ((0.0, 0.0), viewport.unwrap_or_default())
        } else {
            let (Some(outer), Some(style)) = (border_box(vm, ancestor), style_of(vm, ancestor))
            else {
                continue;
            };
            let borders = style.border_widths();
            let Some((_, _, port_w, port_h)) = seen(vm, ancestor)
                .and_then(|seen| seen.geometry.extents.get(&index(seen.node)).copied())
            else {
                continue;
            };
            (
                (outer.x + borders.left, outer.y + borders.top),
                (port_w, port_h),
            )
        };
        let (old_x, old_y) = scroll_offset(vm, ancestor);
        let x = along(rect.x - origin.0, rect.w, port.0, old_x, "nearest");
        let y = along(rect.y - origin.1, rect.h, port.1, old_y, &block);
        let Some(id) = scroller_of(vm, ancestor) else {
            continue;
        };
        if let Some(env) = host(vm).and_then(|h| h.layout_env.as_ref()) {
            env.scrolling.lock().scroll_to(id, x, y, max);
        }
        // Pour les zones plus extérieures, l'élément est là où cette zone
        // vient de l'amener.
        let (new_x, new_y) = scroll_offset(vm, ancestor);
        rect.x -= new_x;
        rect.y -= new_y;
    }
    Ok(Value::Undefined)
}

/// Ancêtre par rapport auquel `offsetLeft` et `offsetTop` se mesurent : le
/// plus proche ancêtre positionné, une cellule ou un tableau, sinon `<body>`.
fn offset_parent(doc: &Document, styles: &StyleMap, node: NodeId) -> Option<NodeId> {
    let element = doc.element(node)?;
    if element.is_html("body") || element.is_html("html") {
        return None;
    }
    // Tables and their cells only count for an element in the flow.
    let in_flow = styles
        .get(node)
        .is_none_or(|style| style.position == brookite::Position::Static);
    doc.ancestors(node).find(|ancestor| {
        doc.element(*ancestor).is_some_and(|e| {
            e.is_html("body")
                || styles
                    .get(*ancestor)
                    .is_some_and(|style| style.is_positioned() || style.is_transformed())
                || in_flow && ["table", "td", "th"].iter().any(|name| e.is_html(name))
        })
    })
}

/// Propriété de géométrie `key` de l'élément `node`.
pub(super) fn property(vm: &mut Vm, node: NodeId, key: &str) -> Option<JsResult> {
    if matches!(key, "scrollTop" | "scrollLeft") {
        let (x, y) = scroll_offset(vm, node);
        let value = if key == "scrollTop" { y } else { x };
        return Some(Ok(Value::Number(f64::from(value))));
    }
    let seen = seen(vm, node);
    if key == "offsetParent" {
        let parent = seen.and_then(|seen| {
            seen.border_box()?;
            seen.in_page(offset_parent(seen.doc, &seen.geometry.styles, seen.node)?)
        });
        return Some(Ok(wrap_opt(vm, parent)));
    }
    let Some((seen, rect)) = seen.and_then(|seen| {
        let rect = seen.border_box()?;
        Some((seen, rect))
    }) else {
        return Some(Ok(Value::Number(0.0)));
    };
    let Some(style) = seen.style() else {
        return Some(Ok(Value::Number(0.0)));
    };
    let (doc, geometry, node) = (seen.doc, seen.geometry, seen.node);
    let is_root = doc.node(node).parent == Some(doc.root());
    let viewport = geometry.viewport;
    let borders = style.border_widths();
    // Boîte de marge intérieure : la boîte de bordure moins les bordures.
    let (client_w, client_h) = if is_root {
        viewport
    } else if style.display == Display::Inline {
        (0.0, 0.0)
    } else {
        (
            rect.w - borders.left - borders.right,
            rect.h - borders.top - borders.bottom,
        )
    };
    let value = match key {
        "offsetWidth" => rect.w.round(),
        "offsetHeight" => rect.h.round(),
        "clientWidth" => client_w.round(),
        "clientHeight" => client_h.round(),
        "scrollWidth" | "scrollHeight" => {
            // Étendue du contenu : la boîte de marge intérieure, agrandie
            // jusqu'au bord des descendants qui en débordent vers la droite
            // ou vers le bas.
            if is_root {
                let (shown, whole) = if key == "scrollWidth" {
                    (viewport.0, geometry.tree.width)
                } else {
                    (viewport.1, geometry.tree.height)
                };
                return Some(Ok(number(whole.max(shown).round())));
            }
            // Zone qui découpe : l'étendue de son contenu défilable.
            // (`overflow` ne s'applique pas à un élément en ligne.)
            if let Some((width, height, _, _)) = geometry
                .extents
                .get(&index(node))
                .filter(|_| style.display != Display::Inline)
            {
                let value = if key == "scrollWidth" {
                    *width
                } else {
                    *height
                };
                return Some(Ok(Value::Number(f64::from(value.round()))));
            }
            let (left, top) = (rect.x + borders.left, rect.y + borders.top);
            let (mut right, mut bottom) = (left + client_w, top + client_h);
            for descendant in doc.descendants(node) {
                if let Some(inner) = geometry.boxes.get(&index(descendant)) {
                    right = right.max(inner.x + inner.w);
                    bottom = bottom.max(inner.y + inner.h);
                }
            }
            if key == "scrollWidth" {
                (right - left).round()
            } else {
                (bottom - top).round()
            }
        }
        "clientLeft" => borders.left.round(),
        "clientTop" => borders.top.round(),
        "offsetLeft" | "offsetTop" => {
            // Origine : le bord intérieur de la bordure du parent de décalage.
            // Un `<body>` non positionné compte pour l'origine de la page,
            // comme dans tous les navigateurs.
            let origin = offset_parent(doc, &geometry.styles, node)
                .and_then(|parent| {
                    let parent_style = geometry.styles.get(parent)?;
                    let is_body = doc.element(parent).is_some_and(|e| e.is_html("body"));
                    if is_body && !parent_style.is_positioned() {
                        return None;
                    }
                    let outer = geometry.boxes.get(&index(parent))?;
                    let widths = parent_style.border_widths();
                    Some((outer.x + widths.left, outer.y + widths.top))
                })
                .unwrap_or((0.0, 0.0));
            if key == "offsetLeft" {
                (rect.x - origin.0).round()
            } else {
                (rect.y - origin.1).round()
            }
        }
        _ => return None,
    };
    Some(Ok(number(value)))
}

// ---- getComputedStyle ---------------------------------------------------------------------

pub(super) fn px(value: f32) -> String {
    // Jusqu'à trois décimales, sans zéros inutiles.
    let rounded = (f64::from(value) * 1000.0).round() / 1000.0;
    format!("{rounded}px")
}

/// A number, to six digits after the point.
fn plain_number(value: f32) -> String {
    format!("{}", (f64::from(value) * 1e6).round() / 1e6)
}

pub(super) fn color(value: Color) -> String {
    if value.a == 255 {
        format!("rgb({}, {}, {})", value.r, value.g, value.b)
    } else {
        // Two decimals if they give the same byte, else three (CSSOM).
        let exact = f64::from(value.a) / 255.0;
        let short = (exact * 100.0).round() / 100.0;
        let same = ((short - exact) * 255.0).abs() < 0.5;
        let alpha = if same {
            short
        } else {
            (exact * 1000.0).round() / 1000.0
        };
        format!("rgba({}, {}, {}, {alpha})", value.r, value.g, value.b)
    }
}

fn size(value: Size, base: f32, auto: &str) -> String {
    match value.resolve(base) {
        Some(resolved) => px(resolved),
        None => auto.to_owned(),
    }
}

/// Computed value of a radius: a percentage stays one.
pub(super) fn radius_text(value: Size) -> String {
    match value {
        Size::Percent(percent) => format!("{percent}%"),
        Size::Calc { px, percent } => format!("calc({percent}% + {px}px)"),
        _ => px(value.resolve(0.0).unwrap_or(0.0)),
    }
}

/// True if the children of the box are blocks, whatever their `display`.
fn makes_blocks(style: &ComputedStyle) -> bool {
    !style.legacy_box && (style.flex_container || style.grid_container)
}

/// Computed value of `display`; `item` if the parent is a flex or a grid
/// container. A floating box, one out of the flow and an item are blocks.
fn computed_display(style: &ComputedStyle, item: bool) -> &'static str {
    let block = item || style.is_out_of_flow() || style.float != Float::None;
    if style.clamped_lines().is_some() {
        return "flow-root";
    }
    let inline = style.display == Display::InlineBlock && !block;
    let (inside, inline_inside) = if style.legacy_box {
        ("-webkit-box", "-webkit-inline-box")
    } else if style.flex_container {
        ("flex", "inline-flex")
    } else if style.grid_container {
        ("grid", "inline-grid")
    } else if style.flow_root && style.display == Display::Block {
        ("flow-root", "flow-root")
    } else {
        return match style.display {
            Display::None | Display::Contents | Display::ListItem | Display::Table => {
                display_name(style.display)
            }
            _ if block => "block",
            _ if style.replaced_inline => "inline",
            display => display_name(display),
        };
    };
    if style.display == Display::None {
        "none"
    } else if inline {
        inline_inside
    } else {
        inside
    }
}

fn display_name(display: Display) -> &'static str {
    match display {
        Display::None => "none",
        Display::Block => "block",
        Display::Inline => "inline",
        Display::InlineBlock => "inline-block",
        Display::ListItem => "list-item",
        Display::Flex => "flex",
        Display::Grid => "grid",
        Display::Table => "table",
        Display::TableRowGroup => "table-row-group",
        Display::TableRow => "table-row",
        Display::TableCell => "table-cell",
        Display::TableCaption => "table-caption",
        Display::Contents => "contents",
    }
}

fn border_style_name(style: BorderStyle) -> String {
    format!("{style:?}").to_ascii_lowercase()
}

/// Valeur résolue de la propriété CSS `name` (écrite avec des tirets) pour
/// un élément de style `style`, de boîte de bordure `rect` et dont le bloc
/// conteneur a pour largeur `base`.
/// One function of `filter` as scripts read it; `text` is the colour of a
/// shadow that gives none.
fn filter_text(function: &brookite::Filter<f32>, text: Color) -> String {
    use brookite::Filter;
    match *function {
        Filter::Blur(radius) => format!("blur({radius}px)"),
        Filter::Amount(kind, amount) => format!("{}({amount})", kind.name()),
        Filter::HueRotate(angle) => format!("hue-rotate({}deg)", angle.to_degrees()),
        Filter::DropShadow {
            dx,
            dy,
            blur,
            color: own,
        } => format!(
            "drop-shadow({} {dx}px {dy}px {blur}px)",
            color(own.unwrap_or(text))
        ),
        Filter::Reference(ref address) => {
            format!(
                "url(\"{}\")",
                address.replace('\\', "\\\\").replace('"', "\\\"")
            )
        }
    }
}

/// Liste de noms, ou `default` si elle est vide ou absente.
fn names(list: Option<&[String]>, default: &str) -> String {
    match list {
        Some(list) if !list.is_empty() => list.join(", "),
        _ => default.to_owned(),
    }
}

/// Liste de durées, en secondes ; `0s` si elle est vide ou absente.
fn times(list: Option<&[f32]>) -> String {
    match list {
        Some(list) if !list.is_empty() => list
            .iter()
            .map(|ms| format!("{}s", ms / 1000.0))
            .collect::<Vec<_>>()
            .join(", "),
        _ => "0s".to_owned(),
    }
}

/// Liste de fonctions de temporisation ; `ease` si elle est vide ou absente.
fn easings(list: Option<&[brookite::Easing]>) -> String {
    use brookite::Easing;
    let one = |easing: &Easing| match *easing {
        Easing::Linear => "linear".to_owned(),
        Easing::CubicBezier(0.25, 0.1, 0.25, 1.0) => "ease".to_owned(),
        Easing::CubicBezier(0.42, 0.0, 1.0, 1.0) => "ease-in".to_owned(),
        Easing::CubicBezier(0.0, 0.0, 0.58, 1.0) => "ease-out".to_owned(),
        Easing::CubicBezier(0.42, 0.0, 0.58, 1.0) => "ease-in-out".to_owned(),
        Easing::CubicBezier(x1, y1, x2, y2) => format!("cubic-bezier({x1}, {y1}, {x2}, {y2})"),
        Easing::Steps(count, true) => format!("steps({count}, start)"),
        Easing::Steps(count, false) => format!("steps({count})"),
    };
    match list {
        Some(list) if !list.is_empty() => list.iter().map(one).collect::<Vec<_>>().join(", "),
        _ => "ease".to_owned(),
    }
}

/// Text of a position on one axis.
pub(super) fn position_text(position: brookite::BgPosition<Size>) -> String {
    let Some(offset) = position.offset else {
        return format!("{}%", position.percent);
    };
    let (px, percent) = match offset {
        Size::Px(px) => (px, 0.0),
        Size::Percent(percent) => (0.0, percent),
        Size::Calc { px, percent } => (px, percent),
        other => (other.resolve(0.0).unwrap_or(0.0), 0.0),
    };
    let (px, percent) = if position.from_end {
        (-px, position.percent - percent)
    } else {
        (px, position.percent + percent)
    };
    if px == 0.0 && percent != 0.0 || matches!(offset, Size::Percent(_)) {
        format!("{percent}%")
    } else if percent == 0.0 {
        format!("{px}px")
    } else {
        let sign = if px < 0.0 { '-' } else { '+' };
        format!("calc({percent}% {sign} {}px)", px.abs())
    }
}

fn resolved(style: &ComputedStyle, rect: Option<Rect>, base: f32, name: &str) -> Option<String> {
    let borders = style.border_widths();
    let pad = |edge: Size| edge.resolve(base).unwrap_or(0.0);
    let laid_out = rect.filter(|_| !matches!(style.display, Display::Inline | Display::None));
    let side = |name: &str| match name.rsplit('-').next() {
        Some("top") => 0,
        Some("right") => 1,
        Some("bottom") => 2,
        _ => 3,
    };
    let edge_of = |edges: [f32; 4], name: &str| edges[side(name)];
    Some(match name {
        "text-overflow" => if style.ellipsis { "ellipsis" } else { "clip" }.to_owned(),
        "-webkit-line-clamp" => style
            .line_clamp
            .map_or_else(|| "none".to_owned(), |lines| lines.to_string()),
        "-webkit-box-orient" => if style.box_vertical {
            "vertical"
        } else {
            "horizontal"
        }
        .to_owned(),
        "color" => color(style.color),
        "background-color" => color(style.background_color),
        "stop-color" => color(style.stop_color),
        "stop-opacity" => plain_number(style.stop_opacity),
        "font-size" => px(style.font_size),
        "font-weight" => format!("{}", style.font_weight),
        "font-style" => if style.italic { "italic" } else { "normal" }.to_owned(),
        "font-family" => style.font_family.join(", "),
        "line-height" => match style.line_height {
            LineHeight::Normal => "normal".to_owned(),
            LineHeight::Number(n) => px(n * style.font_size),
            LineHeight::Px(v) => px(v),
        },
        "text-align" => match style.text_align {
            TextAlign::WebkitLeft => "-webkit-left".to_owned(),
            TextAlign::WebkitRight => "-webkit-right".to_owned(),
            TextAlign::WebkitCenter => "-webkit-center".to_owned(),
            other => format!("{other:?}").to_ascii_lowercase(),
        },
        "white-space" => match format!("{:?}", style.white_space).as_str() {
            "PreWrap" => "pre-wrap".to_owned(),
            "PreLine" => "pre-line".to_owned(),
            other => other.to_ascii_lowercase(),
        },
        "box-sizing" => if style.border_box {
            "border-box"
        } else {
            "content-box"
        }
        .to_owned(),
        // The used size is that of the box `box-sizing` names.
        "width" => match laid_out {
            Some(rect) if style.border_box => px(rect.w),
            Some(rect) => px((rect.w
                - borders.left
                - borders.right
                - pad(style.padding.left)
                - pad(style.padding.right))
            .max(0.0)),
            None => size(style.width, base, "auto"),
        },
        "height" => match laid_out {
            Some(rect) if style.border_box => px(rect.h),
            Some(rect) => px((rect.h
                - borders.top
                - borders.bottom
                - pad(style.padding.top)
                - pad(style.padding.bottom))
            .max(0.0)),
            None => size(style.height, base, "auto"),
        },
        "min-width" => match style.min_width {
            Size::Content(keyword) => keyword.name().to_owned(),
            other => size(other, base, "auto"),
        },
        "min-height" => size(style.min_height, base, "auto"),
        "max-width" => match style.max_width {
            Size::Content(keyword) => keyword.name().to_owned(),
            other => size(other, base, "none"),
        },
        "max-height" => size(style.max_height, base, "none"),
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
            let m = style.margin;
            px(edge_of(
                [pad(m.top), pad(m.right), pad(m.bottom), pad(m.left)],
                name,
            ))
        }
        "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
            let p = style.padding;
            px(edge_of(
                [pad(p.top), pad(p.right), pad(p.bottom), pad(p.left)],
                name,
            ))
        }
        "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-right-radius"
        | "border-bottom-left-radius" => {
            let [tl, tr, br, bl] = style.border_radius;
            let (x, y) = match name {
                "border-top-left-radius" => tl,
                "border-top-right-radius" => tr,
                "border-bottom-right-radius" => br,
                _ => bl,
            };
            let (x, y) = (radius_text(x), radius_text(y));
            if x == y { x } else { format!("{x} {y}") }
        }
        "border-radius" => {
            // As short as the shorthand can be written.
            let list = |values: [String; 4]| {
                let mut kept = &values[..];
                if values[3] == values[1] {
                    kept = &values[..3];
                    if values[2] == values[0] {
                        kept = &values[..2];
                        if values[1] == values[0] {
                            kept = &values[..1];
                        }
                    }
                }
                kept.join(" ")
            };
            let x = list(style.border_radius.map(|(x, _)| radius_text(x)));
            let y = list(style.border_radius.map(|(_, y)| radius_text(y)));
            if x == y { x } else { format!("{x} / {y}") }
        }
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => {
            let trimmed = name.trim_end_matches("-width");
            px(edge_of(
                [borders.top, borders.right, borders.bottom, borders.left],
                trimmed,
            ))
        }
        "border-top-style" | "border-right-style" | "border-bottom-style" | "border-left-style" => {
            let s = style.border_style;
            let all = [s.top, s.right, s.bottom, s.left];
            border_style_name(all[side(name.trim_end_matches("-style"))])
        }
        "border-top-color" | "border-right-color" | "border-bottom-color" | "border-left-color" => {
            let c = style.border_color;
            let all = [c.top, c.right, c.bottom, c.left];
            color(all[side(name.trim_end_matches("-color"))].unwrap_or(style.color))
        }
        "position" => style.position_name().to_owned(),
        "top" | "right" | "bottom" | "left" => {
            let inset = style.inset;
            let all = [inset.top, inset.right, inset.bottom, inset.left];
            size(all[side(name)], base, "auto")
        }
        "float" => format!("{:?}", style.float).to_ascii_lowercase(),
        "clear" => format!("{:?}", style.clear).to_ascii_lowercase(),
        "z-index" => style
            .z_index
            .map_or_else(|| "auto".to_owned(), |z| z.to_string()),
        "overflow-x" => format!("{:?}", style.overflow_x).to_ascii_lowercase(),
        "overflow-y" => format!("{:?}", style.overflow_y).to_ascii_lowercase(),
        "transform-style" => if style.preserves_depth {
            "preserve-3d"
        } else {
            "flat"
        }
        .to_owned(),
        "backface-visibility" | "-webkit-backface-visibility" => if style.hides_back {
            "hidden"
        } else {
            "visible"
        }
        .to_owned(),
        "object-fit" => match style.object_fit {
            brookite::ObjectFit::Fill => "fill",
            brookite::ObjectFit::Contain => "contain",
            brookite::ObjectFit::Cover => "cover",
            brookite::ObjectFit::None => "none",
            brookite::ObjectFit::ScaleDown => "scale-down",
        }
        .to_owned(),
        "object-position" => {
            let (x, y) = style.object_position;
            format!("{} {}", position_text(x), position_text(y))
        }
        "container-type" => match style.container_type {
            brookite::ContainerType::Normal => "normal",
            brookite::ContainerType::InlineSize => "inline-size",
            brookite::ContainerType::Size => "size",
        }
        .to_owned(),
        "container" => {
            let name = resolved(style, rect, base, "container-name")?;
            match resolved(style, rect, base, "container-type")? {
                kind if kind == "normal" => name,
                kind => format!("{name} / {kind}"),
            }
        }
        "container-name" => match &style.container_name {
            None => "none".to_owned(),
            Some(names) => names.join(" "),
        },
        "overscroll-behavior-x" => format!("{:?}", style.overscroll_x).to_ascii_lowercase(),
        "overscroll-behavior-y" => format!("{:?}", style.overscroll_y).to_ascii_lowercase(),
        "visibility" => format!("{:?}", style.visibility).to_ascii_lowercase(),
        "pointer-events" => if style.pointer_events { "auto" } else { "none" }.to_owned(),
        "opacity" => plain_number(style.opacity),
        "animation-name" => names(style.animation.as_ref().map(|a| a.names.as_slice()), "none"),
        "animation-duration" => times(style.animation.as_ref().map(|a| a.durations.as_slice())),
        "animation-delay" => times(style.animation.as_ref().map(|a| a.delays.as_slice())),
        "animation-timing-function" => {
            easings(style.animation.as_ref().map(|a| a.easings.as_slice()))
        }
        "animation-iteration-count" => match style.animation.as_ref().map(|a| &a.iterations) {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|n| {
                    if n.is_finite() {
                        format!("{n}")
                    } else {
                        "infinite".to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "1".to_owned(),
        },
        "animation-direction" => match style.animation.as_ref().map(|a| &a.directions) {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|d| match d {
                    brookite::animation::Direction::Normal => "normal",
                    brookite::animation::Direction::Reverse => "reverse",
                    brookite::animation::Direction::Alternate => "alternate",
                    brookite::animation::Direction::AlternateReverse => "alternate-reverse",
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "normal".to_owned(),
        },
        "animation-fill-mode" => match style.animation.as_ref().map(|a| &a.fill_modes) {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|f| match f {
                    brookite::animation::FillMode::None => "none",
                    brookite::animation::FillMode::Forwards => "forwards",
                    brookite::animation::FillMode::Backwards => "backwards",
                    brookite::animation::FillMode::Both => "both",
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "none".to_owned(),
        },
        "animation-play-state" => match style.animation.as_ref().map(|a| &a.paused) {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|paused| if *paused { "paused" } else { "running" })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "running".to_owned(),
        },
        "transition-property" => names(
            style.transition.as_ref().map(|t| t.properties.as_slice()),
            "all",
        ),
        "transition-duration" => times(style.transition.as_ref().map(|t| t.durations.as_slice())),
        "transition-delay" => times(style.transition.as_ref().map(|t| t.delays.as_slice())),
        "transition-behavior" => match style.transition.as_ref().map(|t| &t.discrete) {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|discrete| {
                    if *discrete {
                        "allow-discrete"
                    } else {
                        "normal"
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
            _ => "normal".to_owned(),
        },
        "transition-timing-function" => {
            easings(style.transition.as_ref().map(|t| t.easings.as_slice()))
        }
        "filter" => match style.filter.as_deref() {
            Some(list) => list
                .iter()
                .map(|function| filter_text(function, style.color))
                .collect::<Vec<_>>()
                .join(" "),
            None => "none".to_owned(),
        },
        "transform" => {
            let (w, h) = rect.map_or((0.0, 0.0), |r| (r.w, r.h));
            match style.transform_functions_matrix(w, h) {
                Some(matrix) if !matrix.is_flat() => {
                    format!("matrix3d({})", matrix.0.map(|v| v.to_string()).join(", "))
                }
                Some(matrix) => {
                    let [a, b, c, d, e, f] = matrix.plane().0;
                    format!("matrix({a}, {b}, {c}, {d}, {e}, {f})")
                }
                None => "none".to_owned(),
            }
        }
        "fill" | "stroke" => {
            let paint = if name == "fill" {
                &style.svg.fill
            } else {
                &style.svg.stroke
            };
            match paint {
                brookite::SvgPaint::None => "none".to_owned(),
                brookite::SvgPaint::Color(c) => color(*c),
                brookite::SvgPaint::CurrentColor => color(style.color),
                brookite::SvgPaint::Server(id, None) => format!("url(\"#{id}\")"),
                brookite::SvgPaint::Server(id, Some(fallback)) => {
                    format!("url(\"#{id}\") {}", color(*fallback))
                }
            }
        }
        "stroke-width" => px(style.svg.stroke_width),
        "stroke-dashoffset" => px(style.svg.dash_offset),
        "fill-opacity" => plain_number(style.svg.fill_opacity),
        "stroke-opacity" => plain_number(style.svg.stroke_opacity),
        "stroke-miterlimit" => plain_number(style.svg.miter_limit),
        "fill-rule" => if style.svg.even_odd {
            "evenodd"
        } else {
            "nonzero"
        }
        .to_owned(),
        "stroke-linecap" => match style.svg.line_cap {
            brookite::SvgLineCap::Butt => "butt",
            brookite::SvgLineCap::Round => "round",
            brookite::SvgLineCap::Square => "square",
        }
        .to_owned(),
        "stroke-linejoin" => match style.svg.line_join {
            brookite::SvgLineJoin::Miter => "miter",
            brookite::SvgLineJoin::Round => "round",
            brookite::SvgLineJoin::Bevel => "bevel",
        }
        .to_owned(),
        "stroke-dasharray" => {
            if style.svg.dash_array.is_empty() {
                "none".to_owned()
            } else {
                style
                    .svg
                    .dash_array
                    .iter()
                    .map(|length| px(*length))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        }
        "translate" => {
            let part = |value: Size| match value {
                Size::Percent(p) => format!("{p}%"),
                other => px(other.resolve(0.0).unwrap_or(0.0)),
            };
            match style.translate {
                Some(brookite::TransformFunction::Translate(x, y)) => {
                    if matches!(y, Size::Px(v) if v == 0.0) {
                        part(x)
                    } else {
                        format!("{} {}", part(x), part(y))
                    }
                }
                Some(brookite::TransformFunction::Translate3(x, y, z)) => {
                    if matches!(z, Size::Px(0.0)) {
                        if matches!(y, Size::Px(0.0)) {
                            part(x)
                        } else {
                            format!("{} {}", part(x), part(y))
                        }
                    } else {
                        format!("{} {} {}", part(x), part(y), part(z))
                    }
                }
                _ => "none".to_owned(),
            }
        }
        "rotate" => {
            let degrees =
                |radians: f32| (f64::from(radians.to_degrees()) * 1000.0).round() / 1000.0;
            match style.rotate {
                Some(brookite::TransformFunction::Rotate(radians)) => {
                    format!("{}deg", degrees(radians))
                }
                Some(brookite::TransformFunction::Turn([x, y, z], radians)) => {
                    let axis = match (x == 0.0, y == 0.0, z == 0.0) {
                        (false, true, true) if x > 0.0 => "x".to_owned(),
                        (true, false, true) if y > 0.0 => "y".to_owned(),
                        (true, true, false) if z > 0.0 => {
                            return Some(format!("{}deg", degrees(radians)));
                        }
                        _ => format!("{x} {y} {z}"),
                    };
                    format!("{axis} {}deg", degrees(radians))
                }
                _ => "none".to_owned(),
            }
        }
        "scale" => match style.scale {
            Some(brookite::TransformFunction::Scale(x, y)) if x == y => format!("{x}"),
            Some(brookite::TransformFunction::Scale(x, y)) => format!("{x} {y}"),
            Some(brookite::TransformFunction::Scale3([x, y, 1.0])) if x == y => format!("{x}"),
            Some(brookite::TransformFunction::Scale3([x, y, 1.0])) => format!("{x} {y}"),
            Some(brookite::TransformFunction::Scale3([x, y, z])) => format!("{x} {y} {z}"),
            _ => "none".to_owned(),
        },
        "perspective" | "-webkit-perspective" => style.perspective.map_or("none".to_owned(), px),
        "perspective-origin" | "-webkit-perspective-origin" => {
            let (w, h) = rect.map_or((0.0, 0.0), |r| (r.w, r.h));
            format!(
                "{} {}",
                px(style.perspective_origin.0.resolve(w).unwrap_or(0.0)),
                px(style.perspective_origin.1.resolve(h).unwrap_or(0.0))
            )
        }
        "transform-origin" => {
            let (w, h) = rect.map_or((0.0, 0.0), |r| (r.w, r.h));
            format!(
                "{} {}",
                px(style.transform_origin.0.resolve(w).unwrap_or(0.0)),
                px(style.transform_origin.1.resolve(h).unwrap_or(0.0))
            )
        }
        "aspect-ratio" => match style.aspect_ratio {
            Some(ratio) if style.own_ratio_first => format!("auto {ratio} / 1"),
            Some(ratio) => format!("{ratio} / 1"),
            None => "auto".to_owned(),
        },
        "flex-direction" => match style.flex_direction {
            brookite::FlexDirection::Row => "row",
            brookite::FlexDirection::RowReverse => "row-reverse",
            brookite::FlexDirection::Column => "column",
            brookite::FlexDirection::ColumnReverse => "column-reverse",
        }
        .to_owned(),
        "flex-wrap" => match style.flex_wrap {
            brookite::FlexWrap::NoWrap => "nowrap",
            brookite::FlexWrap::Wrap => "wrap",
            brookite::FlexWrap::WrapReverse => "wrap-reverse",
        }
        .to_owned(),
        "flex-grow" => format!("{}", style.flex_grow),
        "flex-shrink" => format!("{}", style.flex_shrink),
        "flex-basis" => match style.flex_basis {
            None => "content".to_owned(),
            Some(Size::Auto) => "auto".to_owned(),
            Some(Size::Percent(p)) => format!("{p}%"),
            Some(other) => size(other, base, "auto"),
        },
        "order" => style.order.to_string(),
        "row-gap" => size(style.row_gap, base, "normal"),
        "column-gap" => size(style.column_gap, base, "normal"),
        _ => return None,
    })
}

/// `getComputedStyle(element)` : un objet vivant, dont chaque lecture rend la
/// valeur résolue du moment.
pub(super) fn get_computed_style(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let node = node_arg(vm, &arg(args, 0))?;
    let Some(proto) = host(vm).and_then(|h| h.computed_proto) else {
        return Ok(Value::Null);
    };
    Ok(Value::Object(vm.new_host_object(
        proto,
        CLASS_COMPUTED,
        u64::from(index(node)),
    )))
}

/// Valeur de la propriété `name` (avec des tirets) pour le nœud `data`.
/// Propriétés dont la valeur calculée ne dépend d'aucune boîte : les lire
/// ne demande que le calcul des styles, pas la mise en page.
const STYLE_ONLY: &[&str] = &[
    "display",
    "text-overflow",
    "-webkit-line-clamp",
    "-webkit-box-orient",
    "visibility",
    "position",
    "filter",
    "float",
    "opacity",
    "color",
    "background-color",
    "z-index",
    "pointer-events",
    "white-space",
    "text-align",
    "box-sizing",
    "overflow",
    "overflow-x",
    "overflow-y",
    "font-size",
    "font-weight",
    "font-style",
    "font-family",
];

/// Style calculé de `node`, sans mise en page : celui de la géométrie si
/// elle est à jour, sinon un calcul des styles seuls, gardé jusqu'au
/// prochain changement du document.
///
/// Un script qui lit `getComputedStyle(e).display` entre deux écritures
/// (test de visibilité dans une boucle) ne paie ainsi que les styles.
fn style_only(vm: &mut Vm, node: NodeId) -> Option<Arc<ComputedStyle>> {
    if frame_document(vm, node).is_some() {
        return style_of(vm, node);
    }
    let h = host(vm)?;
    let version = h.doc.version();
    let viewport = h.viewport;
    let now = h.layout_env.as_ref().map(|env| env.animations.now());
    if let Some(geometry) = h.geometry.as_ref()
        && geometry.version == version
        && geometry.viewport == viewport
        && (geometry.time.is_none() || geometry.time == now)
        && holds_for(&h.doc, node, &geometry.animated)
    {
        return geometry.styles.get(node).cloned();
    }
    let fresh = h.styles_only.as_ref().is_some_and(|cached| {
        cached.version == version
            && cached.viewport == viewport
            && (cached.time.is_none() || cached.time == now)
            && holds_for(&h.doc, node, &cached.animated)
    });
    if !fresh {
        let env = h.layout_env.as_ref()?;
        let Some((styles, time)) = crate::style_snapshot(&h.doc, env, viewport) else {
            return style_of(vm, node);
        };
        h.styles_only = Some(StylesOnly {
            version,
            viewport,
            time,
            animated: HashSet::new(),
            styles,
        });
    }
    h.styles_only.as_ref()?.styles.get(node).cloned()
}

/// Whether styles computed before the animations of the elements `animated`
/// changed are still those of `node`: it is not one of them, nor inside one.
fn holds_for(doc: &Document, node: NodeId, animated: &HashSet<NodeId>) -> bool {
    animated.is_empty()
        || !std::iter::successors(Some(node), |node| {
            doc.flat_parent(*node).or(doc.node(*node).parent)
        })
        .any(|node| animated.contains(&node))
}

/// The animations of `node` changed: what was computed for it and for what is
/// inside it no longer holds.
pub(super) fn forget_style(h: &mut super::DomHost, node: NodeId) {
    if let Some(styles) = h.styles_only.as_mut() {
        styles.animated.insert(node);
    }
    if let Some(geometry) = h.geometry.as_mut() {
        geometry.animated.insert(node);
    }
}

/// Styles calculés sans mise en page (voir [`style_only`]).
pub(super) struct StylesOnly {
    version: u64,
    viewport: (f32, f32),
    time: Option<f64>,
    /// As in [`Geometry`].
    animated: HashSet<NodeId>,
    styles: StyleMap,
}

fn computed_value(vm: &mut Vm, data: u64, name: &str) -> Option<String> {
    let node = host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)?;
    // Propriété personnalisée : ses jetons, tels que résolus.
    if name.starts_with("--") {
        let style = style_only(vm, node)?;
        return Some(
            style
                .custom
                .get(name)
                .map(|tokens| brookite::custom::serialize(tokens))
                .unwrap_or_default(),
        );
    }
    if super::backgrounds::NAMES.contains(&name) {
        let style = style_only(vm, node)?;
        let h = host(vm)?;
        let base = url::Url::parse(&super::document_base(&h.doc, &h.url)).ok();
        let absolute = |raw: &str| {
            let url = base.as_ref().and_then(|b| crate::style_image_url(raw, b));
            url.map_or_else(|| raw.to_owned(), |url| url.to_string())
        };
        return super::backgrounds::value(&style, name, &absolute);
    }
    if STYLE_ONLY.contains(&name) {
        let style = style_only(vm, node)?;
        if name == "display" {
            let parent = host(vm)?.doc.flat_parent(node);
            let parent = parent.and_then(|parent| style_only(vm, parent));
            let item = parent.is_some_and(|parent| makes_blocks(&parent));
            return Some(computed_display(&style, item).to_owned());
        }
        return resolved(&style, None, 0.0, name);
    }
    let seen = seen(vm, node)?;
    let (rect, style) = (seen.border_box(), seen.style()?);
    // Largeur du bloc conteneur : celle du contenu du parent, à défaut la fenêtre.
    let (doc, geometry, node) = (seen.doc, seen.geometry, seen.node);
    // Pistes d'une grille : leurs tailles utilisées, `none` hors d'une grille.
    if matches!(name, "grid-template-columns" | "grid-template-rows") {
        let sizes = geometry.tree.grids.get(&node).map(|tracks| {
            if name == "grid-template-columns" {
                &tracks.columns
            } else {
                &tracks.rows
            }
        });
        return Some(match sizes {
            Some(sizes) if !sizes.is_empty() => sizes
                .iter()
                .map(|size| px(*size))
                .collect::<Vec<_>>()
                .join(" "),
            _ => "none".to_owned(),
        });
    }
    let base = doc
        .node(node)
        .parent
        .and_then(|parent| {
            let outer = geometry.boxes.get(&index(parent))?;
            let parent_style = geometry.styles.get(parent)?;
            let borders = parent_style.border_widths();
            let pad = |edge: Size| edge.resolve(outer.w).unwrap_or(0.0);
            Some(
                outer.w
                    - borders.left
                    - borders.right
                    - pad(parent_style.padding.left)
                    - pad(parent_style.padding.right),
            )
        })
        .unwrap_or(geometry.viewport.0);
    // An inline box that is made a block has a width and a height.
    if style.display == Display::Inline {
        let parent = doc.flat_parent(node);
        let parent = parent.and_then(|parent| geometry.styles.get(parent));
        let item = parent.is_some_and(|parent| makes_blocks(parent));
        if computed_display(style, item) == "block" {
            let mut block = ComputedStyle::clone(style);
            block.display = Display::Block;
            return resolved(&block, rect, base, name);
        }
    }
    resolved(style, rect, base, name)
}

/// Propriétés qu'un style calculé énumère (`length`, rangs, `item`) :
/// celles que [`resolved`] sait rendre, par ordre alphabétique.
///
/// LIMITE : les navigateurs énumèrent toutes les propriétés longues qu'ils
/// connaissent ; ici seulement celles dont la valeur est servie.
const COMPUTED_NAMES: &[&str] = &[
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-name",
    "animation-play-state",
    "animation-timing-function",
    "aspect-ratio",
    "background-attachment",
    "background-clip",
    "background-color",
    "background-image",
    "background-origin",
    "background-position-x",
    "background-position-y",
    "background-repeat",
    "background-size",
    "border-bottom-color",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "border-bottom-style",
    "border-bottom-width",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-top-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-top-style",
    "border-top-width",
    "bottom",
    "box-shadow",
    "box-sizing",
    "clear",
    "color",
    "column-gap",
    "container-name",
    "container-type",
    "display",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flex-basis",
    "flex-direction",
    "flex-grow",
    "flex-shrink",
    "flex-wrap",
    "float",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "left",
    "letter-spacing",
    "line-height",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "mask-image",
    "mask-position",
    "mask-size",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "object-fit",
    "object-position",
    "opacity",
    "order",
    "overflow-wrap",
    "overflow-x",
    "overflow-y",
    "overscroll-behavior-x",
    "overscroll-behavior-y",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "perspective",
    "perspective-origin",
    "pointer-events",
    "position",
    "right",
    "rotate",
    "row-gap",
    "scale",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-align",
    "text-indent",
    "text-overflow",
    "text-transform",
    "top",
    "transform",
    "transform-origin",
    "transform-style",
    "transition-behavior",
    "transition-delay",
    "transition-duration",
    "transition-property",
    "transition-timing-function",
    "translate",
    "vertical-align",
    "visibility",
    "white-space",
    "width",
    "word-break",
    "word-spacing",
    "z-index",
    "-webkit-box-orient",
    "-webkit-line-clamp",
];

/// Propriété `key` d'un objet rendu par `getComputedStyle`.
pub(super) fn computed_property(vm: &mut Vm, data: u64, key: &str) -> Option<JsResult> {
    if matches!(
        key,
        "getPropertyValue" | "constructor" | "toString" | "item"
    ) {
        return None;
    }
    if key == "length" {
        return Some(Ok(super::number(COMPUTED_NAMES.len())));
    }
    if let Ok(rank) = key.parse::<usize>() {
        return COMPUTED_NAMES.get(rank).map(|name| string(name));
    }
    let name = css_name(key);
    computed_value(vm, data, &name).map(|value| string(&value))
}

/// `getPropertyValue(nom)` d'un objet rendu par `getComputedStyle`.
pub(super) fn computed_get_property_value(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 0))?.to_ascii_lowercase();
    let data = vm
        .host_data(this)
        .filter(|(class, _)| *class == CLASS_COMPUTED)
        .map(|(_, data)| data);
    let value = data.and_then(|data| computed_value(vm, data, &name));
    string(&value.unwrap_or_default())
}
