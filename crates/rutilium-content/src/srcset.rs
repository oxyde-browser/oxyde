//! Choix de la source d'une image : `srcset`, `sizes` et `<picture>`.
//!
//! Suit « update the image data » de la norme HTML pour ce qui est du choix :
//! les `<source>` d'un `<picture>` sont essayées dans l'ordre (`media`,
//! `type`), puis le `srcset` de l'`<img>`, puis son `src`. Parmi les
//! candidates d'un `srcset`, celle dont la densité est la plus petite au-dessus
//! de celle de l'écran est retenue ; à défaut, la plus dense.
//!
//! Limite : la densité de l'écran est prise égale à 1.

use brookite::Viewport;
use brookite::stylesheet::parse_media_list;
use brookite::syntax::{Token, matching_close, split_top_level, tokenize, trim};
use brookite::values::{Length, fold_calc, parse_length};
use rutilium_dom::{Document, ElementData, NodeId};

/// Densité de l'écran supposée, en pixels d'image par pixel CSS.
const SCREEN_DENSITY: f32 = 1.0;

/// Fenêtre supposée tant que la vraie n'est pas connue (avant la première
/// mise en page) : sans elle, `sizes="50vw"` vaudrait zéro.
const DEFAULT_VIEWPORT: Viewport = Viewport {
    width: 1280.0,
    height: 800.0,
};

/// Nombre maximal de candidates lues dans un `srcset`.
const MAX_CANDIDATES: usize = 64;

/// Source retenue pour une image.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    /// Adresse, telle qu'écrite dans le document.
    pub(crate) url: String,
    /// Pixels d'image par pixel CSS : la taille propre de l'image est
    /// divisée par cette valeur.
    pub(crate) density: f32,
}

/// Ce que dit le descripteur d'une candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Descriptor {
    /// `2x` ; `1x` quand rien n'est écrit.
    Density(f32),
    /// `800w` : largeur de l'image en pixels.
    Width(f32),
}

/// Candidate d'un `srcset`.
#[derive(Clone, Debug, PartialEq)]
struct Candidate<'a> {
    url: &'a str,
    descriptor: Descriptor,
}

/// Vrai si `node` (un `<img>`) dépend de `srcset` ou d'un `<picture>` : sa
/// source peut alors changer avec la fenêtre.
pub(crate) fn is_responsive(doc: &Document, node: NodeId, el: &ElementData) -> bool {
    el.attr("srcset").is_some() || picture_of(doc, node).is_some()
}

/// Source de l'image de l'élément `<img>` `node`, pour une fenêtre de
/// taille `viewport`. `None` si l'élément n'en désigne aucune.
pub(crate) fn choose(
    doc: &Document,
    node: NodeId,
    el: &ElementData,
    viewport: Viewport,
) -> Option<Choice> {
    let viewport = if viewport.width > 0.0 && viewport.height > 0.0 {
        viewport
    } else {
        DEFAULT_VIEWPORT
    };
    if let Some(picture) = picture_of(doc, node) {
        for child in doc.children(picture) {
            if child == node {
                break;
            }
            let Some(source) = doc.element(child).filter(|e| e.is_html("source")) else {
                continue;
            };
            if let Some(choice) = from_source(source, viewport) {
                return Some(choice);
            }
        }
    }
    let src = el.attr("src").map(str::trim).filter(|s| !s.is_empty());
    let mut candidates = el.attr("srcset").map(parse_srcset).unwrap_or_default();
    // Le `src` vaut une candidate `1x`, sauf avec des descripteurs de largeur
    // ou quand une candidate `1x` existe déjà.
    if let Some(src) = src {
        let needed = !candidates.iter().any(|c| match c.descriptor {
            Descriptor::Width(_) => true,
            Descriptor::Density(d) => (d - 1.0).abs() < f32::EPSILON,
        });
        if needed {
            candidates.push(Candidate {
                url: src,
                descriptor: Descriptor::Density(1.0),
            });
        }
    }
    select(&candidates, el.attr("sizes"), viewport).or_else(|| {
        Some(Choice {
            url: src?.to_owned(),
            density: 1.0,
        })
    })
}

/// Le `<picture>` dont `node` est un enfant direct.
fn picture_of(doc: &Document, node: NodeId) -> Option<NodeId> {
    let parent = doc.node(node).parent?;
    doc.element(parent)?.is_html("picture").then_some(parent)
}

