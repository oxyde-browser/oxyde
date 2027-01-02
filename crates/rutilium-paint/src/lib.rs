//! Peinture de Rutilium.
//!
//! Transforme l'arbre de fragments en une [`DisplayList`] : une suite plate de
//! primitives indépendante du moteur de rastérisation, comme les
//! `PaintOp` de Blink/cc. L'interface du navigateur produit la même liste, ce
//! qui donne un seul chemin de rendu vers le GPU.
//!
//! LIMITES CONNUES : bordures pointillées ou tiretées peintes pleines, pas
//! d'ombres ni de dégradés ; l'ordre d'empilement (`z-index`) est établi
//! entre les enfants directs d'une boîte ; une boîte à `overflow` autre que
//! `visible` découpe son contenu ; le décalage d'une zone défilante n'est
//! pas dans la liste, il est appliqué à la composition.

mod background;
mod corners;
mod filter;
pub mod wire;

pub use background::GradientFill;
pub use corners::{Radii, outline, ring};

pub use kurbo::BezPath;
pub use rutilium_layout::{Rect, Sticky};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brookite::{Color, Float, Overflow, Overscroll, Side, Viewport, Visibility};
use rutilium_dom::NodeId;
use rutilium_layout::{
    Adopted, BoxFragment, Cuts, Fragment, Holder, Layer, LayoutTree, Order, Shifts, TextFragment,
    content_box, layers, makes_context, stacks,
};
use rutilium_text::TextLayout;
use rutilium_text::parley::{FontData, PositionedLayoutItem};

/// Glyphe positionné (origine sur la ligne de base).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPos {
    /// Identifiant du glyphe dans la police.
    pub id: u32,
    /// Abscisse.
    pub x: f32,
    /// Ordonnée de la ligne de base.
    pub y: f32,
}

/// Suite de glyphes d'une même police et d'une même couleur.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    /// Données de la police.
    pub font: FontData,
    /// Taille en pixels.
    pub size: f32,
    /// Couleur.
    pub color: Color,
    /// Glyphes positionnés.
    pub glyphs: Vec<GlyphPos>,
    /// Inclinaison synthétique (italique simulé), en degrés.
    pub skew: Option<f32>,
    /// Coordonnées normalisées de police variable.
    pub coords: Vec<i16>,
}

/// Primitive de la liste d'affichage.
#[derive(Clone, Debug)]
pub enum DisplayItem {
    /// Rectangle plein, coins éventuellement arrondis.
    Rect {
        /// Zone.
        rect: Rect,
        /// Couleur de remplissage.
        color: Color,
        /// Rayon des coins.
        radius: Radii,
    },
    /// Contour de rectangle, tracé à l'intérieur de `rect`.
    StrokeRect {
        /// Zone extérieure.
        rect: Rect,
        /// Couleur du trait.
        color: Color,
        /// Épaisseur du trait.
        width: f32,
        /// Rayon des coins extérieurs.
        radius: Radii,
    },
    /// Texte.
    Glyphs(GlyphRun),
    /// Chemin vectoriel (icônes de l'interface), dans un repère décalé de (`x`, `y`).
    Path {
        /// Tracé.
        path: BezPath,
        /// Décalage.
        x: f32,
        /// Décalage.
        y: f32,
        /// Couleur.
        color: Color,
        /// `Some(épaisseur)` pour un trait, `None` pour un remplissage.
        stroke: Option<f32>,
    },
    /// Début d'une zone de découpe.
    PushClip {
        /// Zone.
        rect: Rect,
        /// Rayon des coins.
        radius: Radii,
    },
    /// Début d'un calque translucide : tout ce qui suit, jusqu'au
    /// [`DisplayItem::PopClip`] correspondant, est composé avec `alpha`.
    PushOpacity {
        /// Zone couverte par le calque.
        rect: Rect,
        /// Opacité, de 0 à 1.
        alpha: f32,
    },
    /// Fin de la zone de découpe ou du calque le plus récent.
    PopClip,
    /// Ouvre un calque de masque : ce qui est dessiné jusqu'au
    /// [`DisplayItem::PopClip`] correspondant ne se voit pas, mais son
    /// opacité en chaque point est appliquée au calque qui l'entoure.
    PushMask {
        /// Zone couverte par le masque.
        rect: Rect,
    },
    /// Début d'un groupe transformé : tout ce qui suit, jusqu'au
    /// [`DisplayItem::PopTransform`] correspondant, subit la transformation
    /// affine `matrix`, notée comme `matrix(a, b, c, d, e, f)` en CSS.
    PushTransform {
        /// Coefficients de la transformation, en coordonnées de page.
        matrix: [f32; 6],
    },
    /// Fin du groupe transformé, défilant ou fixe le plus récent.
    PopTransform,
    /// Début du contenu d'une zone défilante : tout ce qui suit, jusqu'au
    /// [`DisplayItem::PopTransform`] correspondant, est décalé du défilement
    /// de la zone `id`, connu à la composition seulement.
    PushScroll {
        /// Identifiant de la zone (voir [`Scroller::id`]).
        id: u32,
    },
    /// Début d'une boîte collante (`position: sticky`) : tout ce qui suit,
    /// jusqu'au [`DisplayItem::PopTransform`] correspondant, est décalé de
    /// [`Sticky::offset`], connu à la composition seulement.
    PushSticky(Sticky),
    /// Début d'un groupe fixe (`position: fixed`) : son contenu ne suit pas
    /// le défilement de la fenêtre.
    PushFixed,
    /// Place of a frame whose document another process draws: the
    /// embedder puts the picture of that document here ([`fill_frames`]).
    /// Nothing is drawn while it has none.
    Frame {
        /// The frame, as the page names it to its embedder.
        id: u32,
        /// Box of the frame's content, in the coordinates of the item.
        rect: Rect,
    },
    /// Barre de défilement de la zone `id`, dessinée à la composition.
    Scrollbar {
        /// Identifiant de la zone.
        id: u32,
        /// Glissière.
        track: Rect,
        /// Vrai pour la barre verticale.
        vertical: bool,
        /// Longueur visible du contenu.
        visible: f32,
        /// Longueur totale du contenu.
        total: f32,
    },
    /// Rectangle rempli d'un dégradé, coins éventuellement arrondis.
    Gradient {
        /// Zone.
        rect: Rect,
        /// Rayon des coins.
        radius: Radii,
        /// Dégradé, en coordonnées de page.
        fill: GradientFill,
    },
    /// Rectangle rempli d'une image répétée dans les deux sens.
    Pattern {
        /// Zone remplie.
        rect: Rect,
        /// Rayon des coins.
        radius: Radii,
        /// Image.
        image: Image,
        /// Coin supérieur gauche d'une tuile.
        origin: (f32, f32),
        /// Taille d'une tuile.
        size: (f32, f32),
    },
    /// Ombre portée d'une boîte : un rectangle flou, dessiné hors de
    /// la boîte seulement.
    Shadow {
        /// Rectangle de l'ombre avant le flou (décalé et étalé).
        rect: Rect,
        /// Rayon de ses coins.
        radius: Radii,
        /// Rayon de flou (`box-shadow`), le double de l'écart type.
        blur: f32,
        /// Couleur.
        color: Color,
        /// Boîte de bordure de l'élément : l'ombre n'y est pas dessinée.
        hole: Rect,
        /// Rayon des coins de cette boîte.
        hole_radius: Radii,
    },
    /// Inner shadow of a box (`box-shadow: inset`): its padding box is
    /// painted around a blurred rectangle that stays clear.
    InsetShadow {
        /// Padding box of the element: nothing is drawn outside it.
        rect: Rect,
        /// Radii of its corners.
        radius: Radii,
        /// Blur radius, twice the standard deviation.
        blur: f32,
        /// Colour.
        color: Color,
        /// Area left clear, before the blur.
        hole: Rect,
        /// Radii of its corners.
        hole_radius: Radii,
    },
    /// Image matricielle étirée dans `rect`.
    Image {
        /// Zone de destination.
        rect: Rect,
        /// Pixels.
        image: Image,
    },
}

/// Image décodée, prête pour le rendu.
///
/// INVARIANT : `data` contient exactement `width × height × 4` octets RGBA
/// (alpha non prémultiplié) ; garanti par [`Image::from_rgba`], seul constructeur.
#[derive(Clone, Debug)]
pub struct Image(peniko::ImageData, f32);

impl Image {
    /// Construit une image à partir de pixels RGBA8. `None` si la taille est
    /// nulle ou si `rgba` n'a pas la longueur attendue.
    #[must_use]
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if expected == 0 || rgba.len() != expected {
            return None;
        }
        Some(Self(
            peniko::ImageData {
                data: peniko::Blob::new(std::sync::Arc::new(rgba)),
                format: peniko::ImageFormat::Rgba8,
                alpha_type: peniko::ImageAlphaType::Alpha,
                width,
                height,
            },
            1.0,
        ))
    }

    /// The same image, `density` of whose pixels make one CSS pixel.
    #[must_use]
    pub fn with_density(self, density: f32) -> Self {
        Self(self.0, density)
    }

    /// The same image, drawn for its box: `object-fit` and `object-position`
    /// do not apply to it.
    #[must_use]
    pub fn for_its_box(self) -> Self {
        self.with_density(0.0)
    }

    /// Width and height in CSS pixels; `None` if it was drawn for its box.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "sides of at most 16,384 pixels")]
    pub fn natural_size(&self) -> Option<(f32, f32)> {
        (self.1 > 0.0).then(|| (self.0.width as f32 / self.1, self.0.height as f32 / self.1))
    }

    /// Largeur en pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// Hauteur en pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// Données au format attendu par le moteur de rendu.
    #[must_use]
    pub fn data(&self) -> &peniko::ImageData {
        &self.0
    }
}

/// Images de fond chargées, par adresse telle que le style calculé la
/// donne (`background-image: url(…)`).
pub type BackgroundImages = std::collections::HashMap<std::sync::Arc<str>, Image>;

/// Image associée à un élément remplacé (`<img>`), si elle est chargée.
pub type ImageSource<'a> = &'a dyn Fn(NodeId) -> Option<Image>;

/// Liste d'affichage du document que contient un cadre (`<iframe>`), dans
/// le repère de ce document ; `None` pour un élément qui n'est pas un
/// cadre chargé.
pub type FrameSource<'a> = &'a dyn Fn(NodeId) -> Option<&'a DisplayList>;

/// Identifiant du défilement de la fenêtre.
pub const ROOT_SCROLLER: u32 = u32::MAX;

/// Zone défilante relevée à la peinture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroller {
    /// Index du nœud qui porte la zone.
    pub id: u32,
    /// Rang, dans [`DisplayList::scrollers`], de la zone défilante qui la
    /// contient ; `None` si c'est la fenêtre.
    pub parent: Option<usize>,
    /// Partie visible : la boîte de marge intérieure, en coordonnées de la
    /// page (sans le défilement des zones qui la contiennent).
    pub port: Rect,
    /// Largeur et hauteur du contenu.
    pub content: (f32, f32),
    /// Axes que l'utilisateur peut faire défiler (`overflow: scroll` ou
    /// `auto`) ; `overflow: hidden` ne défile que par script.
    pub wheel: (bool, bool),
    /// Axes sur lesquels un défilement arrivé en bout de course se
    /// propage à la zone englobante (`overscroll-behavior: auto`).
    pub chain: (bool, bool),
}

