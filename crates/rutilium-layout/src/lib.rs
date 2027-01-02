//! Mise en page de Rutilium.
//!
//! Même principe que LayoutNG dans Blink : chaque nœud est mis en page à
//! partir d'un espace de contraintes (largeur disponible, position) et produit
//! un [`Fragment`] immuable. Les coordonnées des fragments sont absolues, en
//! pixels CSS, depuis le coin supérieur gauche de la page.
//!
//! LIMITES CONNUES (suivies dans `conformance/`) :
//! - pour `flex` et `grid`, voir les modules [`flex`] et [`grid`] ;
//! - tableaux : voir le module [`table`] ; des cellules hors de tout tableau s'empilent ;
//! - pas de flottants (`float`) ; `position: sticky` est mis en page comme `relative` sans décalage, et retenu dans la
//!   partie visible à la composition ([`Sticky`]) ;
//! - une boîte positionnée est peinte après le contenu de son bloc conteneur,
//!   sans tenir compte de `z-index` ;
//! - un élément en ligne contenant un bloc est traité comme un bloc ;
//! - les boîtes en ligne n'ont ni bordure ni marge interne (seul leur fond est peint) ;
//! - une hauteur en pourcentage n'est résolue que si la hauteur du bloc
//!   conteneur est imposée (sinon elle vaut `auto`).

mod cache;
mod controls;
mod ellipsis;
mod find;
mod flex;
mod floats;
mod grid;
mod hit;
mod limits;
mod margins;
mod missing;
mod selection;
mod stacking;
mod sticky;
mod table;
mod window;

pub use cache::LayoutCache;
pub use controls::{PASSWORD_MASK, area_caret_at, field_caret_at};
pub use ellipsis::{Cuts, LineCut};
pub use find::{MAX_MATCHES, TextMatch, clip_around, find_matches, find_text};
pub use hit::{ScrollOffsets, hit_test, hit_test_scrolled, hits};
pub use selection::{TextSelection, select_all, select_between, select_word};
pub use stacking::{Adopted, Layer, Order, layers, makes_context, stacks};
pub use sticky::{Holder, STILL, Sticky, content_box};
pub use window::window_overflow;

use std::fmt::Write as _;
use std::sync::Arc;

use brookite::{
    ComputedStyle, Display, Edges, LineHeight, ListStyle, Overflow, Position, Size, SizeKeyword,
    StyleMap, TextAlign, Viewport, Visibility, WhiteSpace,
};
use rutilium_dom::{Document, NodeData, NodeId};
use rutilium_text::parley::{
    Alignment, AlignmentOptions, BreakReason, FontFamily, FontStyle, FontWeight, InlineBox,
    InlineBoxKind, LineHeight as ParleyLineHeight, PositionedLayoutItem, TextStyle, TextWrapMode,
    VerticalAlign, WhiteSpaceCollapse,
};
use rutilium_text::{TextBrush, TextContext, TextLayout, css_font_family};

use margins::{Margins, Strut};

/// Profondeur maximale de l'arbre mis en page. Au-delà, les descendants sont
/// ignorés : la récursion (donc la pile) reste bornée même face à un document
/// hostile. Blink applique la même borne (512) dès l'analyse.
///
/// Chaque niveau coûte environ 4 Kio de pile : la profondeur maximale en
/// demande un peu plus de 2 Mio. Les binaires qui mettent en page sur leur
/// fil principal sont liés avec une pile de 16 Mio (voir
/// `crates/rutilium/build.rs`) ; un fil créé pour cela doit en demander autant.
const MAX_DEPTH: usize = 512;

/// Profondeur maximale d'imbrication de boîtes « ajustées au contenu » pour
/// lesquelles on refait une passe ; borne le coût à 2^8 passes au pire.
const MAX_SHRINK_DEPTH: usize = 8;

/// Width given to a box to measure its content without a limit.
const UNLIMITED: f32 = 1.0e6;

/// Rectangle en pixels CSS.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    /// Abscisse du bord gauche.
    pub x: f32,
    /// Ordonnée du bord supérieur.
    pub y: f32,
    /// Largeur.
    pub w: f32,
    /// Hauteur.
    pub h: f32,
}

impl Rect {
    /// Vrai si le point est dans le rectangle.
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// The same rectangle with its edges on whole pixels, where a box is
    /// painted: an edge between two pixels would be blurred. What is thinner
    /// than a pixel still shows.
    #[must_use]
    pub fn snapped(&self) -> Self {
        let near = |value: f32| (value + 0.5).floor();
        let size = |start: f32, size: f32| {
            let snapped = near(start + size) - near(start);
            if snapped < 1.0 && size > 1.0 / 16.0 {
                1.0
            } else {
                snapped
            }
        };
        Self {
            x: near(self.x),
            y: near(self.y),
            w: size(self.x, self.w),
            h: size(self.y, self.h),
        }
    }
}

/// Fragment de boîte (bloc, cellule, boîte en ligne-bloc…).
#[derive(Clone)]
pub struct BoxFragment {
    /// Nœud d'origine (`None` pour une boîte anonyme).
    pub node: Option<NodeId>,
    /// Style calculé.
    pub style: Arc<ComputedStyle>,
    /// Boîte de bordure.
    pub border_box: Rect,
    /// Fragments enfants, dans l'ordre de peinture. Shared: a fragment kept
    /// from one layout to the next is not copied.
    pub children: Arc<Vec<Fragment>>,
    /// Node of a box of generated content, which the document does not know:
    /// `node` is `None`, see [`LayoutTree::forget_nodes_from`]. It only tells
    /// the place of the box in [`LayoutTree::order`].
    pub forgotten: Option<NodeId>,
    /// The box is out of the flow, and its fragment is not in that of its
    /// parent: the depth of what holds it is not for it.
    pub adrift: bool,
}

impl BoxFragment {
    /// Rank of the box in the document, from [`LayoutTree::order`]; the
    /// highest one for a box that stands for no node.
    #[must_use]
    pub fn rank(&self, order: &[u32]) -> u32 {
        self.node
            .or(self.forgotten)
            .and_then(|node| order.get(node.index()).copied())
            .unwrap_or(u32::MAX)
    }
}

/// Fragment de texte : un contexte de mise en forme en ligne complet.
#[derive(Clone)]
pub struct TextFragment {
    /// Origine (coin supérieur gauche) de la mise en page.
    pub x: f32,
    /// Origine (coin supérieur gauche) de la mise en page.
    pub y: f32,
    /// Lignes coupées et alignées.
    pub layout: Arc<TextLayout>,
    /// Texte mis en forme, dans les indices d'octets de `layout` ; vide pour
    /// un texte qui n'appartient pas au document (puce de liste).
    pub text: String,
    /// Vrai si le bloc garde les blancs de `text` tels quels (`white-space:
    /// pre`) ; sinon ils sont fusionnés à l'affichage.
    pub preserves_space: bool,
    /// Boîtes en ligne-bloc placées dans ce texte.
    pub boxes: Vec<Fragment>,
    /// Border boxes of the inline elements of this text that have a
    /// background or a border: one per line the element occupies, in
    /// document order (an element before those it contains). They carry no
    /// children; they are painted under the text.
    pub decorations: Vec<BoxFragment>,
    /// Border boxes of the inline elements of this text, one per line that
    /// each occupies, from the origin of the text. Those of generated content
    /// have the index of a node that the document may not know.
    pub elements: Arc<[(NodeId, Rect)]>,
    /// Lines cut short, if any.
    pub cuts: Cuts,
    /// Offsets of the inline elements in `position: relative`.
    pub shifts: Shifts,
    /// The hint of an empty field: it does not move the baseline.
    pub hint: bool,
}

/// How far `position: relative` moves the text of inline elements from its
/// place in the lines, by the index of the element that holds it directly.
#[derive(Clone, Debug, Default)]
pub struct Shifts(Option<Arc<std::collections::HashMap<u32, (f32, f32)>>>);

impl Shifts {
    /// Offset of the text of the element of index `node`.
    #[must_use]
    pub fn of(&self, node: u32) -> (f32, f32) {
        self.0
            .as_ref()
            .and_then(|shifts| shifts.get(&node).copied())
            .unwrap_or_default()
    }
}

/// Résultat de la mise en page d'un nœud.
#[derive(Clone)]
pub enum Fragment {
    /// Boîte.
    Box(BoxFragment),
    /// Texte.
    Text(Box<TextFragment>),
}

impl Fragment {
    fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Self::Box(b) => {
                b.border_box.x += dx;
                b.border_box.y += dy;
                for c in Arc::make_mut(&mut b.children) {
                    c.translate(dx, dy);
                }
            }
            Self::Text(t) => {
                t.x += dx;
                t.y += dy;
                for c in &mut t.boxes {
                    c.translate(dx, dy);
                }
                for d in &mut t.decorations {
                    d.border_box.x += dx;
                    d.border_box.y += dy;
                }
            }
        }
    }
}

impl std::fmt::Debug for Fragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Box(b) => f
                .debug_struct("Box")
                .field("node", &b.node)
                .field("border_box", &b.border_box)
                .field("children", &b.children)
                .finish(),
            Self::Text(t) => f
                .debug_struct("Text")
                .field("x", &t.x)
                .field("y", &t.y)
                .field("width", &t.layout.width())
                .field("height", &t.layout.height())
                .field("lines", &t.layout.len())
                .finish(),
        }
    }
}

/// Pistes d'un conteneur en grille, une fois dimensionnées.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridTracks {
    /// Largeur de chaque colonne.
    pub columns: Vec<f32>,
    /// Hauteur de chaque rangée.
    pub rows: Vec<f32>,
    /// Largeur de contenu de la grille : ses colonnes sans contrainte.
    pub max_content: f32,
    /// Width of the columns when nothing lets them grow past their minimum;
    /// `None` when their number depends on the width.
    pub min_content: Option<f32>,
}

/// Page mise en page.
#[derive(Clone, Debug)]
pub struct LayoutTree {
    /// Pistes de chaque conteneur en grille.
    pub grids: std::collections::HashMap<NodeId, GridTracks>,
    /// Fragment de l'élément racine (`None` si le document est vide ou `display: none`).
    pub root: Option<Fragment>,
    /// Largeur du contenu (au moins celle de la fenêtre).
    pub width: f32,
    /// Hauteur du contenu.
    pub height: f32,
    /// Width and height of the window the page was laid out for.
    pub viewport: (f32, f32),
    /// Rang de chaque nœud dans l'ordre du document (arbre aplati), par
    /// index de nœud ; `u32::MAX` pour un nœud hors du document. La peinture
    /// s'en sert pour ordonner les boîtes positionnées, que la mise en page
    /// range sous leur bloc conteneur et non à leur place dans l'arbre.
    pub order: Order,
    /// `overflow` of the window, see [`window_overflow`].
    pub overflow: (Overflow, Overflow),
    /// Nodes of the generated content that the document does not know, by
    /// index, and the element of the document each belongs to.
    pub generated: std::collections::HashMap<u32, NodeId>,
    /// The `<body>` of the document, child of the root element: the canvas
    /// takes its background when the root element has none.
    pub body: Option<NodeId>,
}

impl LayoutTree {
    /// Rend anonyme toute boîte dont le nœud a un index d'au moins `len`,
    /// et oublie ce qui se rapporte à ces nœuds. Sert quand la mise en page
    /// a porté sur une copie du document augmentée de nœuds (le contenu
    /// généré) que le document d'origine ne connaît pas.
    pub fn forget_nodes_from(&mut self, len: usize) {
        if let Some(root) = &mut self.root
            && let Some(new) = without_nodes(root, len)
        {
            *root = new;
        }
        self.grids.retain(|node, _| node.index() < len);
    }
}

/// `fragment` where the boxes whose node has an index of at least `len` are
/// anonymous; `None` if it holds none, and can stay shared as it is.
fn without_nodes(fragment: &Fragment, len: usize) -> Option<Fragment> {
    let foreign = |b: &BoxFragment| b.node.is_some_and(|node| node.index() >= len);
    let inside = |fragments: &[Fragment]| {
        let mut changed: Option<Vec<Fragment>> = None;
        for (index, child) in fragments.iter().enumerate() {
            if let Some(new) = without_nodes(child, len)
                && let Some(slot) = changed
                    .get_or_insert_with(|| fragments.to_vec())
                    .get_mut(index)
            {
                *slot = new;
            }
        }
        changed
    };
    match fragment {
        Fragment::Box(b) => {
            let children = inside(&b.children);
            if children.is_none() && !foreign(b) {
                return None;
            }
            Some(Fragment::Box(BoxFragment {
                forgotten: b.forgotten.or(b.node.filter(|_| foreign(b))),
                adrift: b.adrift,
                node: b.node.filter(|_| !foreign(b)),
                style: Arc::clone(&b.style),
                border_box: b.border_box,
                children: children.map_or_else(|| Arc::clone(&b.children), Arc::new),
            }))
        }
        Fragment::Text(t) => {
            let boxes = inside(&t.boxes);
            if boxes.is_none() && !t.decorations.iter().any(foreign) {
                return None;
            }
            let mut text = t.clone();
            if let Some(boxes) = boxes {
                text.boxes = boxes;
            }
            for d in &mut text.decorations {
                if foreign(d) {
                    d.node = None;
                }
            }
            Some(Fragment::Text(text))
        }
    }
}

/// Taille intrinsèque d'un élément remplacé (image), si elle est connue.
///
/// [`MISSING_IMAGE`] for an image that failed or that has no address.
pub type IntrinsicSize<'a> = &'a dyn Fn(NodeId) -> Option<(f32, f32)>;

/// Met en page `doc` pour une fenêtre `viewport`.
pub fn layout_document(
    doc: &Document,
    styles: &StyleMap,
    text: &mut TextContext,
    viewport: Viewport,
    intrinsic: IntrinsicSize<'_>,
) -> LayoutTree {
    let mut cache = LayoutCache::default();
    layout_document_cached(doc, styles, text, viewport, intrinsic, &mut cache)
}

/// Size given for an image that is not to come: its text stands for it.
pub const MISSING_IMAGE: (f32, f32) = (-1.0, -1.0);

/// Like [`layout_document`], but takes from `cache` the boxes that are still
/// what they were. [`LayoutCache::prepare`] must have been called with the
/// document to lay out, styles and sizes included.
pub fn layout_document_cached(
    doc: &Document,
    styles: &StyleMap,
    text: &mut TextContext,
    viewport: Viewport,
    intrinsic: IntrinsicSize<'_>,
    cache: &mut LayoutCache,
) -> LayoutTree {
    text.shaped.next_pass();
    cache.begin(doc.len());
    let mut engine = Engine {
        doc,
        styles,
        text,
        intrinsic,
        block_child_cache: vec![None; doc.len()],
        shrink_depth: 0,
        shrink_peak: 0,
        out_of_flow: Vec::new(),
        overlays: Vec::new(),
        inline_origin: (0.0, 0.0),
        room_h: None,
        awaits_height: false,
        open: margins::Open::default(),
        strut: margins::Strut::default(),
        escaping: margins::Margins::default(),
        tops: std::collections::HashMap::new(),
        clamp: None,
        grids: std::collections::HashMap::new(),
        floats: Vec::new(),
        line_trials: 0,
        line_start: None,
        tables: std::collections::HashMap::new(),
        table_sizes: std::collections::HashMap::new(),
        cell_sizes: std::collections::HashMap::new(),
        control_widths: std::collections::HashMap::new(),
        limits: std::collections::HashMap::new(),
        missing: std::collections::HashMap::new(),
        cache,
        depth_peak: 0,
        grid_log: Vec::new(),
        table_log: Vec::new(),
    };
    engine.measure_controls();
    engine.replace_missing_images();
    engine.measure_limits(viewport.width);
    let root = doc
        .children(doc.root())
        .find(|n| doc.element(*n).is_some())
        .and_then(|n| Some((n, styles.get(n)?)))
        .filter(|(_, style)| style.display != Display::None)
        .map(|(node, style)| {
            let margin_top = px(style.margin.top, viewport.width);
            let space = Space {
                cb_w: viewport.width,
                cb_x: 0.0,
                y: margin_top,
                mode: Width::Stretch,
                cb_h: Some(viewport.height),
                fixed_h: None,
                soft_h: false,
                through: false,
            };
            let mut root = engine.layout_box(node, style, space, 0);
            // Bloc conteneur initial : les boîtes fixes, et les boîtes
            // absolues sans ancêtre positionné, se placent dans la fenêtre.
            let initial = Rect {
                x: 0.0,
                y: 0.0,
                w: viewport.width,
                h: viewport.height,
            };
            // A box placed here may hold fixed boxes of its own, which wait
            // for the viewport in their turn.
            loop {
                let pending = std::mem::take(&mut engine.out_of_flow);
                if pending.is_empty() {
                    break;
                }
                for item in pending {
                    let placed = engine.layout_out_of_flow(item, initial, None);
                    Arc::make_mut(&mut root.children).push(placed);
                }
            }
            // Par-dessus tout le reste.
            if !engine.overlays.is_empty() {
                Arc::make_mut(&mut root.children).append(&mut engine.overlays);
            }
            root
        });
    let height = root.as_ref().map_or(0.0, |b| {
        b.border_box.y + b.border_box.h + px(b.style.margin.bottom, viewport.width)
    });
    let order = Order::of(doc, styles);
    let reach = root.as_ref().map_or((0.0, 0.0), window::extent);
    LayoutTree {
        order,
        body: window::body_of(doc),
        overflow: (Overflow::Visible, Overflow::Visible),
        grids: engine.grids,
        root: root.map(Fragment::Box),
        width: reach.0.max(viewport.width),
        height: reach.1.max(height),
        viewport: (viewport.width, viewport.height),
        generated: std::collections::HashMap::new(),
    }
}

/// Transformation (`transform`) de la boîte `b`, en coordonnées de page ;
/// `None` si elle n'est pas transformée.
#[must_use]
pub fn box_transform(b: &BoxFragment) -> Option<brookite::Affine> {
    use brookite::Affine;
    let rect = b.border_box;
    let local = b.style.transform_matrix(rect.w, rect.h)?;
    Some(
        Affine::translate(rect.x, rect.y)
            .then_inner(local)
            .then_inner(Affine::translate(-rect.x, -rect.y)),
    )
}

/// Vrai si la boîte découpe son contenu (`overflow` autre que `visible`).
#[must_use]
pub fn clips_content(style: &ComputedStyle) -> bool {
    style.overflow_x != brookite::Overflow::Visible
        || style.overflow_y != brookite::Overflow::Visible
}

/// Boîte de marge intérieure de `b` : sa boîte de bordure moins les bordures.
#[must_use]
pub fn padding_box(b: &BoxFragment) -> Rect {
    let bw = b.style.border_widths();
    Rect {
        x: b.border_box.x + bw.left,
        y: b.border_box.y + bw.top,
        w: (b.border_box.w - bw.left - bw.right).max(0.0),
        h: (b.border_box.h - bw.top - bw.bottom).max(0.0),
    }
}

/// Where `b` lets its content show: its padding box, without limit on an axis
/// whose `overflow` is `visible`, next to `clip` on the other.
#[must_use]
pub fn clip_rect(b: &BoxFragment) -> Rect {
    const FAR: f32 = 1.0e5;
    let mut rect = padding_box(b);
    if b.style.overflow_x == brookite::Overflow::Visible {
        (rect.x, rect.w) = (rect.x - FAR, rect.w + 2.0 * FAR);
    }
    if b.style.overflow_y == brookite::Overflow::Visible {
        (rect.y, rect.h) = (rect.y - FAR, rect.h + 2.0 * FAR);
    }
    rect
}

/// Taille du contenu défilable de `b`, mesurée depuis le coin de sa boîte de
/// marge intérieure : au moins cette boîte, agrandie jusqu'au bord des
/// descendants qui en débordent vers la droite ou vers le bas.
///
/// LIMITE : les transformations des descendants ne sont pas prises en compte.
#[must_use]
pub fn scrollable_extent(b: &BoxFragment) -> (f32, f32) {
    fn reach(fragment: &Fragment, right: &mut f32, bottom: &mut f32) {
        match fragment {
            Fragment::Box(b) => {
                // Une boîte fixe tient à la fenêtre, pas à ce contenu.
                if b.style.position == Position::Fixed {
                    return;
                }
                *right = right.max(b.border_box.x + b.border_box.w);
                *bottom = bottom.max(b.border_box.y + b.border_box.h);
                if !clips_content(&b.style) {
                    for child in b.children.iter() {
                        reach(child, right, bottom);
                    }
                }
            }
            Fragment::Text(t) => {
                *right = right.max(t.x + t.layout.width());
                *bottom = bottom.max(t.y + t.layout.height());
                for child in &t.boxes {
                    reach(child, right, bottom);
                }
            }
        }
    }
    let port = padding_box(b);
    let (mut right, mut bottom) = (port.x + port.w, port.y + port.h);
    for child in b.children.iter() {
        reach(child, &mut right, &mut bottom);
    }
    (right - port.x, bottom - port.y)
}

#[derive(Clone, Copy, PartialEq)]
enum Width {
    /// Occupe la largeur disponible (bloc dans le flux).
    Stretch,
    /// S'ajuste au contenu (ligne-bloc).
    ShrinkToFit,
    /// Largeur de contenu imposée par le parent (cellule de tableau).
    Fixed(f32),
}

/// Espace de contraintes d'une boîte : son bloc conteneur et ce que le
/// parent lui impose.
#[derive(Clone, Copy)]
struct Space {
    /// Largeur de la boîte de contenu du bloc conteneur.
    cb_w: f32,
    /// Abscisse de la boîte de contenu du bloc conteneur.
    cb_x: f32,
    /// Ordonnée du bord supérieur de bordure de la boîte.
    y: f32,
    /// Règle de calcul de la largeur.
    mode: Width,
    /// Hauteur du bloc conteneur, si elle est imposée (pour les pourcentages).
    cb_h: Option<f32>,
    /// Hauteur de contenu imposée par le parent (boîte positionnée étirée).
    fixed_h: Option<f32>,
    /// `fixed_h` comes from the content (an item of a column without a
    /// height): the percentages inside do not refer to it.
    soft_h: bool,
    /// The box is an inline one that a block breaks: it is laid out as a
    /// block, but percentage heights inside refer to what is around it.
    through: bool,
}

/// Boîte hors flux (`position: absolute` ou `fixed`) en attente de son bloc
/// conteneur.
#[derive(Clone)]
struct OutOfFlow {
    node: NodeId,
    style: Arc<ComputedStyle>,
    /// Position statique : celle qu'aurait la boîte dans le flux.
    static_x: f32,
    static_y: f32,
    /// Where the box stands in the room that its parent gives it, along each
    /// axis: the static position is the start of that room.
    settled: [Settled; 2],
    depth: usize,
}

/// Static alignment of a box out of flow in a flex or grid container: as if it
/// were the only item there (CSS Flexbox §4.1, CSS Grid §9.2).
#[derive(Clone, Copy, Default)]
struct Settled {
    /// Share of the free space before the box.
    share: f32,
    /// The box does not go out of its containing block.
    safe: bool,
    /// Size of the room.
    room: f32,
}

impl Settled {
    /// Alignment in a room of size `room`, along an axis that the container
    /// may turn around (see [`brookite::Alignment::along`]).
    fn new(alignment: brookite::Alignment, horizontal: bool, reversed: bool, room: f32) -> Self {
        use brookite::Alignment as A;
        let safe = matches!(alignment, A::SafeCenter | A::SafeEnd | A::SafeFlexEnd);
        let share = match alignment.along(horizontal, reversed) {
            A::Center | A::SafeCenter | A::SpaceAround | A::SpaceEvenly => 0.5,
            A::End | A::SafeEnd => 1.0,
            _ => 0.0,
        };
        // A lone baseline is at the top, whatever the direction.
        let share = if reversed && alignment != A::Baseline {
            1.0 - share
        } else {
            share
        };
        Self { share, safe, room }
    }

    /// Place of a box that takes `size` of the room, margins included; the
    /// room starts at `start`, and the containing block goes `from` … `to`.
    fn place(self, size: f32, start: f32, (from, to): (f32, f32)) -> f32 {
        let place = start + self.share * (self.room - size);
        if self.safe && (place < from || place + size > to) {
            return place.min(to - size).max(from);
        }
        place
    }
}

/// Résout une hauteur : un pourcentage n'a de sens que si la hauteur du bloc
/// conteneur est imposée.
fn resolve_height(size: Size, cb_h: Option<f32>) -> Option<f32> {
    match size {
        Size::Auto => None,
        Size::Px(v) => Some(v),
        relative => cb_h.and_then(|h| relative.resolve(h)),
    }
}

/// Offset that `position: relative` gives to a box of style `style`, in a
/// containing block of this width and height (CSS 2 §9.4.3).
fn relative_offset(style: &ComputedStyle, (width, height): (f32, Option<f32>)) -> (f32, f32) {
    if style.position != Position::Relative {
        return (0.0, 0.0);
    }
    let inset = style.inset;
    let dx = inset
        .left
        .resolve(width)
        .or_else(|| inset.right.resolve(width).map(|r| -r))
        .unwrap_or(0.0);
    let dy = resolve_height(inset.top, height)
        .or_else(|| resolve_height(inset.bottom, height).map(|b| -b))
        .unwrap_or(0.0);
    (dx, dy)
}

/// What `position: relative` moves in the lines made of `items`.
#[derive(Default)]
struct Moved {
    /// By index of an inline element.
    elements: std::collections::HashMap<u32, (f32, f32)>,
    /// By rank of a box out of flow.
    anchors: std::collections::HashMap<usize, (f32, f32)>,
    /// By rank of an inline-level box, without its own offset.
    boxes: std::collections::HashMap<usize, (f32, f32)>,
}

impl Moved {
    fn by(items: &[InlineItem], size: (f32, Option<f32>)) -> Self {
        let mut moved = Self::default();
        // Offset of each open element, with those around it.
        let mut open: Vec<(f32, f32)> = Vec::new();
        for item in items {
            let around = open.last().copied().unwrap_or_default();
            let still = around == (0.0, 0.0);
            match item {
                InlineItem::Start { style, node } => {
                    let (dx, dy) = relative_offset(style, size);
                    let own = (around.0 + dx, around.1 + dy);
                    if own != (0.0, 0.0)
                        && let Ok(node) = u32::try_from(node.index())
                    {
                        moved.elements.insert(node, own);
                    }
                    open.push(own);
                }
                InlineItem::End => {
                    open.pop();
                }
                InlineItem::Anchor(rank) if !still => {
                    moved.anchors.insert(*rank, around);
                }
                InlineItem::Box(rank, _) if !still => {
                    moved.boxes.insert(*rank, around);
                }
                _ => {}
            }
        }
        moved
    }
}

/// Élément d'un flux en ligne, dans l'ordre du document.
enum InlineItem {
    Start {
        style: Arc<ComputedStyle>,
        node: NodeId,
    },
    End,
    Text(String),
    /// The boxes out of flow that it holds wait at these ranks.
    Box(usize, std::ops::Range<usize>),
    /// Emplacement, dans la ligne, d'une boîte hors flux (rang dans la file
    /// d'attente) : il donne sa position statique.
    Anchor(usize),
}

/// Elements that show in a line though they hold nothing.
const LINE_MAKERS: [&str; 13] = [
    "br", "wbr", "img", "iframe", "canvas", "video", "input", "select", "textarea", "button",
    "object", "embed", "audio",
];

/// Removes from `items` the line break that ends the text, if one does: it
/// ends the last line and does not open another. Takes away, and returns, the
/// anchors that come after it: they are on the line below.
fn drop_last_break(items: &mut Vec<InlineItem>, outer: WhiteSpace) -> Vec<usize> {
    let mut spaces = vec![outer];
    let mut last = None;
    for (index, item) in items.iter().enumerate() {
        match item {
            InlineItem::Start { style, .. } => {
                spaces.push(style.white_space);
                if inline_edges(style, 0.0) != (0.0, 0.0) {
                    last = None;
                }
            }
            InlineItem::End => {
                spaces.pop();
            }
            InlineItem::Anchor(_) => {}
            InlineItem::Box(..) => last = None,
            InlineItem::Text(text) => {
                let space = spaces.last().copied().unwrap_or(outer);
                let breaks = |c: char| c == '\u{2028}' || (c == '\n' && space.preserves_newlines());
                let text =
                    text.trim_end_matches(|c| space.collapses() && collapsible_ws(c) && !breaks(c));
                if text.ends_with(breaks) {
                    last = Some((index, text.len()));
                } else if !text.is_empty() {
                    last = None;
                }
            }
        }
    }
    if let Some((index, end)) = last
        && let Some(InlineItem::Text(text)) = items.get_mut(index)
    {
        text.truncate(end);
        text.pop();
        let mut below = Vec::new();
        let mut at = 0;
        items.retain(|item| {
            at += 1;
            match item {
                InlineItem::Anchor(anchor) if at > index => {
                    below.push(*anchor);
                    false
                }
                _ => true,
            }
        });
        return below;
    }
    Vec::new()
}

/// For each of `items`, whether what comes after it on the line is a line break
/// or nothing: a space before it then goes away.
fn ends_line(items: &[InlineItem], outer: WhiteSpace) -> Vec<bool> {
    let mut spaces = vec![outer];
    // Whether the item ends the line, if it has something to say of it.
    let marks: Vec<Option<bool>> = items
        .iter()
        .map(|item| match item {
            InlineItem::Start { style, .. } => {
                spaces.push(style.white_space);
                None
            }
            InlineItem::End => {
                spaces.pop();
                None
            }
            InlineItem::Anchor(_) => None,
            InlineItem::Box(..) => Some(false),
            InlineItem::Text(text) => {
                let space = spaces.last().copied().unwrap_or(outer);
                let breaks = |c: char| c == '\u{2028}' || (c == '\n' && space.preserves_newlines());
                let first = text
                    .chars()
                    .find(|c| !space.collapses() || !collapsible_ws(*c) || breaks(*c))?;
                Some(breaks(first))
            }
        })
        .collect();
    let mut next = true;
    let mut ends: Vec<bool> = marks
        .iter()
        .rev()
        .map(|mark| {
            let after = next;
            next = mark.unwrap_or(next);
            after
        })
        .collect();
    ends.reverse();
    ends
}