/// Source proposée par un `<source>`, si son `media` et son `type`
/// conviennent.
fn from_source(source: &ElementData, viewport: Viewport) -> Option<Choice> {
    let srcset = source.attr("srcset").filter(|s| !s.trim().is_empty())?;
    if let Some(media) = source.attr("media")
        && !parse_media_list(&tokenize(media)).matches(viewport)
    {
        return None;
    }
    if let Some(kind) = source.attr("type")
        && !supported_type(kind)
    {
        return None;
    }
    select(&parse_srcset(srcset), source.attr("sizes"), viewport)
}

/// Vrai si une image de ce type MIME peut être décodée.
fn supported_type(kind: &str) -> bool {
    let essence = kind.split(';').next().unwrap_or_default().trim();
    // Un type vide ne dit rien : la source est gardée.
    essence.is_empty()
        || [
            "image/png",
            "image/jpeg",
            "image/gif",
            "image/webp",
            "image/bmp",
            "image/x-icon",
            "image/vnd.microsoft.icon",
            "image/svg+xml",
        ]
        .iter()
        .any(|known| essence.eq_ignore_ascii_case(known))
}

/// Candidate retenue parmi `candidates`.
fn select(candidates: &[Candidate<'_>], sizes: Option<&str>, viewport: Viewport) -> Option<Choice> {
    let source_size = candidates
        .iter()
        .any(|c| matches!(c.descriptor, Descriptor::Width(_)))
        .then(|| source_size(sizes, viewport));
    let mut best: Option<(&str, f32)> = None;
    for candidate in candidates {
        let density = match (candidate.descriptor, source_size) {
            (Descriptor::Density(d), _) => d,
            // Une largeur d'affichage nulle : toute image suffit, la plus
            // petite l'emporte.
            (Descriptor::Width(w), Some(size)) if size > 0.0 => w / size,
            (Descriptor::Width(w), _) => SCREEN_DENSITY + w,
        };
        let better = match best {
            None => true,
            Some((_, current)) => {
                if current >= SCREEN_DENSITY {
                    density >= SCREEN_DENSITY && density < current
                } else {
                    density > current
                }
            }
        };
        if better {
            best = Some((candidate.url, density));
        }
    }
    let (url, density) = best?;
    // Sans largeur d'affichage, la densité calculée plus haut n'était qu'un
    // rang : l'image garde sa taille.
    let density = if source_size.is_some_and(|size| size <= 0.0) {
        1.0
    } else {
        density
    };
    Some(Choice {
        url: url.to_owned(),
        density,
    })
}

/// Analyse un attribut `srcset`. Une candidate mal écrite est écartée, les
/// autres gardées.
fn parse_srcset(input: &str) -> Vec<Candidate<'_>> {
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C');
    let mut out = Vec::new();
    let mut rest = input;
    loop {
        rest = rest.trim_start_matches(|c: char| is_space(c) || c == ',');
        if rest.is_empty() || out.len() >= MAX_CANDIDATES {
            return out;
        }
        let end = rest.find(is_space).unwrap_or(rest.len());
        let (url, after) = rest.split_at(end);
        // Une adresse suivie d'une virgule sans blanc : pas de descripteur.
        let trimmed = url.trim_end_matches(',');
        let (url, descriptors, after) = if trimmed.len() < url.len() {
            (trimmed, "", after)
        } else {
            // Les descripteurs vont jusqu'à la prochaine virgule hors
            // parenthèses.
            let mut depth = 0usize;
            let stop = after
                .char_indices()
                .find(|&(_, c)| {
                    match c {
                        '(' => depth += 1,
                        ')' => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    c == ',' && depth == 0
                })
                .map_or(after.len(), |(i, _)| i);
            (url, &after[..stop], &after[stop..])
        };
        rest = after;
        if let Some(descriptor) = parse_descriptors(descriptors)
            && !url.is_empty()
        {
            out.push(Candidate { url, descriptor });
        }
    }
}

/// Descripteurs d'une candidate ; `None` s'ils sont invalides.
fn parse_descriptors(text: &str) -> Option<Descriptor> {
    let mut width = None;
    let mut density = None;
    let mut height = false;
    for word in text.split_ascii_whitespace() {
        let (cut, _) = word.char_indices().last()?;
        let (number, unit) = word.split_at(cut);
        match unit {
            // Entier strictement positif, sans signe.
            "w" if width.is_none() && number.bytes().all(|b| b.is_ascii_digit()) => {
                let value: f32 = number.parse().ok()?;
                width = (value > 0.0).then_some(value);
                width?;
            }
            "x" if density.is_none() && !number.starts_with('+') => {
                let value: f32 = number.parse().ok()?;
                density = (value.is_finite() && value >= 0.0).then_some(value);
                density?;
            }
            // Réservé : admis seulement à côté d'une largeur.
            "h" if !height && number.bytes().all(|b| b.is_ascii_digit()) && !number.is_empty() => {
                height = true;
            }
            _ => return None,
        }
    }
    match (width, density, height) {
        (Some(_), Some(_), _) | (None, _, true) => None,
        (Some(w), None, _) => Some(Descriptor::Width(w)),
        (None, Some(d), false) => Some(Descriptor::Density(d)),
        (None, None, false) => Some(Descriptor::Density(1.0)),
    }
}

/// Largeur d'affichage annoncée par l'attribut `sizes`, en pixels CSS ;
/// `100vw` à défaut.
fn source_size(sizes: Option<&str>, viewport: Viewport) -> f32 {
    let tokens = tokenize(sizes.unwrap_or_default());
    for entry in split_top_level(&tokens, &Token::Comma) {
        let entry = trim(entry);
        let Some((condition, length)) = split_size_entry(entry) else {
            continue;
        };
        let Some(width) = size_length(length, viewport) else {
            continue;
        };
        if condition.is_empty() || parse_media_list(condition).matches(viewport) {
            return width;
        }
    }
    viewport.width
}

/// Sépare une entrée de `sizes` en condition média et longueur : la
/// longueur est sa dernière valeur (un jeton, ou une fonction entière).
fn split_size_entry(entry: &[Token]) -> Option<(&[Token], &[Token])> {
    let last = entry.len().checked_sub(1)?;
    let start = if matches!(entry[last], Token::CloseParen) {
        (0..last)
            .rev()
            .find(|&i| matches!(entry[i], Token::Function(_)) && matching_close(entry, i) == last)?
    } else {
        last
    };
    Some((trim(&entry[..start]), &entry[start..]))
}

/// Valeur en pixels d'une longueur de `sizes` ; `None` si ce n'en est pas
/// une (`auto`, pourcentage).
fn size_length(tokens: &[Token], viewport: Viewport) -> Option<f32> {
    // Comme dans une requête média, em et rem valent la taille initiale.
    const EM: f32 = 16.0;
    let folded = fold_calc(tokens)?;
    let [token] = folded.as_slice() else {
        return None;
    };
    let px = match parse_length(token)? {
        Length::Px(v) => v,
        Length::Em(v) | Length::Rem(v) => v * EM,
        Length::Vw(v) => v * viewport.width / 100.0,
        Length::Vh(v) => v * viewport.height / 100.0,
        Length::Percent(_) => return None,
        Length::Math(id) => id.evaluate(EM, EM, (viewport.width, viewport.height))?,
        Length::Calc(linear) => {
            if linear.has_percent {
                return None;
            }
            linear.px
                + (linear.em + linear.rem) * EM
                + linear.vw * viewport.width / 100.0
                + linear.vh * viewport.height / 100.0
        }
    };
    Some(px.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Viewport = Viewport {
        width: 1000.0,
        height: 800.0,
    };

    fn chosen(html: &str, viewport: Viewport) -> Option<Choice> {
        let doc = rutilium_html::parse_document(html);
        let node = doc.find_html_element(doc.root(), "img")?;
        choose(&doc, node, doc.element(node)?, viewport)
    }

    fn url(html: &str) -> String {
        chosen(html, WINDOW).map(|c| c.url).unwrap_or_default()
    }

    #[test]
    fn srcset_is_split_into_candidates() {
        let parsed =
            parse_srcset("a.png, b.png 2x,c.png 640w ,d, e.png 1.5x, f.png 3q, g,h.png 2x");
        let seen: Vec<(&str, Descriptor)> = parsed.iter().map(|c| (c.url, c.descriptor)).collect();
        assert_eq!(
            seen,
            vec![
                ("a.png", Descriptor::Density(1.0)),
                ("b.png", Descriptor::Density(2.0)),
                ("c.png", Descriptor::Width(640.0)),
                ("d", Descriptor::Density(1.0)),
                ("e.png", Descriptor::Density(1.5)),
                // `f.png 3q` est écartée ; `g,h.png` est une seule adresse.
                ("g,h.png", Descriptor::Density(2.0)),
            ]
        );
        assert!(parse_srcset("a 1x 2x, b 10w 2x, c 20h, d -1x, e 0w, f 1.5w").is_empty());
        assert_eq!(parse_srcset("a 10w 20h").len(), 1);
        assert_eq!(parse_srcset("data:image/png;base64,AAAA 2x").len(), 1);
    }

    #[test]
    fn density_candidates_follow_the_screen() {
        // Écran de densité 1 : la candidate 1x, où qu'elle soit.
        assert_eq!(
            url("<img srcset='grand.png 2x, petit.png 1x'>"),
            "petit.png"
        );
        // Le `src` vaut la candidate 1x manquante.
        assert_eq!(
            url("<img src='base.png' srcset='grand.png 2x'>"),
            "base.png"
        );
        // Aucune ne suffit : la plus dense.
        assert_eq!(url("<img srcset='a.png 0.25x, b.png 0.5x'>"), "b.png");
        // Pas de `srcset` : le `src`.
        assert_eq!(url("<img src='seul.png'>"), "seul.png");
        assert_eq!(chosen("<img alt='rien'>", WINDOW), None);
        let dense = chosen("<img srcset='a.png 2x'>", WINDOW).expect("candidate");
        assert_eq!((dense.url.as_str(), dense.density), ("a.png", 2.0));
    }

    #[test]
    fn width_candidates_follow_sizes() {
        let html = |sizes: &str| {
            format!("<img src='repli.png' srcset='s.png 400w, m.png 800w, l.png 1600w' {sizes}>")
        };
        // Sans `sizes` : 100vw, soit 1000 px ; 1600w est la première qui suffit.
        let full = chosen(&html(""), WINDOW).expect("candidate");
        assert_eq!((full.url.as_str(), full.density), ("l.png", 1.6));
        assert_eq!(url(&html("sizes='50vw'")), "m.png");
        assert_eq!(
            url(&html("sizes='(max-width: 600px) 100vw, 300px'")),
            "s.png"
        );
        assert_eq!(
            url(&html(
                "sizes='(min-width: 600px) calc(50vw + 400px), 100px'"
            )),
            "l.png"
        );
        // Une entrée illisible est passée ; le `src` n'est pas candidat.
        assert_eq!(url(&html("sizes='auto, 25em'")), "s.png");
        // Fenêtre étroite : la même page prend une image plus petite.
        let narrow = Viewport {
            width: 360.0,
            height: 640.0,
        };
        let small = chosen(&html(""), narrow).expect("candidate");
        assert_eq!(small.url, "s.png");
        // Fenêtre pas encore connue : une fenêtre ordinaire est supposée.
        let unknown = Viewport {
            width: 0.0,
            height: 0.0,
        };
        assert_eq!(chosen(&html(""), unknown).expect("candidate").url, "l.png");
    }

    #[test]
    fn picture_sources_are_tried_in_order() {
        let html = "<picture>\
            <source srcset='a.avif' type='image/avif'>\
            <source srcset='large.webp' media='(min-width: 1200px)' type='image/webp'>\
            <source srcset='moyen.webp 1x, moyen2.webp 2x' type='image/webp'>\
            <img src='repli.jpg'>\
            <source srcset='trop-tard.png'>\
            </picture>";
        assert_eq!(url(html), "moyen.webp");
        let wide = Viewport {
            width: 1400.0,
            height: 800.0,
        };
        assert_eq!(chosen(html, wide).expect("source").url, "large.webp");
        // Aucune source ne convient : l'`<img>` décide.
        assert_eq!(
            url("<picture><source srcset='a.avif' type='image/avif'>\
                 <source src='ignore.png'><img src='repli.jpg'></picture>"),
            "repli.jpg"
        );
        // Un `<source>` hors d'un `<picture>` ne compte pas.
        assert_eq!(
            url("<div><source srcset='a.png'><img src='repli.jpg'></div>"),
            "repli.jpg"
        );
    }
}