/// Liste d'affichage : primitives dans l'ordre de peinture.
#[derive(Clone, Debug, Default)]
pub struct DisplayList {
    /// Primitives.
    pub items: Vec<DisplayItem>,
    /// Zones défilantes, chacune après celle qui la contient. The window comes
    /// last, as [`ROOT_SCROLLER`], if the page holds its scrolling.
    pub scrollers: Vec<Scroller>,
    /// Width and height of the painted document.
    pub extent: (f32, f32),
    /// Zones défilantes ouvertes pendant la peinture.
    open_scrollers: Vec<usize>,
    /// What holds the sticky boxes of the boxes open during the painting.
    holders: Vec<Holder>,
    /// Taille de la fenêtre pendant la peinture.
    viewport: (f32, f32),
    /// Nombre de boîtes en cours de peinture.
    depth: usize,
    /// Rang des nœuds dans l'ordre du document pendant la peinture (voir
    /// `LayoutTree::order`).
    order: Arc<Order>,
    /// Images de fond disponibles pendant la peinture.
    backgrounds: BackgroundImages,
    /// Zones whose scrollbars wait for a box painted out of the flow.
    late_scrollbars: HashSet<u32>,
    /// What filters may still add during the painting.
    filter_budget: filter::Budget,
}

impl DisplayList {
    /// What holds the box about to be painted, if it is sticky.
    fn holder(&self) -> Holder {
        self.holders
            .last()
            .copied()
            .unwrap_or_else(|| Holder::window(self.viewport))
    }

    /// True if there is something to read or look at: a text, an image or
    /// a drawing, and not only coloured boxes.
    #[must_use]
    pub fn has_content(&self) -> bool {
        self.items.iter().any(|item| {
            matches!(
                item,
                DisplayItem::Glyphs(_)
                    | DisplayItem::Image { .. }
                    | DisplayItem::Path { .. }
                    | DisplayItem::Pattern { .. }
            )
        })
    }

    /// Ajoute un rectangle plein (ignoré s'il est transparent ou vide).
    pub fn rect(&mut self, rect: Rect, color: Color, radius: impl Into<Radii>) {
        if color.a > 0 && rect.w > 0.0 && rect.h > 0.0 {
            self.items.push(DisplayItem::Rect {
                rect,
                color,
                radius: radius.into(),
            });
        }
    }

    /// Ajoute les glyphes et décorations de `layout`, dont l'origine est (`x`, `y`).
    pub fn text(&mut self, layout: &TextLayout, x: f32, y: f32) {
        self.cut_text(layout, (x, y), &Cuts::default(), &Shifts::default());
    }

    /// The same, without what `cuts` leaves out, and with its ellipses; the
    /// text of the elements of `shifts` moves with them.
    fn cut_text(&mut self, layout: &TextLayout, origin: (f32, f32), cuts: &Cuts, shifts: &Shifts) {
        let shown = cuts.shown.unwrap_or(usize::MAX);
        for (rank, line) in layout.lines().enumerate().take(shown) {
            let cut = cuts.lines.iter().find(|cut| cut.line == rank);
            let end = cut.map_or(f32::INFINITY, |cut| cut.x);
            let metrics = *line.metrics();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                if run.offset() >= end {
                    continue;
                }
                let advance = run.advance().min(end - run.offset());
                let style = run.style();
                let (dx, dy) = shifts.of(style.brush.node);
                let (x, y) = (origin.0 + dx, origin.1 + dy);
                let [r, g, b, a] = style.brush.color;
                let color = Color { r, g, b, a };
                let [br, bg, bb, ba] = style.brush.background;
                self.rect(
                    Rect {
                        x: x + run.offset(),
                        y: y + metrics.block_min_coord,
                        w: advance,
                        h: metrics.block_max_coord - metrics.block_min_coord,
                    },
                    Color {
                        r: br,
                        g: bg,
                        b: bb,
                        a: ba,
                    },
                    0.0,
                );
                let inner = run.run();
                let font_metrics = *inner.font_metrics();
                let glyphs: Vec<GlyphPos> = run
                    .positioned_glyphs()
                    // A mark without an advance goes with its letter.
                    .take_while(|gl| gl.x < end - 0.02 || (gl.advance <= 0.0 && gl.x < end + 0.02))
                    .map(|gl| GlyphPos {
                        id: gl.id,
                        x: x + gl.x,
                        y: y + gl.y,
                    })
                    .collect();
                if !glyphs.is_empty() && color.a > 0 {
                    self.items.push(DisplayItem::Glyphs(GlyphRun {
                        font: inner.font().clone(),
                        size: inner.font_size(),
                        color,
                        glyphs,
                        skew: inner.synthesis().skew(),
                        coords: inner
                            .normalized_coords()
                            .iter()
                            .map(|c| c.to_bits())
                            .collect(),
                    }));
                }
                let mut decoration = |offset: f32, size: f32| {
                    self.rect(
                        Rect {
                            x: x + run.offset(),
                            y: y + run.baseline() - offset,
                            w: advance,
                            h: size.max(1.0),
                        },
                        color,
                        0.0,
                    );
                };
                if let Some(d) = &style.underline {
                    decoration(
                        d.offset.unwrap_or(font_metrics.underline_offset),
                        d.size.unwrap_or(font_metrics.underline_size),
                    );
                }
                if let Some(d) = &style.strikethrough {
                    decoration(
                        d.offset.unwrap_or(font_metrics.strikethrough_offset),
                        d.size.unwrap_or(font_metrics.strikethrough_size),
                    );
                }
            }
            if let Some(cut) = cut {
                self.text(&cut.ellipsis, origin.0 + cut.x, origin.1 + cut.y);
            }
        }
    }
}

/// Couleur de fond du canevas : celle de l'élément racine, ou à défaut celle
/// de `<body>` (propagation prévue par CSS Backgrounds §2.11.2), sinon blanc.
#[must_use]
pub fn canvas_color(tree: &LayoutTree) -> Color {
    canvas_background(tree).unwrap_or(Color::WHITE)
}

/// Fond que le document donne au canevas, s'il en donne un.
fn canvas_background(tree: &LayoutTree) -> Option<Color> {
    let Some(Fragment::Box(root)) = &tree.root else {
        return None;
    };
    if root.style.background_color.a > 0 {
        return Some(root.style.background_color);
    }
    // The body is a child of the root, in the flow or not; the other
    // absolute and fixed boxes that layout stores under the root do not
    // colour the canvas.
    let node = tree.body?;
    let body = root.children.iter().find_map(|c| match c {
        Fragment::Box(b) if b.node == Some(node) => Some(b),
        _ => None,
    })?;
    (body.style.background_color.a > 0).then_some(body.style.background_color)
}

/// Peint la page. Les coordonnées de la liste sont celles de la page (le
/// défilement est appliqué au rendu).
#[must_use]
pub fn paint(
    tree: &LayoutTree,
    viewport: Viewport,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) -> DisplayList {
    paint_with(tree, viewport, images, frames, &BackgroundImages::new())
}

/// Comme [`paint`], avec les images de fond déjà chargées.
#[must_use]
pub fn paint_with(
    tree: &LayoutTree,
    viewport: Viewport,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
    backgrounds: &BackgroundImages,
) -> DisplayList {
    paint_canvas(
        tree,
        viewport,
        Some(canvas_color(tree)),
        images,
        frames,
        backgrounds,
    )
}

/// Peint le document d'un cadre (`<iframe>`) : comme [`paint`], mais le
/// canevas reste transparent si le document ne lui donne pas de fond, et
/// laisse voir la page qui contient le cadre. Les cadres imbriqués :
/// [`paint_frame_embedding`].
#[must_use]
pub fn paint_frame(tree: &LayoutTree, viewport: Viewport, images: ImageSource<'_>) -> DisplayList {
    paint_frame_with(tree, viewport, images, &BackgroundImages::new())
}

/// As [`paint_frame`], with the background images of the frame's
/// document that are loaded.
#[must_use]
pub fn paint_frame_with(
    tree: &LayoutTree,
    viewport: Viewport,
    images: ImageSource<'_>,
    backgrounds: &BackgroundImages,
) -> DisplayList {
    paint_frame_embedding(tree, viewport, images, &|_| None, backgrounds)
}

/// As [`paint_frame_with`], for a document that holds frames itself:
/// `frames` gives the picture of the document of each of its `<iframe>`
/// elements.
#[must_use]
pub fn paint_frame_embedding(
    tree: &LayoutTree,
    viewport: Viewport,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
    backgrounds: &BackgroundImages,
) -> DisplayList {
    paint_canvas(
        tree,
        viewport,
        canvas_background(tree),
        images,
        frames,
        backgrounds,
    )
}

fn paint_canvas(
    tree: &LayoutTree,
    viewport: Viewport,
    background: Option<Color>,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
    backgrounds: &BackgroundImages,
) -> DisplayList {
    let mut list = DisplayList {
        viewport: (viewport.width, viewport.height),
        order: Arc::new(tree.order.clone()),
        backgrounds: backgrounds.clone(),
        ..DisplayList::default()
    };
    if let Some(color) = background {
        list.rect(
            Rect {
                x: 0.0,
                y: 0.0,
                w: tree.width.max(viewport.width),
                h: tree.height.max(viewport.height),
            },
            color,
            0.0,
        );
    }
    if let Some(root) = &tree.root {
        paint_fragment(&mut list, root, images, frames);
    }
    list.order = Arc::default();
    list.backgrounds = BackgroundImages::new();
    list.extent = (tree.width, tree.height);
    let held = |overflow: Overflow| matches!(overflow, Overflow::Hidden | Overflow::Clip);
    let wheel = (!held(tree.overflow.0), !held(tree.overflow.1));
    if wheel != (true, true) {
        // After the others, whose ranks do not change.
        list.scrollers.push(Scroller {
            id: ROOT_SCROLLER,
            parent: None,
            port: Rect {
                x: 0.0,
                y: 0.0,
                w: viewport.width,
                h: viewport.height,
            },
            content: list.extent,
            wheel,
            chain: (true, true),
        });
    }
    list
}

/// Boîtes de contenu des éléments de `tree` que `wanted` retient, dans
/// l'ordre de peinture : la taille à laquelle mettre en page le document
/// d'un cadre avant de peindre la page qui le contient.
#[must_use]
pub fn content_boxes(tree: &LayoutTree, wanted: &dyn Fn(NodeId) -> bool) -> Vec<(NodeId, Rect)> {
    let mut found = Vec::new();
    let mut pending: Vec<&Fragment> = tree.root.iter().collect();
    while let Some(fragment) = pending.pop() {
        match fragment {
            Fragment::Box(b) => {
                if let Some(node) = b.node.filter(|node| wanted(*node)) {
                    found.push((node, content_box(b)));
                }
                pending.extend(b.children.iter().rev());
            }
            Fragment::Text(t) => pending.extend(t.boxes.iter().rev()),
        }
    }
    found
}