/// Removes from `items` the space that ends the text, if an absolute box or
/// the padding of an element comes after it: neither keeps it on the line.
fn drop_last_space(items: &mut [InlineItem], outer: WhiteSpace) {
    let mut spaces = vec![outer];
    // The texts that end with such a space, and whether something hides it.
    let mut last = Vec::new();
    let mut hidden = false;
    for (index, item) in items.iter().enumerate() {
        match item {
            InlineItem::Start { style, .. } => {
                spaces.push(style.white_space);
                hidden |= inline_edges(style, 0.0) != (0.0, 0.0);
            }
            InlineItem::End => {
                spaces.pop();
                hidden = true;
            }
            InlineItem::Anchor(_) => hidden = true,
            InlineItem::Box(..) => last.clear(),
            InlineItem::Text(text) => {
                let space = spaces.last().copied().unwrap_or(outer);
                let blank = |c| space.collapses() && collapsible_ws(c);
                if !text.chars().all(blank) {
                    last.clear();
                    hidden = false;
                }
                if text.ends_with(blank) {
                    last.push(index);
                }
            }
        }
    }
    if !hidden {
        return;
    }
    for index in last {
        if let Some(InlineItem::Text(text)) = items.get_mut(index) {
            text.truncate(text.trim_end_matches(collapsible_ws).len());
        }
    }
}

/// Identifiant Parley du premier emplacement de boîte hors flux ; en dessous,
/// ce sont les boîtes en ligne-bloc.
const ANCHOR_BASE: u64 = 1 << 40;
/// That of the place of the element of index 0, for those that have nothing in
/// the line.
const EMPTY_BASE: u64 = 1 << 41;

/// Characters that carry a spacer: the room taken in a line by the
/// horizontal margins, borders and padding of an inline element, or by
/// `text-indent`. They have no size of their own and are followed by
/// `letter-spacing` of the wanted width. Their line breaking classes keep the
/// room with the text it belongs to, which an inline box would not.
///
/// At the end of an element or for an indent, a word joiner: no break before
/// or after it.
pub(crate) const SPACER: char = '\u{2060}';
/// At the start of an element, an opening punctuation: a line may break
/// before it after a space, never between it and what follows.
pub(crate) const SPACER_START: char = '\u{2045}';

/// Retrait de la première ligne d'un bloc de style `style` (`text-indent`).
/// Un retrait négatif n'est pas rendu.
fn first_line_indent(style: &ComputedStyle, width: f32) -> f32 {
    style.text_indent.resolve(width).unwrap_or(0.0).max(0.0)
}

/// Place prise, avant et après son contenu, par les marges, bordures et
/// marges intérieures horizontales d'un élément en ligne. Une somme négative
/// ne retire rien.
fn inline_edges(style: &ComputedStyle, cb_w: f32) -> (f32, f32) {
    let margin = edges_px(style.margin, cb_w);
    let padding = edges_px(style.padding, cb_w);
    let border = style.border_widths();
    (
        (margin.left + border.left + padding.left).max(0.0),
        (margin.right + border.right + padding.right).max(0.0),
    )
}

/// Inline element with a background or a border.
struct Decorated {
    style: Arc<ComputedStyle>,
    node: NodeId,
}

/// True if an inline element paints something of its own behind its text.
fn is_decorated(style: &ComputedStyle) -> bool {
    let bw = style.border_widths();
    style.visibility == Visibility::Visible
        && (style.background_color.a > 0
            || style.background.is_some()
            || bw.top > 0.0
            || bw.right > 0.0
            || bw.bottom > 0.0
            || bw.left > 0.0)
}

/// Advance of the collapsible white space that ends `line`, whose text is
/// in `text`: spaces, tabs and line feeds, which CSS removes there. Other
/// spaces that hang at the end of a line, such as the ideographic space,
/// keep their place and their background.
fn trailing_collapsible(line: &rutilium_text::parley::Line<'_, TextBrush>, text: &str) -> f32 {
    let Some(PositionedLayoutItem::GlyphRun(last)) = line.items().last() else {
        return 0.0;
    };
    let run = last.run();
    if run.is_rtl() {
        return 0.0;
    }
    let clusters: Vec<_> = run.clusters().collect();
    clusters
        .iter()
        .rev()
        .take_while(|cluster| {
            text.get(cluster.text_range())
                .is_some_and(|piece| piece.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r')))
        })
        .map(|cluster| cluster.advance())
        .sum::<f32>()
        .min(line.metrics().hanging_advance)
}

/// What an inline element has on one line: its extent along the line, and
/// the ascent and descent of its text.
#[derive(Clone, Copy)]
struct LinePiece {
    left: f32,
    right: f32,
    baseline: f32,
    /// Ascent and descent of the element's font, that of its own text here if
    /// it has some.
    own: Option<(f32, f32)>,
}

/// Ascent and descent of the text of each font size, in the order found.
#[derive(Default)]
struct FontSizes(Vec<(f32, (f32, f32))>);

impl FontSizes {
    fn of(&self, size: f32) -> Option<(f32, f32)> {
        self.0
            .iter()
            .find(|(known, _)| (known - size).abs() < 0.01)
            .map(|(_, extent)| *extent)
    }

    /// Extent of a size that no text has: as if its font were that of the first
    /// text found.
    fn scaled(&self, size: f32) -> Option<(f32, f32)> {
        let (known, (up, down)) = self.0.iter().find(|(known, _)| *known > 0.0)?;
        Some((up * size / known, down * size / known))
    }

    fn add(&mut self, size: f32, extent: (f32, f32)) {
        if !self.0.iter().any(|(known, _)| *known == size) {
            self.0.push((size, extent));
        }
    }
}

/// The pieces of each of the elements `decorated`, which are all inside
/// `parent`, on the lines of `layout`: in one pass, for a paragraph may have
/// thousands of them.
fn line_pieces(
    doc: &Document,
    parent: NodeId,
    layout: &TextLayout,
    text: &str,
    decorated: &[Decorated],
    boxes: &[Fragment],
    waiting: &[OutOfFlow],
) -> Vec<Vec<LinePiece>> {
    let mut pieces: Vec<Vec<LinePiece>> = decorated.iter().map(|_| Vec::new()).collect();
    if decorated.is_empty() {
        return pieces;
    }
    // Most paragraphs have a few elements: a table would cost more than it saves.
    let ranks: Option<std::collections::HashMap<NodeId, usize>> =
        (decorated.len() > 8).then(|| {
            let ranked = decorated.iter().enumerate();
            ranked.map(|(rank, element)| (element.node, rank)).collect()
        });
    let rank_of = |node: NodeId| match &ranks {
        Some(ranks) => ranks.get(&node).copied(),
        None => decorated.iter().position(|element| element.node == node),
    };
    let higher = |a: Option<(f32, f32)>, b: (f32, f32)| {
        let (up, down) = a.unwrap_or(b);
        Some((up.max(b.0), down.max(b.1)))
    };
    let mut all_sizes = FontSizes::default();
    // Pieces that no text of their line gives a height, by rank and place.
    let mut bare: Vec<(usize, usize)> = Vec::new();
    for line in layout.lines() {
        let baseline = line.metrics().baseline;
        let mut sizes = FontSizes::default();
        let mut line_end = f32::MIN;
        // The elements with something on this line, each with its piece.
        let mut here: Vec<(usize, LinePiece)> = Vec::new();
        // Widens to `left`..`right` the piece of each element that holds
        // `node`, with `extent` the ascent and descent of the text, `raise`
        // above the baseline of the line.
        let mut cover = |node: Option<NodeId>, left: f32, right: f32, raise: f32, extent| {
            let Some(node) = node else {
                return;
            };
            let around = doc
                .ancestors(node)
                .take_while(|ancestor| *ancestor != parent);
            for holder in std::iter::once(node).chain(around) {
                let Some(rank) = rank_of(holder) else {
                    continue;
                };
                // The elements of a line are met in order: this one is near the end.
                let known = here.iter().rposition(|(known, _)| *known == rank);
                let place = known.unwrap_or_else(|| {
                    let piece = LinePiece {
                        left,
                        right,
                        baseline,
                        own: None,
                    };
                    here.push((rank, piece));
                    here.len() - 1
                });
                let Some((_, piece)) = here.get_mut(place) else {
                    continue;
                };
                piece.left = piece.left.min(left);
                piece.right = piece.right.max(right);
                match extent {
                    Some(extent) if holder == node => {
                        piece.own = higher(piece.own, extent);
                        piece.baseline = baseline - raise;
                    }
                    _ => {}
                }
            }
        };
        for item in line.items() {
            match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    let inner = run.run();
                    let metrics = inner.font_metrics();
                    let extent = (metrics.ascent, metrics.descent);
                    sizes.add(inner.font_size(), extent);
                    all_sizes.add(inner.font_size(), extent);
                    let (left, right) = (run.offset(), run.offset() + run.advance());
                    line_end = line_end.max(right);
                    let node = usize::try_from(run.style().brush.node)
                        .ok()
                        .and_then(|index| doc.id_from_index(index));
                    let extent = (inner.font_size() > 0.0).then_some(extent);
                    cover(node, left, right, baseline - run.baseline(), extent);
                }
                PositionedLayoutItem::InlineBox(placed) => {
                    let (left, right) = (placed.x, placed.x + placed.width);
                    line_end = line_end.max(right);
                    let node = usize::try_from(placed.id)
                        .ok()
                        .and_then(|index| boxes.get(index))
                        .and_then(|fragment| match fragment {
                            Fragment::Box(b) => b.node,
                            Fragment::Text(_) => None,
                        });
                    // A box out of flow is a place in the line, and so is an
                    // element with nothing.
                    let empty = || {
                        let index = usize::try_from(placed.id.checked_sub(EMPTY_BASE)?).ok()?;
                        doc.id_from_index(index)
                    };
                    let anchored = || {
                        let rank = usize::try_from(placed.id.checked_sub(ANCHOR_BASE)?).ok()?;
                        waiting.get(rank).map(|item| item.node)
                    };
                    cover(
                        node.or_else(empty).or_else(anchored),
                        left,
                        right,
                        0.0,
                        None,
                    );
                }
            }
        }
        if here.is_empty() {
            continue;
        }
        let end = line_end - trailing_collapsible(&line, text);
        for (rank, mut piece) in here {
            let (Some(element), Some(list)) = (decorated.get(rank), pieces.get_mut(rank)) else {
                continue;
            };
            // White space that ends a line hangs out of it: it is not in
            // the box.
            if element.style.white_space.collapses() {
                if piece.left >= piece.right {
                    piece.left = piece.left.min(end);
                }
                piece.right = piece.right.min(end.max(piece.left));
            }
            // An element without text of its own on a line (an empty
            // element, or one that holds only boxes) takes the ascent and
            // descent of text of its font size, from the same line if there
            // is some.
            if piece.own.is_none() {
                piece.own = sizes.of(element.style.font_size);
                if piece.own.is_none() {
                    bare.push((rank, list.len()));
                }
            }
            list.push(piece);
        }
    }
    for (rank, place) in bare {
        let size = decorated.get(rank).map(|element| element.style.font_size);
        if let Some(piece) = pieces.get_mut(rank).and_then(|list| list.get_mut(place)) {
            piece.own = size.and_then(|size| all_sizes.of(size).or_else(|| all_sizes.scaled(size)));
        }
    }
    pieces
}

/// Border boxes of the inline element `element` in `layout`, placed at
/// (`x`, `y`): one per line it occupies. `inside` tells whether a node is
/// the element or one of its descendants; `boxes` are the inline-level
/// boxes of the layout, by Parley id.
///
/// The text of an element is found by the node its glyph runs carry, not
/// by byte offsets: Parley collapses white space as it builds its text,
/// which then differs from the text the page gave.
///
/// The box of a line is as wide as what the element has on it, without
/// its margins, and as high as its font (ascent and descent, not the line
/// height) with its vertical padding and borders. An element broken
/// across lines is sliced: only its first box has the left border, only
/// its last one the right border.
///
/// LIMITS: a line where the element has only spacers or boxes takes its
/// height from the font size; with text in both directions the box runs
/// from the leftmost to the rightmost piece of the line.
fn decoration_boxes(
    element: &Decorated,
    pieces: Vec<LinePiece>,
    (x, y): (f32, f32),
    cb_w: f32,
) -> Vec<BoxFragment> {
    let style = &element.style;
    let margin = edges_px(style.margin, cb_w);
    let padding = edges_px(style.padding, cb_w);
    let bw = style.border_widths();
    let count = pieces.len();
    pieces
        .into_iter()
        .enumerate()
        .filter_map(|(index, piece)| {
            let (ascent, descent) = piece
                .own
                .unwrap_or((style.font_size * 0.8, style.font_size * 0.2));
            let (first, last) = (index == 0, index + 1 == count);
            let left = piece.left + if first { margin.left.max(0.0) } else { 0.0 };
            let right = piece.right - if last { margin.right.max(0.0) } else { 0.0 };
            if right <= left {
                return None;
            }
            let style = if first && last {
                Arc::clone(style)
            } else {
                let mut sliced = ComputedStyle::clone(style);
                // The box is cut there: no border, and square corners.
                let square = (brookite::Size::Px(0.0), brookite::Size::Px(0.0));
                let [top_left, top_right, bottom_right, bottom_left] = &mut sliced.border_radius;
                if !first {
                    sliced.border_width.left = 0.0;
                    (*top_left, *bottom_left) = (square, square);
                }
                if !last {
                    sliced.border_width.right = 0.0;
                    (*top_right, *bottom_right) = (square, square);
                }
                Arc::new(sliced)
            };
            // On whole pixels, as block boxes mostly are: the edges of
            // two boxes at the same place then cover each other exactly.
            let top = (y + piece.baseline - ascent - padding.top - bw.top).round();
            let bottom = (y + piece.baseline + descent + padding.bottom + bw.bottom).round();
            let (left, right) = ((x + left).round(), (x + right).round());
            Some(BoxFragment {
                forgotten: None,
                adrift: false,
                node: Some(element.node),
                style,
                border_box: Rect {
                    x: left,
                    y: top,
                    w: right - left,
                    h: bottom - top,
                },
                children: Arc::default(),
            })
        })
        .collect()
}

/// Border box of an inline element of style `style` on each of its lines, from
/// its `pieces`. `cb_w` is the width of the block that holds it.
fn element_boxes<'a>(
    style: &ComputedStyle,
    pieces: &'a [LinePiece],
    cb_w: f32,
) -> impl Iterator<Item = Rect> + use<'a> {
    let margin = edges_px(style.margin, cb_w);
    let padding = edges_px(style.padding, cb_w);
    let bw = style.border_widths();
    let font = (style.font_size * 0.8, style.font_size * 0.2);
    let count = pieces.len();
    pieces.iter().enumerate().map(move |(index, piece)| {
        let (ascent, descent) = piece.own.unwrap_or(font);
        let (first, last) = (index == 0, index + 1 == count);
        let left = piece.left + if first { margin.left.max(0.0) } else { 0.0 };
        let right = piece.right - if last { margin.right.max(0.0) } else { 0.0 };
        // The height of a font is a whole number of pixels.
        let y = piece.baseline.round() - ascent.round() - padding.top - bw.top;
        let bottom = piece.baseline.round() + descent.round() + padding.bottom + bw.bottom;
        Rect {
            x: left,
            y,
            w: (right - left).max(0.0),
            h: (bottom - y).max(0.0),
        }
    })
}

/// Containing block that an inline element of style `style` makes of its
/// `pieces`, from the padding edge of the first one to that of the last one.
fn inline_padding_box(style: &ComputedStyle, pieces: &[LinePiece], cb_w: f32) -> Option<Rect> {
    let (first, last) = (pieces.first()?, pieces.last()?);
    let margin = edges_px(style.margin, cb_w);
    let padding = edges_px(style.padding, cb_w);
    let bw = style.border_widths();
    let extent = |piece: &LinePiece| {
        piece
            .own
            .unwrap_or((style.font_size * 0.8, style.font_size * 0.2))
    };
    let left = first.left + margin.left.max(0.0) + bw.left;
    let right = last.right - margin.right.max(0.0) - bw.right;
    // The height of a font is a whole number of pixels.
    let top = first.baseline.round() - extent(first).0.round() - padding.top;
    let bottom = last.baseline.round() + extent(last).1.round() + padding.bottom;
    Some(Rect {
        x: left,
        y: top,
        w: (right - left).max(0.0),
        h: (bottom - top).max(0.0),
    })
}

struct Engine<'a> {
    doc: &'a Document,
    styles: &'a StyleMap,
    text: &'a mut TextContext,
    intrinsic: IntrinsicSize<'a>,
    /// Cache : l'élément en ligne contient-il un enfant de niveau bloc ?
    block_child_cache: Vec<Option<bool>>,
    shrink_depth: usize,
    /// Deepest `shrink_depth` a box was laid out at since an item's layout
    /// started: tells whether that layout came near `MAX_SHRINK_DEPTH`.
    shrink_peak: usize,
    /// Boîtes hors flux rencontrées, en attente de leur bloc conteneur.
    out_of_flow: Vec<OutOfFlow>,
    /// Fragments à peindre par-dessus toute la page (liste déroulée d'un
    /// `<select>`), déjà placés.
    overlays: Vec<Fragment>,
    /// Origine du contexte en ligne en cours : position statique des boîtes
    /// hors flux qu'il contient.
    inline_origin: (f32, f32),
    /// Height that the limits of a flex or grid container set, for the layout
    /// of its items that comes next.
    room_h: Option<f32>,
    /// Set when the percentage height of a box has nothing to refer to.
    awaits_height: bool,
    /// Edges of the box being laid out that the margins of its children go
    /// through, for [`Engine::layout_children`].
    open: margins::Open,
    /// Margins above the box being laid out, with it.
    strut: margins::Strut,
    /// Margins that go through the bottom of the last box laid out.
    escaping: margins::Margins,
    /// Margins above the boxes already looked at.
    tops: std::collections::HashMap<NodeId, margins::Known>,
    /// Clamp on the lines of the block formatting context laid out.
    clamp: Option<ellipsis::Clamp>,
    /// Pistes des conteneurs en grille déjà mis en page.
    grids: std::collections::HashMap<NodeId, GridTracks>,
    /// Flottants du contexte de formatage de blocs en cours.
    floats: Vec<floats::FloatBox>,
    /// Lines being laid out only to place a float that comes after them.
    line_trials: usize,
    /// What the first line of the next inline content holds before it.
    line_start: Option<floats::LineBefore>,
    /// Tableaux planifiés, en attente de leur mise en page.
    tables: std::collections::HashMap<NodeId, table::TablePlan>,
    /// Largeurs de contenu minimale et maximale des tableaux planifiés.
    table_sizes: std::collections::HashMap<NodeId, (f32, f32)>,
    /// Largeur du libellé des boutons `<input>` et de la plus longue option
    /// des listes déroulantes, mesurée avant la mise en page.
    control_widths: std::collections::HashMap<NodeId, f32>,
    /// Largeurs de contenu minimale et maximale des cellules déjà mesurées.
    cell_sizes: std::collections::HashMap<NodeId, (f32, f32)>,
    /// Boxes already laid out, in this layout or in the ones before.
    /// Styles of the elements whose `min-width` or `max-width` is that of
    /// their content, with this width in place of the keyword.
    limits: std::collections::HashMap<NodeId, Arc<ComputedStyle>>,
    /// Texts shown in place of the images that are not to come.
    missing: std::collections::HashMap<NodeId, String>,
    cache: &'a mut LayoutCache,
    /// Deepest `depth` a box was laid out at (see `shrink_peak`).
    depth_peak: usize,
    /// Grilles dimensionnées, dans l'ordre : ce qu'une mise en page
    /// mémorisée doit rejouer.
    grid_log: Vec<NodeId>,
    /// The same for the tables measured.
    table_log: Vec<NodeId>,
}

fn px(size: Size, base: f32) -> f32 {
    size.resolve(base).unwrap_or(0.0)
}

fn edges_px(edges: Edges<Size>, base: f32) -> Edges<f32> {
    Edges {
        top: px(edges.top, base),
        right: px(edges.right, base),
        bottom: px(edges.bottom, base),
        left: px(edges.left, base),
    }
}

fn is_block_display(display: Display) -> bool {
    !matches!(
        display,
        Display::Inline | Display::InlineBlock | Display::None | Display::Contents
    )
}

/// `width` to the next 64th of a pixel: that of a box fitted to its content.
/// The sum of fitted widths is fitted too: a row has room for its items.
fn fitting(width: f32) -> f32 {
    // What an addition loses does not count.
    (width * 64.0 - 0.01).ceil() / 64.0
}

/// What a line may take past its room: the sum of the widths of its letters is
/// not exact, and the line of a box fitted to its text must not break.
const SLACK: f32 = 0.001;

/// Ordonnée de la ligne de base de la dernière ligne de texte de `fragments`.
///
/// `items` if they are those of a flex or grid container: none floats.
fn last_baseline(fragments: &[Fragment], items: bool) -> Option<f32> {
    fragments.iter().rev().find_map(|f| match f {
        Fragment::Text(t) if t.hint => None,
        Fragment::Text(t) => match t.cuts.shown {
            Some(shown) => {
                let line = t.layout.get(shown.checked_sub(1)?)?;
                Some(t.y + line.metrics().baseline)
            }
            None => t.layout.last_baseline().map(|b| t.y + b),
        },
        // A float, a table or what is out of the flow gives none. A table
        // without an element is that of an `inline-table`.
        Fragment::Box(b)
            if b.style.is_out_of_flow()
                || (!items && b.style.float != brookite::Float::None)
                || (b.style.display == Display::Table && b.node.is_some()) =>
        {
            None
        }
        // An item of a flex or grid container gives its own, even if it scrolls.
        Fragment::Box(b) if !items && scrolls_lines(&b.style) => {
            let margin = b.style.margin.bottom.resolve(0.0).unwrap_or(0.0);
            Some(b.border_box.y + b.border_box.h + margin)
        }
        Fragment::Box(b) => last_baseline(&b.children, holds_items(&b.style)),
    })
}

/// The rank of the line before the last, if it ends with a box too wide for it
/// and the last one is only there because of that.
fn box_past_the_end(layout: &TextLayout) -> Option<usize> {
    let last = layout.len().checked_sub(1)?;
    let rank = last.checked_sub(1)?;
    let forced = layout.get(rank)?.break_reason() == BreakReason::Explicit;
    (!forced && layout.get(last)?.items().next().is_none()).then_some(rank)
}

/// True if no line nor box in flow comes before in `fragments`, the content of
/// a block at the abscissa `x`.
fn first_line_of_block(fragments: &[Fragment], x: f32) -> bool {
    fragments.iter().all(|fragment| match fragment {
        Fragment::Box(b) => b.style.float != brookite::Float::None || b.style.is_out_of_flow(),
        // Le marqueur d'un élément de liste, posé à gauche du contenu, n'est
        // pas une ligne du bloc.
        Fragment::Text(text) => text.x < x,
    })
}

/// True for a flex or a grid container.
fn holds_items(style: &ComputedStyle) -> bool {
    style.flex_container || style.grid_container
}

/// True for a block that scrolls its lines: none of them is its baseline, the
/// bottom of its margin box is (CSS 2 §10.8.1).
fn scrolls_lines(style: &ComputedStyle) -> bool {
    let scrolls = |overflow| !matches!(overflow, Overflow::Visible | Overflow::Clip);
    !holds_items(style) && (scrolls(style.overflow_x) || scrolls(style.overflow_y))
}

/// True for a field or a button, whose text is the baseline even if it scrolls.
fn is_control(doc: &Document, node: Option<NodeId>) -> bool {
    node.and_then(|node| doc.element(node))
        .is_some_and(|element| {
            ["input", "select", "button"]
                .iter()
                .any(|name| element.is_html(name))
        })
}

/// Largeur de boîte de bordure d'un contenu de largeur `inner`, une fois
/// appliqués les `min-width` et `max-width` en pixels de `style`.
fn bounded_width(style: &ComputedStyle, inner: f32, extras: f32) -> f32 {
    let outer = |size: f32| {
        if style.border_box {
            size.max(extras)
        } else {
            size + extras
        }
    };
    let mut width = inner + extras;
    if let Size::Px(max) = style.max_width {
        width = width.min(outer(max));
    }
    if let Size::Px(min) = style.min_width {
        width = width.max(outer(min));
    }
    width
}

/// Ratio of the border box of a replaced element that has one: with
/// `box-sizing: border-box`, `aspect-ratio` is about that box.
fn outer_ratio(style: &ComputedStyle) -> Option<f32> {
    style
        .aspect_ratio
        .filter(|_| style.border_box && !style.own_ratio_first)
}

/// Width of the content of a replaced element of automatic width that keeps
/// its ratio: its `natural` one, or the one that its height and the limits of
/// its height give through the ratio (CSS 2 §10.4). `cb_w` and `cb_h` are the
/// sizes that percentages refer to, if known, and `fixed_h` the height that
/// the parent sets; `extras` holds the paddings and borders of each axis.
fn replaced_width(
    style: &ComputedStyle,
    (iw, ih): (f32, f32),
    (cb_w, cb_h, fixed_h): (Option<f32>, Option<f32>, Option<f32>),
    (extras_w, extras_h): (f32, f32),
) -> f32 {
    if iw <= 0.0 || ih <= 0.0 {
        return iw;
    }
    let inner = |size: f32, extras: f32| {
        if style.border_box {
            (size - extras).max(0.0)
        } else {
            size
        }
    };
    let content_h = |size| resolve_height(size, cb_h).map(|h| inner(h, extras_h));
    let content_w = |size| resolve_height(size, cb_w).map(|w| inner(w, extras_w));
    let by_height = |h: f32| match outer_ratio(style) {
        Some(ratio) => ((h + extras_h) * ratio - extras_w).max(0.0),
        None => iw * h / ih,
    };
    let least = content_h(style.min_height).unwrap_or(0.0);
    let most = content_h(style.max_height)
        .unwrap_or(f32::INFINITY)
        .max(least);
    if let Some(h) = fixed_h.or_else(|| content_h(style.height)) {
        return by_height(h.clamp(least, most));
    }
    let height = match outer_ratio(style) {
        Some(ratio) => ((iw + extras_w) / ratio - extras_h).max(0.0),
        None => ih,
    };
    // The limits of the height hold the width too, unless a limit of the
    // width says otherwise.
    if height > most {
        by_height(most).max(content_w(style.min_width).unwrap_or(0.0).min(iw))
    } else if height < least {
        by_height(least).min(content_w(style.max_width).unwrap_or(f32::INFINITY).max(iw))
    } else {
        iw
    }
}

fn collapsible_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

fn brush(style: &ComputedStyle, node: NodeId, with_background: bool) -> TextBrush {
    let c = style.color;
    let b = style.background_color;
    // `visibility: hidden` : le texte garde sa place mais ne se peint pas.
    let visible = style.visibility == Visibility::Visible;
    TextBrush {
        color: [c.r, c.g, c.b, if visible { c.a } else { 0 }],
        background: if with_background && visible {
            [b.r, b.g, b.b, b.a]
        } else {
            [0; 4]
        },
        node: u32::try_from(node.index()).unwrap_or(0),
        inert: !style.takes_pointer(),
    }
}

/// Takes from the style of an inline box what a block inside it makes void:
/// its sizes never apply, and its margins, borders and padding only go
/// around the lines before and after the block.
fn without_box(style: &mut Arc<ComputedStyle>) {
    let plain = ComputedStyle::initial();
    if style.width == plain.width
        && style.height == plain.height
        && style.min_width == plain.min_width
        && style.min_height == plain.min_height
        && style.max_width == plain.max_width
        && style.max_height == plain.max_height
        && style.width_keyword == plain.width_keyword
        && style.aspect_ratio == plain.aspect_ratio
        && style.margin == plain.margin
        && style.padding == plain.padding
        && style.border_style == plain.border_style
    {
        return;
    }
    let style = Arc::make_mut(style);
    style.width = plain.width;
    style.height = plain.height;
    style.min_width = plain.min_width;
    style.min_height = plain.min_height;
    style.max_width = plain.max_width;
    style.max_height = plain.max_height;
    style.width_keyword = plain.width_keyword;
    style.aspect_ratio = plain.aspect_ratio;
    style.margin = plain.margin;
    style.padding = plain.padding;
    style.border_style = plain.border_style;
}

/// Style Parley correspondant à un style calculé. `family` doit provenir de
/// [`css_font_family`] et vivre aussi longtemps que le résultat.
/// How a box or a span stands on its line, in an element whose font has the
/// size `around`.
fn vertical_align(value: brookite::VerticalAlign, around: f32) -> VerticalAlign {
    match value {
        brookite::VerticalAlign::Baseline => VerticalAlign::BASELINE,
        brookite::VerticalAlign::Top => VerticalAlign::TOP,
        brookite::VerticalAlign::TextTop => VerticalAlign::TEXT_TOP,
        brookite::VerticalAlign::Middle => VerticalAlign::MIDDLE,
        brookite::VerticalAlign::Bottom => VerticalAlign::BOTTOM,
        brookite::VerticalAlign::TextBottom => VerticalAlign::TEXT_BOTTOM,
        brookite::VerticalAlign::Sub => VerticalAlign::length(-(around / 5.0 + 1.0)),
        brookite::VerticalAlign::Super => VerticalAlign::length(around / 3.0 + 1.0),
        brookite::VerticalAlign::Offset(raise) => VerticalAlign::length(raise),
    }
}

fn text_style<'f>(
    style: &ComputedStyle,
    family: &'f str,
    brush: TextBrush,
) -> TextStyle<'f, 'static, TextBrush> {
    TextStyle {
        font_family: FontFamily::from(family),
        font_size: style.font_size,
        font_style: if style.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        font_weight: FontWeight::new(style.font_weight),
        brush,
        has_underline: style.underline,
        has_strikethrough: style.line_through,
        line_height: match style.line_height {
            LineHeight::Normal => ParleyLineHeight::NORMAL,
            LineHeight::Number(n) => ParleyLineHeight::FontSizeRelative(n),
            LineHeight::Px(v) => ParleyLineHeight::Absolute(v),
        },
        text_wrap_mode: if style.white_space.wraps() {
            TextWrapMode::Wrap
        } else {
            TextWrapMode::NoWrap
        },
        white_space_collapse: match style.white_space {
            WhiteSpace::Normal | WhiteSpace::Nowrap => WhiteSpaceCollapse::Collapse,
            WhiteSpace::Pre | WhiteSpace::PreWrap => WhiteSpaceCollapse::Preserve,
            WhiteSpace::PreLine => WhiteSpaceCollapse::PreserveBreaks,
        },
        letter_spacing: style.letter_spacing,
        word_spacing: style.word_spacing,
        word_break: match style.word_break {
            brookite::WordBreak::Normal => rutilium_text::parley::WordBreak::Normal,
            brookite::WordBreak::BreakAll => rutilium_text::parley::WordBreak::BreakAll,
            brookite::WordBreak::KeepAll => rutilium_text::parley::WordBreak::KeepAll,
        },
        overflow_wrap: match style.overflow_wrap {
            brookite::OverflowWrap::Normal => rutilium_text::parley::OverflowWrap::Normal,
            brookite::OverflowWrap::Anywhere => rutilium_text::parley::OverflowWrap::Anywhere,
            brookite::OverflowWrap::BreakWord => rutilium_text::parley::OverflowWrap::BreakWord,
        },
        ..TextStyle::default()
    }
}

