//! Contenu généré : les pseudo-éléments `::before` et `::after`.
//!
//! La mise en page ne connaît que des nœuds. Quand un pseudo-élément a un
//! contenu, elle travaille donc sur une copie du document où il est
//! matérialisé : un élément, premier ou dernier enfant de son hôte, qui
//! porte le style du pseudo-élément et son texte. Les nœuds du document
//! gardent leur identifiant dans la copie ; ceux qu'on y ajoute viennent
//! après, et l'arbre de mise en page les oublie ensuite (leurs boîtes
//! deviennent anonymes). Le document que voient les scripts n'est pas
//! touché.
//!
//! LIMITES CONNUES : le document est recopié à chaque mise en page dès
//! qu'un pseudo-élément a un contenu ; les compteurs (`counter()`) valent
//! un texte vide et une image (`content: url(…)`) ne donne rien ; le texte
//! généré se sélectionne et se cherche comme le reste ; pas de
//! pseudo-élément sur un hôte d'arbre fantôme, ni dans le document d'un
//! cadre ; `getComputedStyle(élément, '::before')` rend le style de
//! l'élément.

use std::sync::Arc;

use brookite::{ComputedStyle, ContentItem, ListStyle, PseudoElement, StyleMap, Viewport};
use rutilium_dom::{Document, ElementData, Namespace, NodeId};
use rutilium_layout::{IntrinsicSize, LayoutCache, LayoutTree};
use rutilium_text::TextContext;

/// Vrai si l'élément peut porter du contenu généré : ni élément remplacé,
/// ni élément vide, ni élément SVG.
fn accepts_content(el: &ElementData) -> bool {
    el.ns == Namespace::Html
        && !matches!(
            el.name.as_str(),
            "img"
                | "br"
                | "hr"
                | "input"
                | "textarea"
                | "select"
                | "option"
                | "video"
                | "audio"
                | "iframe"
                | "canvas"
                | "embed"
                | "object"
                | "meter"
                | "progress"
        )
}

/// Texte que donne `content` pour l'élément `el`.
fn content_text(items: &[ContentItem], el: &ElementData) -> String {
    let mut text = String::new();
    for item in items {
        match item {
            ContentItem::Text(piece) => text.push_str(piece),
            ContentItem::Attr(name) => text.push_str(el.attr(name).unwrap_or("")),
        }
    }
    text
}

/// Copie de `doc` où chaque pseudo-élément qui a un contenu est un élément
/// réel, avec les styles qui vont avec. `None` s'il n'y en a aucun. The
/// added nodes keep the same index from one copy to the next, as long as
/// `cache` lasts: the boxes laid out for them can be kept too.
fn materialize(
    doc: &Document,
    styles: &StyleMap,
    cache: &mut LayoutCache,
) -> Option<(Document, StyleMap)> {
    if !styles.has_pseudo() {
        return None;
    }
    let mut wanted: Vec<(NodeId, PseudoElement, usize, Arc<ComputedStyle>)> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for host in doc.descendants(doc.root()) {
        let Some(el) = doc.element(host).filter(|el| accepts_content(el)) else {
            continue;
        };
        if doc.shadow_root(host).is_some() {
            continue;
        }
        let marker = |which| which == PseudoElement::Marker;
        // The marker goes before `::before`.
        for which in [
            PseudoElement::Before,
            PseudoElement::Marker,
            PseudoElement::After,
        ] {
            let Some(style) = styles.pseudo(host, which) else {
                continue;
            };
            let item = styles.get(host).filter(|_| marker(which));
            if marker(which) && !item.is_some_and(|item| item.has_inner_marker()) {
                // The layout draws those outside of the text itself.
                continue;
            }
            let number;
            let items = match style.content.as_deref() {
                // Hidden.
                Some([]) if marker(which) => continue,
                Some(items) => items,
                None if item.is_some_and(|item| item.list_style == ListStyle::Decimal) => {
                    let text = format!("{}. ", rutilium_layout::list_number(doc, host));
                    number = [ContentItem::Text(text)];
                    &number
                }
                // A box that has the shape of the marker.
                None if marker(which) => &[],
                None => continue,
            };
            let rank = cache.generated_rank(host, which);
            if texts.len() <= rank {
                texts.resize(rank + 1, String::new());
            }
            if let Some(text) = texts.get_mut(rank) {
                *text = content_text(items, el);
            }
            wanted.push((host, which, rank, Arc::clone(style)));
        }
    }
    if wanted.is_empty() {
        return None;
    }
    let mut copy = doc.displayed_copy();
    // Nodes outside the tree fill the room up to the first index.
    for _ in copy.len()..cache.generated_base(doc.len()) {
        copy.create_comment("");
    }
    let nodes: Vec<(NodeId, Option<NodeId>)> = texts
        .iter()
        .map(|text| {
            // Un nom qu'aucune règle ne désigne ; le style est fourni à part.
            let node = copy.create_element("rutilium-contenu", Namespace::None, Vec::new());
            let leaf = copy.create_text(text);
            (node, (!text.is_empty()).then_some(leaf))
        })
        .collect();
    let mut added: Vec<(NodeId, Arc<ComputedStyle>)> = Vec::new();
    for (host, which, rank, style) in wanted {
        let Some((node, leaf)) = nodes.get(rank).copied() else {
            continue;
        };
        if let Some(leaf) = leaf {
            copy.append_child(node, leaf);
        }
        match which {
            PseudoElement::Before | PseudoElement::Marker => {
                let first = copy.children(host).next();
                copy.insert_before(host, node, first);
            }
            PseudoElement::After | PseudoElement::Placeholder => copy.append_child(host, node),
        }
        added.push((node, style));
    }
    let extended = styles.with_nodes(copy.len(), &added);
    Some((copy, extended))
}