/// Insère dans `list` la liste d'affichage `frame` d'un cadre, décalée et
/// découpée à sa boîte de contenu `rect`. A document larger than the box
/// scrolls in it: the frame is a scroll zone named after its element,
/// `id`.
///
/// LIMITE : les zones défilantes du document du cadre et ses éléments fixes
/// sont dessinés à leur position de départ.
fn embed_frame(list: &mut DisplayList, frame: &DisplayList, rect: Rect, id: u32) {
    const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    if rect.w <= 0.0 || rect.h <= 0.0 || frame.items.is_empty() {
        return;
    }
    let content = (frame.extent.0.max(rect.w), frame.extent.1.max(rect.h));
    let wheel = (content.0 > rect.w + 0.5, content.1 > rect.h + 0.5);
    let scrolls = wheel.0 || wheel.1;
    // Its own document may hold its scrolling: see `DisplayList::scrollers`.
    let window = frame.scrollers.last().filter(|s| s.id == ROOT_SCROLLER);
    let by_user = window.map_or((true, true), |window| window.wheel);
    let wheel = (wheel.0 && by_user.0, wheel.1 && by_user.1);
    list.items.push(DisplayItem::PushClip {
        rect,
        radius: Radii::default(),
    });
    if scrolls {
        list.scrollers.push(Scroller {
            id,
            parent: list.open_scrollers.last().copied(),
            port: rect,
            content,
            wheel,
            chain: (true, true),
        });
        list.items.push(DisplayItem::PushScroll { id });
    }
    list.items.push(DisplayItem::PushTransform {
        matrix: [1.0, 0.0, 0.0, 1.0, rect.x, rect.y],
    });
    for item in &frame.items {
        match item {
            // Leur fin est un `PopTransform`, qui reste en place.
            DisplayItem::PushScroll { .. } => {
                list.items
                    .push(DisplayItem::PushTransform { matrix: IDENTITY });
            }
            // A fixed box sticks to the corner of the frame, without end.
            DisplayItem::PushFixed => list.items.push(DisplayItem::PushSticky(Sticky {
                scroller: id,
                rect: Rect::default(),
                limits: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: f32::MAX,
                    h: f32::MAX,
                },
                port: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: rect.w,
                    h: rect.h,
                },
                top: Some(0.0),
                right: None,
                bottom: None,
                left: Some(0.0),
            })),
            // LIMIT: the zones that scroll inside the frame do not.
            DisplayItem::PushSticky(sticky) => list.items.push(DisplayItem::PushSticky(Sticky {
                scroller: if sticky.scroller == ROOT_SCROLLER {
                    id
                } else {
                    rutilium_layout::STILL
                },
                ..*sticky
            })),
            DisplayItem::Scrollbar { .. } => {}
            other => list.items.push(other.clone()),
        }
    }
    list.items.push(DisplayItem::PopTransform);
    if scrolls {
        list.items.push(DisplayItem::PopTransform);
        let thickness = 8.0_f32.min(rect.w).min(rect.h);
        if wheel.1 {
            list.items.push(DisplayItem::Scrollbar {
                id,
                track: Rect {
                    x: rect.x + rect.w - thickness,
                    y: rect.y,
                    w: thickness,
                    h: rect.h,
                },
                vertical: true,
                visible: rect.h,
                total: content.1,
            });
        }
        if wheel.0 {
            list.items.push(DisplayItem::Scrollbar {
                id,
                track: Rect {
                    x: rect.x,
                    y: rect.y + rect.h - thickness,
                    w: rect.w,
                    h: thickness,
                },
                vertical: false,
                visible: rect.w,
                total: content.0,
            });
        }
    }
    list.items.push(DisplayItem::PopClip);
}

/// The display list to give as the document of a frame that another
/// process draws: the place of the frame `id`, `width` by `height`.
#[must_use]
pub fn frame_placeholder(id: u32, width: f32, height: f32) -> DisplayList {
    DisplayList {
        items: vec![DisplayItem::Frame {
            id,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: width,
                h: height,
            },
        }],
        ..DisplayList::default()
    }
}

/// The frames that `list` leaves to other processes, with the width and
/// height of each: the first place of each frame, the only one that
/// [`fill_frames`] fills.
#[must_use]
pub fn frame_places(list: &DisplayList) -> Vec<(u32, f32, f32)> {
    let mut places: Vec<(u32, f32, f32)> = Vec::new();
    for item in &list.items {
        if let DisplayItem::Frame { id, rect } = item
            && !places.iter().any(|(placed, ..)| placed == id)
        {
            places.push((*id, rect.w, rect.h));
        }
    }
    places
}

/// `outer` then `inner`, as `matrix(a, b, c, d, e, f)`.
fn then(outer: [f32; 6], inner: [f32; 6]) -> [f32; 6] {
    let [a, b, c, d, e, f] = outer;
    let [g, h, i, j, k, l] = inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

/// Where the place of the frame `frame` of `list` is in the window: the
/// box around it, under the transforms and the scroll zones open around
/// it, whose positions `scroll` gives. `None` if the page has no place
/// for it. The clips are not looked at: the box may be out of sight.
#[must_use]
pub fn frame_box(
    list: &DisplayList,
    frame: u32,
    scroll: &dyn Fn(u32) -> (f32, f32),
) -> Option<Rect> {
    let moved = |x: f32, y: f32| [1.0, 0.0, 0.0, 1.0, x, y];
    let window = scroll(ROOT_SCROLLER);
    let mut matrix = moved(-window.0, -window.1);
    let mut outer: Vec<[f32; 6]> = Vec::new();
    for item in &list.items {
        match item {
            DisplayItem::PushTransform { matrix: inner } => {
                outer.push(matrix);
                matrix = then(matrix, *inner);
            }
            DisplayItem::PushScroll { id } => {
                let (sx, sy) = scroll(*id);
                outer.push(matrix);
                matrix = then(matrix, moved(-sx, -sy));
            }
            DisplayItem::PushSticky(sticky) => {
                let (sx, sy) = sticky.offset(scroll(sticky.scroller));
                outer.push(matrix);
                matrix = then(matrix, moved(sx, sy));
            }
            DisplayItem::PushFixed => {
                outer.push(matrix);
                matrix = then(matrix, moved(window.0, window.1));
            }
            DisplayItem::PopTransform => {
                if let Some(previous) = outer.pop() {
                    matrix = previous;
                }
            }
            DisplayItem::Frame { id, rect } if *id == frame => {
                let [a, b, c, d, e, f] = matrix;
                let corners = [
                    (rect.x, rect.y),
                    (rect.x + rect.w, rect.y),
                    (rect.x, rect.y + rect.h),
                    (rect.x + rect.w, rect.y + rect.h),
                ]
                .map(|(x, y)| (a * x + c * y + e, b * x + d * y + f));
                let low = |pick: fn(&(f32, f32)) -> f32| {
                    corners.iter().map(pick).fold(f32::INFINITY, f32::min)
                };
                let high = |pick: fn(&(f32, f32)) -> f32| {
                    corners.iter().map(pick).fold(f32::NEG_INFINITY, f32::max)
                };
                let (x, y) = (low(|p| p.0), low(|p| p.1));
                let (w, h) = (high(|p| p.0) - x, high(|p| p.1) - y);
                return [x, y, w, h]
                    .iter()
                    .all(|n| n.is_finite())
                    .then_some(Rect { x, y, w, h });
            }
            _ => {}
        }
    }
    None
}

/// The frame of `list` under the point (`x`, `y`) of the window, with
/// that point in the coordinates of the frame's own window. `scroll`
/// gives the scroll position of each zone of the page. The place of a
/// frame is under the clips, the transforms and the scroll zones open
/// around it; of two frames under the point, the one painted last wins.
///
/// A point where the page paints something after the frame is the
/// page's, not the frame's: a dialog, a menu or a field that the page
/// shows over a frame must keep the pointer, and with it the keyboard.
/// The box of what is painted counts, not its exact shape: in doubt the
/// point is the page's.
///
/// LIMIT: an element of the page that paints nothing at the point (a
/// transparent layer, a box shadow) does not hide the frame.
#[must_use]
pub fn frame_at(
    list: &DisplayList,
    x: f32,
    y: f32,
    scroll: &dyn Fn(u32) -> (f32, f32),
) -> Option<(u32, f32, f32)> {
    /// The point of the group that `matrix` sends to (`x`, `y`).
    fn local(matrix: [f32; 6], x: f32, y: f32) -> Option<(f32, f32)> {
        let [a, b, c, d, e, f] = matrix;
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let (px, py) = (x - e, y - f);
        let point = ((d * px - c * py) / det, (a * py - b * px) / det);
        (point.0.is_finite() && point.1.is_finite()).then_some(point)
    }
    let inside = |matrix: [f32; 6], rect: &Rect| {
        local(matrix, x, y).is_some_and(|(px, py)| {
            px >= rect.x && px < rect.x + rect.w && py >= rect.y && py < rect.y + rect.h
        })
    };
    let moved = |x: f32, y: f32| [1.0, 0.0, 0.0, 1.0, x, y];
    let window = scroll(ROOT_SCROLLER);
    let mut matrix = moved(-window.0, -window.1);
    let mut outer: Vec<[f32; 6]> = Vec::new();
    // One entry for each clip open: whether the point is in it and in
    // those around it.
    let mut clips: Vec<bool> = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    let mut found = None;
    for item in &list.items {
        match item {
            DisplayItem::PushTransform { matrix: inner } => {
                outer.push(matrix);
                matrix = then(matrix, *inner);
            }
            DisplayItem::PushScroll { id } => {
                let (sx, sy) = scroll(*id);
                outer.push(matrix);
                matrix = then(matrix, moved(-sx, -sy));
            }
            DisplayItem::PushSticky(sticky) => {
                let (sx, sy) = sticky.offset(scroll(sticky.scroller));
                outer.push(matrix);
                matrix = then(matrix, moved(sx, sy));
            }
            DisplayItem::PushFixed => {
                outer.push(matrix);
                matrix = then(matrix, moved(window.0, window.1));
            }
            DisplayItem::PopTransform => {
                if let Some(previous) = outer.pop() {
                    matrix = previous;
                }
            }
            DisplayItem::PushClip { rect, .. } => {
                let around = clips.last().copied().unwrap_or(true);
                clips.push(around && inside(matrix, rect));
            }
            // They hide nothing from the pointer.
            DisplayItem::PushOpacity { .. } | DisplayItem::PushMask { .. } => {
                clips.push(clips.last().copied().unwrap_or(true));
            }
            DisplayItem::PopClip => {
                clips.pop();
            }
            DisplayItem::Frame { id, rect } => {
                // Only the first place of a frame is filled.
                if seen.contains(id) {
                    continue;
                }
                seen.push(*id);
                if clips.last().copied().unwrap_or(true)
                    && inside(matrix, rect)
                    && let Some((px, py)) = local(matrix, x, y)
                {
                    found = Some((*id, px - rect.x, py - rect.y));
                }
            }
            // The compositor draws them over everything, for the page.
            DisplayItem::Scrollbar { track, .. } => {
                if found.is_some() && inside(matrix, track) {
                    found = None;
                }
            }
            // A shadow is drawn around a box, not at it, and an inner one
            // belongs to a box that counts by its background.
            DisplayItem::Shadow { .. } | DisplayItem::InsetShadow { .. } => {}
            painted => {
                if found.is_some()
                    && clips.last().copied().unwrap_or(true)
                    && painted_box(painted).is_some_and(|rect| inside(matrix, &rect))
                {
                    found = None;
                }
            }
        }
    }
    found
}

/// The box that `item` paints in, if it paints: wider than the shape
/// where the shape is not a rectangle.
fn painted_box(item: &DisplayItem) -> Option<Rect> {
    match item {
        DisplayItem::Rect { rect, color, .. } | DisplayItem::StrokeRect { rect, color, .. } => {
            (color.a > 0).then_some(*rect)
        }
        DisplayItem::Gradient { rect, .. }
        | DisplayItem::Pattern { rect, .. }
        | DisplayItem::Image { rect, .. } => Some(*rect),
        DisplayItem::Glyphs(run) => {
            let first = run.glyphs.first()?;
            let (mut left, mut right, mut top, mut bottom) = (first.x, first.x, first.y, first.y);
            for glyph in &run.glyphs {
                left = left.min(glyph.x);
                right = right.max(glyph.x);
                top = top.min(glyph.y);
                bottom = bottom.max(glyph.y);
            }
            // A glyph is drawn from its origin on the baseline: about one
            // size to the right and above, some of it below.
            Some(Rect {
                x: left - run.size * 0.25,
                y: top - run.size,
                w: right - left + run.size * 1.25,
                h: bottom - top + run.size * 1.5,
            })
        }
        DisplayItem::Path { path, x, y, .. } => {
            use kurbo::Shape as _;
            let bounds = path.bounding_box();
            #[expect(clippy::cast_possible_truncation, reason = "coordinates of a picture")]
            Some(Rect {
                x: bounds.x0 as f32 + x,
                y: bounds.y0 as f32 + y,
                w: bounds.width() as f32,
                h: bounds.height() as f32,
            })
        }
        _ => None,
    }
}

/// The picture of a frame that another process draws, for
/// [`fill_frames`].
#[derive(Clone, Debug)]
pub struct FramePicture<'a> {
    /// Colour behind the frame's document.
    pub background: Color,
    /// Display list of the frame's document.
    pub list: &'a DisplayList,
    /// Scroll position of the zones of that document that have moved, by
    /// identifier; [`ROOT_SCROLLER`] is the frame's window.
    pub scroll: Vec<(u32, (f32, f32))>,
}