/// Number of the list item `node`: how many there are up to it.
#[must_use]
pub fn list_number(doc: &Document, node: NodeId) -> usize {
    let mut index = 1usize;
    let mut cur = doc.node(node).prev_sibling;
    while let Some(n) = cur {
        if doc.element(n).is_some_and(|e| e.is_html("li")) {
            index += 1;
        }
        cur = doc.node(n).prev_sibling;
    }
    index
}

impl Engine<'_> {
    /// Size of the image of `node`, if it has one.
    fn natural_size(&self, node: NodeId) -> Option<(f32, f32)> {
        (self.intrinsic)(node).filter(|size| *size != MISSING_IMAGE)
    }

    fn style(&self, node: NodeId) -> Option<&Arc<ComputedStyle>> {
        self.limits.get(&node).or_else(|| self.styles.get(node))
    }

    /// Enfants à mettre en page : `display: none` et commentaires écartés,
    /// `display: contents` aplati.
    fn flow_children(&self, node: NodeId, out: &mut Vec<NodeId>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        // Une liste déroulante est dessinée d'un bloc : ses options ne sont
        // pas mises en page.
        if self.doc.element(node).is_some_and(|e| e.is_html("select")) {
            return;
        }
        // Un `<svg>` est dessiné d'un bloc lui aussi, et le contenu d'un
        // `<canvas>` n'est qu'un repli pour qui ne sait pas le dessiner.
        if self.doc.element(node).is_some_and(|e| {
            e.is_html("canvas") || (e.ns == rutilium_dom::Namespace::Svg && e.name == "svg")
        }) {
            return;
        }
        // L'arbre affiché est l'arbre aplati (arbres fantômes, emplacements).
        for child in self.doc.shown_children(node) {
            match &self.doc.node(child).data {
                NodeData::Text(_) => out.push(child),
                NodeData::Element(_) => match self.style(child).map(|s| s.display) {
                    None | Some(Display::None) => {}
                    Some(Display::Contents) => self.flow_children(child, out, depth + 1),
                    Some(_) => out.push(child),
                },
                _ => {}
            }
        }
    }

    /// Vrai si `node` participe au flux de blocs de son parent.
    fn is_block_level(&mut self, node: NodeId, depth: usize) -> bool {
        let Some(style) = self.style(node) else {
            return false;
        };
        if style.is_out_of_flow() {
            // It does not break the line that it is in.
            return false;
        }
        match style.display {
            Display::Inline => self.has_block_child(node, depth),
            d => is_block_display(d),
        }
    }

    /// Un élément en ligne contenant un bloc est promu en bloc (voir limites).
    fn has_block_child(&mut self, node: NodeId, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        if let Some(Some(cached)) = self.block_child_cache.get(node.index()) {
            return *cached;
        }
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);
        let result = children
            .into_iter()
            .any(|c| self.is_block_level(c, depth + 1));
        if let Some(slot) = self.block_child_cache.get_mut(node.index()) {
            *slot = Some(result);
        }
        result
    }

    /// Met en page une boîte dans l'espace de contraintes `space`.
    fn layout_box_anew(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        space: Space,
        depth: usize,
    ) -> BoxFragment {
        let Space {
            cb_w,
            cb_x,
            y,
            mode,
            cb_h,
            fixed_h,
            soft_h,
            through,
        } = space;
        self.shrink_peak = self.shrink_peak.max(self.shrink_depth);
        let pad = edges_px(style.padding, cb_w);
        let bw = style.border_widths();
        let extras_w = pad.left + pad.right + bw.left + bw.right;
        let extras_h = pad.top + pad.bottom + bw.top + bw.bottom;
        let margin_left = style.margin.left.resolve(cb_w);
        let margin_right = style.margin.right.resolve(cb_w);
        let (ml, mr) = (margin_left.unwrap_or(0.0), margin_right.unwrap_or(0.0));

        let to_content_w = |outer: f32| {
            if style.border_box {
                (outer - extras_w).max(0.0)
            } else {
                outer
            }
        };
        // Room for the content; none when the width is not limited yet.
        let room = (cb_w - ml - mr - extras_w).max(0.0);
        let dimensions =
            self.intrinsic_dimensions(node, style, Some(room).filter(|w| *w < UNLIMITED / 2.0));
        let intrinsic = dimensions.map(|(w, h, _)| (w, h));
        // Une image garde ses proportions ; un champ de formulaire, non.
        let keeps_ratio = dimensions.is_some_and(|(_, _, ratio)| ratio);
        // `aspect-ratio` ne vaut pas pour un élément remplacé, qui a le sien.
        let ratio = style.aspect_ratio.filter(|_| intrinsic.is_none());
        let specified = style
            .width
            .resolve(cb_w)
            .map(to_content_w)
            .or_else(|| {
                // Élément remplacé : largeur intrinsèque, ou déduite de la hauteur imposée.
                let natural = intrinsic?;
                Some(if keeps_ratio {
                    let given = (Some(cb_w), cb_h, fixed_h);
                    replaced_width(style, natural, given, (extras_w, extras_h))
                } else {
                    natural.0
                })
            })
            .or_else(|| {
                // `aspect-ratio` : une boîte ajustée à son contenu tire sa
                // largeur de sa hauteur imposée.
                let ratio = ratio.filter(|_| mode == Width::ShrinkToFit)?;
                let own_h = fixed_h.or_else(|| {
                    resolve_height(style.height, cb_h).map(|h| {
                        if style.border_box {
                            (h - extras_h).max(0.0)
                        } else {
                            h
                        }
                    })
                })?;
                Some(if style.border_box {
                    ((own_h + extras_h) * ratio - extras_w).max(0.0)
                } else {
                    own_h * ratio
                })
            });
        // Hauteur de contenu qu'`aspect-ratio` donne à une largeur de contenu.
        let ratio_h = |content_w: f32| {
            ratio.map(|ratio| {
                if style.border_box {
                    ((content_w + extras_w) / ratio - extras_h).max(0.0)
                } else {
                    content_w / ratio
                }
            })
        };
        let clamp_w = |w: f32| {
            let max = style
                .max_width
                .resolve(cb_w)
                .map(to_content_w)
                .unwrap_or(f32::INFINITY);
            let min = style
                .min_width
                .resolve(cb_w)
                .map(to_content_w)
                .unwrap_or(0.0);
            w.min(max).max(min).max(0.0)
        };
        let available = (cb_w - ml - mr - extras_w).max(0.0);
        let keyword = style.width_keyword;
        let mut shrink = false;
        // Un tableau fixe lui-même sa largeur : celle de ses colonnes.
        let planned = (style.display == Display::Table).then(|| {
            let wanted = match mode {
                Width::Fixed(w) => Some(w.max(0.0)),
                _ => specified.map(clamp_w),
            };
            let (limit, floor) = (clamp_w(available), clamp_w(0.0));
            self.plan_table_box(node, style, wanted, limit, floor, depth + 1)
        });
        let content_w = match (planned, mode, specified) {
            (Some(w), _, _) => w,
            (None, Width::Fixed(w), _) => w.max(0.0),
            (None, _, Some(w)) => clamp_w(w),
            (None, Width::Stretch, None) if keyword == SizeKeyword::None => clamp_w(available),
            // Largeur définie par le contenu : `fit-content` part de la place
            // disponible, `min-content` et `max-content` d'une largeur sans
            // contrainte ; la seconde passe ramène la boîte à son contenu.
            (None, _, None) => {
                shrink = true;
                let unbounded =
                    matches!(keyword, SizeKeyword::MinContent | SizeKeyword::MaxContent)
                        && self.shrink_depth < MAX_SHRINK_DEPTH;
                if unbounded {
                    UNLIMITED
                } else {
                    clamp_w(available)
                }
            }
        };

        // Marges automatiques : centrage horizontal d'un bloc de largeur imposée.
        let auto_margins = |free: f32| match (margin_left, margin_right) {
            (None, None) => free / 2.0,
            (None, Some(_)) => free,
            (Some(_), None) => 0.0,
            // Without one, the parent places the box when it asks to.
            // `justify-self` of the box wins over it.
            (Some(_), Some(_)) if style.justify_self != brookite::Alignment::Normal => 0.0,
            (Some(_), Some(_)) => match style.aligned_by_parent {
                Some(TextAlign::WebkitCenter) => free / 2.0,
                Some(TextAlign::WebkitRight) => free,
                _ => 0.0,
            },
        };
        let mut border_x = cb_x + ml;
        if mode == Width::Stretch {
            let free = (cb_w - content_w - extras_w - ml - mr).max(0.0);
            border_x += auto_margins(free);
        }

        let mut content_x = border_x + bw.left + pad.left;
        let content_y = y + bw.top + pad.top;
        let to_content_h = |outer: f32| {
            if style.border_box {
                (outer - extras_h).max(0.0)
            } else {
                outer
            }
        };
        // Hauteur imposée : elle sert de base aux pourcentages des enfants.
        // The limits of the height hold that of the content too.
        let most = resolve_height(style.max_height, cb_h).map_or(f32::INFINITY, to_content_h);
        let least = resolve_height(style.min_height, cb_h).map_or(0.0, to_content_h);
        let aligns_children = style.flex_container || style.grid_container;
        let own_h = fixed_h.or_else(|| {
            let h = resolve_height(style.height, cb_h).map(to_content_h)?;
            Some(if aligns_children {
                h.min(most).max(least)
            } else {
                h
            })
        });
        // `aspect-ratio` : la hauteur découle de la largeur, si elle est déjà connue.
        let definite_h = own_h.or_else(|| if shrink { None } else { ratio_h(content_w) });
        self.awaits_height |= cb_h.is_none()
            && [style.height, style.min_height, style.max_height]
                .iter()
                .any(|h| !matches!(h, Size::Auto | Size::Px(_)));
        // What the percentages inside refer to.
        let soft_h = soft_h && style.display != Display::Table;
        let basis_h = if through {
            cb_h
        } else {
            definite_h.filter(|_| !soft_h)
        };
        let room_h = definite_h.filter(|_| soft_h && aligns_children);
        // Les boîtes hors flux rencontrées plus bas attendent ce bloc conteneur.
        let out_of_flow_start = self.out_of_flow.len();
        // Contexte de formatage de blocs : ses flottants lui sont propres.
        let outer_floats = self
            .establishes_bfc(node, style, mode)
            .then(|| std::mem::take(&mut self.floats));
        let floats_start = self.floats.len();
        let open = self.open_edges(node, style, mode, (cb_w, cb_h));
        self.room_h = room_h;
        let strut = self.strut;
        self.open = open;
        let (mut children, mut content_h) = self.layout_children(
            node,
            style,
            content_x,
            content_y,
            content_w,
            basis_h,
            depth + 1,
        );

        let mut content_w = content_w;
        if shrink && self.shrink_depth < MAX_SHRINK_DEPTH {
            // Grille : la somme de ses colonnes sans contrainte.
            let wanted = match self.grids.get(&node).filter(|_| style.grid_container) {
                _ if style.contains_width() => 0.0,
                Some(tracks) if keyword == SizeKeyword::MinContent => {
                    tracks.min_content.unwrap_or(tracks.max_content)
                }
                Some(tracks) => tracks.max_content,
                None if keyword == SizeKeyword::MinContent => {
                    self.min_content_of(Some(node), style, &children)
                }
                None => self.max_content_of(style, &children, content_w),
            };
            let mut fitted = fitting(wanted).min(content_w);
            // Content that cannot get narrower overflows the room available
            // along with its box (CSS 2 §10.3.5: the preferred minimum width).
            if wanted > content_w {
                let narrowest = self.min_content_of(Some(node), style, &children);
                fitted = fitted.max(fitting(narrowest.min(wanted)));
            }
            let fitted = clamp_w(fitted);
            if (fitted - content_w).abs() > 0.01 {
                self.shrink_depth += 1;
                content_w = fitted;
                if mode == Width::Stretch {
                    // Les marges automatiques centrent la boîte une fois sa
                    // largeur connue.
                    let free = (cb_w - content_w - extras_w - ml - mr).max(0.0);
                    border_x = cb_x + ml + auto_margins(free);
                    content_x = border_x + bw.left + pad.left;
                }
                // La seconde passe remet en attente les mêmes boîtes hors flux
                // et replace les mêmes flottants.
                self.out_of_flow.truncate(out_of_flow_start);
                self.floats.truncate(floats_start);
                self.room_h = room_h;
                self.open = open;
                self.strut = strut;
                (children, content_h) = self.layout_children(
                    node,
                    style,
                    content_x,
                    content_y,
                    content_w,
                    basis_h,
                    depth + 1,
                );
                self.shrink_depth -= 1;
            }
        }

        // A flex or grid container whose content does not give its height (it
        // has a `min-height`, say) places what it holds within the height it
        // ends up with.
        self.room_h = None;
        let held = if style.contains_height() {
            0.0
        } else {
            content_h
        };
        let limited = held.min(most).max(least);
        if aligns_children && definite_h.is_none() && (limited - content_h).abs() > 0.01 {
            self.out_of_flow.truncate(out_of_flow_start);
            self.floats.truncate(floats_start);
            self.room_h = Some(limited);
            (children, content_h) = self.layout_children(
                node,
                style,
                content_x,
                content_y,
                content_w,
                None,
                depth + 1,
            );
            self.room_h = None;
        }

        // What is laid out from here on, out of flow, has margins of its own.
        let escaping = std::mem::take(&mut self.escaping);
        if let Some(outer) = outer_floats {
            // La boîte s'étend jusqu'au bas de ses flottants.
            if let Some(bottom) = self.float_bottom() {
                content_h = content_h.max(bottom - content_y);
            }
            self.floats = outer;
        }
        if style.contains_height() {
            content_h = 0.0;
        }
        let specified_h = definite_h.or_else(|| ratio_h(content_w)).or_else(|| {
            intrinsic.map(|(iw, ih)| {
                if iw > 0.0 && keeps_ratio {
                    match outer_ratio(style) {
                        Some(ratio) => ((content_w + extras_w) / ratio - extras_h).max(0.0),
                        None => ih * content_w / iw,
                    }
                } else {
                    ih
                }
            })
        });
        let mut height = specified_h.unwrap_or(content_h);
        // Une hauteur tirée d'`aspect-ratio` cède devant un contenu plus haut.
        if own_h.is_none() && ratio.is_some() && style.overflow_y == brookite::Overflow::Visible {
            height = height.max(content_h);
        }
        // La hauteur d'une cellule est un minimum ; celle d'un tableau vaut
        // pour sa grille, et sa mise en page l'a déjà prise en compte.
        match style.display {
            Display::Table => height = content_h,
            Display::TableCell => height = height.max(content_h),
            _ => {}
        }
        if fixed_h.is_none() {
            height = height.min(most).max(least);
        }
        // Une cellule plus haute que son contenu l'aligne verticalement.
        // Dans un tableau, c'est lui qui s'en charge : la cellule y est
        // mise en page à la hauteur de son contenu, et rien ne bouge ici.
        // A button centres its content the same way, unless it is itself a
        // flex or grid container.
        let button = self.doc.element(node).is_some_and(|e| e.is_html("button"))
            && !style.flex_container
            && !style.grid_container;
        if style.display == Display::TableCell || button {
            let free = (height - content_h).max(0.0);
            let offset = match style.vertical_align {
                _ if button => free / 2.0,
                brookite::VerticalAlign::Middle => free / 2.0,
                brookite::VerticalAlign::Bottom => free,
                _ => 0.0,
            };
            if offset > 0.0 {
                for child in &mut children {
                    child.translate(0.0, offset);
                }
                // La position statique des boîtes hors flux suit le contenu.
                for item in self.out_of_flow.iter_mut().skip(out_of_flow_start) {
                    item.static_y += offset;
                }
            }
        }
        let border_box = Rect {
            x: border_x,
            y,
            w: content_w + extras_w,
            h: height.max(0.0) + extras_h,
        };

        // Une boîte positionnée est le bloc conteneur de ses descendants
        // absolus : sa boîte de marge intérieure (la bordure exclue). Une
        // boîte transformée ou filtrée l'est aussi, y compris pour les boîtes
        // fixes.
        // A filter on the root element applies to the whole window: fixed boxes
        // stay in place there.
        let root = || {
            let parent = self.doc.node(node).parent;
            parent.is_some_and(|parent| self.doc.node(parent).parent.is_none())
        };
        let transformed = style.is_transformed() || style.holds_out_of_flow() && !root();
        if style.is_positioned() || transformed {
            let padding_box = Rect {
                x: border_box.x + bw.left,
                y: border_box.y + bw.top,
                w: border_box.w - bw.left - bw.right,
                h: border_box.h - bw.top - bw.bottom,
            };
            // Les boîtes fixes remontent jusqu'à la fenêtre, à moins que la
            // boîte ne les tienne aussi : alors même celles que contient une
            // boîte placée ici.
            let mut fixed = Vec::new();
            while self.out_of_flow.len() > out_of_flow_start {
                for item in self.out_of_flow.split_off(out_of_flow_start) {
                    if item.style.position == Position::Fixed && !transformed {
                        fixed.push(item);
                    } else {
                        let placed = self.layout_out_of_flow(item, padding_box, Some(node));
                        children.push(placed);
                    }
                }
            }
            self.out_of_flow.extend(fixed);
        }

        // Un contrôle de formulaire affiche sa valeur, son libellé ou sa
        // marque dans sa boîte de contenu.
        if self
            .doc
            .element(node)
            .is_some_and(|e| e.is_html("input") || e.is_html("select") || e.is_html("textarea"))
        {
            let content = Rect {
                x: border_box.x + bw.left + pad.left,
                y: border_box.y + bw.top + pad.top,
                w: (border_box.w - bw.left - bw.right - pad.left - pad.right).max(0.0),
                h: (border_box.h - bw.top - bw.bottom - pad.top - pad.bottom).max(0.0),
            };
            children.extend(self.control_content(node, style, content));
        }
        // Une zone de texte qui a le focus montre son curseur dans son texte.
        if self.doc.focus() == Some(node) {
            self.push_area_caret(node, style, border_box, &mut children);
        }

        // A height that is not that of the content keeps its margins inside.
        self.escaping = if (height - content_h).abs() < 0.01 {
            escaping
        } else {
            Margins::default()
        };
        BoxFragment {
            forgotten: None,
            adrift: false,
            node: Some(node),
            style: Arc::clone(style),
            border_box,
            children: Arc::new(children),
        }
    }

    /// Inline element, in the lines of the block `parent`, that is the
    /// containing block of the box out of flow `item` (CSS 2 §10.1).
    fn inline_holder(&self, item: &OutOfFlow, parent: NodeId) -> Option<NodeId> {
        let fixed = item.style.position == Position::Fixed;
        std::iter::successors(self.doc.flat_parent(item.node), |around| {
            self.doc.flat_parent(*around)
        })
        .take_while(|around| *around != parent)
        .find(|around| {
            self.style(*around).is_some_and(|style| {
                style.display == Display::Inline
                    && (style.is_positioned() && !fixed || style.filter.is_some())
            })
        })
    }

    /// Lays out the boxes out of flow, from the rank `start`, whose
    /// containing block is an inline element of `layout`: it goes from the
    /// start of its first box to the end of its last one.
    #[expect(clippy::too_many_arguments, reason = "lines that were just built")]
    fn fill_inline_elements(
        &mut self,
        start: usize,
        parent: NodeId,
        layout: &TextLayout,
        text: &str,
        shifts: &Shifts,
        (x, y): (f32, f32),
        width: f32,
        boxes: &mut Vec<Fragment>,
    ) {
        let holders: Vec<Option<NodeId>> = self
            .out_of_flow
            .iter()
            .skip(start)
            .map(|item| self.inline_holder(item, parent))
            .collect();
        let mut elements: Vec<Decorated> = Vec::new();
        for node in holders.iter().flatten() {
            if elements.iter().all(|element| element.node != *node)
                && let Some(style) = self.style(*node).cloned()
            {
                elements.push(Decorated { style, node: *node });
            }
        }
        if elements.is_empty() {
            return;
        }
        let waiting = &self.out_of_flow;
        let pieces = line_pieces(self.doc, parent, layout, text, &elements, boxes, waiting);
        let blocks: Vec<Option<Rect>> = elements
            .iter()
            .zip(&pieces)
            .map(|(element, pieces)| {
                let (dx, dy) = u32::try_from(element.node.index())
                    .map(|node| shifts.of(node))
                    .unwrap_or_default();
                let block = inline_padding_box(&element.style, pieces, width)?;
                Some(Rect {
                    x: block.x + x + dx,
                    y: block.y + y + dy,
                    ..block
                })
            })
            .collect();
        for (item, holder) in self.out_of_flow.split_off(start).into_iter().zip(holders) {
            let rank = elements
                .iter()
                .position(|element| Some(element.node) == holder);
            if let Some(Some(block)) = rank.and_then(|rank| blocks.get(rank)) {
                let placed = self.layout_out_of_flow(item, *block, None);
                boxes.push(placed);
            } else {
                self.out_of_flow.push(item);
            }
        }
    }

    /// Décale de (`dx`, `dy`) la position statique des boîtes hors flux mises
    /// en attente depuis le rang `from` : elles suivent la boîte qui les
    /// contient quand celle-ci est déplacée après sa mise en page.
    fn shift_out_of_flow(&mut self, from: usize, dx: f32, dy: f32) {
        for waiting in self.out_of_flow.iter_mut().skip(from) {
            waiting.static_x += dx;
            waiting.static_y += dy;
        }
    }

    /// Met en page une boîte hors flux dans son bloc conteneur `cb` (CSS 2
    /// §10.3.7 et §10.6.4). `holder` is the element that holds it, if it is
    /// not an inline one nor the window.
    fn layout_out_of_flow(
        &mut self,
        item: OutOfFlow,
        cb: Rect,
        holder: Option<NodeId>,
    ) -> Fragment {
        let waiting = self.out_of_flow.len();
        let style = &item.style;
        let inset = style.inset;
        let (left, right) = (inset.left.resolve(cb.w), inset.right.resolve(cb.w));
        let (top, bottom) = (inset.top.resolve(cb.h), inset.bottom.resolve(cb.h));
        let margin_left = style.margin.left.resolve(cb.w);
        let margin_right = style.margin.right.resolve(cb.w);
        let margin_top = style.margin.top.resolve(cb.w);
        let margin_bottom = style.margin.bottom.resolve(cb.w);
        let (ml, mr) = (margin_left.unwrap_or(0.0), margin_right.unwrap_or(0.0));
        let (mt, mb) = (margin_top.unwrap_or(0.0), margin_bottom.unwrap_or(0.0));
        let pad = edges_px(style.padding, cb.w);
        let bw = style.border_widths();
        let extras_w = pad.left + pad.right + bw.left + bw.right;
        let extras_h = pad.top + pad.bottom + bw.top + bw.bottom;
        let content = |outer: f32, extras: f32| {
            if style.border_box {
                (outer - extras).max(0.0)
            } else {
                outer
            }
        };
        let clamp_w = |w: f32| {
            let max = style
                .max_width
                .resolve(cb.w)
                .map_or(f32::INFINITY, |v| content(v, extras_w));
            let min = style
                .min_width
                .resolve(cb.w)
                .map_or(0.0, |v| content(v, extras_w));
            w.min(max).max(min).max(0.0)
        };
        // A replaced element keeps its size; a form control stretches.
        let has_intrinsic = self.doc.element(item.node).is_some_and(|el| {
            let control = ["input", "select", "textarea"];
            el.name == "svg"
                || (self.intrinsic_size(item.node, style).is_some()
                    && !control.iter().any(|name| el.is_html(name)))
        });
        // Largeur : imposée, étirée entre `left` et `right`, ou ajustée au contenu.
        let (mode, available) = match (style.width.resolve(cb.w), left, right) {
            (Some(w), _, _) => (Width::Fixed(clamp_w(content(w, extras_w))), cb.w),
            (None, Some(l), Some(r)) if !has_intrinsic => (
                Width::Fixed(clamp_w((cb.w - l - r - ml - mr - extras_w).max(0.0))),
                cb.w,
            ),
            (None, l, r) => (
                Width::ShrinkToFit,
                (cb.w - l.unwrap_or(0.0) - r.unwrap_or(0.0)).max(0.0),
            ),
        };
        // Hauteur : imposée, ou étirée entre `top` et `bottom`.
        let clamp_h = |h: f32| {
            let max = resolve_height(style.max_height, Some(cb.h))
                .map_or(f32::INFINITY, |v| content(v, extras_h));
            let min =
                resolve_height(style.min_height, Some(cb.h)).map_or(0.0, |v| content(v, extras_h));
            h.min(max).max(min).max(0.0)
        };
        let fixed_h = match (resolve_height(style.height, Some(cb.h)), top, bottom) {
            (Some(h), _, _) => Some(clamp_h(content(h, extras_h))),
            (None, Some(t), Some(b)) if !has_intrinsic => {
                Some(clamp_h((cb.h - t - b - mt - mb - extras_h).max(0.0)))
            }
            _ => None,
        };
        let space = Space {
            cb_w: available,
            cb_x: 0.0,
            y: 0.0,
            mode,
            cb_h: Some(cb.h),
            fixed_h,
            soft_h: false,
            through: false,
        };
        let fragment = self.layout_box(item.node, style, space, item.depth);
        let (w, h) = (fragment.border_box.w, fragment.border_box.h);
        // Position : les décalages l'emportent ; à défaut, la position statique.
        // Des marges automatiques centrent une boîte dont tout le reste est fixé.
        let x = match (left, right) {
            (Some(l), Some(r)) => {
                let free = cb.w - l - r - w;
                match (margin_left, margin_right) {
                    (None, None) => cb.x + l + (free / 2.0).max(0.0),
                    (None, Some(m)) => cb.x + l + (free - m).max(0.0),
                    _ => cb.x + l + ml,
                }
            }
            (Some(l), None) => cb.x + l + ml,
            (None, Some(r)) => cb.x + cb.w - r - mr - w,
            (None, None) => {
                ml + item.settled[0].place(w + ml + mr, item.static_x, (cb.x, cb.x + cb.w))
            }
        };
        let y = match (top, bottom) {
            (Some(t), Some(b)) => {
                let free = cb.h - t - b - h;
                match (margin_top, margin_bottom) {
                    (None, None) => cb.y + t + (free / 2.0).max(0.0),
                    (None, Some(m)) => cb.y + t + (free - m).max(0.0),
                    _ => cb.y + t + mt,
                }
            }
            (Some(t), None) => cb.y + t + mt,
            (None, Some(b)) => cb.y + cb.h - b - mb - h,
            (None, None) => {
                mt + item.settled[1].place(h + mt + mb, item.static_y, (cb.y, cb.y + cb.h))
            }
        };
        let mut fragment = Fragment::Box(BoxFragment {
            adrift: holder.is_none() || self.doc.flat_parent(item.node) != holder,
            ..fragment
        });
        if let Fragment::Box(b) = &fragment {
            let (dx, dy) = (x - b.border_box.x, y - b.border_box.y);
            fragment.translate(dx, dy);
            self.shift_out_of_flow(waiting, dx, dy);
        }
        fragment
    }

    /// Largeur de contenu la plus grande d'une boîte de style `style` dont
    /// les enfants sont `children` : la plus large des boîtes empilées, ou
    /// la somme des éléments d'une rangée flexible.
    fn max_content_of(&self, style: &ComputedStyle, children: &[Fragment], available: f32) -> f32 {
        if style.contains_width() {
            return 0.0;
        }
        if style.flex_container && style.flex_direction.is_row() {
            let in_flow = children
                .iter()
                .filter(|c| !matches!(c, Fragment::Box(b) if b.style.is_out_of_flow()))
                .count();
            let gap = style.column_gap.resolve(available).unwrap_or(0.0);
            #[expect(
                clippy::cast_precision_loss,
                reason = "nombre d'éléments petit devant 2^24"
            )]
            let gaps = gap * in_flow.saturating_sub(1) as f32;
            children
                .iter()
                .filter(|c| !matches!(c, Fragment::Box(b) if b.style.is_out_of_flow()))
                .map(|c| flex::item_contribution(style, c, self.max_content(c, available)))
                .sum::<f32>()
                + gaps
        } else {
            // Floats stand side by side, and beside the lines and the boxes
            // that come next, if these do not let them in.
            let mut widest = 0.0_f32;
            let (mut left, mut right) = (0.0_f32, 0.0_f32);
            for child in children {
                let width = self.max_content(child, available);
                let Fragment::Box(b) = child else {
                    widest = widest.max(left + width + right);
                    (left, right) = (0.0, 0.0);
                    continue;
                };
                if b.style.is_out_of_flow() {
                    continue;
                }
                widest = widest.max(left + right);
                if matches!(b.style.clear, brookite::Clear::Left | brookite::Clear::Both) {
                    left = 0.0;
                }
                if matches!(
                    b.style.clear,
                    brookite::Clear::Right | brookite::Clear::Both
                ) {
                    right = 0.0;
                }
                match b.style.float {
                    brookite::Float::Left => left += width,
                    brookite::Float::Right => right += width,
                    brookite::Float::None => {
                        let beside = match b.node {
                            Some(node) => self.avoids_floats(node, &b.style),
                            None => b.style.display == Display::Table,
                        };
                        widest = widest.max(if beside { left + width + right } else { width });
                        (left, right) = (0.0, 0.0);
                    }
                }
            }
            widest.max(left + right)
        }
    }

    /// Taille intrinsèque de `node` : celle de son image, ou la taille par
    /// défaut d'un champ de formulaire.
    fn intrinsic_size(&self, node: NodeId, style: &ComputedStyle) -> Option<(f32, f32)> {
        self.intrinsic_dimensions(node, style, None)
            .map(|(w, h, _)| (w, h))
    }

    /// Comme [`Engine::intrinsic_size`], avec un troisième terme : vrai si
    /// l'élément garde ses proportions quand une seule dimension est imposée.
    /// `available` is the width that an element with a ratio but no size of
    /// its own fills (`<iframe>` with `aspect-ratio`).
    fn intrinsic_dimensions(
        &self,
        node: NodeId,
        style: &ComputedStyle,
        available: Option<f32>,
    ) -> Option<(f32, f32, bool)> {
        let element = self.doc.element(node)?;
        // `<canvas>` : ses attributs `width` et `height`, 300 × 150 à défaut.
        let attribute = |name: &str, default: f32| {
            element
                .attr(name)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| *v >= 0.0)
                .unwrap_or(default)
        };
        // Width, height, and whether the element has a ratio. Without one,
        // the size is the one it takes for want of a better one.
        let own = if let Some((w, h)) = self.natural_size(node) {
            let missing = |name: &str| element.attr(name).is_none_or(|value| value.contains('%'));
            let ratio = element.name != "svg"
                || !missing("viewBox")
                || !(missing("width") || missing("height"));
            Some((w, h, ratio))
        } else if element.is_html("canvas") {
            Some((attribute("width", 300.0), attribute("height", 150.0), true))
        } else if element.is_html("iframe") || element.is_html("video") {
            // Their attributes are presentational hints.
            Some((300.0, 150.0, false))
        } else if element.name == "svg"
            && let Some(ratio) = style.aspect_ratio
            // A percentage is not the room that is there, and where it has no
            // meaning yet the picture counts for its default width.
            && let Some(room) = if style.width == Size::Auto {
                available
            } else {
                Some(300.0)
            }
        {
            // A `viewBox` or `aspect-ratio` alone: a ratio without a size.
            Some((room, room / ratio, true))
        } else {
            None
        };
        if let Some((w, h, keeps)) = own {
            // `aspect-ratio` takes the place of the ratio of the element.
            return Some(match style.aspect_ratio {
                Some(ratio) if !(keeps && style.own_ratio_first) => {
                    // A ratio without a size: the element fills the room.
                    let w = if keeps { w } else { available.unwrap_or(w) };
                    (w, w / ratio, true)
                }
                _ => (w, h, keeps),
            });
        }
        if !element.is_html("input") && !element.is_html("select") && !element.is_html("textarea") {
            return None;
        }
        self.control_size(node, element, style)
            .map(|(w, h)| (w, h, false))
    }

    /// Whether the replaced element `node` has a ratio (a `viewBox`,
    /// `aspect-ratio`) but no size: it takes the width it is given.
    pub(crate) fn has_only_a_ratio(&self, node: NodeId, style: &ComputedStyle) -> bool {
        style.width == Size::Auto
            && style.aspect_ratio.is_some()
            && self.doc.element(node).is_some_and(|el| {
                el.is_html("iframe") || el.is_html("video") || self.is_picture_without_size(node)
            })
    }

    /// Whether `node` is an SVG picture that has no width of its own.
    pub(crate) fn is_picture_without_size(&self, node: NodeId) -> bool {
        self.doc.element(node).is_some_and(|el| el.name == "svg")
            && self.natural_size(node).is_none()
    }

    /// Border-box width that the replaced element or form control `b` has by
    /// itself, whatever it was given; `None` for another box, or for a width
    /// set in pixels.
    fn natural_width(&self, b: &BoxFragment) -> Option<f32> {
        if matches!(b.style.width, Size::Px(_)) {
            return None;
        }
        let (w, h, keeps) = self.intrinsic_dimensions(b.node?, &b.style, None)?;
        let automatic = b.style.width == Size::Auto;
        // A percentage height that was known has done its work.
        if automatic
            && !matches!(b.style.height, Size::Auto | Size::Px(_))
            && b.border_box.w < UNLIMITED / 2.0
        {
            return Some(b.border_box.w);
        }
        let pad = edges_px(b.style.padding, 0.0);
        let bw = b.style.border_widths();
        let extras = (
            pad.left + pad.right + bw.left + bw.right,
            pad.top + pad.bottom + bw.top + bw.bottom,
        );
        let natural = if keeps {
            replaced_width(&b.style, (w, h), (None, None, None), extras)
        } else {
            w
        };
        let natural = bounded_width(&b.style, natural, extras.0);
        // The box may be wider, stretched by what is around it. Narrower, a
        // percentage was known: that of a container sized by its height, say.
        Some(if automatic {
            natural
        } else {
            natural.min(b.border_box.w)
        })
    }

    /// Whether the width of `b` is that of its container for want of a size:
    /// it asks for no room by itself.
    fn fills_the_room(&self, b: &BoxFragment) -> bool {
        !matches!(b.style.height, Size::Px(_))
            && b.node.is_some_and(|n| self.has_only_a_ratio(n, &b.style))
    }

    /// Taille par défaut d'un champ de formulaire.
    fn control_size(
        &self,
        node: NodeId,
        element: &rutilium_dom::ElementData,
        style: &ComputedStyle,
    ) -> Option<(f32, f32)> {
        let line = style.line_height_px();
        Some(match element.name.as_str() {
            "input" => match element.attr("type").map(str::to_ascii_lowercase).as_deref() {
                Some("checkbox" | "radio") => (13.0, 13.0),
                Some("hidden") => (0.0, 0.0),
                // Un bouton prend la largeur de son libellé, estimée d'après
                // le corps du texte.
                Some("submit" | "reset" | "button") => {
                    (self.control_widths.get(&node).copied().unwrap_or(0.0), line)
                }
                _ => (150.0, line),
            },
            // Une liste déroulante prend la largeur de sa plus longue option,
            // et la place de sa flèche.
            "select" => {
                let widest = self.control_widths.get(&node).copied().unwrap_or(24.0);
                (widest + style.font_size * 1.2, line)
            }
            _ => (150.0, line * 2.0),
        })
    }

    /// Largeur extérieure qu'occuperait `fragment` sans contrainte de largeur.
    fn max_content(&self, fragment: &Fragment, available: f32) -> f32 {
        match fragment {
            Fragment::Text(t) => {
                let mut max = fitting(t.layout.calculate_content_widths().max);
                // An inline-level box whose width is a percentage was laid
                // out against the width being measured: it asks for the
                // room of its content only.
                for inline in &t.boxes {
                    if let Fragment::Box(b) = inline
                        && !b.style.is_out_of_flow()
                        && (matches!(b.style.width, Size::Percent(_) | Size::Calc { .. })
                            || !matches!(b.style.min_width, Size::Auto | Size::Px(_))
                            || self.fills_the_room(b))
                    {
                        let margins = px(b.style.margin.left, available)
                            + px(b.style.margin.right, available);
                        max += self.max_content(inline, available) - (b.border_box.w + margins);
                    }
                }
                max.max(0.0).min(available + 1.0e6)
            }
            Fragment::Box(b) => {
                let margins =
                    px(b.style.margin.left, available) + px(b.style.margin.right, available);
                let pad = edges_px(b.style.padding, available);
                let bw = b.style.border_widths();
                let extras = pad.left + pad.right + bw.left + bw.right;
                if self.fills_the_room(b) {
                    return bounded_width(&b.style, 0.0, extras) + margins;
                }
                if let Some(width) = self.natural_width(b) {
                    return width + margins;
                }
                if let Some(width) = flex::specified_width(b) {
                    return width + margins;
                }
                if matches!(b.style.width, Size::Px(_)) {
                    return b.border_box.w + margins;
                }
                let grid = b
                    .node
                    .filter(|_| b.style.grid_container)
                    .and_then(|n| self.grids.get(&n));
                let inner = match (grid, self.table_widths(b)) {
                    _ if b.style.contains_width() => 0.0,
                    (Some(tracks), _) => tracks.max_content,
                    (None, Some((_, max))) => max,
                    (None, None) => self.max_content_of(&b.style, &b.children, available),
                };
                // Le contenu ne descend pas sous `min-width` ni ne dépasse
                // un `max-width` en pixels.
                let outer = bounded_width(&b.style, inner, extras);
                outer + margins
            }
        }
    }

    /// Met en page les enfants de `node` dans la boîte de contenu donnée ;
    /// renvoie les fragments et la hauteur de contenu. `height` : hauteur de
    /// cette boîte de contenu si elle est imposée.
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    fn layout_children(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        x: f32,
        y: f32,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (Vec<Fragment>, f32) {
        let open = std::mem::take(&mut self.open);
        let entering = self.strut;
        if depth > MAX_DEPTH {
            return (Vec::new(), 0.0);
        }
        if self.missing.contains_key(&node) {
            let size = (width, height);
            let text = self.layout_inline(&[node], style, node, x, y, size, 0.0, depth);
            let height = text.layout.height();
            return (vec![Fragment::Text(Box::new(text))], height);
        }
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);

        if style.display == Display::Table {
            return self.layout_table(node, x, y, width, height, depth);
        }
        if style.display == Display::TableRow {
            return self.layout_stray_row(node, style, x, y, width, height, depth);
        }
        if style.flex_container {
            return self.layout_flex(style, node, &children, x, y, width, height, depth);
        }
        if style.grid_container {
            return self.layout_grid(style, node, &children, x, y, width, height, depth);
        }
        self.open = open;
        self.strut = entering;
        self.layout_flow(node, style, children, x, y, width, height, depth)
    }

    /// Lays out `children`, from the element `node`, as blocks and lines.
    #[expect(clippy::too_many_arguments, reason = "boîte de contenu explicite")]
    fn layout_flow(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        children: Vec<NodeId>,
        x: f32,
        y: f32,
        width: f32,
        height: Option<f32>,
        depth: usize,
    ) -> (Vec<Fragment>, f32) {
        let open = std::mem::take(&mut self.open);
        let entering = self.strut;
        let mut fragments = Vec::new();
        if style.display == Display::ListItem
            && let Some(marker) = self.list_marker(node, style, x, y)
        {
            fragments.push(marker);
        }

        let clamps = style.clamped_lines();
        if let Some(lines) = clamps {
            let goes_on = self.clamp.as_ref().is_some_and(|clamp| clamp.goes_on);
            self.clamp = Some(ellipsis::Clamp::new(lines, goes_on));
        }
        let (waiting, floats) = (self.out_of_flow.len(), self.floats.len());
        let mut cursor = y;
        let mut pending_margin = Margins::default();
        // True until something in flow separates the margins of the children
        // from the top of the box: they are above it, already counted.
        let mut leading = open.top;
        let mut floating = false;
        // True while the margins at the end are those of an empty box that
        // `clear` brought down: they do not go through the bottom.
        let mut held = false;
        let mut run: Vec<NodeId> = Vec::new();
        // What the lines of `run` are known to hold before a float.
        let mut run_lines = floats::RunLines::default();
        let mut next = 0;
        while let Some(&child) = children.get(next) {
            let parts = self.stray_table_parts(&children[next..]);
            if parts > 0 {
                self.flush_inline(
                    &mut run,
                    style,
                    node,
                    x,
                    &mut cursor,
                    &mut pending_margin,
                    (width, height),
                    depth,
                    &mut fragments,
                );
                (leading, held) = (false, false);
                let top = cursor + std::mem::take(&mut pending_margin).sum();
                let parts = children[next..next + parts].to_vec();
                next += parts.len();
                if let Some(table) =
                    self.layout_anonymous_table(style, parts, (x, width), top, depth)
                {
                    cursor = table.border_box.y + table.border_box.h;
                    fragments.push(Fragment::Box(table));
                }
                continue;
            }
            next += 1;
            // Une boîte hors flux ne prend pas de place : elle attend son bloc
            // conteneur, avec pour position statique le point où elle serait.
            if let Some(child_style) = self.style(child).filter(|s| s.is_out_of_flow()) {
                // Boîte en ligne à l'origine : sa position statique est dans
                // la ligne en cours, elle suit donc le texte qui l'entoure.
                // A block is under that line.
                if !run.is_empty()
                    || matches!(child_style.display, Display::Inline | Display::InlineBlock)
                {
                    run.push(child);
                    continue;
                }
                let item = OutOfFlow {
                    node: child,
                    style: Arc::clone(child_style),
                    static_x: x,
                    static_y: cursor + pending_margin.sum().max(0.0),
                    settled: Default::default(),
                    depth,
                };
                self.out_of_flow.push(item);
                continue;
            }
            if let Some(child_style) = self
                .style(child)
                .filter(|s| s.float != brookite::Float::None)
                .cloned()
            {
                // Flottant : placé au niveau du flux en cours — en haut de la
                // suite en ligne s'il y en a une —, il ne prend pas de place.
                let top = cursor + pending_margin.sum().max(0.0);
                floating = true;
                let line = self.line_before_float(
                    &run,
                    &mut run_lines,
                    style,
                    node,
                    (x, top),
                    (width, height),
                    first_line_of_block(&fragments, x),
                    depth,
                );
                let placed =
                    self.place_float(child, &child_style, x, width, (top, line), height, depth);
                fragments.push(placed);
                continue;
            }
            if !self.is_block_level(child, depth) {
                run.push(child);
                continue;
            }
            if self.flush_inline(
                &mut run,
                style,
                node,
                x,
                &mut cursor,
                &mut pending_margin,
                (width, height),
                depth,
                &mut fragments,
            ) {
                (leading, held) = (false, false);
            }
            let Some(mut child_style) = self.style(child).cloned() else {
                continue;
            };
            let through = child_style.display == Display::Inline;
            if through {
                without_box(&mut child_style);
            }
            if child_style.width == Size::Auto
                && child_style.width_keyword == SizeKeyword::None
                && self
                    .doc
                    .element(child)
                    .is_some_and(|element| element.is_html("button"))
            {
                // A button never fills the width, even as a block.
                Arc::make_mut(&mut child_style).width_keyword = SizeKeyword::FitContent;
            }
            let margin_bottom = px(child_style.margin.bottom, width);
            // Fusion des marges entre frères adjacents.
            let strut = if leading {
                entering
            } else {
                Strut {
                    from: cursor,
                    margins: pending_margin,
                }
            };
            let above = self.margins_above(child, &child_style, (width, height), strut, depth);
            // A box moved down by `clear` is not against what is above it.
            leading &= !(floating && child_style.clear != brookite::Clear::None);
            // `clear` : la boîte passe sous les flottants désignés. Its top
            // margin then counts for nothing.
            let under = self.float_clearance(child_style.clear);
            let clear = under.filter(|clear| *clear > strut.with(above.top).end());
            leading &= clear.is_none();
            let mut gap = pending_margin.with(above.margins);
            let (mut band_x, mut band_w) = (x, width);
            let avoids = !self.floats.is_empty() && self.avoids_floats(child, &child_style);
            let needed = match child_style.width {
                Size::Px(w) => w,
                _ => 0.0,
            };
            if leading {
                // One that does not fit beside the floats goes under them,
                // and its margin does not move the box it is in.
                gap = pending_margin;
                leading =
                    !avoids || self.float_fit(cursor, 1.0, needed, x, width).0 - cursor < 0.01;
            }
            let mut top = clear.unwrap_or(if above.through {
                strut.with(above.top).end()
            } else {
                cursor + gap.sum()
            });
            if avoids {
                // Une boîte qui établit son propre contexte se range à côté
                // des flottants, ou dessous si elle n'y tient pas.
                let (fit_top, left, right) = self.float_fit(top, 1.0, needed, x, width);
                top = fit_top;
                band_x = left;
                band_w = (right - left).max(0.0);
            }
            self.strut = match clear {
                _ if leading => strut.with(above.top),
                Some(clear) => Strut {
                    from: clear - above.top.sum(),
                    margins: above.top,
                },
                None => Strut {
                    from: cursor,
                    margins: pending_margin.with(above.top),
                },
            };
            let space = Space {
                cb_w: band_w,
                cb_x: band_x,
                y: top,
                mode: Width::Stretch,
                cb_h: height,
                fixed_h: None,
                soft_h: false,
                through,
            };
            let waiting = self.out_of_flow.len();
            let fragment = self.layout_box(child, &child_style, space, depth);
            let escaping = std::mem::take(&mut self.escaping);
            if above.through && fragment.border_box.h == 0.0 {
                // Bloc vide de hauteur nulle : ses marges haute et basse se
                // rejoignent et fusionnent avec celles de ses voisins. Un
                // bloc vide descendu par `clear` compte, lui : c'est ainsi
                // qu'un conteneur englobe ses flottants (« clearfix »).
                held |= under.is_some_and(|under| under > cursor);
                if let Some(clear) = clear {
                    cursor = clear - above.top.sum();
                    gap = above.margins;
                }
                pending_margin = gap;
            } else {
                cursor = fragment.border_box.y + fragment.border_box.h;
                pending_margin = escaping.and(margin_bottom);
                (leading, held) = (false, false);
            }
            let mut fragment = Fragment::Box(fragment);
            // Positionnement relatif : la boîte est décalée après coup, sans
            // effet sur le flux.
            let (dx, dy) = relative_offset(&child_style, (width, height));
            if (dx, dy) != (0.0, 0.0) {
                fragment.translate(dx, dy);
                self.shift_out_of_flow(waiting, dx, dy);
            }
            fragments.push(fragment);
        }
        if self.flush_inline(
            &mut run,
            style,
            node,
            x,
            &mut cursor,
            &mut pending_margin,
            (width, height),
            depth,
            &mut fragments,
        ) {
            held = false;
        }
        if open.bottom && !held {
            self.escaping = pending_margin;
        } else {
            cursor += pending_margin.sum();
        }
        if clamps.is_some()
            && let Some(clamp) = self.clamp.take()
            && let Some(bottom) = clamp.bottom
        {
            // What comes after the last line shown takes no room.
            cursor = cursor.min(bottom);
            if clamp.ends_whole && clamp.left_out && !clamp.goes_on {
                // The last line shown was whole, and other lines follow: it
                // is laid out again with an ellipsis.
                self.out_of_flow.truncate(waiting);
                self.floats.truncate(floats);
                self.clamp = Some(ellipsis::Clamp::new(0, true));
                self.open = open;
                self.strut = entering;
                return self.layout_children(node, style, x, y, width, height, depth);
            }
        }
        (fragments, (cursor - y).max(0.0))
    }

    /// Met en page la suite en ligne accumulée dans `run`, s'il y en a une.
    /// Returns whether it made lines.
    #[expect(clippy::too_many_arguments, reason = "état du flux de blocs en cours")]
    fn flush_inline(
        &mut self,
        run: &mut Vec<NodeId>,
        style: &Arc<ComputedStyle>,
        parent: NodeId,
        x: f32,
        cursor: &mut f32,
        pending_margin: &mut Margins,
        (width, height): (f32, Option<f32>),
        depth: usize,
        fragments: &mut Vec<Fragment>,
    ) -> bool {
        if run.is_empty() {
            return false;
        }
        let nodes = std::mem::take(run);
        // Une suite faite uniquement de blancs fusionnables (et de boîtes
        // hors flux) ne crée aucune ligne.
        let mut waiting = Vec::new();
        let empty = nodes
            .iter()
            .all(|n| self.makes_no_line(*n, style.white_space, &mut waiting, depth));
        if empty {
            // Les boîtes hors flux de la suite se placent comme des blocs.
            for n in waiting {
                if let Some(child_style) = self.style(n).filter(|s| s.is_out_of_flow()).cloned() {
                    // The inline elements around it move it.
                    let (dx, dy) = std::iter::successors(self.doc.flat_parent(n), |around| {
                        self.doc.flat_parent(*around)
                    })
                    .take_while(|around| *around != parent)
                    .filter_map(|around| self.style(around))
                    .map(|around| relative_offset(around, (width, height)))
                    .fold((0.0, 0.0), |sum, own| (sum.0 + own.0, sum.1 + own.1));
                    // It would be on a line of its own, if it is inline.
                    let inline =
                        matches!(child_style.display, Display::Inline | Display::InlineBlock);
                    let top = *cursor + pending_margin.sum().max(0.0);
                    let static_x = if inline {
                        let (left, right) = self.float_band(top, top + 1.0, x, width);
                        match style.text_align {
                            TextAlign::Center | TextAlign::WebkitCenter => {
                                f32::midpoint(left, right)
                            }
                            TextAlign::Right | TextAlign::WebkitRight | TextAlign::End => right,
                            _ => left,
                        }
                    } else {
                        x
                    };
                    let item = OutOfFlow {
                        node: n,
                        style: child_style,
                        static_x: static_x + dx,
                        static_y: top + dy,
                        settled: Default::default(),
                        depth,
                    };
                    if self.inline_holder(&item, parent).is_some() {
                        // An element without a line is a point.
                        let (x, y) = (item.static_x, item.static_y);
                        let (w, h) = (0.0, 0.0);
                        let placed = self.layout_out_of_flow(item, Rect { x, y, w, h }, None);
                        fragments.push(placed);
                    } else {
                        self.out_of_flow.push(item);
                    }
                }
            }
            return false;
        }
        *cursor += std::mem::take(pending_margin).sum();
        // `text-indent` vaut pour la première ligne du bloc : pas après une
        // boîte de bloc ou une autre suite en ligne, sauf avec `each-line`.
        let first = first_line_of_block(fragments, x);
        let indent = if first || style.text_indent_each_line {
            first_line_indent(style, width)
        } else {
            0.0
        };
        let mut fragment = self.layout_inline(
            &nodes,
            style,
            parent,
            x,
            *cursor,
            (width, height),
            indent,
            depth,
        );
        *cursor += self.cut_lines(&mut fragment, style, parent, width);
        if let Some(clamp) = &mut self.clamp
            && clamp.left == 0
        {
            clamp.bottom.get_or_insert(*cursor);
        }
        fragments.push(Fragment::Text(Box::new(fragment)));
        true
    }

    /// True if `node`, in the flow of a line, gives no line on its own: a
    /// space, an inline box without content nor edges, a box out of flow.
    /// The latter go to `waiting`. `space` is the `white-space` around it.
    fn makes_no_line(
        &self,
        node: NodeId,
        space: WhiteSpace,
        waiting: &mut Vec<NodeId>,
        depth: usize,
    ) -> bool {
        if let Some(text) = self.doc.text(node) {
            return text.is_empty() || (space.collapses() && text.chars().all(collapsible_ws));
        }
        let Some(style) = self.style(node) else {
            return true;
        };
        if style.is_out_of_flow() {
            waiting.push(node);
            return true;
        }
        if style.display != Display::Inline
            || style.float != brookite::Float::None
            || inline_edges(style, 0.0) != (0.0, 0.0)
            || depth > MAX_DEPTH
            || self.doc.element(node).is_some_and(|e| {
                e.ns != rutilium_dom::Namespace::Html
                    || LINE_MAKERS.iter().any(|name| e.is_html(name))
            })
        {
            return false;
        }
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);
        children
            .into_iter()
            .all(|child| self.makes_no_line(child, style.white_space, waiting, depth + 1))
    }

    /// Puce ou numéro d'un élément de liste, placé à gauche de son contenu.
    fn list_marker(
        &mut self,
        node: NodeId,
        style: &Arc<ComputedStyle>,
        x: f32,
        y: f32,
    ) -> Option<Fragment> {
        // One inside is part of the text, as generated content.
        if style.list_inside {
            return None;
        }
        // What the page says of `::marker`.
        let own = self.styles.pseudo(node, brookite::PseudoElement::Marker);
        let words = match own {
            Some(own) => own.content.as_deref(),
            None => style.list_text.as_deref(),
        };
        let text = match words {
            Some(items) => items
                .iter()
                .map(|item| match item {
                    brookite::ContentItem::Text(text) => text.as_str(),
                    brookite::ContentItem::Attr(name) => self
                        .doc
                        .element(node)
                        .and_then(|e| e.attr(name))
                        .unwrap_or_default(),
                })
                .collect(),
            None => match style.list_style {
                ListStyle::None => return None,
                ListStyle::Disc => "\u{2022}".to_owned(),
                ListStyle::Circle => "\u{25e6}".to_owned(),
                ListStyle::Square => "\u{25aa}".to_owned(),
                ListStyle::DisclosureOpen => "\u{25be}".to_owned(),
                ListStyle::DisclosureClosed => "\u{25b8}".to_owned(),
                ListStyle::Decimal => format!("{}.\u{a0}", list_number(self.doc, node)),
            },
        };
        if text.is_empty() {
            return None;
        }
        let mut style = ComputedStyle::clone(own.unwrap_or(style));
        style.white_space = brookite::WhiteSpace::Pre;
        let family = css_font_family(&style.font_family);
        let root = text_style(&style, &family, brush(&style, node, false));
        let mut builder = self
            .text
            .layouts
            .tree_builder(&mut self.text.fonts, 1.0, true, &root);
        builder.push_text(&text);
        let (mut layout, _) = builder.build();
        layout.break_all_lines(None);
        layout.align(Alignment::Start, AlignmentOptions::default());
        // A text ends with the space that it wants.
        let gap = if words.is_some() || style.list_style == ListStyle::Decimal {
            0.0
        } else {
            style.font_size * 0.4
        };
        let marker_x = x - layout.full_width() - gap;
        Some(Fragment::Text(Box::new(TextFragment {
            x: marker_x,
            y,
            layout: Arc::new(layout),
            text: String::new(),
            preserves_space: false,
            boxes: Vec::new(),
            decorations: Vec::new(),
            elements: Arc::default(),
            cuts: Cuts::default(),
            shifts: Shifts::default(),
            hint: false,
        })))
    }

    /// Aplati le sous-arbre en ligne de `node` en éléments de flux.
    fn collect_inline(
        &mut self,
        node: NodeId,
        (available, height): (f32, Option<f32>),
        items: &mut Vec<InlineItem>,
        boxes: &mut Vec<Fragment>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        if let Some(text) = self.doc.text(node) {
            // `text-transform` : celui de l'élément qui porte le texte.
            let transform = self
                .doc
                .node(node)
                .parent
                .and_then(|parent| self.style(parent))
                .map_or(brookite::TextTransform::None, |style| style.text_transform);
            let after_letter = items.iter().rev().find_map(|item| match item {
                InlineItem::Text(before) => before.chars().next_back(),
                _ => None,
            });
            let text = transform.apply(text, after_letter.is_some_and(char::is_alphanumeric));
            items.push(InlineItem::Text(text.into_owned()));
            return;
        }
        let Some(el) = self.doc.element(node) else {
            return;
        };
        let Some(style) = self.style(node).cloned() else {
            return;
        };
        if style.is_out_of_flow() {
            // Hors flux au milieu d'un texte : sa position statique sera celle
            // de son emplacement dans la ligne ; en attendant, l'origine du
            // contexte en ligne.
            let (static_x, static_y) = self.inline_origin;
            items.push(InlineItem::Anchor(self.out_of_flow.len()));
            self.out_of_flow.push(OutOfFlow {
                node,
                style,
                static_x,
                static_y,
                settled: Default::default(),
                depth,
            });
            return;
        }
        if el.is_html("br") {
            // U+2028 : saut de ligne obligatoire, non fusionné avec les blancs.
            items.push(InlineItem::Text("\u{2028}".to_owned()));
            return;
        }
        // A replaced element or a form control stays one box in the line
        // when a page gives it `display: inline`.
        let atomic = style.display == Display::InlineBlock
            || (style.display == Display::Inline
                && [
                    "img", "iframe", "canvas", "video", "input", "select", "textarea", "button",
                ]
                .iter()
                .any(|name| el.is_html(name)));
        if atomic {
            let margin = edges_px(style.margin, available);
            let space = Space {
                cb_w: available,
                cb_x: 0.0,
                y: 0.0,
                mode: Width::ShrinkToFit,
                cb_h: height,
                fixed_h: None,
                soft_h: false,
                through: false,
            };
            let waiting = self.out_of_flow.len();
            let fragment = self.layout_box(node, &style, space, depth);
            // La boîte en ligne réservée inclut les marges. `layout_box` a déjà
            // décalé le fragment de la marge gauche ; reste la marge haute.
            let mut fragment = Fragment::Box(fragment);
            fragment.translate(0.0, margin.top);
            self.shift_out_of_flow(waiting, 0.0, margin.top);
            let waiting = waiting..self.out_of_flow.len();
            items.push(InlineItem::Box(boxes.len(), waiting));
            boxes.push(fragment);
            return;
        }
        items.push(InlineItem::Start { style, node });
        let mut children = Vec::new();
        self.flow_children(node, &mut children, depth);
        for child in children {
            self.collect_inline(child, (available, height), items, boxes, depth + 1);
        }
        items.push(InlineItem::End);
    }

    /// Contexte de mise en forme en ligne : construit le texte stylé, coupe
    /// les lignes à `width` et place les boîtes en ligne-bloc.
    /// `height` is the height of the containing block, when it is set: the
    /// percentages of these boxes refer to it.
    #[expect(clippy::too_many_arguments, reason = "espace de contraintes explicite")]
    fn layout_inline(
        &mut self,
        nodes: &[NodeId],
        style: &Arc<ComputedStyle>,
        parent: NodeId,
        x: f32,
        y: f32,
        (width, height): (f32, Option<f32>),
        indent: f32,
        depth: usize,
    ) -> TextFragment {
        let mut items = Vec::new();
        let mut boxes = Vec::new();
        let line_start = self.line_start.take();
        let out_of_flow_start = self.out_of_flow.len();
        self.inline_origin = (x, y);
        for node in nodes {
            if *node == parent
                && let Some(text) = self.missing.get(node)
            {
                // The line of an image that did not come.
                let text = style.text_transform.apply(text, false);
                items.push(InlineItem::Text(text.into_owned()));
                continue;
            }
            self.collect_inline(*node, (width, height), &mut items, &mut boxes, depth);
        }

        // The caret of a text field goes on the line after the last break.
        let mut below = Vec::new();
        if !self
            .doc
            .element(parent)
            .is_some_and(|e| e.is_html("textarea"))
        {
            below = drop_last_break(&mut items, style.white_space);
            drop_last_space(&mut items, style.white_space);
        }

        // Les chaînes de familles doivent survivre au constructeur Parley.
        let root_family = css_font_family(&style.font_family);
        let families: Vec<String> = items
            .iter()
            .map(|item| match item {
                InlineItem::Start { style, .. } => css_font_family(&style.font_family),
                _ => String::new(),
            })
            .collect();

        let root = text_style(style, &root_family, brush(style, parent, false));
        let mut builder = self
            .text
            .layouts
            .tree_builder(&mut self.text.fonts, 1.0, true, &root);
        // Everything the paragraph is shaped from, in order: the shaped
        // paragraph is kept under this key from one layout to the next.
        // Each entry opens with a control character and text carries its
        // length, so that two different sequences never read the same.
        let mut key = format!("{root:?}");
        let mut source = String::new();
        // Cale de fin de chaque élément en ligne ouvert.
        let mut closing: Vec<(f32, bool, bool)> = Vec::new();
        // The inline elements.
        let mut elements: Vec<Decorated> = Vec::new();
        // For each open one, its rank, and whether it has something in a line.
        let mut open: Vec<(NodeId, bool)> = Vec::new();
        // Brush of each open inline element: its spacers carry it, so that
        // they are found as part of the element.
        let mut brushes: Vec<TextBrush> = Vec::new();
        // `text-indent` : une cale de `indent` pixels en tête de la première
        // ligne et, avec `each-line`, après chaque `<br>`. Un retrait négatif
        // n'est pas rendu.
        const COLLAPSIBLE: [char; 4] = [' ', '\t', '\n', '\r'];
        // True at the start of the line and after a collapsible space.
        let mut after_space = true;
        // True while a spacer stands between the previous text and the
        // next one: only then does the collapsing need this help, and the
        // text is otherwise left whole, with its wrap opportunities.
        let mut hidden = true;
        // Whether the text library would end a line beside a box here. It goes
        // by the last text, of which there is none at the start: a spacer
        // without width tells it that `white-space` has changed.
        let mut breaks = true;
        // Out-of-flow elements alone make no line: nothing is put beside them.
        let has_line = items.iter().any(|item| match item {
            InlineItem::Box(..) => true,
            InlineItem::Text(text) => !text.trim_start_matches(COLLAPSIBLE).is_empty(),
            _ => false,
        });
        let spacer_style = |width: f32, wraps: bool, brush: Option<TextBrush>| TextStyle {
            font_size: 0.0,
            line_height: ParleyLineHeight::Absolute(0.0),
            letter_spacing: width,
            word_spacing: 0.0,
            has_underline: false,
            has_strikethrough: false,
            text_wrap_mode: if wraps {
                TextWrapMode::Wrap
            } else {
                TextWrapMode::NoWrap
            },
            brush: brush.unwrap_or(root.brush),
            ..root.clone()
        };
        macro_rules! spacer {
            ($width:expr, $wraps:expr) => {
                spacer!($width, $wraps, SPACER)
            };
            ($width:expr, $wraps:expr, $mark:expr) => {{
                // One without width is no part of the element.
                let brush = brushes.last().copied().filter(|_| $width > 0.0);
                let spacer = spacer_style($width, $wraps, brush);
                let _ = write!(key, "\u{1}{spacer:?}\u{2}1:{}\u{3}", $mark);
                builder.push_style_span(spacer);
                builder.push_text($mark.encode_utf8(&mut [0; 4]));
                builder.pop_style_span();
                source.push($mark);
                breaks = $wraps;
            }};
        }
        // A place in the line, without size: it neither breaks a word nor makes
        // a line.
        macro_rules! place {
            ($id:expr, $ends:expr) => {{
                let (id, ends): (u64, bool) = ($id, $ends);
                if ends && source.ends_with(['\n', '\u{2028}']) {
                    // Alone on the line that a break opened, a place would
                    // take away the height of that line.
                    spacer!(0.0, breaks, SPACER_START);
                    hidden = true;
                }
                // After a space, it is the box that has the space kept before
                // it, which one out of flow does not; the line may break there
                // anyway.
                let spaced = builder.has_pending_whitespace() && !ends;
                hidden |= spaced;
                let _ = write!(key, "\u{4}{id}");
                builder.push_inline_box(InlineBox {
                    id,
                    kind: if spaced {
                        InlineBoxKind::InFlow
                    } else {
                        InlineBoxKind::OutOfFlow
                    },
                    index: 0,
                    width: 0.0,
                    height: 0.0,
                    baseline: None,
                    vertical_align: VerticalAlign::BASELINE,
                });
            }};
        }
        let root_wraps = style.white_space.wraps();
        if let Some((held, spaced)) = line_start.as_ref().map(floats::LineBefore::start) {
            if !root_wraps {
                spacer!(0.0, false, SPACER_START);
            }
            let _ = write!(key, "\u{5}{held:?}");
            builder.push_inline_box(held);
            if spaced {
                let _ = write!(key, "\u{2}1: \u{3}");
                builder.push_text(" ");
                source.push(' ');
            } else {
                after_space = false;
            }
            if !(spaced && root_wraps) {
                spacer!(0.0, root_wraps, SPACER_START);
            }
        } else if indent > 0.0 && !items.is_empty() {
            spacer!(indent, root_wraps);
        }
        // Font size of each open element, and whether its own height is still
        // to be counted in a line that is not as high as its text.
        let outer = style;
        let quirks = self.doc.quirks_mode == rutilium_dom::QuirksMode::Quirks;
        let mut sizes: Vec<(f32, bool)> = Vec::new();
        let ends = ends_line(&items, style.white_space);
        for ((item, family), ends) in items.iter().zip(&families).zip(ends) {
            match item {
                InlineItem::Start { style, node } => {
                    let (before, after) = inline_edges(style, width);
                    let wraps = style.white_space.wraps();
                    let around = sizes.last().map_or(outer.font_size, |size| size.0);
                    let span = TextStyle {
                        vertical_align: vertical_align(style.vertical_align, around),
                        ..text_style(style, family, brush(style, *node, false))
                    };
                    let apart = style.vertical_align != brookite::VerticalAlign::Baseline
                        || style.font_size != outer.font_size
                        || style.line_height != outer.line_height;
                    sizes.push((style.font_size, apart && !quirks));
                    let _ = write!(key, "\u{1}{span:?}");
                    builder.push_style_span(span);
                    brushes.push(brush(style, *node, false));
                    elements.push(Decorated {
                        style: Arc::clone(style),
                        node: *node,
                    });
                    open.push((*node, before > 0.0));
                    if before > 0.0 {
                        spacer!(before, wraps, SPACER_START);
                        hidden = true;
                    }
                    closing.push((after, style.white_space.collapses(), wraps));
                }
                InlineItem::End => {
                    if let Some((after, _, wraps)) = closing.pop()
                        && after > 0.0
                    {
                        spacer!(after, wraps);
                        hidden = true;
                        if let Some((_, filled)) = open.last_mut() {
                            *filled = true;
                        }
                    }
                    if let Some((node, filled)) = open.pop() {
                        if !filled && has_line {
                            place!(EMPTY_BASE + node.index() as u64, ends);
                        }
                        if let Some((_, around)) = open.last_mut() {
                            *around |= filled || has_line;
                        }
                    }
                    brushes.pop();
                    sizes.pop();
                    key.push('\u{3}');
                    builder.pop_style_span();
                }
                InlineItem::Text(text) => {
                    let (collapses, wraps) = closing
                        .last()
                        .map_or((style.white_space.collapses(), root_wraps), |span| {
                            (span.1, span.2)
                        });
                    // A spacer hides the neighbouring text from the white
                    // space collapsing: a space that follows another space,
                    // or that opens the line, is dropped here.
                    let text = if collapses && after_space && hidden {
                        text.trim_start_matches(COLLAPSIBLE)
                    } else {
                        text.as_str()
                    };
                    if let Some((node, filled)) = open.last_mut()
                        && !*filled
                        && !(collapses && text.trim_start_matches(COLLAPSIBLE).is_empty())
                    {
                        *filled = true;
                        // A line break alone leaves nothing on its line.
                        if has_line && text.trim_start_matches(COLLAPSIBLE).starts_with('\u{2028}')
                        {
                            place!(EMPTY_BASE + node.index() as u64, true);
                        }
                    }
                    if !text.is_empty() {
                        hidden = false;
                        breaks = wraps;
                        after_space = text.ends_with('\u{2028}')
                            || (collapses && text.ends_with(COLLAPSIBLE));
                    }
                    source.push_str(text);
                    let _ = write!(key, "\u{2}{}:{text}", text.len());
                    builder.push_text(text);
                    if indent > 0.0 && style.text_indent_each_line && text == "\u{2028}" {
                        spacer!(indent, root_wraps);
                        hidden = true;
                    }
                }
                InlineItem::Anchor(index) => {
                    place!(ANCHOR_BASE + *index as u64, ends);
                }
                InlineItem::Box(index, _) => {
                    let Some(Fragment::Box(b)) = boxes.get(*index) else {
                        continue;
                    };
                    if let Some((_, filled)) = open.last_mut() {
                        *filled = true;
                    }
                    let wraps = closing.last().map_or(root_wraps, |(_, _, wraps)| *wraps);
                    if breaks != wraps {
                        spacer!(0.0, wraps, SPACER_START);
                    }
                    let margin = edges_px(b.style.margin, width);
                    let empty = b.border_box.h <= 0.0 && margin.top + margin.bottom <= 0.0;
                    let apart = sizes
                        .last_mut()
                        .is_some_and(|size| std::mem::take(&mut size.1));
                    if empty || apart {
                        // The line has its height all the same, and that of the
                        // element that holds the box.
                        spacer!(0.0, wraps, SPACER_START);
                    }
                    after_space = false;
                    hidden = false;
                    // Ligne de base d'une boîte en ligne-bloc : celle de sa dernière
                    // ligne de texte (CSS 2 §10.8.1) ; à défaut, son bord inférieur.
                    // À ce stade le fragment est en (marge gauche, marge haute), donc
                    // les ordonnées sont déjà relatives au haut de la boîte de marge.
                    let placed = InlineBox {
                        id: *index as u64,
                        kind: InlineBoxKind::InFlow,
                        index: 0,
                        width: b.border_box.w + margin.left + margin.right,
                        height: b.border_box.h + margin.top + margin.bottom,
                        baseline: if scrolls_lines(&b.style) && !is_control(self.doc, b.node) {
                            None
                        } else {
                            last_baseline(&b.children, holds_items(&b.style))
                        },
                        vertical_align: vertical_align(
                            b.style.vertical_align,
                            sizes.last().map_or(style.font_size, |size| size.0),
                        ),
                    };
                    let _ = write!(key, "\u{5}{placed:?}");
                    builder.push_inline_box(placed);
                    if !wraps {
                        // A box that goes past the end does not send the line
                        // back to where it can break: the text after it does.
                        spacer!(0.0, false);
                    }
                }
            }
        }
        // Shaping is the expensive part: a paragraph built from the same
        // styles, text and boxes as in the previous layout is taken from
        // there, and only broken into lines again.
        let (mut layout, built) = if let Some(kept) = self.text.shaped.get(&key) {
            drop(builder);
            kept
        } else {
            let (layout, built) = builder.build();
            self.text.shaped.put(key, &layout, &built);
            (layout, built)
        };
        if self.floats.is_empty() {
            layout.break_all_lines(Some(width));
            // The box is fitted to this text, to a rounding. Something in the
            // middle may still go past the end, before a negative margin.
            if layout.len() > 1 && (layout.calculate_content_widths().max - width).abs() < SLACK {
                layout.break_all_lines(Some(width + SLACK));
            }
        } else {
            let height = style.line_height_px();
            self.break_lines_around_floats(&mut layout, x, y, width, (height, root_wraps), None);
        }
        if let Some(last) = box_past_the_end(&layout) {
            let height = style.line_height_px();
            self.break_lines_around_floats(
                &mut layout,
                x,
                y,
                width,
                (height, root_wraps),
                Some(last),
            );
        }
        let alignment = match style.text_align {
            TextAlign::Start => Alignment::Start,
            TextAlign::End => Alignment::End,
            TextAlign::Left | TextAlign::WebkitLeft => Alignment::Left,
            TextAlign::Right | TextAlign::WebkitRight => Alignment::Right,
            TextAlign::Center | TextAlign::WebkitCenter => Alignment::Center,
            TextAlign::Justify => Alignment::Justify,
        };
        layout.align(alignment, AlignmentOptions::default());

        for index in below {
            if let Some(waiting) = self.out_of_flow.get_mut(index) {
                waiting.static_x = x;
                waiting.static_y = y + layout.height();
            }
        }
        let moved = Moved::by(&items, (width, height));
        let held: std::collections::HashMap<usize, std::ops::Range<usize>> = items
            .iter()
            .filter_map(|item| match item {
                InlineItem::Box(rank, waiting) if !waiting.is_empty() => {
                    Some((*rank, waiting.clone()))
                }
                _ => None,
            })
            .collect();
        for line in layout.lines() {
            let line_top = line.metrics().block_min_coord;
            // Whether the line holds something, up to there.
            let mut begun = false;
            for item in line.items() {
                let placed = match item {
                    PositionedLayoutItem::InlineBox(placed) => placed,
                    PositionedLayoutItem::GlyphRun(run) => {
                        begun |= run.advance() > 0.0;
                        continue;
                    }
                };
                begun |= placed.id < ANCHOR_BASE || placed.width > 0.0;
                if placed.id >= ANCHOR_BASE {
                    // Position statique : ce point de la ligne, en haut de sa boîte.
                    let Ok(rank) = usize::try_from(placed.id - ANCHOR_BASE) else {
                        continue;
                    };
                    let (dx, dy) = moved.anchors.get(&rank).copied().unwrap_or_default();
                    if let Some(waiting) = self.out_of_flow.get_mut(rank) {
                        let inline = matches!(
                            waiting.style.display,
                            Display::Inline | Display::InlineBlock
                        );
                        (waiting.static_x, waiting.static_y) = if inline {
                            (x + placed.x + dx, y + line_top + dy)
                        } else if begun {
                            // A block would open a line of its own.
                            (x + dx, y + line.metrics().block_max_coord + dy)
                        } else {
                            (x + dx, y + line_top + dy)
                        };
                    }
                } else if let Ok(rank) = usize::try_from(placed.id)
                    && let Some(fragment) = boxes.get_mut(rank)
                {
                    let (mut dx, mut dy) = moved.boxes.get(&rank).copied().unwrap_or_default();
                    if let Fragment::Box(b) = &*fragment {
                        let own = relative_offset(&b.style, (width, height));
                        (dx, dy) = (dx + own.0, dy + own.1);
                    }
                    let (dx, dy) = (x + placed.x + dx, y + placed.y + dy);
                    fragment.translate(dx, dy);
                    // What is out of flow in the box goes with it.
                    for index in held.get(&rank).cloned().unwrap_or_default() {
                        if let Some(waiting) = self.out_of_flow.get_mut(index) {
                            waiting.static_x += dx;
                            waiting.static_y += dy;
                        }
                    }
                }
            }
        }
        let shifts = if moved.elements.is_empty() {
            Shifts::default()
        } else {
            Shifts(Some(Arc::new(moved.elements)))
        };
        let pieces = line_pieces(self.doc, parent, &layout, &built, &elements, &boxes, &[]);
        let mut decorations = Vec::new();
        let mut spans = Vec::new();
        for (element, pieces) in elements.iter().zip(pieces) {
            let (dx, dy) = u32::try_from(element.node.index())
                .map(|node| shifts.of(node))
                .unwrap_or_default();
            spans.extend(element_boxes(&element.style, &pieces, width).map(|rect| {
                let (x, y) = (rect.x + dx, rect.y + dy);
                (element.node, Rect { x, y, ..rect })
            }));
            if is_decorated(&element.style) {
                decorations.extend(decoration_boxes(element, pieces, (x + dx, y + dy), width));
            }
        }
        let (start, origin) = (out_of_flow_start, (x, y));
        self.fill_inline_elements(
            start, parent, &layout, &built, &shifts, origin, width, &mut boxes,
        );
        TextFragment {
            x,
            y,
            layout: Arc::new(layout),
            text: source,
            preserves_space: !style.white_space.collapses(),
            boxes,
            decorations,
            elements: spans.into(),
            cuts: Cuts::default(),
            shifts,
            hint: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(html: &str, width: f32) -> (Document, LayoutTree) {
        let doc = rutilium_html::parse_document(html);
        let viewport = Viewport {
            width,
            height: 600.0,
        };
        let sheets = brookite::collect_style_elements(&doc);
        let styles = brookite::compute_styles(&doc, &sheets, viewport);
        let mut text = TextContext::new();
        let tree = layout_document(&doc, &styles, &mut text, viewport, &|_| None);
        (doc, tree)
    }

    fn find<'a>(doc: &Document, fragment: &'a Fragment, tag_id: &str) -> Option<&'a BoxFragment> {
        match fragment {
            Fragment::Box(b) => {
                let is_target = b
                    .node
                    .and_then(|n| doc.element(n))
                    .is_some_and(|e| e.id() == Some(tag_id) || e.name == tag_id);
                if is_target {
                    return Some(b);
                }
                b.children.iter().find_map(|c| find(doc, c, tag_id))
            }
            Fragment::Text(t) => t.boxes.iter().find_map(|c| find(doc, c, tag_id)),
        }
    }

    fn rect(doc: &Document, tree: &LayoutTree, tag_id: &str) -> Rect {
        find(doc, tree.root.as_ref().expect("racine"), tag_id)
            .expect("fragment")
            .border_box
    }

    const RESET: &str = "<style>body{margin:0} div{height:10px}</style>";

    #[test]
    fn an_item_that_hides_its_overflow_keeps_its_baseline() {
        let height = |display: &str, overflow: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<!doctype html><style>div{{font:16px/20px monospace}}</style>\
                     <div id=a>ab<span style='display:{display}'>\
                     <b style='display:block;padding:3px;overflow:{overflow}'>cd</b></span></div>"
                ),
                400.0,
            );
            rect(&doc, &tree, "a").h
        };
        for display in ["inline-flex", "inline-grid"] {
            let visible = height(display, "visible");
            assert_eq!(height(display, "hidden"), visible, "{display}");
            assert_eq!(height(display, "auto"), visible, "{display}");
        }
        assert!(height("inline-block", "hidden") > height("inline-block", "visible"));
    }

    #[test]
    fn block_stacking_and_width() {
        let (doc, tree) = layout(&format!("{RESET}<div id=a></div><div id=b></div>"), 800.0);
        assert_eq!(
            rect(&doc, &tree, "a"),
            Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 10.0
            }
        );
        assert_eq!(
            rect(&doc, &tree, "b"),
            Rect {
                x: 0.0,
                y: 10.0,
                w: 800.0,
                h: 10.0
            }
        );
        assert_eq!(tree.height, 20.0);
    }

    #[test]
    fn box_model() {
        let (doc, tree) = layout(
            &format!(
                "{RESET}<div id=a style='margin:5px 10px; padding:3px; border:2px solid; width:50%'></div>\
                 <div id=b style='width:100px; padding:10px; box-sizing:border-box; margin:0 auto'></div>"
            ),
            400.0,
        );
        assert_eq!(
            rect(&doc, &tree, "a"),
            Rect {
                x: 10.0,
                y: 5.0,
                w: 210.0,
                h: 20.0
            }
        );
        // Largeur de bordure 100, centré : (400 - 100) / 2. Hauteur : border-box 10px, mais
        // la marge interne (20px) l'emporte sur une boîte de contenu négative.
        assert_eq!(
            rect(&doc, &tree, "b"),
            Rect {
                x: 150.0,
                y: 30.0,
                w: 100.0,
                h: 20.0
            }
        );
    }

    #[test]
    fn percentages_count_as_their_content_until_the_tracks_are_sized() {
        let (doc, tree) = layout(
            "<style>body{margin:0} b{display:inline-block; width:60px} p,i{display:block; margin:0}</style>
             <section style='float:left;display:grid'><i style='width:100%'><b></b></i></section>
             <nav style='clear:both;display:grid;width:min-content'><p><b></b> <b></b></p></nav>
             <div style='width:10px'><aside style='float:left;display:grid;grid-template-columns:50%'>\
               <p><b></b></p></aside></div>",
            800.0,
        );
        let width = |tag: &str| rect(&doc, &tree, tag).w;
        // The item in percent, a grid as narrow as it can be, a column in
        // percent of a width that depends on it.
        assert_eq!(width("section"), 60.0);
        assert_eq!(width("nav"), 60.0);
        assert_eq!(width("aside"), 60.0);
    }

    #[test]
    fn a_ratio_and_a_height_give_an_empty_grid_item_its_width() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{height:100px}</style>
             <nav style='display:grid;width:min-content;grid-auto-flow:column;height:100px'>\
               <i style='aspect-ratio:1/2'></i>\
               <i style='aspect-ratio:1/1;max-width:25px'></i>\
               <i style='aspect-ratio:.1/1;min-width:25px'></i></nav>",
            800.0,
        );
        assert_eq!(rect(&doc, &tree, "nav").w, 100.0);
    }

    #[test]
    fn a_flexible_grid_in_a_shrink_to_fit_box_takes_its_widest_content() {
        // `minmax(0, 1fr)` lets the column shrink to nothing: the width that
        // the grid asks for is its content on one line, not its longest word.
        let (doc, tree) = layout(
            "<body style='margin:0'><div style='float:left'>
               <section style='display:grid;grid-template-columns:minmax(0,1fr)'>
                 <p style='margin:0'><b style='display:inline-block;width:60px'></b><b style='display:inline-block;width:60px'></b></p>
               </section></div>
             <div style='float:left;width:0;clear:both'><nav style='display:inline-grid;grid-template-columns:minmax(0,1fr)'>
                 <i style='display:block;width:60px'></i></nav></div>",
 800.0,
        );
        let wide = rect(&doc, &tree, "section").w;
        assert!(wide >= 120.0, "{wide}");
        // And its smallest width is that of its columns, even none.
        let narrow = rect(&doc, &tree, "nav").w;
        assert!(narrow.abs() < 0.1, "{narrow}");
    }

    #[test]
    fn flex_rows_and_grids_keep_room_for_all_their_items() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{display:block; height:10px}
               .outer{display:flex; width:100px} .wide{flex:none; width:90px; height:10px}
               .row{display:flex; gap:5px} .box{display:inline-block; padding:0 3px}
             </style>
             <div class=outer><div id=row><div class=row>\
               <p><i style='width:30px'></i></p><p><i style='width:40px'></i></p></div></div>\
               <div class=wide></div></div>
             <div class=outer><div id=wrap><div class=row style='flex-wrap:wrap'>\
               <p><i style='width:30px'></i></p><p><i style='width:40px'></i></p></div></div>\
               <div class=wide></div></div>
             <div class=outer><div id=grid>\
               <div style='display:grid; grid-template-columns:auto auto'>\
               <p><i style='width:30px'></i></p><p><i style='width:40px'></i></p></div></div>\
               <div class=wide></div></div>
             <div style='width:20px'><a class=box id=narrow><i style='width:50px'></i></a></div>",
            400.0,
        );
        let width = |id: &str| rect(&doc, &tree, id).w;
        // A single line holds both items and the gap.
        assert_eq!(width("row"), 75.0);
        // One that wraps can put each item on its own line.
        assert_eq!(width("wrap"), 40.0);
        assert_eq!(width("grid"), 70.0);
        // A box sized by its content never gets narrower than it.
        assert_eq!(width("narrow"), 56.0);
    }

    #[test]
    fn a_menu_button_shrinks_to_its_longest_word() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>
             <div style='display:flex; width:200px'>\
               <div id=item><a id=button style='display:inline-flex; padding:0 5px'>\
               <span>mm mm mm mm mm mm mm mm mm mm mm mm</span></a></div>\
               <div style='flex:none; width:190px'></div></div>
             <span id=word style='display:inline-block'>mm</span>",
            400.0,
        );
        let width = |id: &str| rect(&doc, &tree, id).w;
        assert_eq!(width("button"), width("item"));
        assert!((width("item") - width("word") - 10.0).abs() <= 1.0);
    }

    #[test]
    fn absolute_relative_and_fixed_positioning() {
        let (doc, tree) = layout(
            "<style>body{margin:0}
               #cb{position:relative; width:200px; height:100px; margin:10px; border:5px solid}
               #abs{position:absolute; left:10px; top:20px; width:30px; height:40px}
               #fill{position:absolute; left:10px; right:20px; top:0; bottom:50%}
               #br{position:absolute; right:0; bottom:0; width:10px; height:10px}
               #rel{position:relative; left:7px; top:3px; height:10px}
               #after{height:10px}
               #fixed{position:fixed; right:0; top:0; width:50px; height:20px}
             </style>
             <div id=cb><div id=abs></div><div id=fill></div><div id=br></div>\
             <div id=rel></div><div id=after></div><div id=fixed></div></div>",
            400.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        // Bloc conteneur : la boîte de marge intérieure de #cb, en (15, 15), 200 × 100.
        assert_eq!(at("cb"), (10.0, 10.0, 210.0, 110.0));
        assert_eq!(at("abs"), (25.0, 35.0, 30.0, 40.0));
        assert_eq!(at("fill"), (25.0, 15.0, 170.0, 50.0));
        assert_eq!(at("br"), (205.0, 105.0, 10.0, 10.0));
        // Décalage relatif : la boîte bouge, pas le flux qui la suit.
        assert_eq!(at("rel"), (22.0, 18.0, 200.0, 10.0));
        assert_eq!(at("after"), (15.0, 25.0, 200.0, 10.0));
        // Fixe : par rapport à la fenêtre (400 × 600).
        assert_eq!(at("fixed"), (350.0, 0.0, 50.0, 20.0));
    }

    #[test]
    fn flex_row_grows_stretches_and_aligns() {
        let (doc, tree) = layout(
            "<style>body{margin:0} #f{display:flex; width:300px; height:100px}
               #a{flex:1; height:20px} #b{flex:2} #c{width:60px; height:40px; align-self:center}
             </style>
             <div id=f><div id=a></div><div id=b></div><div id=c></div></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        // 240 px libres partagés 1 : 2 ; #b, sans hauteur, s'étire sur la ligne.
        assert_eq!(at("a"), (0.0, 0.0, 80.0, 20.0));
        assert_eq!(at("b"), (80.0, 0.0, 160.0, 100.0));
        assert_eq!(at("c"), (240.0, 30.0, 60.0, 40.0));
    }

    #[test]
    fn flex_column_wrap_and_justify() {
        let (doc, tree) = layout(
            "<style>body{margin:0}
               #col{display:flex; flex-direction:column; width:100px; height:200px}
               #top{height:50px} #rest{flex:1}
               #wrap{display:flex; flex-wrap:wrap; justify-content:space-between; width:100px}
               #wrap div{width:40px; height:10px}
               #shrink{display:flex; width:100px}
               #shrink div{width:80px; height:10px}
             </style>
             <div id=col><div id=top></div><div id=rest></div></div>
             <div id=wrap><div id=w1></div><div id=w2></div><div id=w3></div></div>
             <div id=shrink><div id=s1></div><div id=s2></div></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(at("top"), (0.0, 0.0, 100.0, 50.0));
        assert_eq!(at("rest"), (0.0, 50.0, 100.0, 150.0));
        // Deux éléments par ligne, écartés ; le troisième passe à la ligne.
        assert_eq!(at("w1"), (0.0, 200.0, 40.0, 10.0));
        assert_eq!(at("w2"), (60.0, 200.0, 40.0, 10.0));
        assert_eq!(at("w3"), (0.0, 210.0, 40.0, 10.0));
        // Trop larges pour le conteneur : chacun rétrécit de moitié du dépassement.
        assert_eq!(at("s1"), (0.0, 220.0, 50.0, 10.0));
        assert_eq!(at("s2"), (50.0, 220.0, 50.0, 10.0));
    }

    #[test]
    fn nested_flex_and_grid_containers_stay_linear() {
        // Un conteneur met en page chaque élément plusieurs fois : sans
        // mémoire, quarante niveaux demanderaient plus de 2^40 passes.
        for display in ["flex", "grid", "flex; flex-direction: column"] {
            let depth = 40;
            let html = format!(
                "<style>body{{margin:0}} div{{display:{display}}} #f{{display:block; width:50px; height:20px}}</style>{}<div id=f></div>{}",
                "<div>".repeat(depth),
                "</div>".repeat(depth),
            );
            let (doc, tree) = layout(&html, 800.0);
            let leaf = rect(&doc, &tree, "f");
            assert_eq!(
                (leaf.x, leaf.y, leaf.w, leaf.h),
                (0.0, 0.0, 50.0, 20.0),
                "{display}"
            );
        }
        // Les pistes d'une grille imbriquée restent connues après un réemploi.
        let (doc, tree) = layout(
            "<style>body{margin:0} #a{display:flex} #b{display:grid; grid-template-columns:30px 40px}</style>
             <div id=a><div id=b><div></div><div></div></div></div>",
            800.0,
        );
        let inner = doc
            .descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some("b")))
            .expect("grille");
        assert_eq!(
            tree.grids.get(&inner).map(|g| g.columns.clone()),
            Some(vec![30.0, 40.0])
        );
    }

    #[test]
    fn grid_tracks_placement_and_spans() {
        let (doc, tree) = layout(
            "<style>body{margin:0}
               #g{display:grid; width:300px; gap:10px;
                  grid-template-columns:100px 1fr 2fr; grid-template-rows:50px auto}
               #a{grid-column:1 / 3} #c{grid-row:2; grid-column:3; height:30px} #d{height:20px}
               #areas{display:grid; width:200px; grid-template-columns:repeat(2, 1fr);
                      grid-template-areas:'tete tete' 'menu corps'; grid-auto-rows:40px}
               #tete{grid-area:tete} #corps{grid-area:corps; justify-self:end; width:30px}
             </style>
             <div id=g><div id=a></div><div id=b></div><div id=c></div><div id=d></div></div>
             <div id=areas><div id=tete></div><div id=corps></div></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        // Colonnes : 100, puis 180 px libres partagés 1 : 2 ; rangées : 50 et 30.
        assert_eq!(at("g"), (0.0, 0.0, 300.0, 90.0));
        assert_eq!(at("a"), (0.0, 0.0, 170.0, 50.0));
        assert_eq!(at("b"), (180.0, 0.0, 120.0, 50.0));
        assert_eq!(at("c"), (180.0, 60.0, 120.0, 30.0));
        assert_eq!(at("d"), (0.0, 60.0, 100.0, 20.0));
        let tracks = tree
            .grids
            .values()
            .find(|t| t.columns.len() == 3)
            .expect("pistes de la grille");
        assert_eq!(tracks.columns, [100.0, 60.0, 120.0]);
        assert_eq!(tracks.rows, [50.0, 30.0]);
        // Zones nommées : l'en-tête couvre les deux colonnes.
        assert_eq!(at("tete"), (0.0, 90.0, 200.0, 40.0));
        assert_eq!(at("corps"), (170.0, 130.0, 30.0, 40.0));
    }

    #[test]
    fn percentage_height_needs_a_definite_container() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div style='height:200px'><div id=half style='height:50%'></div></div>\
             <div><div id=auto style='height:50%'></div></div>",
            400.0,
        );
        assert_eq!(rect(&doc, &tree, "half").h, 100.0);
        assert_eq!(rect(&doc, &tree, "auto").h, 0.0);
    }

    #[test]
    fn margins_go_through_the_edges_of_a_parent() {
        let (doc, tree) = layout(
            "<style>body{margin:8px} p{margin:16px 0;height:20px} div{margin:0 0 3px}</style>\
             <div id=first><section><p id=a></p></section></div>\
             <div id=line>x<p></p></div>\
             <div id=border style='border-top:1px solid'><p id=b></p></div>\
             <div id=root style='display:flow-root'><p></p></div>\
             <div id=empty><p style='height:auto'> <span></span></p></div>\
             <div id=tall style='min-height:50px'><p></p></div>\
             <div id=last></div><div id=negative><p style='margin:-10px 0'></p></div>",
            400.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.y, r.h)
        };
        assert_eq!(at("first"), (16.0, 20.0), "above `body` and `section`");
        assert_eq!(at("a"), at("first"));
        let line = at("line");
        assert_eq!(line.0, 52.0, "one margin between two paragraphs");
        let border = at("border");
        assert_eq!(border, (line.0 + line.1 + 16.0, 37.0));
        assert_eq!(at("b").0, border.0 + 17.0);
        let root = at("root");
        assert_eq!(root, (border.0 + 37.0 + 16.0, 52.0), "both margins inside");
        assert_eq!(at("empty"), (root.0 + 52.0 + 16.0, 0.0));
        let tall = at("tall");
        assert_eq!(tall, (root.0 + 52.0 + 16.0, 50.0), "through the empty box");
        assert_eq!(at("last"), (tall.0 + 53.0, 0.0));
        assert_eq!(at("negative"), (tall.0 + 53.0 - 10.0, 20.0));
    }

    #[test]
    fn clear_keeps_margins_apart() {
        let (doc, tree) = layout(
            "<style>body{margin:0} section{overflow:hidden;width:100px} .f{float:left;width:20px}\
             .c{clear:left} .h{height:10px}</style>\
             <section id=a><div class=f style='height:1px'></div><div class=c></div>\
             <div style='margin-top:99px'></div></section>\
             <section><div class=f style='height:70px'></div><div id=b>\
             <div id=b1 class='c h' style='margin-top:25px'></div></div></section>\
             <section><div class=f style='height:30px'></div><div id=c>\
             <div id=c1 class='c h' style='margin-top:45px'></div></div></section>\
             <section><div id=d><div class=f style='width:100px;height:50px'></div>\
             <div id=d1 class=h style='margin-top:60px;overflow:hidden;width:90px'></div></div></section>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.y, r.h)
        };
        assert_eq!(at("a"), (0.0, 100.0), "the last margin stays inside");
        assert_eq!((at("b"), at("b1")), ((100.0, 80.0), (170.0, 10.0)));
        assert_eq!((at("c"), at("c1")), ((225.0, 10.0), (225.0, 10.0)));
        assert_eq!((at("d"), at("d1")), ((235.0, 60.0), (285.0, 10.0)));
    }

    #[test]
    fn a_last_break_and_an_empty_inline_box_give_no_line() {
        let (doc, tree) = layout(
            "<div id=one>a</div><div id=end>a<br> </div><div id=bold><b>a<br></b></div>\
             <div id=alone><br></div><div id=two>a<br><br></div><div id=next>a<br><i>b</i></div>\
             <pre id=pre>a\n</pre><div id=anchor><a name=x> </a><p style='margin:0'>a</p></div>\
             <div id=empty><span><b></b></span></div><div id=edge><b style='padding:1px'></b></div>",
            400.0,
        );
        let h = |id: &str| rect(&doc, &tree, id).h;
        let line = h("one");
        for id in ["end", "bold", "alone", "anchor", "edge"] {
            assert_eq!(h(id), line, "{id}");
        }
        assert_eq!((h("two"), h("next")), (2.0 * line, 2.0 * line));
        assert!(h("pre") < 1.5 * line);
        assert_eq!(h("empty"), 0.0);
    }

    #[test]
    fn the_text_of_an_image_that_failed_takes_its_place() {
        let size = |doctype: &str, image: &str, given: Option<(f32, f32)>| {
            let doc = rutilium_html::parse_document(&format!(
                "{doctype}<style>div{{font:10px/20px monospace}}</style><div><img id=a {image}></div>"
            ));
            let viewport = Viewport {
                width: 300.0,
                height: 600.0,
            };
            let sheets = brookite::collect_style_elements(&doc);
            let styles = brookite::compute_styles(&doc, &sheets, viewport);
            let mut text = TextContext::new();
            let tree = layout_document(&doc, &styles, &mut text, viewport, &|node| {
                let image = doc.element(node).is_some_and(|el| el.is_html("img"));
                given.filter(|_| image)
            });
            let found = rect(&doc, &tree, "a");
            (found.w, found.h)
        };
        let failed = Some(MISSING_IMAGE);
        let standard = "<!doctype html>";
        let sized = "width=100 height=50 alt='some words'";
        let (width, height) = size(standard, "alt='some words'", failed);
        assert!(width > 20.0 && height > 19.0, "{width} {height}");
        // The size that the page gives to the image is not that of its text.
        assert_eq!(size(standard, sized, failed), (width, height));
        // Out of a line, it is.
        let block = format!("{sized} style='display:block'");
        assert_eq!(size(standard, &block, failed), (100.0, 50.0));
        // It stays as long as the image may come, or without a text.
        assert_eq!(size(standard, sized, None), (100.0, 50.0));
        let bare = "width=100 height=50 title=words";
        assert_eq!(size(standard, bare, failed), (100.0, 50.0));
        assert_eq!(size("", sized, failed), (100.0, 50.0));
        assert_eq!(size(standard, "alt='some words'", None).0, 0.0);
    }

    #[test]
    fn a_float_after_content_is_beside_or_under_its_line() {
        let places = |html: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<!doctype html><style>body{{margin:0;font:10px/20px monospace}}\
                     #w{{display:flow-root;width:200px}} i{{float:left;width:60px;height:30px}}\
                     b{{display:inline-block;width:150px;height:40px;vertical-align:top}}</style>\
                     <div id=w>{html}</div>"
                ),
                800.0,
            );
            let (float, around) = (rect(&doc, &tree, "a"), rect(&doc, &tree, "w"));
            (float.x, float.y, around.h)
        };
        assert_eq!(places("ab <i id=a></i>"), (0.0, 0.0, 30.0));
        assert_eq!(places("<b></b><i id=a></i>"), (0.0, 40.0, 70.0));
        assert_eq!(places("ab<br><i id=a></i>"), (0.0, 20.0, 50.0));
        assert_eq!(places("<br>ab<i id=a></i>"), (0.0, 20.0, 50.0));
        // The photo of a profile, then its name that fills the width.
        let name = "<b style='width:100%'></b><i id=a style='width:100%'></i>";
        assert_eq!(places(name), (0.0, 40.0, 70.0));
        // A line that goes under a float counts in the height.
        assert_eq!(
            places("<i id=a style='width:100%'></i>ab"),
            (0.0, 0.0, 50.0)
        );
    }

    #[test]
    fn text_that_does_not_wrap_stays_beside_a_float() {
        let sizes = |style: &str, html: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<!doctype html><style>body{{margin:0;font:10px/20px monospace}}\
                     #w{{display:flow-root;width:40px;{style}}}\
                     i{{float:left;width:10px;height:10px}}</style><div id=w>{html}</div>"
                ),
                800.0,
            );
            (rect(&doc, &tree, "a").y, rect(&doc, &tree, "w").h)
        };
        let nowrap = "white-space:nowrap";
        assert_eq!(sizes(nowrap, "<i id=a></i>abcd efgh ijkl"), (0.0, 20.0));
        assert_eq!(sizes(nowrap, "a <i id=a></i>abcd efgh ijkl"), (0.0, 20.0));
        assert_eq!(sizes("", "<i id=a></i>abcdefghij"), (0.0, 30.0));
        // The line is already full: the float goes under it.
        assert_eq!(
            sizes(nowrap, "abcd efgh <i></i>ij <i id=a></i>"),
            (20.0, 30.0)
        );
    }

    #[test]
    fn a_line_goes_on_from_one_float_to_the_next() {
        // Each of these floats, without a size, is where it would be if it were
        // the only one.
        let bits = [
            "ab <i></i>",
            "cd<i></i>",
            "<i></i>",
            " <i></i>",
            "<b>ef </b><i></i>",
            "<u></u><i></i>",
            "gh<br><i></i>",
        ];
        for start in 0..bits.len() {
            for step in 1..bits.len() {
                let html: String = (0..24)
                    .map(|at| bits[(start + at * step) % bits.len()])
                    .collect();
                let places = |html: &str| {
                    let (_, tree) = layout(
                        &format!(
                            "<!doctype html><style>body{{margin:0;font:10px/20px monospace}}\
                             u{{display:inline-block;width:9px;height:30px}}\
                             i{{float:right;width:0;height:0}}</style>\
                             <div style='width:80px'>{html}</div>"
                        ),
                        800.0,
                    );
                    let mut floats = Vec::new();
                    fn walk(fragment: &Fragment, out: &mut Vec<(f32, f32)>) {
                        if let Fragment::Box(b) = fragment {
                            if b.style.float != brookite::Float::None {
                                out.push((b.border_box.x, b.border_box.y));
                            }
                            b.children.iter().for_each(|child| walk(child, out));
                        }
                    }
                    walk(tree.root.as_ref().expect("a root"), &mut floats);
                    floats
                };
                let (all, cut) = (places(&html), html.rfind("<i>").expect("a float"));
                let alone = format!("{}{}", html[..cut].replace("<i></i>", ""), &html[cut..]);
                assert_eq!(all.last(), places(&alone).last(), "{html}");
            }
        }
    }

    #[test]
    fn a_box_too_wide_for_its_line_adds_no_line_after_it() {
        let height = |html: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<!doctype html><style>div{{width:24px;font:14px/21px monospace}}\
                     b{{display:inline-block;width:32px;height:32px;vertical-align:top}}</style>\
                     <div id=a>{html}</div>"
                ),
                800.0,
            );
            rect(&doc, &tree, "a").h
        };
        assert_eq!(height("<b></b>"), 32.0);
        assert_eq!(height("<b></b><b></b>"), 64.0);
        assert_eq!(height("<b></b>ab"), 53.0);
    }

    #[test]
    fn a_button_is_as_wide_as_its_content() {
        let (doc, tree) = layout(
            "<!doctype html><style>button{display:block;padding:0;border:0;margin:0 auto}\
             b{display:block;width:40px;height:10px}</style>\
             <div style='width:200px'><button id=a><b></b></button></div>",
            800.0,
        );
        let button = rect(&doc, &tree, "a");
        assert_eq!((button.x, button.w), (88.0, 40.0));
    }

    #[test]
    fn min_and_max_width_may_be_those_of_the_content() {
        let width = |outer: &str, own: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}} u{{display:inline-block; width:30px; height:10px}}
                     </style><div style='{outer}'><div id=a style='{own}'><u></u><u></u></div></div>"
                ),
                300.0,
            );
            rect(&doc, &tree, "a").w
        };
        assert_eq!(width("", "width:10px; min-width:max-content"), 60.0);
        assert_eq!(width("", "width:10px; min-width:min-content"), 30.0);
        assert_eq!(width("", "max-width:fit-content"), 60.0);
        assert_eq!(width("", "max-width:-webkit-max-content"), 60.0);
        // No more than the room there is, unless the content needs it.
        assert_eq!(width("width:40px", "width:0; min-width:fit-content"), 40.0);
        assert_eq!(width("width:20px", "width:0; min-width:fit-content"), 30.0);
        // An item does not shrink below it, and the padding is around it.
        let item = "flex:0 1 0; padding:0 5px; min-width:max-content";
        assert_eq!(width("display:flex; width:40px", item), 70.0);
        let item = "flex:0 1 0; padding:0 5px; box-sizing:border-box; min-width:max-content";
        assert_eq!(width("display:flex; width:40px", item), 70.0);
    }

    #[test]
    fn boxes_stand_on_their_line_as_vertical_align_says() {
        let place = |align: &str, own: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<!doctype html><style>body{{margin:0}} div{{font:10px/40px monospace}}
                     b{{display:inline-block; width:5px; height:10px; vertical-align:{align}}}
                     </style><div id=d>x<b id=a style='{own}'></b></div>"
                ),
                300.0,
            );
            (rect(&doc, &tree, "a").y, rect(&doc, &tree, "d").h)
        };
        assert_eq!(place("top", ""), (0.0, 40.0));
        assert_eq!(place("bottom", ""), (30.0, 40.0));
        let (baseline, _) = place("baseline", "");
        assert_eq!(place("4px", "").0, baseline - 4.0);
        // A fifth of the size of the font, and one pixel.
        assert_eq!(place("sub", "").0, baseline + 3.0);
        assert!(place("middle", "").0 > baseline);
        assert!(place("text-top", "").0 < place("text-bottom", "").0);
        // The line has the height of its tallest box.
        assert_eq!(place("top", "height:60px; overflow:hidden").1, 60.0);
        // The item of a flex container does not float: it gives the baseline.
        let item = |float: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>div{{font:10px/20px monospace}}</style><div id=d>x<b
                     style='display:inline-flex'><i style='{float}'>y</i></b></div>"
                ),
                300.0,
            );
            rect(&doc, &tree, "d").h
        };
        assert_eq!(item("float:left"), item(""));
    }

    #[test]
    fn an_absolute_box_is_placed_in_the_inline_element_that_holds_it() {
        let (doc, tree) = layout(
            "<style>body{margin:0} div{font:10px/20px monospace; width:300px}
             #e{position:relative; padding:0 4px} #b{position:absolute; top:0; right:-3px;
             width:5px; height:5px} #c{position:absolute; inset:0}
             u{display:inline-block; width:30px; height:10px}</style>
             <div><u></u><span id=e><u></u><i id=b></i><i id=c></i></span></div>",
            300.0,
        );
        let b = find(&doc, tree.root.as_ref().expect("root"), "b")
            .expect("box")
            .border_box;
        // The element goes from 30 to 68.
        assert_eq!((b.x, b.w, b.h), (66.0, 5.0, 5.0));
        let c = find(&doc, tree.root.as_ref().expect("root"), "c")
            .expect("box")
            .border_box;
        assert_eq!((c.x, c.y, c.w), (30.0, b.y, 38.0));
        assert!(c.h < 20.0, "{}", c.h);
    }

    #[test]
    fn the_baseline_of_an_inline_block_is_that_of_its_last_line_in_the_flow() {
        let height = |block: &str, inside: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>div{{font:10px/20px monospace}} b{{display:inline-block}}</style>
                     <div id=d>x<b style='{block}'>{inside}</b></div>"
                ),
                300.0,
            );
            find(&doc, tree.root.as_ref().expect("root"), "d")
                .expect("box")
                .border_box
                .h
        };
        assert_eq!(height("", "text"), 20.0);
        // A hidden bubble under a link does not make the line taller.
        let bubble = "text<i style='position:absolute; top:100%'>bubble</i>";
        assert_eq!(height("position:relative", bubble), 20.0);
        // The bottom of a box that scrolls is on the baseline.
        assert!(height("overflow:hidden", "text") > 23.0);
        // A line that holds only an empty box has its height.
        let (doc, tree) = layout(
            "<style>div{font:10px/20px monospace} b{display:inline-block}</style>
             <div id=d><b></b></div>",
            300.0,
        );
        assert_eq!(
            find(&doc, tree.root.as_ref().expect("root"), "d")
                .expect("box")
                .border_box
                .h,
            20.0
        );
    }

    #[test]
    fn a_space_before_a_last_absolute_box_is_gone() {
        let place = |align: &str, inside: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}} div{{font:10px/20px monospace; width:100px;
                     text-align:{align}}} a{{position:absolute}}
                     u{{display:inline-block; width:30px; height:10px}}</style>
                     <div>{inside}<a id=a></a></div>"
                ),
                300.0,
            );
            find(&doc, tree.root.as_ref().expect("root"), "a")
                .expect("box")
                .border_box
                .x
        };
        assert_eq!(place("left", "<u></u> "), 30.0);
        assert_eq!(place("right", "<u></u> "), 100.0);
        assert_eq!(place("center", ""), 50.0);
    }

    #[test]
    fn an_absolute_box_after_the_last_break_is_on_the_line_below() {
        let (doc, tree) = layout(
            "<style>a{position:absolute}</style>\
             <div id=one>a</div><div>a<br><a id=x>x</a></div><div id=same>a<a id=y>y</a></div>",
            400.0,
        );
        let y = |id: &str| rect(&doc, &tree, id).y;
        let line = rect(&doc, &tree, "one").h;
        assert!((y("x") - y("one") - 2.0 * line).abs() < 0.5);
        assert!((y("y") - y("same")).abs() < 0.5);
    }

    #[test]
    fn an_absolute_block_is_under_the_line_before_it_and_does_not_break_it() {
        let (doc, tree) = layout(
            "<style>body{margin:0}p{margin:0;line-height:20px;position:relative}\
                 i{position:absolute;display:block;width:9px;height:9px}</style>\
             <p>text<i id=a></i></p><p><span>text<i id=b></i></span> tail</p>\
             <p style='text-align:center'><i id=c></i>text</p><p>text<br><i id=d></i></p>",
            400.0,
        );
        let place = |id: &str| (rect(&doc, &tree, id).x, rect(&doc, &tree, id).y);
        assert_eq!(place("a"), (0.0, 20.0));
        assert_eq!(place("b"), (0.0, 40.0));
        assert_eq!(place("c"), (0.0, 40.0));
        assert_eq!(place("d"), (0.0, 80.0));
    }

    #[test]
    fn absolute_children_of_flex_and_grid_containers_are_aligned() {
        let place = |container: &str, child: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}}div{{width:200px;height:100px;{container}}}\
                     i{{position:absolute;width:20px;height:10px;{child}}}</style><div><i id=a></i></div>"
                ),
                400.0,
            );
            (rect(&doc, &tree, "a").x, rect(&doc, &tree, "a").y)
        };
        let center = "justify-content:center;align-items:center";
        assert_eq!(place(&format!("display:flex;{center}"), ""), (90.0, 45.0));
        let margins = place(&format!("display:flex;{center}"), "margin:0 0 20px 10px");
        assert_eq!(margins, (95.0, 35.0));
        let beside = place(&format!("display:flex;{center}"), "left:0");
        assert_eq!(beside, (0.0, 45.0));
        let column = "display:flex;flex-direction:column;justify-content:flex-end";
        assert_eq!(place(column, "align-self:center"), (90.0, 90.0));
        assert_eq!(
            place("display:flex;flex-direction:row-reverse", ""),
            (180.0, 0.0)
        );
        assert_eq!(
            place("display:flex;flex-wrap:wrap-reverse", ""),
            (0.0, 90.0)
        );
        let large = "width:300px;height:10px";
        assert_eq!(
            place("display:flex;justify-content:center", large),
            (-50.0, 0.0)
        );
        let safe = "display:flex;justify-content:safe center";
        assert_eq!(place(safe, large), (0.0, 0.0));
        let grid = "display:grid;grid-template:30px 30px/60px 60px";
        assert_eq!(
            place(grid, "justify-self:end;align-self:center"),
            (180.0, 45.0)
        );
        let holder = format!("{grid};padding:0 0 0 20px;position:relative");
        assert_eq!(place(&holder, "justify-self:center"), (100.0, 0.0));
    }

    #[test]
    fn boxes_that_turn_together_keep_their_depth() {
        let place = |outer: &str, inner: &str, between: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}}div,i{{display:block;width:100px;height:100px}}\
                     </style><div style='{outer}'>{between}<i id=a style='{inner}'></i></div>"
                ),
                400.0,
            );
            let Some(Fragment::Box(root)) = &tree.root else {
                panic!("no root")
            };
            let is_a = |b: &BoxFragment| {
                b.node
                    .and_then(|n| doc.element(n))
                    .is_some_and(|e| e.attr("id") == Some("a"))
            };
            let mut found = None;
            walk(
                root,
                Holder::window((400.0, 300.0)),
                Affine::IDENTITY,
                &mut |b, matrix, seen| {
                    if is_a(b) {
                        let r = b.border_box;
                        let (x, _, w, _) = matrix.bounds(r.x, r.y, r.w, r.h);
                        found = Some((x.round(), w.round(), seen));
                    }
                },
            );
            found.expect("the box")
        };
        fn walk(
            b: &BoxFragment,
            holder: Holder,
            around: Affine,
            visit: &mut dyn FnMut(&BoxFragment, Affine, bool),
        ) {
            let matrix = holder
                .transform(b)
                .map_or(around, |own| around.then_inner(own));
            visit(b, matrix, holder.shows(b));
            let holder = holder.inside(b);
            for child in b.children.iter() {
                if let Fragment::Box(child) = child {
                    walk(child, holder, matrix, visit);
                }
            }
        }
        use brookite::Affine;
        let turn = "transform:rotateY(60deg)";
        let back = "transform:rotateY(-60deg)";
        // Each one is flattened before the next…
        assert_eq!(place(turn, back, ""), (38.0, 25.0, true));
        // … unless they turn together.
        let solid = format!("{turn};transform-style:preserve-3d");
        assert_eq!(place(&solid, back, ""), (0.0, 100.0, true));
        // Even when the outer one is seen edge on.
        let edge = "transform:rotateY(90deg);transform-style:preserve-3d";
        assert_eq!(
            place(edge, "transform:rotateY(-90deg)", ""),
            (0.0, 100.0, true)
        );
        // The two sides of a card, which has turned.
        let card = "transform:rotateY(180deg);transform-style:preserve-3d";
        let side = "backface-visibility:hidden";
        assert!(!place(card, side, "").2);
        assert!(place(card, &format!("{side};transform:rotateY(180deg)"), "").2);
        // What is closer is larger, if it is the child of the box and not
        // only placed in it.
        let near = "transform:translateZ(200px);position:absolute;top:0;left:0";
        let scene = "perspective:400px;position:relative";
        assert_eq!(place(scene, near, ""), (-50.0, 200.0, true));
        assert_eq!(place(scene, near, "<b>"), (0.0, 100.0, true));
    }

    #[test]
    fn reversed_lines_start_from_the_far_side() {
        let place = |container: &str, child: &str| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}}div{{display:flex;width:200px;height:100px;{container}}}\
                     i{{width:20px;height:10px;{child}}}</style><div><i id=a></i></div>"
                ),
                400.0,
            );
            (rect(&doc, &tree, "a").x, rect(&doc, &tree, "a").y)
        };
        let wrap = "flex-wrap:wrap-reverse";
        assert_eq!(place(wrap, ""), (0.0, 90.0));
        assert_eq!(place(wrap, "align-self:flex-end"), (0.0, 0.0));
        assert_eq!(place(wrap, "align-self:end;margin-bottom:5px"), (0.0, 85.0));
        let row = "flex-direction:row-reverse";
        assert_eq!(place(row, "margin:0 10px 0 30px"), (170.0, 0.0));
        let end = format!("{row};justify-content:end");
        assert_eq!(place(&end, ""), (180.0, 0.0));
        let left = format!("{row};justify-content:left");
        assert_eq!(place(&left, ""), (0.0, 0.0));
        let center = "align-items:center";
        assert_eq!(place(center, "align-self:auto"), (0.0, 45.0));
        assert_eq!(place(center, "align-self:normal"), (0.0, 0.0));
    }

    #[test]
    fn the_clearance_of_an_empty_box_covers_its_margin_before_a_line() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style><div id=a><span style='float:left;height:100px'></span>\
                 <div style='clear:both;margin-top:50px'></div>x</div><div id=b></div>",
            400.0,
        );
        let end = rect(&doc, &tree, "b").y;
        assert!((100.0..150.0).contains(&end), "{end}");
    }

    #[test]
    fn an_empty_box_is_placed_without_its_bottom_margin() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style><div style='height:10px'></div>\
             <div id=z style='margin-bottom:5px'></div><section><div id=a style='margin-bottom:15px'></div></section>\
             <div id=b style='margin:20px 0 30px'></div>\
             <div id=c style='height:5px;overflow:clip;border-bottom:1px solid'>\
             <p style='margin:40px 0;height:1px'></p></div>",
            400.0,
        );
        let y = |id: &str| rect(&doc, &tree, id).y;
        assert_eq!((y("z"), y("a"), y("b"), y("c")), (10.0, 25.0, 30.0, 50.0));
    }

    #[test]
    fn sibling_margins_collapse() {
        let (doc, tree) = layout(
            &format!(
                "{RESET}<div id=a style='margin-bottom:30px'></div><div id=b style='margin-top:20px'></div>"
            ),
            400.0,
        );
        assert_eq!(rect(&doc, &tree, "b").y, 40.0);
    }

    #[test]
    fn text_wraps_and_grows_the_block() {
        let (doc, tree) = layout(
            "<style>body{margin:0} p{margin:0; font-size:20px; line-height:30px}</style>\
             <p id=one>mot</p><p id=many>mot mot mot mot mot mot mot mot mot mot mot mot</p>",
            120.0,
        );
        assert_eq!(rect(&doc, &tree, "one").h, 30.0);
        let many = rect(&doc, &tree, "many");
        assert!(
            many.h >= 90.0,
            "le texte doit passer sur plusieurs lignes : {many:?}"
        );
        assert_eq!(many.h % 30.0, 0.0);
    }

    #[test]
    fn whitespace_between_blocks_creates_no_line() {
        let (doc, tree) = layout(
            &format!("{RESET}<div id=a></div>\n   \n<div id=b></div>"),
            300.0,
        );
        assert_eq!(rect(&doc, &tree, "b").y, 10.0);
    }

    #[test]
    fn an_image_sized_by_its_container_does_not_widen_a_flex_item() {
        // A card holding a picture larger than the card: the automatic
        // minimum size of the item leaves the picture out.
        for (css, wide) in [
            ("display:block; width:100%", 300.0),
            ("width:100%", 300.0),
            ("max-width:100%", 300.0),
            ("width:600px; max-width:100%", 300.0),
            ("width:calc(100% - 20px)", 280.0),
            ("width:600px", 600.0),
        ] {
            let doc = rutilium_html::parse_document(&format!(
                "<style>body{{margin:0}} #row{{display:flex; flex-direction:row-reverse;\
                 width:500px}} #side{{flex:0 0 200px}}\
                 #card{{flex:0 0 300px}} img{{{css}}}</style>\
                 <div id=row><div id=side>x</div><div id=card><p>some text</p>\
                 <a><img id=pic></a></div></div>"
            ));
            let viewport = Viewport {
                width: 500.0,
                height: 600.0,
            };
            let sheets = brookite::collect_style_elements(&doc);
            let styles = brookite::compute_styles(&doc, &sheets, viewport);
            let picture = |node: NodeId| {
                doc.element(node)
                    .is_some_and(|e| e.name == "img")
                    .then_some((1400.0, 800.0))
            };
            let tree = layout_document(&doc, &styles, &mut TextContext::new(), viewport, &picture);
            assert_eq!(rect(&doc, &tree, "pic").w, wide, "{css}");
            let card = rect(&doc, &tree, "card");
            let expected = if wide > 300.0 { 600.0 } else { 300.0 };
            assert_eq!((card.x, card.w), (300.0 - expected, expected), "{css}");
        }
    }

    #[test]
    fn a_flexed_item_counts_for_its_own_width_in_a_track() {
        // The title of a list row takes what the version leaves it: laid
        // out wide while the track is measured, it asks for nothing.
        let (doc, tree) = layout(
            "<style>body{margin:0} #g{display:grid; grid-template-columns:1fr 1fr;\
             width:600px} .row{display:flex; width:100%} .title{flex-grow:1; width:0;\
             overflow:hidden; white-space:nowrap}</style>\
             <div id=g><div id=a><div class=row><div class=title>a rather long title</div>\
             <div>1.0</div></div></div><div id=b>b</div></div>",
            600.0,
        );
        let (a, b) = (rect(&doc, &tree, "a"), rect(&doc, &tree, "b"));
        assert_eq!((a.x, a.w), (0.0, 300.0));
        assert_eq!((b.x, b.w), (300.0, 300.0));
    }

    #[test]
    fn an_item_that_cannot_grow_counts_for_its_flex_basis() {
        let (doc, tree) = layout(
            "<style>body{margin:0} .row{display:flex; float:left; clear:left}\
             .row div{width:200px; height:10px}</style>\
             <div class=row id=none><div style='flex:0'></div></div>\
             <div class=row id=fixed><div style='flex:0 0 250px'></div></div>\
             <div class=row id=grown><div style='flex:1 1 50px'></div></div>",
            600.0,
        );
        let width = |id| rect(&doc, &tree, id).w;
        assert_eq!(
            (width("none"), width("fixed"), width("grown")),
            (0.0, 250.0, 200.0)
        );
    }

    #[test]
    fn a_safe_alignment_does_not_overflow_at_the_start() {
        let offsets = |alignment: &str, width: u32| {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0}} #c{{display:flex; width:50px; height:20px;\
                 place-content:{alignment}; align-items:{alignment}}}\
                 #i{{flex:none; width:{width}px; height:10px}}</style>\
                 <div id=c><div id=i></div></div>"
                ),
                300.0,
            );
            let item = rect(&doc, &tree, "i");
            (item.x, item.y)
        };
        assert_eq!(offsets("center", 80), (-15.0, 5.0));
        assert_eq!(offsets("unsafe center", 80), (-15.0, 5.0));
        assert_eq!(offsets("safe center", 80), (0.0, 5.0));
        assert_eq!(offsets("safe center", 20), (15.0, 5.0));
        assert_eq!(offsets("safe end", 80), (0.0, 10.0));
        assert_eq!(offsets("last baseline", 20), (0.0, 10.0));
    }

    #[test]
    fn a_percentage_wide_icon_follows_its_aspect_ratio_box() {
        // The icon of a button: an `<svg>` without `viewBox`, as wide as a
        // box whose width comes from its height. The flex item is 20 px
        // wide, not the 300 px an `<svg>` has by default.
        let doc = rutilium_html::parse_document(
            "<style>body{margin:0} #btn{display:flex; justify-content:center; width:300px}\
             #icons{display:inline-flex}\
             #box{display:inline-flex; aspect-ratio:1/1; height:20px}</style>\
             <div id=btn><span id=icons><span id=box>\
             <svg style='width:100%;height:100%'></svg></span></span>\
             <span id=label>Label</span></div>",
        );
        let viewport = Viewport {
            width: 500.0,
            height: 600.0,
        };
        let sheets = brookite::collect_style_elements(&doc);
        let styles = brookite::compute_styles(&doc, &sheets, viewport);
        let svg = |node: NodeId| {
            doc.element(node)
                .is_some_and(|e| e.name == "svg")
                .then_some((300.0, 150.0))
        };
        let tree = layout_document(&doc, &styles, &mut TextContext::new(), viewport, &svg);
        let icons = rect(&doc, &tree, "icons");
        let label = rect(&doc, &tree, "label");
        assert_eq!(icons.w, 20.0, "{icons:?}");
        assert!(icons.x > 100.0, "centred with the label: {icons:?}");
        assert_eq!(label.x, icons.x + 20.0, "{label:?}");
    }

    #[test]
    fn a_percentage_wide_inline_block_does_not_widen_a_flex_item() {
        let (doc, tree) = layout(
            "<style>body{margin:0} #row{display:flex; width:400px}\
             #col{display:flex; flex-direction:column}\
             #wide{display:inline-block; width:100%}</style>\
             <div id=row><div id=text>some text</div>\
             <div id=col><div><span id=wide>ok</span></div></div></div>",
            500.0,
        );
        let text = rect(&doc, &tree, "text");
        let col = rect(&doc, &tree, "col");
        assert!(text.x >= 0.0, "the text stays in the row: {text:?}");
        assert!(col.w < 100.0, "as wide as its content: {col:?}");
        assert!(col.x + col.w <= 400.0, "inside the row: {col:?}");
    }

    #[test]
    fn a_stretched_width_does_not_widen_what_shrinks_to_fit() {
        let (doc, tree) = layout(
            "<style>body{margin:0;width:180px} i{display:inline-block;width:10px;height:10px}
               table{border-spacing:0} td{padding:0}
               #in{display:inline-block;width:stretch;padding:0 7px}</style>
             <table id=cell><tr><td style='width:stretch'><i></i><td><i></i></table>
             <div id=out style='display:inline-block'><div id=in><i></i></div></div>",
            800.0,
        );
        // The keyword counts as `auto` on a cell.
        assert_eq!(rect(&doc, &tree, "cell").w, 20.0);
        // The box around takes the width of the content, which then fills it.
        assert_eq!(rect(&doc, &tree, "out").w, 24.0);
        assert_eq!(rect(&doc, &tree, "in").w, 24.0);
    }

    #[test]
    fn inline_boxes_take_a_percentage_of_a_set_height() {
        let (doc, tree) = layout(
            "<style>body{margin:0;line-height:0} #set{height:50px} i{display:inline-block;width:10px}
               .full{height:100%} .half{min-height:50%} .max{height:40px;max-height:20%}</style>
             <div id=set><i id=a class=full></i><span><i id=b class=half></i></span>
               <i id=c class=max></i><button id=d class=full></button></div>
             <div><i id=free class=full></i></div>",
            800.0,
        );
        let height = |id: &str| rect(&doc, &tree, id).h;
        assert_eq!(height("a"), 50.0);
        assert_eq!(height("b"), 25.0);
        assert_eq!(height("c"), 10.0);
        assert_eq!(height("d"), 50.0);
        // No height is set around: the percentage counts as `auto`.
        assert_eq!(height("free"), 0.0);
    }

    #[test]
    fn replaced_elements_keep_their_ratio_within_their_limits() {
        let (doc, tree) = layout(
            "<style>body{margin:0;width:200px} canvas,iframe{display:block;border:0}
               .row{display:flex;height:50px} .grid{display:grid}</style>
             <canvas id=max width=80 height=40 style='max-height:20px'></canvas>
             <canvas id=both width=80 height=40 style='max-width:60px;min-height:50px'></canvas>
             <canvas id=ratio width=80 height=40 style='aspect-ratio:4'></canvas>
             <canvas id=own width=80 height=40 style='aspect-ratio:auto 4'></canvas>
             <iframe id=frame style='aspect-ratio:4'></iframe>
             <div class=row><canvas id=row width=80 height=40></canvas></div>
             <div class=grid><canvas id=grid width=80 height=40 style='width:100%'></canvas></div>
             <div style='display:flex;width:60px'>
               <canvas id=shrunk width=80 height=40 style='max-width:100%'></canvas></div>
             <div style='display:flex;flex-direction:column'>
               <canvas id=column width=80 height=40></canvas></div>
             <div style='display:flex'><div style='display:flex;flex-direction:column'>
               <canvas id=nested width=80 height=40 style='min-width:50%'></canvas></div></div>",
            800.0,
        );
        let size = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.w, r.h)
        };
        assert_eq!(size("max"), (40.0, 20.0));
        // Limits that disagree: each holds its own side.
        assert_eq!(size("both"), (60.0, 50.0));
        assert_eq!(size("ratio"), (80.0, 20.0));
        assert_eq!(size("own"), (80.0, 40.0));
        // No size of its own: it fills the width.
        assert_eq!(size("frame"), (200.0, 50.0));
        // Stretched by its row, it widens.
        assert_eq!(size("row"), (100.0, 50.0));
        assert_eq!(size("grid"), (200.0, 100.0));
        assert_eq!(size("shrunk"), (60.0, 30.0));
        // A column stretches it, without changing what it asks for.
        assert_eq!(size("column"), (200.0, 100.0));
        assert_eq!(size("nested"), (80.0, 40.0));
    }

    #[test]
    fn an_out_of_flow_element_alone_makes_no_line_under_nowrap() {
        for content in [
            "<a>x</a>",
            " <a>x</a> ",
            "<span><a>x</a></span>",
            "<a>x</a><a>y</a>",
        ] {
            for mode in ["normal", "nowrap", "pre"] {
                if mode == "pre" && content.starts_with(' ') {
                    continue;
                }
                let (doc, tree) = layout(
                    &format!(
                        "<style>a{{position:absolute}}</style>\
                         <div id=d style='white-space:{mode}'>{content}</div>"
                    ),
                    300.0,
                );
                assert_eq!(rect(&doc, &tree, "d").h, 0.0, "{mode}: {content}");
            }
        }
    }

    #[test]
    fn boxes_stay_on_the_line_under_nowrap() {
        let (doc, tree) = layout(
            "<style>body{margin:0;width:40px;font-size:10px} i{display:inline-block;width:14px;height:8px}\
             .n,nobr{white-space:nowrap}</style>\
             <div class=n><i id=a></i><i></i><i></i><i id=b></i></div>\
             <div class=n><b><i id=c></i></b> <b><i></i></b> <b><i></i></b><b><i id=d></i></b></div>\
             <div><i></i> <nobr><i id=e></i><i id=f></i></nobr></div>",
            800.0,
        );
        let y = |id: &str| rect(&doc, &tree, id).y;
        assert_eq!(y("a"), y("b"));
        assert_eq!(rect(&doc, &tree, "b").x, 42.0);
        assert_eq!(y("c"), y("d"));
        assert_eq!(
            (rect(&doc, &tree, "e").x, y("e")),
            (0.0, y("f")),
            "goes down whole"
        );
    }

    #[test]
    fn an_old_flex_box_holds_its_text_and_inline_elements_together() {
        let (doc, tree) = layout(
            "<style>body{margin:0} div{display:-webkit-box;width:600px} i{display:inline-block}\
             p{margin:0}</style>\
             <div id=a style='-webkit-box-orient:vertical'>some <b>bold</b> text <i id=i>x</i>\
             <p id=p>block</p></div><div id=b>some <b>bold</b> text</div><p id=one>x</p>",
            800.0,
        );
        let r = |id: &str| rect(&doc, &tree, id);
        let line = r("one").h;
        assert!(r("i").x > 30.0);
        assert_eq!((r("p").y, r("a").h), (line, 2.0 * line));
        assert_eq!(r("b").h, line);
    }

    #[test]
    fn clamped_and_overflowing_lines_end_with_an_ellipsis() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font:10px/20px sans-serif} p{margin:0} b{display:inline-block;width:40px;height:10px}
               .e{width:100px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
               .c{width:100px;display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2}</style>
             <div id=fits class=e><b></b></div><div id=long class=e><b></b> <b></b> <b></b></div>
             <div id=seen class=e style='overflow:visible'><b></b> <b></b> <b></b></div>
             <div id=two class=c><b></b><b></b><b></b><b></b></div>
             <div id=four class=c><b></b><b></b><b></b><b></b><b></b><b></b><b></b></div>
             <div id=parts class=c><p>x</p><p>y</p><p>z</p></div>
             <div id=off class=c style='display:block'>x<br>y<br>z</div>
             <div id=flex class=c style='-webkit-line-clamp:none'><p>x</p><p>y</p><p>z</p></div>",
            800.0,
        );
        fn texts<'a>(b: &'a BoxFragment, out: &mut Vec<&'a TextFragment>) {
            for child in b.children.iter() {
                match child {
                    Fragment::Box(b) => texts(b, out),
                    Fragment::Text(t) => out.push(t),
                }
            }
        }
        // Height of the box, lines with an ellipsis, and boxes left out, for
        // each text it holds.
        let of = |id: &str| {
            let b = find(&doc, tree.root.as_ref().expect("root"), id).expect("box");
            let mut all = Vec::new();
            texts(b, &mut all);
            let cuts: Vec<_> = all
                .iter()
                .map(|t| {
                    let lines: Vec<usize> = t.cuts.lines.iter().map(|cut| cut.line).collect();
                    (lines, t.cuts.boxes.clone())
                })
                .collect();
            (b.border_box.h, cuts)
        };
        let whole = || (vec![], vec![]);
        assert_eq!(of("fits"), (20.0, vec![whole()]));
        assert_eq!(of("long"), (20.0, vec![(vec![0], vec![2])]));
        assert_eq!(of("seen"), (20.0, vec![whole()]));
        assert_eq!(of("two"), (40.0, vec![whole()]));
        assert_eq!(of("four"), (40.0, vec![(vec![1], vec![4, 5, 6])]));
        assert_eq!(
            of("parts"),
            (40.0, vec![whole(), (vec![0], vec![]), whole()])
        );
        assert_eq!(of("off").0, 60.0);
        assert_eq!(of("flex").0, 60.0);
    }

    #[test]
    fn a_container_has_no_size_from_its_content() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{display:block;width:10px;height:30px}
               .w{container-type:inline-size} .s{container-type:size}</style>
             <div id=a class=w style='width:max-content;padding:5px'><i></i></div>
             <div id=b class=s><i></i></div>
             <div class=s style='display:flex;align-items:center;min-height:50px'><i id=c></i></div>
             <div style='display:flex;width:100px'><div id=d class=w><i></i></div><div id=e class=s style='flex:1'><i></i></div></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.y, r.w, r.h)
        };
        assert_eq!(at("a"), (0.0, 10.0, 40.0));
        assert_eq!(at("b"), (40.0, 800.0, 0.0));
        assert_eq!(at("c"), (50.0, 10.0, 30.0));
        assert_eq!(at("d"), (90.0, 0.0, 30.0));
        assert_eq!(at("e"), (90.0, 100.0, 30.0));
    }

    #[test]
    fn the_hint_of_a_field_does_not_move_the_line() {
        let height = |field: &str| {
            let (doc, tree) = layout(
                &format!("<style>::placeholder{{font-size:60px}}</style><p id=line>x{field}y</p>"),
                800.0,
            );
            rect(&doc, &tree, "line").h
        };
        assert_eq!(height("<input placeholder=hint>"), height("<input>"));
        assert_eq!(
            height("<textarea placeholder=hint></textarea>"),
            height("<textarea></textarea>")
        );
    }

    #[test]
    fn a_relative_offset_moves_any_box_and_what_it_holds() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font-size:0} .r{position:relative;left:5px;top:3px}
               u{display:inline-block;width:20px;height:10px} a{position:absolute;width:1px;height:1px}
               .t{display:table} .c{display:table-cell} .l{display:table-row}</style>
             <div><span class=r><u id=inline></u><a id=anchor></a><u class=r id=twice></u></span><u
               id=next></u></div>
             <div style='height:10px'><div class=r style='float:left'><u id=float></u><a id=held></a></div></div>
             <div class=t><div class='r l' id=row><div class='r c' id=cell><u></u></div></div></div>
             <div><u class=r style='left:auto;right:10%;top:auto;bottom:2px' id=back></u></div>
             <div><span class=r><a id=alone></a></span></div>",
            200.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y)
        };
        assert_eq!(at("inline"), (5.0, 3.0));
        assert_eq!(at("anchor"), (25.0, 3.0));
        assert_eq!(at("twice"), (30.0, 6.0));
        // The room that they take does not move.
        assert_eq!(at("next"), (40.0, 0.0));
        assert_eq!(at("float"), (5.0, 13.0));
        assert_eq!(at("held"), (25.0, 13.0));
        assert_eq!(at("row"), (5.0, 23.0));
        assert_eq!(at("cell"), (10.0, 26.0));
        assert_eq!(at("back"), (-20.0, 28.0));
        assert_eq!(at("alone"), (5.0, 43.0));
    }

    #[test]
    fn cells_without_a_table_stand_side_by_side() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font-size:0} .c{display:table-cell} .r{display:table-row}
               u{display:block;width:20px;height:10px} .f{float:left;width:50px;height:5px}</style>
             <div> <div class=c id=a><u></u></div> <div class=c id=b><u></u><u></u></div> </div>
             <div><u></u><div class=r id=row><div class=c><u></u></div></div>
               <div class=c id=under><u></u></div><u id=after></u></div>
             <div style='float:left;clear:both' id=fitted><div class=f></div>
               <div class=c><u></u></div><div class=c id=second><u></u></div></div>
             <div style='float:left;clear:both' id=share>
               <div class=c style='width:40%'><u></u></div></div>",
            400.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(at("a"), (0.0, 0.0, 20.0, 20.0));
        assert_eq!(at("b"), (20.0, 0.0, 20.0, 20.0));
        // Two rows of one table, between two blocks.
        assert_eq!(at("row"), (0.0, 30.0, 20.0, 10.0));
        assert_eq!(at("under"), (0.0, 40.0, 20.0, 10.0));
        assert_eq!(at("after"), (0.0, 50.0, 20.0, 10.0));
        // The table stands beside the float, and both count in the width.
        assert_eq!(at("fitted"), (0.0, 60.0, 90.0, 10.0));
        assert_eq!(at("second"), (70.0, 60.0, 20.0, 10.0));
        // 20 pixels are 40 % of the table.
        assert_eq!(rect(&doc, &tree, "share").w, 50.0);
    }

    #[test]
    fn a_line_break_stays_in_the_text_of_a_flex_or_grid_item() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font:10px/20px sans-serif} .f{display:flex} .g{display:grid}
               i{width:10px;height:10px}</style>
             <div class=f id=row>one<br>two<i id=after></i></div>
             <div class=g id=grid>one<br>two<wbr>three</div>
             <div class=f id=hidden>one<br style='display:none'>two</div>
             <div class=f id=two>one<i id=between></i><br>two</div>",
            800.0,
        );
        // One item of two lines, then the next one on the same row.
        assert_eq!(rect(&doc, &tree, "row").h, 40.0);
        let after = rect(&doc, &tree, "after");
        assert!(after.y == 0.0 && after.x > 0.0, "{after:?}");
        assert_eq!(rect(&doc, &tree, "grid").h, 40.0);
        assert_eq!(rect(&doc, &tree, "hidden").h, 20.0);
        // The break opens the text that follows it.
        assert_eq!(rect(&doc, &tree, "two").h, 40.0);
    }

    #[test]
    fn a_picture_with_only_a_ratio_has_a_default_width() {
        let (doc, tree) = layout(
            "<style>body{margin:0} svg{display:block;width:100%} .f{display:flex}</style>
             <div class=f><div id=item><svg id=a viewBox='0 0 30 10'></svg></div></div>
             <div style='width:120px'><svg id=b viewBox='0 0 30 10'></svg></div>
             <div style='width:120px'><svg id=c style='width:auto' viewBox='0 0 30 10'></svg></div>
             <div class=f style='width:200px'><svg id=d viewBox='0 0 30 10'></svg>
               <i id=beside style='width:30px;height:10px'></i></div>
             <div class=f style='width:200px'><svg id=e viewBox='0 0 30 10'></svg>
               <svg viewBox='0 0 30 10'></svg></div>",
            800.0,
        );
        let size = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.w, r.h)
        };
        assert_eq!(rect(&doc, &tree, "item").w, 300.0);
        assert_eq!(size("a"), (300.0, 100.0));
        assert_eq!(size("b"), (120.0, 40.0));
        assert_eq!(size("c"), (120.0, 40.0));
        // It is no wider than that, and shrinks to nothing beside others.
        assert!((size("d").0 - 173.9).abs() < 0.1, "{:?}", size("d"));
        let beside = rect(&doc, &tree, "beside");
        assert!((beside.w - 26.1).abs() < 0.1, "{beside:?}");
        assert_eq!(size("e").0, 100.0);
    }

    #[test]
    fn a_minimum_height_gives_flex_and_grid_items_their_place() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{width:10px;height:10px} .c{min-height:50px;width:100px}
               .f{display:flex} .g{display:grid}</style>
             <div class='c f' id=row style='align-items:center'><i id=a></i></div>
             <div class='c f' style='flex-direction:column;justify-content:flex-end'><i id=b></i></div>
             <div class='c f'><i id=c style='height:auto'></i></div>
             <div class='c g' style='align-content:center'><i id=d></i></div>
             <div class='c f' style='flex-direction:column'><i id=e style='flex:1'></i>
               <i id=f style='height:100%'></i></div>
             <div class=f><div class=f style='flex-direction:column'>
               <div style='min-height:50px'><i id=g style='display:block;height:100%'></i></div></div></div>
             <div class=g style='max-height:5px'><i id=h style='height:auto;line-height:20px'>x</i></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.y, r.h)
        };
        assert_eq!(rect(&doc, &tree, "row").h, 50.0);
        assert_eq!(at("a"), (20.0, 10.0));
        assert_eq!(at("b"), (90.0, 10.0));
        assert_eq!(at("c"), (100.0, 50.0));
        assert_eq!(at("d"), (170.0, 10.0));
        // The item grows, but the height stays unknown to percentages.
        assert_eq!(at("e"), (200.0, 50.0));
        assert_eq!(at("f"), (250.0, 0.0));
        // Stretched by a row, the column has a height, and so do its items.
        assert_eq!(at("g"), (250.0, 50.0));
        // A maximum does not make a row lower than its content.
        assert_eq!(at("h"), (300.0, 20.0));
    }

    #[test]
    fn an_inline_box_around_a_block_has_no_size_of_its_own() {
        let (doc, tree) = layout(
            "<style>body{margin:0} .h{height:100px;width:200px}
               .s{width:50px;height:20px;padding:5px;margin:9px;border:1px solid}</style>
             <div class=h><span><b><div id=one style='height:50%'></div></b></span></div>
             <div class=h><span class=s><div id=two style='height:100%'></div></span></div>
             <div class=h style='display:flex'><span class=s><div id=three style='height:50%'></div></span></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(at("one"), (0.0, 0.0, 200.0, 50.0));
        assert_eq!(at("two"), (0.0, 100.0, 200.0, 100.0));
        // A flex item is no longer an inline box.
        assert_eq!(at("three"), (15.0, 215.0, 50.0, 10.0));
    }

    #[test]
    fn percentage_rows_refer_to_the_height_they_give_the_grid() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{height:20px}</style>
             <div id=grid style='display:grid;grid-template-rows:50% auto'>
               <i style='height:40px'></i><i id=second></i></div>
             <div style='display:flex;flex-direction:column;max-height:10px;justify-content:space-around'>
               <i id=first style='flex:none'></i></div>",
            800.0,
        );
        assert_eq!(rect(&doc, &tree, "grid").h, 60.0);
        assert_eq!(rect(&doc, &tree, "second").y, 30.0);
        // Too high to be spread, the item starts where the container does.
        assert_eq!(rect(&doc, &tree, "first").y, 60.0);
    }

    #[test]
    fn inline_block_shrinks_to_fit() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <p style='margin:0'>a <span id=ib style='display:inline-block; padding:0 5px'>bc</span> d</p>",
            500.0,
        );
        let ib = rect(&doc, &tree, "ib");
        assert!(ib.w > 10.0 && ib.w < 100.0, "ajusté au contenu : {ib:?}");
        assert!(ib.x > 0.0, "placé après le texte qui le précède : {ib:?}");
    }

    #[test]
    fn table_row_cells_side_by_side() {
        let (doc, tree) = layout(
            "<style>body{margin:0} td{padding:0}</style>\
             <table><tr><td id=c1>a</td><td id=c2>b<br>c</td></tr></table>",
            300.0,
        );
        let (c1, c2) = (rect(&doc, &tree, "c1"), rect(&doc, &tree, "c2"));
        assert_eq!(c1.x, 2.0, "espacement de bordure par défaut");
        assert_eq!(c2.x, c1.x + c1.w + 2.0);
        assert!(c1.w < 40.0, "la colonne s'ajuste à son contenu : {}", c1.w);
        assert_eq!(c1.h, c2.h, "les cellules d'une rangée ont la même hauteur");
    }

    const TABLE: &str = "<style>body{margin:0} table{border-spacing:0} td,th{padding:0}</style>";

    #[test]
    fn table_columns_follow_specified_widths() {
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table id=t style='width:400px'><tr>\
                 <td id=a style='width:100px'></td><td id=b></td><td id=c style='width:25%'></td>\
                 </tr></table>"
            ),
            800.0,
        );
        let (a, b, c) = (
            rect(&doc, &tree, "a"),
            rect(&doc, &tree, "b"),
            rect(&doc, &tree, "c"),
        );
        assert_eq!(rect(&doc, &tree, "t").w, 400.0);
        assert_eq!((a.x, a.w), (0.0, 100.0));
        assert_eq!((b.x, b.w), (100.0, 200.0));
        assert_eq!((c.x, c.w), (300.0, 100.0));
    }

    #[test]
    fn table_columns_follow_col_elements() {
        // Disposition automatique : largeur en pixels (attribut ou style),
        // `span`, largeur du groupe pour ses colonnes, pourcentage.
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table id=t style='width:400px'>                 <col width=50><colgroup style='width:60px'><col span=2></colgroup>                 <col style='width:25%'>                 <tr><td id=a></td><td id=b></td><td id=c></td><td id=d></td><td id=e></td></tr>                 </table>"
            ),
            800.0,
        );
        let widths: Vec<f32> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|id| rect(&doc, &tree, id).w)
            .collect();
        assert_eq!(widths, [50.0, 60.0, 60.0, 100.0, 130.0]);

        // Disposition fixe : la colonne déclarée passe avant la cellule de
        // la première rangée, et une colonne sans cellule compte.
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table id=t style='width:300px;table-layout:fixed'>                 <col style='width:40px'><col><col style='width:60px'>                 <tr><td id=a style='width:90px'></td><td id=b style='width:100px'></td></tr>                 </table>"
            ),
            800.0,
        );
        // 40, 100 et 60 demandés pour 300 : les colonnes s'élargissent au
        // prorata.
        assert_eq!(rect(&doc, &tree, "a").w, 60.0);
        assert_eq!(rect(&doc, &tree, "b").w, 150.0);
        assert_eq!(rect(&doc, &tree, "t").w, 300.0);
    }

    #[test]
    fn table_cells_align_on_the_row_baseline() {
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<style>td{{vertical-align:baseline; font:20px/20px monospace}}</style>                 <table><tr>                 <td><div id=a>a</div></td>                 <td style='padding-top:30px'><div id=b>b</div></td>                 <td style='font-size:10px; line-height:10px'><div id=c>c</div></td>                 <td id=vide style='height:5px'></td>                 <td id=haut style='vertical-align:top'><div id=d>d</div></td>                 </tr></table>"
            ),
            800.0,
        );
        let top = |id: &str| rect(&doc, &tree, id).y;
        // Même police : la cellule sans marge descend à la hauteur de celle
        // qui en a une. Le texte plus petit descend davantage, sa ligne de
        // base étant plus près de son bord haut.
        assert_eq!((top("a"), top("b")), (30.0, 30.0));
        assert!(top("c") > 30.0 && top("c") < 50.0, "{}", top("c"));
        // `top` reste en haut ; la rangée a grandi pour loger les cellules
        // descendues.
        assert_eq!(top("d"), 0.0);
        assert_eq!(rect(&doc, &tree, "haut").h, 50.0);
    }

    #[test]
    fn table_spans_and_row_heights() {
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table style='width:300px'>\
                 <tr><td id=a rowspan=2 style='height:80px'></td>\
                     <td id=b style='height:30px;width:100px'></td>\
                     <td id=c style='width:100px'></td></tr>\
                 <tr><td id=d colspan=2 style='height:20px'></td></tr></table>"
            ),
            800.0,
        );
        let (a, b, d) = (
            rect(&doc, &tree, "a"),
            rect(&doc, &tree, "b"),
            rect(&doc, &tree, "d"),
        );
        assert_eq!((a.y, a.h), (0.0, 80.0), "la cellule couvre deux rangées");
        assert_eq!(b.h + d.h, 80.0, "les rangées se partagent la hauteur");
        assert_eq!(d.y, b.h);
        assert_eq!((d.x, d.w), (b.x, 200.0), "la cellule couvre deux colonnes");
    }

    #[test]
    fn table_shrinks_and_centers() {
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table id=t style='margin:0 auto'><tr>\
                 <td><div style='width:120px;height:10px'></div></td>\
                 <td><div style='width:80px;height:10px'></div></td></tr></table>"
            ),
            800.0,
        );
        let t = rect(&doc, &tree, "t");
        assert_eq!((t.x, t.w), (300.0, 200.0));
    }

    #[test]
    fn table_fixed_layout_and_header_order() {
        let (doc, tree) = layout(
            &format!(
                "{TABLE}<table style='width:300px;table-layout:fixed'>\
                 <tbody><tr><td id=b style='height:10px;width:60px'>un-mot-vraiment-très-long</td>\
                 <td id=c></td></tr></tbody>\
                 <thead><tr><th id=h style='height:20px'></th><th></th></tr></thead></table>"
            ),
            800.0,
        );
        let (h, b, c) = (
            rect(&doc, &tree, "h"),
            rect(&doc, &tree, "b"),
            rect(&doc, &tree, "c"),
        );
        assert_eq!(h.y, 0.0, "l'en-tête passe avant le corps");
        assert_eq!(b.y, 20.0);
        // La première rangée affichée est l'en-tête, sans largeur : parts égales.
        assert_eq!((b.w, c.w), (150.0, 150.0));
    }

    #[test]
    fn table_vertical_align_and_collapse() {
        let (doc, tree) = layout(
            "<style>body{margin:0} table{border-collapse:collapse} \
             td{padding:0;border:2px solid black}</style>\
             <table><tr><td id=a style='height:100px'></td>\
             <td id=b><div id=i style='width:30px;height:20px'></div></td></tr></table>",
            800.0,
        );
        let (a, b, i) = (
            rect(&doc, &tree, "a"),
            rect(&doc, &tree, "b"),
            rect(&doc, &tree, "i"),
        );
        assert_eq!(b.x, a.x + a.w, "pas d'espacement en mode fusionné");
        assert_eq!(b.w, 32.0, "la bordure commune n'est comptée qu'une fois");
        assert_eq!(i.y - b.y, 2.0 + 40.0, "contenu centré verticalement");
    }

    #[test]
    fn what_is_not_a_cell_shares_an_anonymous_one() {
        let (doc, tree) = layout(
            "<style>body{margin:0} .t{display:table} .c{display:table-cell;width:30px;height:20px}\
             .b{width:50px;height:10px} .a{position:absolute;width:5px;height:5px}</style>\
             <div class=t><div id=a1 class=b></div><div id=a2 class=b></div></div>\
             <div class=t><div id=b1 class=b></div> <div id=b2 class=c></div>\
             <div id=b3 class=b></div><div id=b4 class=b></div></div>\
             <div class=t id=text>some text</div>\
             <div class=t id=out><div id=o class=a></div> <div id=oc class=c></div></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.x, r.y)
        };
        assert_eq!((at("a1"), at("a2")), ((0.0, 0.0), (0.0, 10.0)), "stacked");
        assert_eq!((at("b1").0, at("b2")), (0.0, (50.0, 20.0)));
        assert_eq!((at("b3"), at("b4")), ((80.0, 20.0), (80.0, 30.0)));
        let text = rect(&doc, &tree, "text");
        assert!(text.w > 20.0 && text.h > 10.0, "text shows: {text:?}");
        assert_eq!(at("o"), at("oc"), "a box out of flow takes no column");
        assert_eq!(rect(&doc, &tree, "out").w, 30.0);
    }

    #[test]
    fn percentage_heights_refer_to_a_cell_of_known_height() {
        let (doc, tree) = layout(
            "<style>body{margin:0} table{border-spacing:0} td{padding:0} i{display:block}\
             .f{height:100%}</style>\
             <table height=200><tr style='height:80px'><td><i id=a style='height:50%'></i>\
             <tr><td><i id=b class=f>x</i></table>\
             <table><tr><td style='height:60px'><i id=c class=f></i><td style='height:70px'></table>\
             <table><tr><td><i id=d class=f></i><td style='height:70px'></table>\
             <div style='display:table;height:90px'><i id=e class=f></i></div>",
            800.0,
        );
        let at = |id: &str| {
            let r = rect(&doc, &tree, id);
            (r.y, r.h)
        };
        // The row without a height takes what the other leaves.
        assert_eq!((at("a"), at("b")), ((20.0, 40.0), (80.0, 120.0)));
        assert_eq!(at("c"), (200.0, 70.0));
        assert_eq!(
            at("d").1,
            0.0,
            "neither the cell nor the table has a height"
        );
        assert_eq!(at("e"), (340.0, 90.0));
    }

    #[test]
    fn nested_cells_of_known_height_are_laid_out_few_times() {
        let open = "<table style='height:100%'><tr><td style='height:9px'><i>a</i>".repeat(60);
        crate::cache::LAID_OUT.with(|count| count.set(0));
        layout(&format!("<div style='height:500px'>{open}</div>"), 800.0);
        let count = crate::cache::LAID_OUT.with(std::cell::Cell::get);
        assert!(count < 20_000, "{count} boxes laid out");
    }

    #[test]
    fn floats_stack_side_by_side_and_wrap() {
        let (doc, tree) = layout(
            "<style>body{margin:0} .f{float:left;width:100px;height:40px}</style>\
             <div id=c style='width:250px'><div class=f id=a></div><div class=f id=b></div>\
             <div class=f id=d></div><div id=r style='float:right;width:30px;height:10px'></div></div>",
            800.0,
        );
        let (a, b, d, r) = (
            rect(&doc, &tree, "a"),
            rect(&doc, &tree, "b"),
            rect(&doc, &tree, "d"),
            rect(&doc, &tree, "r"),
        );
        assert_eq!((a.x, a.y), (0.0, 0.0));
        assert_eq!((b.x, b.y), (100.0, 0.0));
        assert_eq!(
            (d.x, d.y),
            (0.0, 40.0),
            "le troisième flottant passe à la ligne"
        );
        assert_eq!(
            (r.x, r.y),
            (220.0, 40.0),
            "à droite, pas plus haut que le précédent"
        );
        assert_eq!(
            rect(&doc, &tree, "c").h,
            0.0,
            "un bloc ordinaire ne contient pas ses flottants"
        );
        assert_eq!(
            tree.height, 80.0,
            "la racine s'étend jusqu'au bas des flottants"
        );
    }

    #[test]
    fn clear_and_flow_root_contain_floats() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=c style='overflow:hidden'><div style='float:left;width:50px;height:70px'></div></div>\
             <div style='float:right;width:20px;height:30px'></div>\
             <div id=n style='clear:both;height:10px'></div>",
            400.0,
        );
        assert_eq!(
            rect(&doc, &tree, "c").h,
            70.0,
            "overflow: hidden contient ses flottants"
        );
        assert_eq!(
            rect(&doc, &tree, "n").y,
            100.0,
            "clear passe sous le flottant"
        );
    }

    #[test]
    fn text_and_flow_roots_avoid_floats() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font-size:10px;line-height:20px}</style>\
             <div style='float:left;width:100px;height:30px'></div>\
             <p id=p style='margin:0'>un deux trois quatre cinq six sept huit neuf dix onze douze</p>\
             <div id=o style='overflow:hidden;height:10px'></div>",
            200.0,
        );
        // La première ligne commence à droite du flottant.
        let hit = hit_test(&doc, &tree, 105.0, 10.0).expect("texte à côté du flottant");
        let in_paragraph = doc
            .ancestors(hit)
            .chain([hit])
            .any(|n| doc.element(n).is_some_and(|e| e.id() == Some("p")));
        assert!(in_paragraph, "du texte à droite du flottant");
        let p = rect(&doc, &tree, "p");
        assert_eq!(p.x, 0.0, "le bloc lui-même passe sous le flottant");
        assert!(p.h >= 60.0, "le texte est coupé plus court : {}", p.h);
        let o = rect(&doc, &tree, "o");
        assert_eq!(
            o.x, 0.0,
            "sous le flottant, la boîte retrouve toute la largeur"
        );
        assert_eq!(o.w, 200.0);
    }

    #[test]
    fn shrink_to_fit_sums_floats() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=c style='float:left'><div style='float:left;width:60px;height:10px'></div>\
             <div style='float:left;width:40px;height:10px'></div></div>",
            400.0,
        );
        let c = rect(&doc, &tree, "c");
        assert_eq!((c.w, c.h), (100.0, 10.0));
    }

    #[test]
    fn comparison_functions_size_boxes() {
        let (doc, tree) = layout(
            "<style>body{margin:0} div{height:10px}</style>\
             <div id=a style='width:min(100%, 600px)'></div>\
             <div style='width:200px'><div id=b style='width:min(100%, 600px)'></div>\
             <div id=c style='width:clamp(50px, 50%, 80px)'></div>\
             <div id=d style='margin-left:max(10%, 5px);width:calc(100% - max(10%, 5px))'></div></div>",
            1000.0,
        );
        assert_eq!(rect(&doc, &tree, "a").w, 600.0);
        assert_eq!(rect(&doc, &tree, "b").w, 200.0);
        assert_eq!(rect(&doc, &tree, "c").w, 80.0);
        let d = rect(&doc, &tree, "d");
        assert_eq!((d.x, d.w), (20.0, 180.0));
    }

    #[test]
    fn inline_elements_keep_their_horizontal_edges() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font-size:20px} b{display:inline-block;width:10px;height:10px}</style>\
             <div><b id=a></b><span style='margin-left:30px;padding:0 5px;border-left:2px solid'><b id=c></b></span><b id=d></b></div>",
            400.0,
        );
        assert_eq!(rect(&doc, &tree, "a").x, 0.0);
        assert_eq!(rect(&doc, &tree, "c").x, 47.0);
        assert_eq!(rect(&doc, &tree, "d").x, 62.0);
    }

    /// Border boxes of the decorated inline elements of the first text of
    /// the page, as (x, y, w, h).
    fn decorations(tree: &LayoutTree) -> Vec<(f32, f32, f32, f32)> {
        let mut stack: Vec<&Fragment> = tree.root.iter().collect();
        while let Some(fragment) = stack.pop() {
            match fragment {
                Fragment::Box(b) => stack.extend(b.children.iter().rev()),
                Fragment::Text(t) => {
                    return t
                        .decorations
                        .iter()
                        .map(|d| {
                            (
                                d.border_box.x,
                                d.border_box.y,
                                d.border_box.w,
                                d.border_box.h,
                            )
                        })
                        .collect();
                }
            }
        }
        Vec::new()
    }

    #[test]
    fn a_decorated_inline_element_has_a_border_box() {
        let page = |span: &str, width: f32| {
            let html = format!(
                "<style>body{{margin:0}} p{{margin:0;font:20px/40px sans-serif}}</style>\
                 <p>xx<span style='{span}'>xxx</span>x</p>"
            );
            decorations(&layout(&html, width).1)
        };
        // Nothing to paint, no box.
        assert!(page("padding:0 5px", 400.0).is_empty());
        // The box has the height of the font, not of the line.
        let plain = page("background:#00f", 400.0);
        let [(x, y, w, h)] = plain[..] else {
            panic!("{plain:?}");
        };
        assert!(x > 0.0 && w > 0.0 && y > 0.0, "{plain:?}");
        assert!((20.0..30.0).contains(&h), "{plain:?}");
        // It starts after the margin, and does not cover it.
        assert_eq!(
            page("background:#00f;margin:0 7px", 400.0),
            [(x + 7.0, y, w, h)]
        );
        // Padding and borders are inside the box, on the four sides.
        assert_eq!(
            page("border:2px solid;padding:3px 5px;margin-left:7px", 400.0),
            [(x + 7.0, y - 5.0, w + 14.0, h + 10.0)]
        );
        // One box per line, each from the start of its line.
        let broken = decorations(
            &layout(
                "<style>body{margin:0} p{margin:0;font:20px/40px sans-serif}</style>\
                 <p><span style='background:#00f;padding:0 5px'>xxxx xxxx</span></p>",
                70.0,
            )
            .1,
        );
        assert_eq!(broken.len(), 2, "{broken:?}");
        assert_eq!((broken[0].0, broken[0].1, broken[0].3), (0.0, y, h));
        assert_eq!((broken[1].0, broken[1].1, broken[1].3), (0.0, y + 40.0, h));
    }

    #[test]
    fn inline_edges_do_not_break_away_from_their_text() {
        // Without wrapping, the narrowest box is the widest one: no line
        // may break between the padding and the text.
        let (doc, tree) = layout(
            "<style>body{margin:0} div{white-space:nowrap} span{padding:0 20px;margin:0 3px}</style>\
             <div id=wide style='width:max-content'><span>aaa</span> bb</div>\
             <div id=narrow style='width:min-content'><span>aaa</span> bb</div>",
            400.0,
        );
        let (wide, narrow) = (rect(&doc, &tree, "wide"), rect(&doc, &tree, "narrow"));
        assert!(wide.w > 46.0, "{wide:?}");
        assert_eq!(narrow.w, wide.w);
        assert_eq!(narrow.h, wide.h);
    }

    #[test]
    fn text_indent_shifts_the_first_line() {
        let (doc, tree) = layout(
            "<style>body{margin:0} b{display:inline-block;width:10px;height:10px}</style>\
             <div style='text-indent:25px'><b id=p></b><br><b id=q></b></div>\
             <div style='width:200px;text-indent:10%'><b id=c></b></div>",
            400.0,
        );
        assert_eq!(rect(&doc, &tree, "p").x, 25.0);
        assert_eq!(rect(&doc, &tree, "q").x, 0.0);
        assert_eq!(rect(&doc, &tree, "c").x, 20.0);
    }

    #[test]
    fn text_indent_is_for_the_first_line_of_the_block() {
        let (doc, tree) = layout(
            "<style>body{margin:0} b{display:inline-block;width:10px;height:10px}
               div{text-indent:25px} .each{text-indent:25px each-line} p{margin:0;text-indent:0}
             </style>\
             <div><b id=p1></b><p>x</p><b id=p2></b></div>\
             <div class=each><b id=e1></b><br><b id=e2></b><p>x</p><b id=e3></b></div>\
             <ul><li style='text-indent:25px'><b id=puce></b></li></ul>",
            400.0,
        );
        // Après un bloc, la ligne n'est plus la première du conteneur.
        assert_eq!(rect(&doc, &tree, "p1").x, 25.0);
        assert_eq!(rect(&doc, &tree, "p2").x, 0.0);
        // `each-line` : aussi après un saut de ligne forcé et après un bloc.
        assert_eq!(rect(&doc, &tree, "e1").x, 25.0);
        assert_eq!(rect(&doc, &tree, "e2").x, 25.0);
        assert_eq!(rect(&doc, &tree, "e3").x, 25.0);
        // Le marqueur d'un élément de liste ne compte pas pour une ligne.
        assert_eq!(rect(&doc, &tree, "puce").x, 40.0 + 25.0);
    }

    #[test]
    fn a_row_fitted_to_its_items_keeps_them_on_one_line() {
        // One font size or another, the widths of the letters are not whole.
        for size in ["11px", "12.3px", "13px", "14.7px", "17px"] {
            let (doc, tree) = layout(
                &format!(
                    "<style>body{{margin:0;font-size:{size}}}
                     #out{{display:flex}} #row{{display:flex;flex-wrap:wrap;gap:4px}}</style>
                     <div id=out><div id=row><b id=first>name of a place</b><i>to</i>\
                     <u id=last>17 hours ago</u></div></div>"
                ),
                600.0,
            );
            let (a, b) = (rect(&doc, &tree, "first"), rect(&doc, &tree, "last"));
            assert_eq!(a.y, b.y, "{size}");
            let row = rect(&doc, &tree, "row");
            assert!(
                (row.x + row.w - b.x - b.w).abs() < 0.05,
                "{size}: {row:?} {b:?}"
            );
        }
    }

    #[test]
    fn a_negative_margin_at_the_end_does_not_hide_what_overflows_before_it() {
        let (doc, tree) = layout(
            "<style>body{margin:0;font:10px/1 monospace} #c{width:40px} img{height:6px}</style>
             <div id=c><img id=a style='width:30px'><img id=b style='width:20px'>\
             <img style='width:10px;margin-left:-20px'></div>",
            600.0,
        );
        assert_eq!(rect(&doc, &tree, "b").x, 0.0);
        assert!(rect(&doc, &tree, "b").y > rect(&doc, &tree, "a").y);
    }

    #[test]
    fn painted_boxes_have_their_edges_on_whole_pixels() {
        let snapped = |x, w| {
            let all = Rect { x, y: x, w, h: w }.snapped();
            assert_eq!((all.x, all.w), (all.y, all.h));
            (all.x, all.w)
        };
        assert_eq!(snapped(10.3, 20.3), (10.0, 21.0));
        assert_eq!(snapped(-0.5, 1.0), (0.0, 1.0));
        // What follows starts where this ends.
        assert_eq!(snapped(30.6, 9.4), (31.0, 9.0));
        // A thin line shows, an empty box does not.
        assert_eq!(snapped(5.1, 0.2), (5.0, 1.0));
        assert_eq!(snapped(5.1, 0.0), (5.0, 0.0));
    }

    #[test]
    fn width_keywords_follow_content() {
        let (doc, tree) = layout(
            "<style>body{margin:0} i{display:inline-block;width:40px;height:10px}</style>\
             <div id=max style='width:max-content'><i></i> <i></i> <i></i></div>\
             <div id=min style='width:min-content'><i></i> <i></i> <i></i></div>\
             <div id=fit style='width:fit-content;margin:0 auto'><i></i></div>\
             <div style='width:60px'><div id=big style='width:max-content'><i></i> <i></i></div></div>",
            400.0,
        );
        let max = rect(&doc, &tree, "max");
        assert!(
            max.w > 120.0 && max.w < 140.0,
            "trois boîtes sur une ligne : {}",
            max.w
        );
        assert_eq!(rect(&doc, &tree, "min").w, 40.0);
        let fit = rect(&doc, &tree, "fit");
        assert_eq!(
            (fit.x, fit.w),
            (180.0, 40.0),
            "ajusté au contenu puis centré"
        );
        let big = rect(&doc, &tree, "big");
        assert!(
            big.w > 80.0,
            "max-content dépasse la place disponible : {}",
            big.w
        );
    }

    #[test]
    fn aspect_ratio_links_width_and_height() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=a style='width:200px;aspect-ratio:2/1'></div>\
             <div id=b style='float:left;height:50px;aspect-ratio:3'></div>\
             <div id=c style='clear:both;width:100px;aspect-ratio:1'>\
             <div style='height:150px'></div></div>\
             <div id=d style='width:100px;aspect-ratio:1;box-sizing:border-box;padding:10px'></div>",
            400.0,
        );
        assert_eq!(rect(&doc, &tree, "a").h, 100.0);
        assert_eq!(rect(&doc, &tree, "b").w, 150.0);
        assert_eq!(
            rect(&doc, &tree, "c").h,
            150.0,
            "le contenu l'emporte s'il est plus haut"
        );
        assert_eq!(
            rect(&doc, &tree, "d").h,
            100.0,
            "le rapport vaut pour la boîte de bordure"
        );
    }

    #[test]
    fn transforms_move_hit_testing_not_layout() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=a style='width:100px;height:50px;transform:translate(200px,100px)'></div>\
             <div id=b style='height:10px'></div>",
            800.0,
        );
        assert_eq!(
            rect(&doc, &tree, "a").x,
            0.0,
            "la mise en page ignore la transformation"
        );
        assert_eq!(rect(&doc, &tree, "b").y, 50.0);
        let root = tree.root.as_ref().expect("racine");
        let id_at = |x: f32, y: f32| {
            hit_test(&doc, &tree, x, y)
                .and_then(|n| doc.element(n))
                .and_then(|e| e.id().map(str::to_owned))
        };
        assert_eq!(
            id_at(250.0, 120.0).as_deref(),
            Some("a"),
            "la boîte est là où elle se peint"
        );
        assert_ne!(
            id_at(50.0, 20.0).as_deref(),
            Some("a"),
            "et plus à sa place d'origine"
        );
        let a = find(&doc, root, "a").expect("fragment");
        let matrix = box_transform(a).expect("transformation");
        assert_eq!(matrix.apply(0.0, 0.0), (200.0, 100.0));
    }

    #[test]
    fn translate_rotate_and_scale_apply_before_transform() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=a style='width:100px;height:50px;transform-origin:0 0;\
                  translate:200px 100px;scale:2;transform:translate(10px,0)'></div>\
             <div id=b style='width:10px;height:10px;rotate:x 90deg'></div>\
             <div id=c style='width:10px;height:10px;rotate:none'></div>",
            800.0,
        );
        let root = tree.root.as_ref().expect("racine");
        let a = find(&doc, root, "a").expect("fragment");
        // Translation, puis échelle, puis `transform` : (10, 0) doublé, puis déplacé.
        let matrix = box_transform(a).expect("transformation");
        assert_eq!(matrix.apply(0.0, 0.0), (220.0, 100.0));
        assert_eq!(matrix.apply(100.0, 50.0), (420.0, 200.0));
        // Turned to be seen edge on: nothing is left of its height.
        let b = find(&doc, root, "b").expect("fragment");
        assert!(b.style.is_transformed());
        let (_, _, w, h) = box_transform(b)
            .expect("transformation")
            .bounds(0.0, 0.0, 10.0, 10.0);
        assert!((w - 10.0).abs() < 1e-4 && h < 1e-4, "{w} {h}");
        let c = find(&doc, root, "c").expect("fragment");
        assert!(!c.style.is_transformed());
    }

    #[test]
    fn a_cell_outside_a_table_aligns_its_content() {
        let (doc, tree) = layout(
            "<style>body{margin:0}\
               .c{display:table-cell;position:relative;width:100px;height:100px}</style>\
             <div class=c style='vertical-align:middle'>\
               <div id=flux style='height:20px'></div>\
               <div id=hors style='position:absolute;width:10px;height:10px'></div></div>\
             <div id=c2 class=c style='vertical-align:bottom'><div id=bas style='height:20px'></div></div>\
             <div id=c3 class=c><div id=haut style='height:20px'></div></div>",
            800.0,
        );
        assert_eq!(rect(&doc, &tree, "flux").y, 40.0);
        // La position statique d'une boîte hors flux suit le contenu.
        assert_eq!(rect(&doc, &tree, "hors").y, 60.0);
        assert_eq!(rect(&doc, &tree, "bas").y - rect(&doc, &tree, "c2").y, 80.0);
        assert_eq!(rect(&doc, &tree, "haut").y - rect(&doc, &tree, "c3").y, 0.0);
    }

    #[test]
    fn a_button_centers_its_content() {
        let (doc, tree) = layout(
            "<style>body{margin:0} button{padding:0;border:1px solid;width:64px;height:40px}\
               i{display:block;width:20px;height:20px;} #in{margin:0 auto}</style>\
             <button id=b><i id=in></i></button>\
             <button id=f style='display:flex'><i id=start></i></button>\
             <button id=t style='height:10px;vertical-align:top'><i id=tall></i></button>",
            800.0,
        );
        // The width and the height given to a button hold its borders.
        let button = rect(&doc, &tree, "b");
        assert_eq!((button.w, button.h), (64.0, 40.0));
        let inside = rect(&doc, &tree, "in");
        assert_eq!(inside.x - button.x, 22.0);
        assert!(
            (inside.y - button.y - 10.0).abs() <= 1.0,
            "{inside:?} in {button:?}"
        );
        // A flex container places its items by its own rules.
        let (flex, start) = (rect(&doc, &tree, "f"), rect(&doc, &tree, "start"));
        assert_eq!((start.x - flex.x, start.y - flex.y), (1.0, 1.0));
        // Content taller than the button starts at its top.
        let (small, tall) = (rect(&doc, &tree, "t"), rect(&doc, &tree, "tall"));
        assert_eq!(tall.y - small.y, 1.0);
    }

    #[test]
    fn an_empty_cleared_block_makes_its_parent_contain_floats() {
        let (doc, tree) = layout(
            "<style>body{margin:0} .f{float:left;width:60px;height:40px}</style>
             <div id=a><div class=f></div>x<div style='clear:both'></div></div>
             <div id=b><div class=f></div>x<div style='display:table;clear:both'></div></div>
             <div id=c><div style='clear:both'></div><div style='clear:both'></div></div>
             <div id=d style='height:5px'></div>",
            800.0,
        );
        // Le bloc vide passe sous le flottant, et son parent le suit.
        assert_eq!(rect(&doc, &tree, "a").h, 40.0);
        assert_eq!(rect(&doc, &tree, "b").y, 40.0);
        assert_eq!(rect(&doc, &tree, "b").h, 40.0);
        // Sans flottant à dépasser, un bloc vide reste sans effet.
        assert_eq!(rect(&doc, &tree, "c").h, 0.0);
        assert_eq!(rect(&doc, &tree, "d").y, 80.0);
    }

    #[test]
    fn text_is_transformed_spaced_and_broken() {
        let (doc, tree) = layout(
            "<style>body{margin:0} span{display:inline-block}</style>\
             <p style='text-transform:uppercase'>bon<b>jour</b> l'été</p>\
             <p style='text-transform:capitalize'>le <i>pe</i>tit o'neil <b style='text-transform:none'>reste</b></p>\
             <p style='text-transform:lowercase'>CRIS</p>\
             <span id=a>abc def</span><span id=b style='letter-spacing:5px'>abc def</span>\
             <span id=c style='word-spacing:20px'>abc def</span>\
             <div id=d style='width:50px'>abcdefghijklmnopqrstuvwxyz</div>\
             <div id=e style='width:50px;overflow-wrap:anywhere'>abcdefghijklmnopqrstuvwxyz</div>\
             <div id=f style='width:50px;word-break:break-all'>abcdefghijklmnopqrstuvwxyz</div>",
            800.0,
        );
        let text = select_all(&tree).text;
        assert!(text.contains("BONJOUR L'ÉTÉ"), "{text}");
        // Chaque mot prend une capitale, même coupé par un élément ; une
        // apostrophe ne commence pas un mot.
        assert!(text.contains("Le Petit O'neil"), "{text}");
        assert!(text.contains("reste") && text.contains("cris"), "{text}");
        // Sept caractères espacés de cinq pixels ; un blanc entre deux mots.
        let width = |id: &str| rect(&doc, &tree, id).w;
        assert!(
            (width("b") - width("a") - 35.0).abs() < 0.5,
            "{}",
            width("b")
        );
        assert!(
            (width("c") - width("a") - 20.0).abs() < 0.5,
            "{}",
            width("c")
        );
        // Un mot trop long déborde sur une ligne, ou se coupe si on le permet.
        let height = |id: &str| rect(&doc, &tree, id).h;
        assert!(height("e") > height("d") * 2.0);
        assert!(height("f") > height("d") * 2.0);
    }

    #[test]
    fn scroll_containers_measure_and_offset_their_content() {
        let (doc, tree) = layout(
            "<style>body{margin:0}</style>\
             <div id=s style='width:100px;height:50px;overflow:auto;border:5px solid black'>\
             <div id=a style='height:40px'></div><div id=b style='width:300px;height:40px'></div>\
             </div><div id=after style='height:20px'></div>",
            400.0,
        );
        let root = tree.root.as_ref().expect("racine");
        let scroller = find(&doc, root, "s").expect("fragment");
        assert_eq!(scrollable_extent(scroller), (300.0, 80.0));
        assert_eq!(padding_box(scroller).h, 50.0);
        let id_at = |x: f32, y: f32, top: f32| {
            let node = scroller.node;
            hit_test_scrolled(&doc, &tree, x, y, &|n| {
                if n.is_some() && n == node {
                    (0.0, top)
                } else {
                    (0.0, 0.0)
                }
            })
            .and_then(|n| doc.element(n))
            .and_then(|e| e.id().map(str::to_owned))
        };
        assert_eq!(id_at(20.0, 20.0, 0.0).as_deref(), Some("a"));
        assert_eq!(
            id_at(20.0, 20.0, 30.0).as_deref(),
            Some("b"),
            "le contenu a défilé"
        );
        // Le contenu qui dépasse est découpé : on atteint ce qui est dessous.
        assert_eq!(id_at(20.0, 70.0, 0.0).as_deref(), Some("after"));
    }

    #[test]
    fn hit_testing_finds_deepest_node() {
        let (doc, tree) = layout(
            "<style>body{margin:0} p{margin:0; font-size:20px; line-height:30px}</style>\
             <p><a id=lien href=x>lien cliquable</a></p>",
            500.0,
        );
        let hit = hit_test(&doc, &tree, 10.0, 15.0).expect("nœud touché");
        let link = doc
            .ancestors(hit)
            .chain([hit])
            .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some("lien")));
        assert!(link.is_some(), "le clic doit tomber dans le lien");
        assert!(hit_test(&doc, &tree, 10.0, 500.0).is_none());
    }

    #[test]
    fn nested_shrink_to_fit_items_are_reused_across_passes() {
        // A shrink-to-fit box lays its content out twice, one pass deeper
        // the second time: what the first pass computed for the items
        // inside is reused, and the boxes still fit their content.
        for depth in [6, 12] {
            let html = format!(
                "<style>body{{margin:0}} div{{display:inline-flex}} \
                 #f{{display:block; width:50px; height:20px}}</style>{}<div id=f></div>{}",
                "<div><div>".repeat(depth),
                "</div></div>".repeat(depth),
            );
            let (doc, tree) = layout(&html, 800.0);
            let leaf = rect(&doc, &tree, "f");
            assert_eq!((leaf.w, leaf.h), (50.0, 20.0), "{depth}");
            let outer = rect(&doc, &tree, "div");
            assert_eq!((outer.x, outer.w), (0.0, 50.0), "{depth}");
        }
    }

    #[test]
    fn shaped_paragraphs_are_reused_from_one_layout_to_the_next() {
        // The same text context lays the page out again and again, as a
        // page that reads its geometry between two changes: each result
        // is the one a fresh context gives.
        let page = |second: &str, width: f32| {
            let html = format!(
                "<body style='margin:0;font-size:16px'><p>A first paragraph that is long \
                 enough to be <b style='padding:0 4px'>broken</b> into several lines.</p>\
                 <p>{second} <span style='display:inline-block;width:30px;height:10px'>\
                 </span> end</p></body>"
            );
            let doc = rutilium_html::parse_document(&html);
            let viewport = Viewport {
                width,
                height: 600.0,
            };
            let sheets = brookite::collect_style_elements(&doc);
            let styles = brookite::compute_styles(&doc, &sheets, viewport);
            (doc, styles, viewport)
        };
        let mut kept = TextContext::new();
        let mut sizes = Vec::new();
        for (second, width) in [
            ("Second", 300.0),
            ("Second", 300.0),
            ("Second", 120.0),
            ("Changed text", 120.0),
            ("Second", 300.0),
        ] {
            let (doc, styles, viewport) = page(second, width);
            let again = layout_document(&doc, &styles, &mut kept, viewport, &|_| None);
            let fresh =
                layout_document(&doc, &styles, &mut TextContext::new(), viewport, &|_| None);
            assert_eq!(
                format!("{again:?}"),
                format!("{fresh:?}"),
                "{second} {width}"
            );
            sizes.push(kept.shaped.len());
        }
        // Nothing accumulates: a paragraph that is no longer laid out is
        // dropped after one more pass.
        assert_eq!(sizes[0], sizes[1]);
        assert_eq!(sizes[4], sizes[0] + 1, "{sizes:?}");
        let (doc, styles, viewport) = page("Second", 300.0);
        layout_document(&doc, &styles, &mut kept, viewport, &|_| None);
        assert_eq!(kept.shaped.len(), sizes[0]);
    }

    #[test]
    fn a_fixed_box_inside_an_absolute_box_is_laid_out() {
        for outer in ["absolute", "fixed"] {
            let html = format!(
                "<body style='margin:0'><div style='position:{outer};left:10px;top:130px;\
                 width:100px;height:30px;overflow:hidden'>menu<div id=f style='position:fixed;\
                 left:10px;top:170px;width:50px;height:20px'>x</div></div></body>"
            );
            let (doc, tree) = layout(&html, 400.0);
            let r = rect(&doc, &tree, "f");
            assert_eq!((r.x, r.y, r.w, r.h), (10.0, 170.0, 50.0, 20.0), "{outer}");
        }
    }

    #[test]
    fn a_fixed_box_is_hit_outside_its_clipping_ancestors() {
        // Le corps, sans hauteur, découpe son contenu : la boîte fixe qui
        // couvre la fenêtre reste atteignable (une fenêtre modale, par exemple).
        let (doc, tree) = layout(
            "<style>html, body { overflow: hidden; margin: 0 }
               #voile { position: fixed; top: 0; right: 0; bottom: 0; left: 0; overflow: scroll }
             </style>
             <div id=voile><div id=dedans style='height: 2000px'></div></div>",
            500.0,
        );
        let hit = hit_test(&doc, &tree, 250.0, 300.0).expect("boîte fixe touchée");
        assert_eq!(
            doc.element(hit).and_then(|e| e.id()),
            Some("dedans"),
            "le point tombe dans le contenu de la boîte fixe"
        );
    }

    #[test]
    fn a_filter_on_the_root_leaves_fixed_boxes_in_the_window() {
        let page = |root: &str| {
            layout(
                &format!(
                    "<style>html{{{root}}} body{{margin:0;height:3000px}}
                     div{{position:fixed;top:100px;width:50px;height:40px}}</style>
                     <div id=a></div>
                     <p style='position:relative;z-index:1'><i>
                     <div id=b style='left:100px'></div></i></p>"
                ),
                500.0,
            )
        };
        // The window has scrolled by 60 pixels.
        let at = |(doc, tree): &(Document, LayoutTree), x: f32, y: f32| {
            let scroll = |zone: Option<NodeId>| (0.0, if zone.is_none() { 60.0 } else { 0.0 });
            hit_test_scrolled(doc, tree, x, y, &scroll)
                .and_then(|hit| doc.element(hit)?.id().map(str::to_owned))
        };
        let filtered = page("filter:grayscale(1)");
        assert_eq!(at(&filtered, 10.0, 190.0).as_deref(), Some("a"));
        assert_eq!(at(&filtered, 110.0, 190.0).as_deref(), Some("b"));
        assert_eq!(at(&filtered, 10.0, 110.0), None);
        // A transform holds them: they scroll with the page.
        let moved = page("transform:translateX(0)");
        assert_eq!(at(&moved, 10.0, 110.0).as_deref(), Some("a"));
        assert_eq!(at(&moved, 10.0, 190.0), None);
    }

    #[test]
    fn deep_nesting_is_bounded() {
        // Sur une pile de la taille de celle du fil principal des binaires
        // (voir `MAX_DEPTH`) : celle d'un fil de test, 2 Mio, est trop juste
        // pour la profondeur maximale.
        let worker = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let html = format!("{}x", "<div>".repeat(5000));
                let (_, tree) = layout(&html, 300.0);
                tree.root.is_some()
            })
            .expect("fil de test");
        assert!(worker.join().expect("mise en page sans débordement"));
    }

    #[test]
    fn center_and_align_place_the_blocks_they_hold() {
        let (doc, tree) = layout(
            "<!doctype html><style>body{margin:0} .b{width:100px; height:10px}</style>
             <center><div class=b id=middle></div>\
               <div class=b style='margin-right:20px' id=margin></div>\
               <div class=b style='margin-left:auto' id=auto></div>\
               <div style='display:flex'><div class=b id=item></div></div></center>
             <div align=right><div class=b id=right></div></div>
             <div style='text-align:center'><div class=b id=css></div></div>",
            400.0,
        );
        let x = |id: &str| rect(&doc, &tree, id).x;
        assert_eq!(x("middle"), 150.0);
        assert_eq!(x("margin"), 140.0);
        // An automatic margin takes the room first.
        assert_eq!(x("auto"), 300.0);
        assert_eq!(x("item"), 0.0);
        assert_eq!(x("right"), 300.0);
        assert_eq!(x("css"), 0.0);
    }
}