/// Met en page `doc`, contenu généré compris. Les boîtes des
/// pseudo-éléments sont anonymes dans l'arbre rendu : aucun nœud de l'arbre
/// n'est étranger à `doc`. The boxes that the changes made since the last
/// layout cannot reach come from `cache`.
pub(crate) fn layout(
    doc: &Document,
    styles: &StyleMap,
    text: &mut TextContext,
    viewport: Viewport,
    intrinsic: IntrinsicSize<'_>,
    cache: &mut LayoutCache,
) -> LayoutTree {
    let (overflow, styles) = cache.window_overflow(doc, styles);
    let mut tree = layout_page(doc, &styles, text, viewport, intrinsic, cache);
    tree.overflow = overflow;
    tree
}

fn layout_page(
    doc: &Document,
    styles: &StyleMap,
    text: &mut TextContext,
    viewport: Viewport,
    intrinsic: IntrinsicSize<'_>,
    cache: &mut LayoutCache,
) -> LayoutTree {
    if styles.has_pseudo() {
        cache.generated_base(doc.len());
    }
    cache.prepare(doc, styles, text, viewport, intrinsic);
    if let Some(tree) = cache.same_layout() {
        return tree;
    }
    let Some((copy, extended)) = materialize(doc, styles, cache) else {
        let tree =
            rutilium_layout::layout_document_cached(doc, styles, text, viewport, intrinsic, cache);
        cache.keep_layout(&tree);
        return tree;
    };
    let known = doc.len();
    // Un nœud ajouté à la copie n'a pas de taille propre, et `intrinsic` ne
    // connaît que les nœuds de `doc`.
    let guarded = |node: NodeId| (node.index() < known).then(|| intrinsic(node)).flatten();
    let mut tree =
        rutilium_layout::layout_document_cached(&copy, &extended, text, viewport, &guarded, cache);
    tree.forget_nodes_from(known);
    for index in known..copy.len() {
        let owner = copy
            .id_from_index(index)
            .and_then(|node| copy.ancestors(node).find(|a| a.index() < known));
        if let (Ok(index), Some(owner)) = (u32::try_from(index), owner) {
            tree.generated.insert(index, owner);
        }
    }
    cache.keep_layout(&tree);
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use brookite::{StyleCache, compute_styles_cached, parse_stylesheet};
    use rutilium_layout::Fragment;

    const VIEWPORT: Viewport = Viewport {
        width: 500.0,
        height: 400.0,
    };

    const SHEET: &str = "
        body { margin: 3px } .a { display: flex; gap: 2px } .b { float: left; width: 40% }
        .c { position: relative; padding: 1.3px } .d { position: absolute; right: 3px; bottom: 10% }
        .e { display: grid; grid-template-columns: 1fr auto } .f { display: inline-block; border: 1px solid }
        .g { overflow: hidden; height: 40.7px } .h { clear: both; margin: 5px auto; width: 70% }
        .a::before { content: 'before' } .c::after { content: attr(title); display: block }
        .e::after { content: ''; width: 9px; height: 9px; display: inline-block }
        .g::before { content: 'x'; position: absolute; top: 0 } .h::after { content: 'g'; display: table }
        .i { display: list-item; list-style: decimal } .j { display: contents }
        .k { background: red; padding: 0 2px; text-transform: capitalize } .l { position: fixed; left: 5px }
        .m { width: min-content } .n { width: fit-content; margin: auto } .o { text-indent: 9px }
        .p { display: table } .q { display: table-cell; vertical-align: middle; height: 30px }
        .r { flex: 1; min-width: 0 } .s { display: inline-flex; flex-direction: column }
        .t { display: none } .u { transform: translate(3px) } .v { font-size: 1.3em }
        .w { container-type: inline-size } .x { container-type: size; height: 50px }
        @container (width < 200px) { .a { display: block } .c { width: 50cqw } .e::before { content: 'e' } }
        @container (height < 90px) { .b { height: 10cqh; float: none } }
    ";

    struct Random(u64);

    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % n as u64).unwrap_or(0)
        }
    }

    /// All there is in a layout, one line per fragment.
    fn describe(tree: &LayoutTree) -> Vec<String> {
        fn walk(fragment: &Fragment, order: &[u32], out: &mut Vec<String>) {
            match fragment {
                Fragment::Box(b) => {
                    out.push(format!(
                        "{:?} {:?} {:?} {:?} {}",
                        b.node,
                        b.border_box,
                        b.style.display,
                        b.style.color,
                        b.rank(order)
                    ));
                    b.children.iter().for_each(|c| walk(c, order, out));
                }
                Fragment::Text(t) => {
                    out.push(format!(
                        "text {} {} {:?} {} {}",
                        t.x,
                        t.y,
                        t.text,
                        t.layout.len(),
                        t.layout.width()
                    ));
                    for d in &t.decorations {
                        out.push(format!("around {:?} {:?}", d.node, d.border_box));
                    }
                    t.boxes.iter().for_each(|c| walk(c, order, out));
                }
            }
            out.push("end".to_owned());
        }
        let mut out = vec![format!("{} {}", tree.width, tree.height)];
        tree.root
            .iter()
            .for_each(|root| walk(root, &tree.order, &mut out));
        let mut grids: Vec<_> = tree.grids.iter().map(|g| format!("{g:?}")).collect();
        grids.sort_unstable();
        out.extend(grids);
        out
    }

    fn mutate(doc: &mut Document, nodes: &mut Vec<NodeId>, random: &mut Random) -> String {
        const CLASSES: &str = "abcdefghijklmnopqrstuvwx";
        const TAGS: [&str; 10] = [
            "p", "div", "span", "li", "table", "td", "img", "slot", "select", "input",
        ];
        let class = |random: &mut Random| {
            let mut one = || {
                let at = random.below(CLASSES.len());
                CLASSES.get(at..=at).unwrap_or_default()
            };
            format!("{} {}", one(), one())
        };
        let node = nodes[random.below(nodes.len())];
        match random.below(13) {
            0..=2 => {
                let class = class(random);
                doc.set_attr(node, "class", &class);
                format!("class {class} on {node:?}")
            }
            3 => {
                let name =
                    ["title", "slot", "name", "colspan", "alt", "id", "data-x"][random.below(7)];
                let value = ["", "2", "word"][random.below(3)];
                doc.set_attr(node, name, value);
                format!("{name}={value} on {node:?}")
            }
            4 => {
                let style = [
                    "",
                    "width: 31.3px",
                    "height: 50%",
                    "margin-top: 4.1px",
                    "transform: none",
                    "color: green",
                ][random.below(6)];
                doc.set_attr(node, "style", style);
                format!("style {style} on {node:?}")
            }
            5..=6 => {
                let new = doc.create_element(TAGS[random.below(10)], Namespace::Html, Vec::new());
                doc.set_attr(new, "class", &class(random));
                let text = doc.create_text("some words here");
                doc.append_child(new, text);
                nodes.push(new);
                let before = doc.children(node).next().filter(|_| random.below(2) == 0);
                doc.insert_before(node, new, before);
                format!("{new:?} into {node:?}")
            }
            7 => {
                doc.detach(node);
                format!("{node:?} out")
            }
            8..=9 => {
                let target = nodes[random.below(nodes.len())];
                if !doc.contains(node, target) {
                    let before = doc.children(target).nth(random.below(3));
                    doc.insert_before(target, node, before.filter(|b| *b != node));
                }
                format!("{node:?} moved to {target:?}")
            }
            10 => {
                let text = doc.children(node).find(|c| doc.text(*c).is_some());
                match text {
                    Some(text) => doc.set_text(text, ["", "t", "longer text"][random.below(3)]),
                    None => doc.insert_text(node, None, "inserted"),
                }
                format!("text in {node:?}")
            }
            _ => {
                match random.below(4) {
                    0 => doc.set_focus(None, 0),
                    1 => {
                        let on = random.below(2) == 0;
                        doc.set_state(node, rutilium_dom::STATE_SELECT_OPEN, on);
                    }
                    caret => doc.set_focus(Some(node), caret - 2),
                }
                format!("state of {node:?}")
            }
        }
    }

    #[test]
    fn a_layout_with_kept_boxes_is_the_full_one() {
        let sheets = [parse_stylesheet(SHEET)];
        let mut text = TextContext::new();
        for seed in 1..=60u64 {
            let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut doc = rutilium_html::parse_document(
                "<!doctype html><body><div class=a><p class=c>one <b class=k>two</b> three</p>\
                 <div class=r><p>four</p></div></div><ol><li>x<li>y</ol><div class=e><p>u</p>\
                 <p class=f>v</p></div><table><tr><td>cell<td>other</table><div class=g>w</div>\
                 <div class=b>float</div><p>text beside the float</p>",
            );
            let mut nodes: Vec<NodeId> = doc
                .descendants(doc.root())
                .filter(|n| {
                    doc.element(*n)
                        .is_some_and(|e| !e.is_html("html") && !e.is_html("body"))
                })
                .collect();
            let (mut styles, mut cache) = (StyleCache::default(), LayoutCache::default());
            for step in 0..40 {
                let mut done = format!("seed {seed} step {step}:");
                if step == 10 || random.below(12) == 0 {
                    let host = nodes[random.below(nodes.len())];
                    if let Some(root) = doc.attach_shadow(host, true) {
                        for tag in ["slot", "p", "slot"] {
                            let node = doc.create_element(tag, Namespace::Html, Vec::new());
                            doc.append_child(root, node);
                            nodes.push(node);
                        }
                    }
                }
                for _ in 0..=random.below(3) {
                    done += " ";
                    done += &mutate(&mut doc, &mut nodes, &mut random);
                }
                // An image that arrives on the way.
                let size = |node: NodeId| {
                    doc.element(node)
                        .filter(|e| {
                            e.is_html("img") && (step > 20 || node.index().is_multiple_of(2))
                        })
                        .map(|_| (20.0, 10.0))
                };
                let mut settle = |styles: &mut StyleCache, cache: &mut LayoutCache| loop {
                    let map = compute_styles_cached(&doc, &sheets, VIEWPORT, None, styles);
                    let tree = layout(&doc, &map, &mut text, VIEWPORT, &size, cache);
                    let sizes = crate::container_sizes(&map, &tree);
                    if !styles.containers_changed(&doc, &map, sizes, None) {
                        break tree;
                    }
                };
                let kept = settle(&mut styles, &mut cache);
                let full = settle(&mut StyleCache::default(), &mut LayoutCache::default());
                let (kept, full) = (describe(&kept), describe(&full));
                if let Some((a, b)) = kept.iter().zip(&full).find(|(a, b)| a != b) {
                    panic!("{done}\nkept {a}\nfull {b}");
                }
                assert_eq!(kept.len(), full.len(), "{done}");
            }
        }
    }
}