/// A copy of `list` where the place of each frame holds the picture that
/// `pictures` gives for it: a background colour and the display list of
/// the frame's document, clipped to the place and drawn at the scroll
/// positions given with it. A place without a picture stays empty.
#[must_use]
pub fn fill_frames<'a>(
    list: &DisplayList,
    pictures: &dyn Fn(u32) -> Option<FramePicture<'a>>,
) -> DisplayList {
    let moved = |x: f32, y: f32| DisplayItem::PushTransform {
        matrix: [1.0, 0.0, 0.0, 1.0, x, y],
    };
    let mut filled = DisplayList {
        items: Vec::with_capacity(list.items.len()),
        scrollers: list.scrollers.clone(),
        extent: list.extent,
        ..DisplayList::default()
    };
    // A frame has one place: a page that names it again gets nothing
    // more, so that it cannot have the picture copied many times.
    let mut placed: Vec<u32> = Vec::new();
    for item in &list.items {
        let DisplayItem::Frame { id, rect } = item else {
            filled.items.push(item.clone());
            continue;
        };
        if placed.contains(id) {
            continue;
        }
        placed.push(*id);
        let Some(FramePicture {
            background,
            list: picture,
            scroll,
        }) = pictures(*id)
        else {
            continue;
        };
        // A position that is not a number moves nothing.
        let scroll = |zone: u32| {
            scroll
                .iter()
                .find(|(id, _)| *id == zone)
                .map_or((0.0, 0.0), |(_, (x, y))| {
                    (
                        if x.is_finite() { *x } else { 0.0 },
                        if y.is_finite() { *y } else { 0.0 },
                    )
                })
        };
        let window = scroll(ROOT_SCROLLER);
        filled.items.push(DisplayItem::PushClip {
            rect: *rect,
            radius: Radii::default(),
        });
        if background.a > 0 {
            filled.items.push(DisplayItem::Rect {
                rect: *rect,
                color: background,
                radius: Radii::default(),
            });
        }
        filled
            .items
            .push(moved(rect.x - window.0, rect.y - window.1));
        // The picture comes from another process, of another site: it is
        // not trusted to close what it opens, nor to close only that. A
        // closing item that does not match the last group the picture
        // itself opened is dropped, and what the picture leaves open is
        // closed here, so that nothing of it leaves the clip of its place
        // or closes a group of the page.
        let mut open: Vec<DisplayItem> = Vec::new();
        for inner in &picture.items {
            match inner {
                DisplayItem::PushClip { .. }
                | DisplayItem::PushOpacity { .. }
                | DisplayItem::PushMask { .. } => {
                    open.push(DisplayItem::PopClip);
                    filled.items.push(inner.clone());
                }
                DisplayItem::PushTransform { .. } => {
                    open.push(DisplayItem::PopTransform);
                    filled.items.push(inner.clone());
                }
                // Groups that follow a scroll position: the page's
                // compositor does not know the zones of the frame, so
                // the position is written in the picture.
                DisplayItem::PushScroll { id } => {
                    let (x, y) = scroll(*id);
                    open.push(DisplayItem::PopTransform);
                    filled.items.push(moved(-x, -y));
                }
                DisplayItem::PushFixed => {
                    open.push(DisplayItem::PopTransform);
                    filled.items.push(moved(window.0, window.1));
                }
                DisplayItem::PushSticky(sticky) => {
                    let (x, y) = sticky.offset(scroll(sticky.scroller));
                    open.push(DisplayItem::PopTransform);
                    filled.items.push(moved(x, y));
                }
                DisplayItem::PopClip => {
                    if matches!(open.last(), Some(DisplayItem::PopClip)) {
                        open.pop();
                        filled.items.push(DisplayItem::PopClip);
                    }
                }
                DisplayItem::PopTransform => {
                    if matches!(open.last(), Some(DisplayItem::PopTransform)) {
                        open.pop();
                        filled.items.push(DisplayItem::PopTransform);
                    }
                }
                // A frame within the frame is not drawn yet, and must not
                // be taken for a frame of the page.
                DisplayItem::Scrollbar { .. } | DisplayItem::Frame { .. } => {}
                other => filled.items.push(other.clone()),
            }
        }
        while let Some(end) = open.pop() {
            filled.items.push(end);
        }
        filled.items.push(DisplayItem::PopTransform);
        filled.items.push(DisplayItem::PopClip);
    }
    filled
}

fn paint_fragment(
    list: &mut DisplayList,
    fragment: &Fragment,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    match fragment {
        Fragment::Box(b) => paint_box(list, b, &[], images, frames),
        Fragment::Text(t) => paint_text(list, t, images, frames),
    }
}

/// Découpe et défilement que la boîte `b` impose à son contenu : la zone de
/// découpe, et l'identifiant de sa zone défilante.
fn content_wrappers(b: &BoxFragment) -> (Option<DisplayItem>, Option<u32>) {
    let style = &b.style;
    let clips = rutilium_layout::clips_content(style);
    if !clips {
        return (None, None);
    }
    let clip = DisplayItem::PushClip {
        rect: rutilium_layout::clip_rect(b).snapped(),
        radius: clip_radius(b),
    };
    // Zone défilante : `overflow: clip` découpe sans défiler.
    let scrollable = |overflow: Overflow| !matches!(overflow, Overflow::Visible | Overflow::Clip);
    let scroller = b
        .node
        .filter(|_| scrollable(style.overflow_x) || scrollable(style.overflow_y))
        .map(|node| u32::try_from(node.index()).unwrap_or(ROOT_SCROLLER - 1));
    (Some(clip), scroller)
}

/// Peint une boîte positionnée relevée par [`layers`], sous les découpes et
/// les défilements des boîtes qui la contiennent.
fn paint_layer(
    list: &mut DisplayList,
    layer: &Layer<'_>,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    if layer.opacity <= 0.0 {
        return;
    }
    for b in &layer.clips {
        open_content(list, b);
    }
    list.holders.push(layer.holder);
    let translucent = layer.opacity < 1.0;
    if translucent {
        push_opacity(list, layer.fragment, layer.opacity);
    }
    paint_box(list, layer.fragment, &layer.adopted, images, frames);
    if translucent {
        list.items.push(DisplayItem::PopClip);
    }
    list.holders.pop();
    for b in layer.clips.iter().rev() {
        close_content(list, b, false);
    }
}

/// What is painted at its place in the flow, in one order for the whole
/// content of a stacking context.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Backgrounds and borders of the blocks.
    Blocks,
    /// Floats, each as a whole.
    Floats,
    /// Text, images, and what stands among them: inline blocks, flex items.
    Foreground,
}

/// Zone that scrolls the content of `b`, if it has one: `overflow: clip`
/// cuts without scrolling.
fn scroller_of(b: &BoxFragment) -> Option<u32> {
    content_wrappers(b).1
}

/// Opens the clip and the scrolling that `b` puts on its content.
fn open_content(list: &mut DisplayList, b: &BoxFragment) {
    let (clip, scroller) = content_wrappers(b);
    list.items.extend(clip);
    let Some(id) = scroller else {
        return;
    };
    let style = &b.style;
    let known = list.scrollers.iter().position(|s| s.id == id);
    let index = known.unwrap_or_else(|| {
        let by_user = |overflow: Overflow| matches!(overflow, Overflow::Scroll | Overflow::Auto);
        list.scrollers.push(Scroller {
            id,
            parent: list.open_scrollers.last().copied(),
            port: rutilium_layout::padding_box(b),
            content: rutilium_layout::scrollable_extent(b),
            wheel: (by_user(style.overflow_x), by_user(style.overflow_y)),
            chain: (
                style.overscroll_x == Overscroll::Auto,
                style.overscroll_y == Overscroll::Auto,
            ),
        });
        list.scrollers.len() - 1
    });
    list.open_scrollers.push(index);
    list.items.push(DisplayItem::PushScroll { id });
}

/// Closes what [`open_content`] opened; `last` when the content is complete:
/// the scrollbars come over it.
fn close_content(list: &mut DisplayList, b: &BoxFragment, last: bool) {
    if let Some(id) = scroller_of(b) {
        list.items.push(DisplayItem::PopTransform);
        list.open_scrollers.pop();
        if last && !list.late_scrollbars.contains(&id) {
            paint_scrollbars(list, b, id);
        }
    }
    if rutilium_layout::clips_content(&b.style) {
        list.items.push(DisplayItem::PopClip);
    }
}

