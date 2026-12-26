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

use brookite::{ComputedStyle, ContentItem, PseudoElement, StyleMap, Viewport};
use rutilium_dom::{Document, ElementData, Namespace, NodeId};
use rutilium_layout::{IntrinsicSize, LayoutTree};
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
/// réel, avec les styles qui vont avec. `None` s'il n'y en a aucun.
fn materialize(doc: &Document, styles: &StyleMap) -> Option<(Document, StyleMap)> {
    if !styles.has_pseudo() {
        return None;
    }
    let mut copy = doc.clone();
    let mut added: Vec<(NodeId, Arc<ComputedStyle>)> = Vec::new();
    // Le parcours suit le document d'origine : la copie change en chemin.
    for host in doc.descendants(doc.root()) {
        let Some(el) = doc.element(host).filter(|el| accepts_content(el)) else {
            continue;
        };
        if doc.shadow_root(host).is_some() {
            continue;
        }
        for which in [PseudoElement::Before, PseudoElement::After] {
            let Some(style) = styles.pseudo(host, which) else {
                continue;
            };
            let Some(items) = style.content.as_deref() else {
                continue;
            };
            // Un nom qu'aucune règle ne désigne ; le style est fourni à part.
            let node = copy.create_element("rutilium-contenu", Namespace::None, Vec::new());
            let text = content_text(items, el);
            if !text.is_empty() {
                let leaf = copy.create_text(&text);
                copy.append_child(node, leaf);
            }
            match which {
                PseudoElement::Before => {
                    let first = copy.children(host).next();
                    copy.insert_before(host, node, first);
                }
                PseudoElement::After => copy.append_child(host, node),
            }
            added.push((node, Arc::clone(style)));
        }
    }
    if added.is_empty() {
        return None;
    }
    let extended = styles.with_nodes(copy.len(), &added);
    Some((copy, extended))
}

/// Met en page `doc`, contenu généré compris. Les boîtes des
/// pseudo-éléments sont anonymes dans l'arbre rendu : aucun nœud de l'arbre
/// n'est étranger à `doc`.
pub(crate) fn layout(
    doc: &Document,
    styles: &StyleMap,
    text: &mut TextContext,
    viewport: Viewport,
    intrinsic: IntrinsicSize<'_>,
) -> LayoutTree {
    let Some((copy, extended)) = materialize(doc, styles) else {
        return rutilium_layout::layout_document(doc, styles, text, viewport, intrinsic);
    };
    let known = doc.len();
    // Un nœud ajouté à la copie n'a pas de taille propre, et `intrinsic` ne
    // connaît que les nœuds de `doc`.
    let guarded = |node: NodeId| (node.index() < known).then(|| intrinsic(node)).flatten();
    let mut tree = rutilium_layout::layout_document(&copy, &extended, text, viewport, &guarded);
    tree.forget_nodes_from(known);
    tree
}