/// Barres de défilement de la zone `id`, par-dessus le contenu, là où il
/// déborde.
fn paint_scrollbars(list: &mut DisplayList, b: &BoxFragment, id: u32) {
    let port = rutilium_layout::padding_box(b);
    let content = rutilium_layout::scrollable_extent(b);
    let thickness = 8.0_f32.min(port.w).min(port.h);
    let by_user = |overflow: Overflow| matches!(overflow, Overflow::Scroll | Overflow::Auto);
    if by_user(b.style.overflow_y) && content.1 > port.h + 0.5 {
        list.items.push(DisplayItem::Scrollbar {
            id,
            track: Rect {
                x: port.x + port.w - thickness,
                y: port.y,
                w: thickness,
                h: port.h,
            },
            vertical: true,
            visible: port.h,
            total: content.1,
        });
    }
    if by_user(b.style.overflow_x) && content.0 > port.w + 0.5 {
        list.items.push(DisplayItem::Scrollbar {
            id,
            track: Rect {
                x: port.x,
                y: port.y + port.h - thickness,
                w: port.w,
                h: thickness,
            },
            vertical: false,
            visible: port.w,
            total: content.0,
        });
    }
}

/// Paints what `phase` takes of `children`, at their place in the flow.
fn paint_flow(
    list: &mut DisplayList,
    children: &[Fragment],
    phase: Phase,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    for child in children {
        match child {
            Fragment::Text(t) if phase == Phase::Foreground => {
                paint_text(list, t, images, frames);
            }
            Fragment::Text(_) => {}
            Fragment::Box(b) if stacks(&b.style) => {}
            // These order their own content, and count as a whole.
            Fragment::Box(b) if b.style.float != Float::None => {
                if phase == Phase::Floats {
                    paint_box(list, b, &[], images, frames);
                }
            }
            Fragment::Box(b) if b.style.is_item => {
                if phase == Phase::Foreground {
                    paint_box(list, b, &[], images, frames);
                }
            }
            Fragment::Box(b) => {
                if b.style.visibility == Visibility::Visible {
                    match phase {
                        Phase::Blocks => paint_decorations(list, b),
                        Phase::Floats => {}
                        Phase::Foreground => paint_replaced(list, b, images, frames),
                    }
                }
                let start = list.items.len();
                open_content(list, b);
                let open = list.items.len();
                let inner = list.holder().inside(b);
                list.holders.push(inner);
                paint_flow(list, &b.children, phase, images, frames);
                list.holders.pop();
                // Nothing inside, and no scrollbar: only what closes the rest.
                let empty = list.items.len() == open;
                close_content(list, b, phase == Phase::Foreground);
                if empty && list.items.len() - open == open - start {
                    list.items.truncate(start);
                }
            }
        }
    }
}

/// Ouvre un calque d'opacité `alpha` autour de `b`. Il la couvre largement :
/// son contenu peut en déborder.
fn push_opacity(list: &mut DisplayList, b: &BoxFragment, alpha: f32) {
    let margin = 100_000.0;
    list.items.push(DisplayItem::PushOpacity {
        rect: Rect {
            x: b.border_box.x - margin,
            y: b.border_box.y - margin,
            w: b.border_box.w + 2.0 * margin,
            h: b.border_box.h + 2.0 * margin,
        },
        alpha,
    });
}

/// Peint une boîte : son fond et ses bordures si elle est visible, puis ses
/// enfants dans l'ordre d'empilement, découpés si elle ne laisse pas
/// déborder son contenu ; le tout dans un calque si elle est translucide,
/// et dans un groupe transformé si elle porte un `transform`.
///
/// `adopted` comes from the [`Layer`] of the box, if it has one.
fn paint_box<'a>(
    list: &mut DisplayList,
    b: &'a BoxFragment,
    adopted: &[Adopted<'a>],
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    let style = &b.style;
    if style.opacity <= 0.0 {
        return;
    }
    let holder = list.holder();
    let fixed = holder.is_fixed(b);
    if fixed {
        list.items.push(DisplayItem::PushFixed);
    }
    let sticky = holder.sticky(b);
    if let Some(sticky) = sticky {
        list.items.push(DisplayItem::PushSticky(sticky));
    }
    let transform = rutilium_layout::box_transform(b);
    if let Some(matrix) = transform {
        list.items
            .push(DisplayItem::PushTransform { matrix: matrix.0 });
    }
    let masked = style.is_masked();
    let filters = style.filter.as_deref().unwrap_or_default();
    let alpha = style.opacity * filter::opacity(filters);
    let translucent = alpha < 1.0 || masked;
    if translucent {
        push_opacity(list, b, alpha);
    }
    let filtered = list.items.len();
    if style.visibility == Visibility::Visible {
        paint_decorations(list, b);
        paint_replaced(list, b, images, frames);
    }
    open_content(list, b);
    let inner = holder.inside(b);
    list.holders.push(inner);
    // Ordre d'empilement (CSS 2, annexe E) : un contexte d'empilement — et la
    // racine — ordonne tout son contenu : les boîtes positionnées d'indice
    // négatif, puis le contenu dans le flux, puis les autres boîtes
    // positionnées, où qu'elles soient dans l'arbre ; à indice égal, l'ordre
    // du document. The other boxes painted as a whole only order what stays
    // in the flow: the context around them paints the rest.
    let orders = list.depth == 0 || makes_context(style);
    list.depth += 1;
    let found = if orders {
        layers(&Arc::clone(&list.order), b, inner, adopted)
    } else {
        Vec::new()
    };
    let below = found.partition_point(Layer::is_below);
    // The scrollbars of a zone come over the last layer that it holds.
    let mut last: HashMap<u32, usize> = HashMap::new();
    let mut inside = None;
    for (at, layer) in found.iter().enumerate().skip(below) {
        for id in layer.clips.iter().filter_map(|b| scroller_of(b)) {
            last.insert(id, at);
        }
        if !layer.outside {
            inside = Some(at);
        }
    }
    list.late_scrollbars.extend(last.keys());
    let mut complete = false;
    let paint = |list: &mut DisplayList, layer: &Layer<'_>, complete: bool| {
        if layer.outside {
            close_content(list, b, complete);
        }
        paint_layer(list, layer, images, frames);
        if layer.outside {
            open_content(list, b);
        }
    };
    for layer in &found[..below] {
        paint(list, layer, false);
    }
    for phase in [Phase::Blocks, Phase::Floats, Phase::Foreground] {
        paint_flow(list, &b.children, phase, images, frames);
    }
    for (at, layer) in found.iter().enumerate().skip(below) {
        let now = layer.outside && !complete && inside.is_none_or(|inside| at > inside);
        paint(list, layer, now);
        complete |= now;
        for (depth, zone) in layer.clips.iter().enumerate() {
            let Some(id) = scroller_of(zone).filter(|id| last.get(id) == Some(&at)) else {
                continue;
            };
            list.late_scrollbars.remove(&id);
            for around in &layer.clips[..=depth] {
                open_content(list, around);
            }
            for around in layer.clips[..=depth].iter().rev() {
                close_content(list, around, std::ptr::eq(*around, *zone));
            }
        }
    }
    list.depth -= 1;
    list.holders.pop();
    close_content(list, b, !complete);
    if masked {
        background::paint_mask(list, b);
    }
    if !filters.is_empty() {
        let mut group = list.items.split_off(filtered);
        filter::apply(filters, style.color, &mut group, &mut list.filter_budget);
        list.items.append(&mut group);
    }
    if translucent {
        list.items.push(DisplayItem::PopClip);
    }
    if transform.is_some() {
        list.items.push(DisplayItem::PopTransform);
    }
    if sticky.is_some() {
        list.items.push(DisplayItem::PopTransform);
    }
    if fixed {
        list.items.push(DisplayItem::PopTransform);
    }
}

/// Radii that `overflow` clips the content of `b` with: none where it clips
/// in one direction only.
fn clip_radius(b: &BoxFragment) -> Radii {
    if b.style.overflow_x == Overflow::Visible || b.style.overflow_y == Overflow::Visible {
        return Radii::default();
    }
    background::box_rect(b, brookite::BgBox::Padding).1
}

/// Fond et bordures d'une boîte.
fn paint_decorations(list: &mut DisplayList, b: &BoxFragment) {
    let r = b.border_box.snapped();
    let style = &b.style;
    background::paint_background(list, b);

    let bw = style.border_widths();
    let radius = Radii::of(&style.border_radius, r);
    let colors =
        [Side::Top, Side::Right, Side::Bottom, Side::Left].map(|s| style.border_color_of(s));
    let uniform = bw.top == bw.right
        && bw.top == bw.bottom
        && bw.top == bw.left
        && colors.iter().all(|c| *c == colors[0]);
    if uniform && bw.top > 0.0 {
        if colors[0].a > 0 {
            list.items.push(DisplayItem::StrokeRect {
                rect: r,
                color: colors[0],
                width: bw.top,
                radius,
            });
        }
    } else if radius.is_round() {
        let widths = [bw.top, bw.right, bw.bottom, bw.left];
        corners::paint_uneven_borders(list, r, radius, widths, colors);
    } else {
        list.rect(
            Rect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: bw.top,
            },
            colors[0],
            0.0,
        );
        list.rect(
            Rect {
                x: r.x + r.w - bw.right,
                y: r.y,
                w: bw.right,
                h: r.h,
            },
            colors[1],
            0.0,
        );
        list.rect(
            Rect {
                x: r.x,
                y: r.y + r.h - bw.bottom,
                w: r.w,
                h: bw.bottom,
            },
            colors[2],
            0.0,
        );
        list.rect(
            Rect {
                x: r.x,
                y: r.y,
                w: bw.left,
                h: r.h,
            },
            colors[3],
            0.0,
        );
    }
}

/// Image or frame that a box shows.
fn paint_replaced(
    list: &mut DisplayList,
    b: &BoxFragment,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    if let Some((node, frame)) = b.node.and_then(|node| Some((node, frames(node)?))) {
        let id = u32::try_from(node.index()).unwrap_or(ROOT_SCROLLER - 1);
        embed_frame(list, frame, content_box(b).snapped(), id);
    }
    if let Some(image) = b.node.and_then(images) {
        let rect = content_box(b).snapped();
        if rect.w > 0.0 && rect.h > 0.0 {
            // `border-radius` découpe aussi le contenu d'un élément remplacé.
            let place = image
                .natural_size()
                .map_or(rect, |natural| background::fitted(b, rect, natural));
            let overflows = place.x < rect.x
                || place.y < rect.y
                || place.x + place.w > rect.x + rect.w
                || place.y + place.h > rect.y + rect.h;
            let radius = Radii::of(&b.style.border_radius, b.border_box);
            let clipped = radius.is_round() || overflows;
            if clipped {
                // At the edge of the content, inside the border.
                let (rect, radius) = background::box_rect(b, brookite::BgBox::Content);
                list.items.push(DisplayItem::PushClip { rect, radius });
            }
            list.items.push(DisplayItem::Image { rect: place, image });
            if clipped {
                list.items.push(DisplayItem::PopClip);
            }
        }
    }
}

fn paint_text(
    list: &mut DisplayList,
    t: &TextFragment,
    images: ImageSource<'_>,
    frames: FrameSource<'_>,
) {
    // Backgrounds and borders of the inline elements, under the text.
    for decoration in &t.decorations {
        paint_decorations(list, decoration);
    }
    list.cut_text(&t.layout, (t.x, t.y), &t.cuts, &t.shifts);
    // Les boîtes positionnées sont peintes par leur contexte d'empilement.
    for (rank, child) in t.boxes.iter().enumerate() {
        let hoisted = matches!(child, Fragment::Box(b) if stacks(&b.style));
        if !hoisted && !t.cuts.boxes.contains(&rank) {
            paint_fragment(list, child, images, frames);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Depth of clips and of transforms after each item of `list`, as
    /// the compositor counts them; `None` if an item closes a group that
    /// is not open, or the wrong kind of group.
    fn depths(list: &DisplayList) -> Option<Vec<usize>> {
        let mut open = Vec::new();
        let mut depths = Vec::new();
        for item in &list.items {
            match item {
                DisplayItem::PushClip { .. }
                | DisplayItem::PushOpacity { .. }
                | DisplayItem::PushMask { .. } => open.push(true),
                DisplayItem::PushTransform { .. }
                | DisplayItem::PushScroll { .. }
                | DisplayItem::PushFixed
                | DisplayItem::PushSticky(_) => open.push(false),
                DisplayItem::PopClip if open.pop() != Some(true) => return None,
                DisplayItem::PopTransform if open.pop() != Some(false) => return None,
                _ => {}
            }
            depths.push(open.len());
        }
        open.is_empty().then_some(depths)
    }

    #[test]
    fn a_box_cut_between_two_lines_is_square_where_it_is_cut() {
        let list = paint_html(
            "<style>body{margin:0;font:20px/40px sans-serif}</style>\
             <span style='background:#010203;border-radius:8px'>xxxx<br>xxxx</span>",
        );
        let radii: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                DisplayItem::Rect { color, radius, .. } if color.b == 3 => Some(radius.0),
                _ => None,
            })
            .collect();
        let (round, square) = ([8.0; 2], [0.0; 2]);
        assert_eq!(
            radii,
            [
                [round, square, square, round],
                [square, round, round, square]
            ]
        );
    }

    #[test]
    fn round_corners_clip_content_only_when_both_directions_do() {
        for (overflow, round) in [("overflow:hidden", true), ("overflow-x:clip", false)] {
            let list = paint_html(&format!(
                "<div style='width:50px;height:50px;border-radius:50%;{overflow}'>a</div>"
            ));
            let clip = list.items.iter().find_map(|item| match item {
                DisplayItem::PushClip { rect, radius } if rect.w == 50.0 => Some(radius.is_round()),
                _ => None,
            });
            assert_eq!(clip, Some(round), "{overflow}");
        }
    }

    #[test]
    fn the_corners_of_an_image_are_cut_inside_its_border() {
        let doc = rutilium_html::parse_document(
            "<style>body{margin:0} img{width:60px;height:60px;border:20px solid red;\
             border-radius:50%}</style><img src=a.png>",
        );
        let viewport = Viewport {
            width: 400.0,
            height: 300.0,
        };
        let sheets = brookite::collect_style_elements(&doc);
        let styles = brookite::compute_styles(&doc, &sheets, viewport);
        let mut text = rutilium_text::TextContext::new();
        let tree = rutilium_layout::layout_document(&doc, &styles, &mut text, viewport, &|_| {
            Some((60.0, 60.0))
        });
        let image = Image::from_rgba(1, 1, vec![0; 4]).expect("one pixel");
        let list = paint(&tree, viewport, &|_| Some(image.clone()), &|_| None);
        let clip = list.items.iter().find_map(|item| match item {
            DisplayItem::PushClip { rect, radius } if radius.is_round() => Some((rect.w, radius.0)),
            _ => None,
        });
        assert_eq!(clip, Some((60.0, [[30.0; 2]; 4])));
    }

    #[test]
    fn an_image_is_fitted_in_its_box() {
        let image = Image::from_rgba(4, 2, vec![0; 32])
            .expect("eight pixels")
            .with_density(0.1);
        // The image is 40 by 20 pixels, its box 60 by 60.
        for (css, place, clipped) in [
            ("", (0.0, 0.0, 60.0, 60.0), false),
            ("object-position: 5px 0", (5.0, 0.0, 60.0, 60.0), true),
            ("object-fit: contain", (0.0, 15.0, 60.0, 30.0), false),
            ("object-fit: cover", (-30.0, 0.0, 120.0, 60.0), true),
            ("object-fit: none", (10.0, 20.0, 40.0, 20.0), false),
            ("object-fit: scale-down", (10.0, 20.0, 40.0, 20.0), false),
            (
                "object-fit: none; object-position: right 5px top",
                (15.0, 0.0, 40.0, 20.0),
                false,
            ),
            (
                "object-fit: cover; object-position: 100% 50%",
                (-60.0, 0.0, 120.0, 60.0),
                true,
            ),
        ] {
            let doc = rutilium_html::parse_document(&format!(
                "<style>body{{margin:0}} img{{width:60px;height:60px;{css}}}</style><img src=a.png>"
            ));
            let viewport = Viewport {
                width: 400.0,
                height: 300.0,
            };
            let sheets = brookite::collect_style_elements(&doc);
            let styles = brookite::compute_styles(&doc, &sheets, viewport);
            let img = |node| doc.element(node).is_some_and(|e| e.is_html("img"));
            let mut text = rutilium_text::TextContext::new();
            let tree =
                rutilium_layout::layout_document(&doc, &styles, &mut text, viewport, &|node| {
                    image.natural_size().filter(|_| img(node))
                });
            let list = paint(
                &tree,
                viewport,
                &|node| img(node).then(|| image.clone()),
                &|_| None,
            );
            let at = list
                .items
                .iter()
                .position(|item| matches!(item, DisplayItem::Image { .. }))
                .expect("the image is painted");
            let DisplayItem::Image { rect, .. } = list.items[at] else {
                unreachable!()
            };
            assert_eq!((rect.x, rect.y, rect.w, rect.h), place, "{css}");
            let clip = matches!(list.items.get(at + 1), Some(DisplayItem::PopClip));
            assert_eq!(clip, clipped, "{css}");
        }
    }

    #[test]
    fn the_place_of_a_frame_follows_transforms_and_scroll_zones() {
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect { x, y, w, h };
        let list = DisplayList {
            items: vec![
                DisplayItem::PushScroll { id: 4 },
                DisplayItem::Frame {
                    id: 1,
                    rect: rect(50.0, 1200.0, 100.0, 200.0),
                },
                DisplayItem::PopTransform,
                DisplayItem::PushTransform {
                    matrix: [2.0, 0.0, 0.0, 2.0, 200.0, 0.0],
                },
                DisplayItem::Frame {
                    id: 2,
                    rect: rect(10.0, 10.0, 40.0, 40.0),
                },
                DisplayItem::PopTransform,
            ],
            ..DisplayList::default()
        };
        let still = |_: u32| (0.0, 0.0);
        assert_eq!(
            frame_box(&list, 1, &still),
            Some(rect(50.0, 1200.0, 100.0, 200.0))
        );
        // The window scrolled by 1000, the zone by 30 more.
        let scrolled = |id: u32| match id {
            ROOT_SCROLLER => (0.0, 1000.0),
            4 => (0.0, 30.0),
            _ => (0.0, 0.0),
        };
        assert_eq!(
            frame_box(&list, 1, &scrolled),
            Some(rect(50.0, 170.0, 100.0, 200.0))
        );
        assert_eq!(
            frame_box(&list, 2, &still),
            Some(rect(220.0, 20.0, 80.0, 80.0))
        );
        // A fixed frame stays where it is when the window scrolls.
        let fixed = DisplayList {
            items: vec![
                DisplayItem::PushFixed,
                DisplayItem::Frame {
                    id: 5,
                    rect: rect(150.0, 230.0, 200.0, 60.0),
                },
                DisplayItem::PopTransform,
            ],
            ..DisplayList::default()
        };
        assert_eq!(
            frame_box(&fixed, 5, &still),
            frame_box(&fixed, 5, &scrolled)
        );
        // No place for it, or one that cannot be told: nothing.
        assert_eq!(frame_box(&list, 3, &still), None);
        assert_eq!(frame_box(&list, 1, &|_| (f32::NAN, f32::INFINITY)), None);
    }

    #[test]
    fn the_pointer_finds_a_frame_under_clips_transforms_and_scroll_zones() {
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect { x, y, w, h };
        let list = DisplayList {
            items: vec![
                // A frame in a scroll zone clipped to 100 by 100 at (50, 50).
                DisplayItem::PushClip {
                    rect: rect(50.0, 50.0, 100.0, 100.0),
                    radius: Radii::default(),
                },
                DisplayItem::PushScroll { id: 4 },
                DisplayItem::Frame {
                    id: 1,
                    rect: rect(50.0, 120.0, 100.0, 200.0),
                },
                DisplayItem::PopTransform,
                DisplayItem::PopClip,
                // A frame drawn at twice its size from (200, 0).
                DisplayItem::PushTransform {
                    matrix: [2.0, 0.0, 0.0, 2.0, 200.0, 0.0],
                },
                DisplayItem::Frame {
                    id: 2,
                    rect: rect(10.0, 10.0, 40.0, 40.0),
                },
                // A second place for the same frame is not one.
                DisplayItem::Frame {
                    id: 2,
                    rect: rect(100.0, 100.0, 40.0, 40.0),
                },
                DisplayItem::PopTransform,
                // A fixed frame, and a group that cannot be turned back.
                DisplayItem::PushFixed,
                DisplayItem::Frame {
                    id: 3,
                    rect: rect(0.0, 300.0, 20.0, 20.0),
                },
                DisplayItem::PopTransform,
                DisplayItem::PushTransform {
                    matrix: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                },
                DisplayItem::Frame {
                    id: 5,
                    rect: rect(0.0, 0.0, 1000.0, 1000.0),
                },
                DisplayItem::PopTransform,
                // More closings than openings change nothing.
                DisplayItem::PopClip,
                DisplayItem::PopTransform,
            ],
            ..DisplayList::default()
        };
        let still = |_: u32| (0.0, 0.0);
        // In the zone's clip, on the frame.
        assert_eq!(frame_at(&list, 60.0, 130.0, &still), Some((1, 10.0, 10.0)));
        // On the frame, but out of the zone's clip.
        assert_eq!(frame_at(&list, 60.0, 160.0, &still), None);
        // In the clip, above the frame.
        assert_eq!(frame_at(&list, 60.0, 100.0, &still), None);
        // Once the zone has scrolled by 60, the frame is under that point.
        let zone = |id: u32| if id == 4 { (0.0, 60.0) } else { (0.0, 0.0) };
        assert_eq!(frame_at(&list, 60.0, 100.0, &zone), Some((1, 10.0, 40.0)));
        // Twice the size: 20 pixels of the window are 10 of the frame.
        assert_eq!(frame_at(&list, 240.0, 40.0, &still), Some((2, 10.0, 10.0)));
        assert_eq!(frame_at(&list, 410.0, 210.0, &still), None);
        // A fixed frame stays under the same point when the window scrolls.
        let window = |id: u32| {
            if id == ROOT_SCROLLER {
                (0.0, 500.0)
            } else {
                (0.0, 0.0)
            }
        };
        assert_eq!(frame_at(&list, 5.0, 305.0, &still), Some((3, 5.0, 5.0)));
        assert_eq!(frame_at(&list, 5.0, 305.0, &window), Some((3, 5.0, 5.0)));
        // The others have moved up with the window.
        assert_eq!(frame_at(&list, 240.0, 40.0, &window), None);
        // A point that is not a number is on nothing.
        assert_eq!(frame_at(&list, f32::NAN, 40.0, &still), None);
        assert_eq!(
            frame_at(&list, 0.0, 0.0, &|_| (f32::NAN, f32::INFINITY)),
            None
        );
    }

    #[test]
    fn a_point_where_the_page_paints_over_a_frame_is_the_pages() {
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect { x, y, w, h };
        let fill = |x: f32, y: f32, w: f32, h: f32, alpha: u8| DisplayItem::Rect {
            rect: rect(x, y, w, h),
            color: Color {
                a: alpha,
                ..Color::rgb(40, 40, 40)
            },
            radius: Radii::default(),
        };
        let list = DisplayList {
            items: vec![
                // Painted before the frame: under it.
                fill(0.0, 0.0, 400.0, 300.0, 255),
                DisplayItem::Frame {
                    id: 1,
                    rect: rect(20.0, 30.0, 300.0, 200.0),
                },
                // A dialog of the page over the frame, moved by a group.
                DisplayItem::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, 60.0, 50.0],
                },
                fill(0.0, 0.0, 100.0, 40.0, 255),
                DisplayItem::PopTransform,
                // The outline of a field without a background.
                DisplayItem::StrokeRect {
                    rect: rect(200.0, 100.0, 80.0, 20.0),
                    color: Color::rgb(0, 0, 0),
                    width: 1.0,
                    radius: Radii::default(),
                },
                // Something clipped away from the point.
                DisplayItem::PushClip {
                    rect: rect(0.0, 0.0, 10.0, 10.0),
                    radius: Radii::default(),
                },
                fill(20.0, 180.0, 300.0, 50.0, 255),
                DisplayItem::PopClip,
                // A layer that paints nothing, and a shadow.
                fill(20.0, 140.0, 300.0, 20.0, 0),
                DisplayItem::Shadow {
                    rect: rect(20.0, 140.0, 300.0, 20.0),
                    radius: Radii::default(),
                    blur: 4.0,
                    color: Color::rgb(0, 0, 0),
                    hole: rect(0.0, 0.0, 0.0, 0.0),
                    hole_radius: Radii::default(),
                },
                // A second frame over the first.
                DisplayItem::Frame {
                    id: 2,
                    rect: rect(250.0, 160.0, 60.0, 60.0),
                },
            ],
            ..DisplayList::default()
        };
        let still = |_: u32| (0.0, 0.0);
        // On the frame, where nothing is over it.
        assert_eq!(frame_at(&list, 30.0, 40.0, &still), Some((1, 10.0, 10.0)));
        // Under the page's dialog and under the outlined field.
        assert_eq!(frame_at(&list, 100.0, 70.0, &still), None);
        assert_eq!(frame_at(&list, 240.0, 110.0, &still), None);
        // Next to the dialog.
        assert_eq!(frame_at(&list, 170.0, 70.0, &still), Some((1, 150.0, 40.0)));
        // What is clipped away, what paints nothing and a shadow hide nothing.
        assert_eq!(
            frame_at(&list, 100.0, 200.0, &still),
            Some((1, 80.0, 170.0))
        );
        assert_eq!(
            frame_at(&list, 100.0, 150.0, &still),
            Some((1, 80.0, 120.0))
        );
        // The frame painted last wins over the one under it.
        assert_eq!(frame_at(&list, 260.0, 170.0, &still), Some((2, 10.0, 10.0)));
    }

    #[test]
    fn the_picture_of_a_frame_cannot_leave_its_place() {
        let place = Rect {
            x: 10.0,
            y: 20.0,
            w: 300.0,
            h: 150.0,
        };
        let huge = Rect {
            x: -5_000.0,
            y: -5_000.0,
            w: 10_000.0,
            h: 10_000.0,
        };
        let red = Color::rgb(255, 0, 0);
        let paint = DisplayItem::Rect {
            rect: huge,
            color: red,
            radius: Radii::default(),
        };
        // The page: a scroll zone, the frame, then something of its own.
        let page = DisplayList {
            items: vec![
                DisplayItem::PushScroll { id: 3 },
                DisplayItem::Frame { id: 7, rect: place },
                DisplayItem::Frame { id: 7, rect: huge },
                DisplayItem::PopTransform,
            ],
            ..DisplayList::default()
        };
        // Pictures a hostile frame process may send: they close groups
        // they did not open, the wrong kind of group, or leave some open.
        let hostile: [Vec<DisplayItem>; 4] = [
            vec![
                DisplayItem::PopTransform,
                DisplayItem::PopClip,
                paint.clone(),
            ],
            vec![
                DisplayItem::PushTransform {
                    matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                },
                DisplayItem::PopClip,
                DisplayItem::PopClip,
                paint.clone(),
            ],
            vec![
                DisplayItem::PushClip {
                    rect: huge,
                    radius: Radii::default(),
                },
                DisplayItem::PushOpacity {
                    rect: huge,
                    alpha: 0.5,
                },
                DisplayItem::PushFixed,
                DisplayItem::PushMask { rect: huge },
                paint.clone(),
            ],
            vec![
                DisplayItem::PushScroll { id: 3 },
                DisplayItem::PopTransform,
                DisplayItem::PopTransform,
                DisplayItem::PopClip,
                DisplayItem::Frame { id: 9, rect: huge },
                paint.clone(),
                DisplayItem::PopTransform,
            ],
        ];
        for items in hostile {
            let picture = DisplayList {
                items,
                ..DisplayList::default()
            };
            let filled = fill_frames(&page, &|frame| {
                (frame == 7).then_some(FramePicture {
                    background: Color::WHITE,
                    list: &picture,
                    scroll: vec![(3, (f32::NAN, 40.0))],
                })
            });
            let depths = depths(&filled).unwrap_or_else(|| panic!("{:?}", filled.items));
            // The frame is placed once, whatever the page repeats.
            let clips = filled
                .items
                .iter()
                .filter(|item| matches!(item, DisplayItem::PushClip { rect, .. } if *rect == place))
                .count();
            assert_eq!(clips, 1, "{:?}", filled.items);
            // What the frame paints is under the page's scroll zone, the
            // clip of the place and the move to the place at least.
            let painted = filled
                .items
                .iter()
                .position(|item| matches!(item, DisplayItem::Rect { color, .. } if *color == red))
                .expect("the frame's rectangle");
            assert!(depths[painted] >= 3, "{:?}", filled.items);
            let clip = filled
                .items
                .iter()
                .position(
                    |item| matches!(item, DisplayItem::PushClip { rect, .. } if *rect == place),
                )
                .expect("clip");
            assert!(
                depths[clip..painted].iter().all(|depth| *depth >= 2),
                "{:?}",
                filled.items
            );
            // The page's own scroll zone is closed by the page's item, the
            // last one, and by nothing of the frame.
            assert_eq!(depths[filled.items.len() - 2], 1, "{:?}", filled.items);
            // No place of a frame is left, not even one the frame named.
            assert!(frame_places(&filled).is_empty());
        }
    }

    fn paint_html(html: &str) -> DisplayList {
        let doc = rutilium_html::parse_document(html);
        let viewport = Viewport {
            width: 400.0,
            height: 300.0,
        };
        let sheets = brookite::collect_style_elements(&doc);
        let styles = brookite::compute_styles(&doc, &sheets, viewport);
        let mut text = rutilium_text::TextContext::new();
        let tree = rutilium_layout::layout_document(&doc, &styles, &mut text, viewport, &|_| None);
        paint(&tree, viewport, &|_| None, &|_| None)
    }

    #[test]
    fn inline_elements_paint_their_background_and_border_under_their_text() {
        let list = paint_html(
            "<body style='margin:0'><p style='margin:0'>a <span style='background:#010203;\
             padding:2px 6px;border:1px solid #040506;border-radius:4px'>b</span> c</p></body>",
        );
        let colour = |r, g, b| Color { r, g, b, a: 255 };
        let background = list.items.iter().position(|item| {
            matches!(item, DisplayItem::Rect { color, radius, .. }
                if *color == colour(1, 2, 3) && radius.is_round())
        });
        let border = list.items.iter().position(|item| {
            matches!(item, DisplayItem::StrokeRect { color, width, .. }
                if *color == colour(4, 5, 6) && *width == 1.0)
        });
        let text = list
            .items
            .iter()
            .position(|item| matches!(item, DisplayItem::Glyphs(_)));
        assert!(background.is_some() && border.is_some(), "{:?}", list.items);
        assert!(background < border && border < text);
    }

    #[test]
    fn only_the_root_and_the_body_colour_the_canvas() {
        let canvas = |html: &str| {
            let doc = rutilium_html::parse_document(html);
            let viewport = Viewport {
                width: 400.0,
                height: 300.0,
            };
            let sheets = brookite::collect_style_elements(&doc);
            let styles = brookite::compute_styles(&doc, &sheets, viewport);
            let mut text = rutilium_text::TextContext::new();
            let tree =
                rutilium_layout::layout_document(&doc, &styles, &mut text, viewport, &|_| None);
            canvas_color(&tree)
        };
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert_eq!(canvas("<body style='background:#f00'>a</body>"), red);
        assert_eq!(
            canvas("<html style='background:#f00'><body>a</body></html>"),
            red
        );
        // A body that is itself out of flow still colours the canvas.
        for position in ["fixed", "absolute", "relative"] {
            let html = format!("<body style='position:{position};background:#f00'>a</body>");
            assert_eq!(canvas(&html), red, "body {position}");
        }
        // A fixed or absolute box, stored under the root, is not the body.
        for position in ["fixed", "absolute"] {
            let html = format!(
                "<body>a<div style='position:{position};top:0;background:#f00'>b</div></body>"
            );
            assert_eq!(canvas(&html), Color::WHITE, "{position}");
        }
    }

    #[test]
    fn positioned_boxes_are_ordered_across_the_stacking_context() {
        let list = paint_html(
            "<style>body{margin:0} div{width:10px; height:10px}
               #tot{position:absolute; background:#010101}
               #flux{background:#020202}
               #profond{position:relative; background:#030303}
               #zone{overflow:hidden; width:20px; height:20px}
               #dessous{position:relative; z-index:-1; background:#040404}
               #apres{background:#050505}
             </style>
             <div id=tot></div>
             <div id=zone><div id=flux></div><div><div id=profond></div></div></div>
             <div id=dessous></div>
             <div id=apres></div>",
        );
        let grey = |item: &DisplayItem| match item {
            DisplayItem::Rect { color, .. } if color.r == color.g && color.r < 10 => Some(color.r),
            _ => None,
        };
        // Le premier rectangle est le fond du canevas.
        let order: Vec<u8> = list.items.iter().skip(1).filter_map(grey).collect();
        // Indice négatif, puis le flux, puis les boîtes positionnées dans
        // l'ordre du document, même enfouies dans une boîte du flux.
        assert_eq!(order, [4, 2, 5, 1, 3], "{:?}", list.items);
        // La boîte enfouie reste découpée par la zone qui la contient.
        let deep = list
            .items
            .iter()
            .position(|item| grey(item) == Some(3))
            .expect("boîte enfouie");
        let clips = list.items[..deep]
            .iter()
            .filter(|item| matches!(item, DisplayItem::PushClip { rect, .. } if rect.w == 20.0))
            .count();
        assert_eq!(clips, 2, "{:?}", list.items);
        let pushes = list
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    DisplayItem::PushClip { .. }
                        | DisplayItem::PushOpacity { .. }
                        | DisplayItem::PushMask { .. }
                )
            })
            .count();
        let pops = list
            .items
            .iter()
            .filter(|item| matches!(item, DisplayItem::PopClip))
            .count();
        assert_eq!(pushes, pops);
    }

    #[test]
    fn flex_and_grid_items_stack_by_z_index_without_being_positioned() {
        for display in ["flex", "grid"] {
            let list = paint_html(&format!(
                "<style>body{{margin:0}} div{{width:10px; height:10px}}
                   #row{{display:{display}}} #item{{z-index:5; background:#010101}}
                   #below{{z-index:-1; background:#020202}}
                   #flow{{margin-top:-10px; background:#030303}}
                   #block{{z-index:9; background:#040404}}
                   #over{{position:relative; background:#050505}}
                 </style>
                 <div id=row><div id=item></div><div id=below></div></div>
                 <div id=flow></div><div id=block></div><div id=over></div>"
            ));
            let order: Vec<u8> = list
                .items
                .iter()
                .skip(1)
                .filter_map(|item| match item {
                    DisplayItem::Rect { color, .. } if color.r == color.g && color.r < 10 => {
                        Some(color.r)
                    }
                    _ => None,
                })
                .collect();
            // `z-index` says nothing of a block outside a flex or grid container.
            assert_eq!(order, [2, 3, 4, 5, 1], "{display}");
        }
    }

    #[test]
    fn sticky_boxes_are_held_in_the_visible_part() {
        let list = paint_html(
            "<style>body{margin:0}
               #bloc{height:500px; margin-top:40px}
               #haut{position:sticky; top:10px; height:20px}
               #bas{position:sticky; bottom:0; height:20px}
               #libre{position:sticky; height:20px}
               #zone{overflow:auto; height:100px; margin-top:50px}
               #dedans{position:sticky; top:0; height:10px; margin-top:30px}
             </style>
             <div id=bloc><div id=haut></div><div id=libre></div></div>
             <div id=zone><div id=dedans></div><div style='height:400px'></div></div>
             <div style='height:800px'></div><div id=bas></div>",
        );
        let stickies: Vec<Sticky> = list
            .items
            .iter()
            .filter_map(|item| match item {
                DisplayItem::PushSticky(sticky) => Some(*sticky),
                _ => None,
            })
            .collect();
        // Sans décalage fixé, rien ne retient la boîte.
        assert_eq!(stickies.len(), 3, "{stickies:?}");
        let (top, inner, bottom) = (stickies[0], stickies[1], stickies[2]);

        // `top` : la boîte suit le haut de la fenêtre, sans sortir de son bloc.
        assert_eq!(top.scroller, ROOT_SCROLLER);
        assert_eq!(
            (top.rect.y, top.limits.y, top.limits.h),
            (40.0, 40.0, 500.0)
        );
        assert_eq!(top.offset((0.0, 0.0)), (0.0, 0.0));
        assert_eq!(top.offset((0.0, 100.0)), (0.0, 70.0));
        assert_eq!(top.offset((0.0, 5000.0)), (0.0, 480.0));

        // Dans une zone défilante, c'est son défilement et sa partie visible
        // qui comptent.
        assert_ne!(inner.scroller, ROOT_SCROLLER);
        assert_eq!(
            (inner.port.y, inner.port.h, inner.rect.y),
            (590.0, 100.0, 620.0)
        );
        assert_eq!(inner.offset((0.0, 0.0)), (0.0, 0.0));
        assert_eq!(inner.offset((0.0, 50.0)), (0.0, 20.0));

        // `bottom` : la boîte, plus bas que la fenêtre, remonte à son bord.
        let (_, lifted) = bottom.offset((0.0, 0.0));
        assert_eq!(bottom.rect.y + lifted + bottom.rect.h, 300.0);
        assert_eq!(bottom.offset((0.0, 5000.0)), (0.0, 0.0));
    }

    #[test]
    fn stacking_order_clipping_and_opacity() {
        let list = paint_html(
            "<style>body{margin:0}
               #c{position:relative; overflow:hidden; width:50px; height:50px; opacity:0.5}
               #c div{width:10px; height:10px}
               #front{position:absolute; z-index:2; background:#030303}
               #back{position:absolute; z-index:-1; background:#010101}
               #flow{background:#020202}
               #hidden{visibility:hidden; background:#040404}
             </style>
             <div id=c><div id=front></div><div id=back></div><div id=flow></div>\
             <div id=hidden></div></div>",
        );
        // Les petits carrés, dans l'ordre de peinture : dessous, flux, dessus ;
        // le carré invisible n'est pas peint.
        let squares: Vec<u8> = list
            .items
            .iter()
            .filter_map(|item| match item {
                DisplayItem::Rect { rect, color, .. } if rect.w == 10.0 => Some(color.r),
                _ => None,
            })
            .collect();
        assert_eq!(squares, [1, 2, 3]);
        let layers: Vec<&str> = list
            .items
            .iter()
            .filter_map(|item| match item {
                DisplayItem::PushOpacity { alpha, .. } if (*alpha - 0.5).abs() < 1.0e-6 => {
                    Some("calque")
                }
                DisplayItem::PushClip { rect, .. } if rect.w == 50.0 => Some("découpe"),
                DisplayItem::PopClip => Some("fin"),
                _ => None,
            })
            .collect();
        assert_eq!(layers, ["calque", "découpe", "fin", "fin"]);
    }

    #[test]
    fn boxes_are_painted_in_the_phases_of_their_stacking_context() {
        for (body, expected) in [
            // A float over the blocks that follow, even nested.
            (
                "<i class=f><b class=c1></b></i><div><b class=c2></b></div>",
                "21",
            ),
            // Items and inline blocks over the blocks and the floats.
            (
                "<div style='display:flex'><b class=c1></b></div><i class='f c2'></i>\
                 <i class=c3></i>",
                "321",
            ),
            // `z-index: auto` does not hold the boxes inside.
            (
                "<div class='r c1'><b class='r c2' style='z-index:-1'></b></div>\
                 <i class=c3></i>",
                "231",
            ),
            (
                "<div class='r c1' style='z-index:0'><b class='r c2' style='z-index:-1'></b></div>\
                 <i class=c3></i>",
                "312",
            ),
            // A translucent box is a stacking context.
            ("<i class=c1 style='opacity:.5'></i><i class=c2></i>", "21"),
            // A fixed box stays in the order of the context of its element.
            (
                "<div class='r c1' style='z-index:1;height:9px'><b class=c2 \
                 style='position:fixed;z-index:9'></b>\
                 </div><i class='r c3' style='z-index:2'></i>",
                "123",
            ),
            // Unseen with the box around its element.
            (
                "<div style='opacity:0'><b class='a c1'></b></div><i class=c2></i>",
                "2",
            ),
        ] {
            let list = paint_html(&format!(
                "<style>body{{margin:0}} i,b{{display:block;width:20px;height:20px}}\
                 .f{{float:left}} .r{{position:relative}} .a{{position:absolute}}\
                 .c1{{background:#010101}} .c2{{background:#020202}} .c3{{background:#030303}}\
                 </style>{body}"
            ));
            let order: String = list
                .items
                .iter()
                .filter_map(|item| match item {
                    DisplayItem::Rect { color, .. } if color.r < 9 => Some(color.r.to_string()),
                    _ => None,
                })
                .collect();
            assert_eq!(order, expected, "{body}");
        }
    }

    #[test]
    fn a_mask_is_painted_in_its_own_layer() {
        let list = paint_html(
            "<style>body{margin:0} i{display:block;width:20px;height:20px;background:#010101}
               #m{mask-image:linear-gradient(black,transparent)}
               #svg{mask:url(#clip)}
             </style><i id=m></i><i id=svg></i>",
        );
        let order: Vec<&str> = list
            .items
            .iter()
            .filter_map(|item| match item {
                DisplayItem::PushOpacity { .. } => Some("calque"),
                DisplayItem::Rect { color, .. } if color.r == 1 => Some("fond"),
                DisplayItem::PushMask { .. } => Some("masque"),
                DisplayItem::PushClip { .. } => Some("clip"),
                DisplayItem::Gradient { .. } => Some("dégradé"),
                DisplayItem::PopClip => Some("fin"),
                _ => None,
            })
            .collect();
        // Le second élément vise un `<mask>` de SVG, non géré : il reste peint,
        // before the first one, which is a stacking context.
        assert_eq!(
            order,
            [
                "fond",
                "calque",
                "fond",
                "masque",
                "clip",
                "dégradé",
                "fin",
                "fin",
                "fin"
            ]
        );
    }

    #[test]
    fn canvas_takes_body_background() {
        let list = paint_html("<body style='background:#0E1116; margin:0'>");
        let DisplayItem::Rect { rect, color, .. } = &list.items[0] else {
            panic!("fond attendu")
        };
        assert_eq!(*color, Color::rgb(0x0e, 0x11, 0x16));
        assert_eq!((rect.w, rect.h), (400.0, 300.0));
    }

    #[test]
    fn boxes_borders_and_text() {
        let list = paint_html(
            "<body style='margin:0'>\
             <div style='background:red; border:2px solid blue; height:10px'></div>\
             <p style='color:green'>texte <u>souligné</u></p>",
        );
        let rects = list
            .items
            .iter()
            .filter(|i| matches!(i, DisplayItem::Rect { .. }))
            .count();
        let strokes: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::StrokeRect { color, width, .. } => Some((*color, *width)),
                _ => None,
            })
            .collect();
        let glyph_runs: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::Glyphs(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(strokes, vec![(Color::rgb(0, 0, 255), 2.0)]);
        assert!(rects >= 3, "fond du canevas, fond du div, soulignement");
        assert!(glyph_runs.len() >= 2);
        assert!(
            glyph_runs
                .iter()
                .all(|g| g.color == Color::rgb(0, 128, 0) && !g.glyphs.is_empty())
        );
    }
}
