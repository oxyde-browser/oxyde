//! Texte de Rutilium : polices du système, mise en forme (HarfRust), coupure de
//! lignes et bidi, fournis par Parley. Ce crate fixe le type de « pinceau »
//! attaché à chaque suite de glyphes et regroupe les contextes partagés.

pub use parley;

use std::sync::Arc;

pub mod woff;

use parley::fontique::{Blob, FontInfoOverride};
use parley::{FontContext, LayoutContext};

/// Polices de la maquette embarquées dans l'exécutable (licence OFL 1.1, voir
/// `assets/fonts/*/OFL.txt`). Polices variables : un fichier couvre toutes les graisses.
const BUNDLED_FONTS: [&[u8]; 3] = [
    include_bytes!("../../../assets/fonts/inter/Inter.ttf"),
    include_bytes!("../../../assets/fonts/space-grotesk/SpaceGrotesk.ttf"),
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMono.ttf"),
];

/// Enregistre les polices embarquées ; renvoie le nombre de familles ajoutées.
fn register_bundled_fonts(fonts: &mut FontContext) -> usize {
    BUNDLED_FONTS
        .iter()
        .map(|bytes| {
            fonts
                .collection
                .register_fonts(Blob::new(Arc::new(*bytes)), None)
                .len()
        })
        .sum()
}

/// Données attachées à chaque suite de glyphes produite par la mise en page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TextBrush {
    /// Couleur du texte, RGBA non prémultiplié.
    pub color: [u8; 4],
    /// Couleur de fond de la boîte en ligne (alpha nul : aucun fond).
    pub background: [u8; 4],
    /// Index (dans l'arène du document) du nœud qui a produit ce texte.
    pub node: u32,
    /// True if the pointer goes through this text.
    pub inert: bool,
}

/// Mise en page de texte terminée (lignes coupées et alignées).
pub type TextLayout = parley::Layout<TextBrush>;

/// Contextes partagés par toutes les mises en page de texte d'un processus de
/// rendu : base de polices et tampons réutilisables.
pub struct TextContext {
    /// Base de polices (polices du système + polices enregistrées).
    pub fonts: FontContext,
    /// Tampons de mise en page.
    pub layouts: LayoutContext<TextBrush>,
    /// Polices de pages déjà vues, (famille, clé) : vrai si elles sont
    /// enregistrées, faux si elles sont inutilisables.
    web_fonts: std::collections::HashMap<(String, String), bool>,
    /// Shaped paragraphs kept from one layout of the document to the next.
    pub shaped: ShapedCache,
    fonts_version: u64,
}

/// Shaped paragraphs of the current and of the previous layout pass.
///
/// Shaping is by far the most expensive part of laying out text, and a
/// page that reads its geometry between two small changes has the whole
/// document laid out again, with nearly all of its paragraphs unchanged.
/// A paragraph is kept under a key that describes everything it was built
/// from (styles, text, inline boxes); line breaking and alignment are not
/// part of it and are redone on the copy handed out.
///
/// The cache holds two generations: [`ShapedCache::next_pass`] drops what
/// the previous pass did not use, so its size follows the document.
#[derive(Default)]
pub struct ShapedCache {
    current: std::collections::HashMap<String, (TextLayout, String)>,
    previous: std::collections::HashMap<String, (TextLayout, String)>,
}

impl ShapedCache {
    /// Starts a layout pass: what the last pass used stays available,
    /// what it did not use is dropped.
    ///
    /// A pass that shaped little, because whole boxes were taken from the
    /// layout before, says nothing of the other paragraphs: they stay until
    /// about as many were used.
    pub fn next_pass(&mut self) {
        if self.current.len() * 2 >= self.previous.len() {
            self.previous = std::mem::take(&mut self.current);
        }
    }

    /// The paragraph shaped under `key`, before line breaking.
    pub fn get(&mut self, key: &str) -> Option<(TextLayout, String)> {
        if let Some(hit) = self.current.get(key) {
            return Some(hit.clone());
        }
        let (key, hit) = self.previous.remove_entry(key)?;
        let copy = hit.clone();
        self.current.insert(key, hit);
        Some(copy)
    }

    /// Keeps a paragraph shaped under `key`, before line breaking.
    pub fn put(&mut self, key: String, layout: &TextLayout, text: &str) {
        self.current.insert(key, (layout.clone(), text.to_owned()));
    }

    /// Forgets everything: the set of fonts changed.
    pub fn clear(&mut self) {
        self.current.clear();
        self.previous.clear();
    }

    /// Number of paragraphs kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.current.len() + self.previous.len()
    }

    /// True when nothing is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for TextContext {
    fn default() -> Self {
        Self::new()
    }
}

impl TextContext {
    /// A number that changes when a font is added: what was laid out before
    /// may not look the same.
    #[must_use]
    pub fn fonts_version(&self) -> u64 {
        self.fonts_version
    }

    /// Crée les contextes, charge l'index des polices du système et
    /// enregistre les polices embarquées (Inter, Space Grotesk, JetBrains Mono).
    ///
    /// ÉCART CONNU : ces polices sont aussi visibles des pages web, alors que
    /// Chromium réserve ses polices d'interface à l'interface.
    #[must_use]
    pub fn new() -> Self {
        let mut fonts = FontContext::new();
        register_bundled_fonts(&mut fonts);
        Self {
            fonts,
            layouts: LayoutContext::new(),
            web_fonts: std::collections::HashMap::new(),
            shaped: ShapedCache::default(),
            fonts_version: 0,
        }
    }

    /// Enregistre une police téléchargée par une page (`@font-face`) sous le
    /// nom de famille `family`. `key` identifie le fichier (son adresse) : le
    /// même fichier n'est enregistré qu'une fois sous un même nom. Renvoie
    /// `false` si les données ne sont pas une police TrueType ou OpenType.
    ///
    /// Les formats compressés WOFF et WOFF2 sont lus (voir [`woff`]).
    ///
    /// LIMITE CONNUE : la police reste enregistrée pour toutes les pages du
    /// processus.
    pub fn register_web_font(&mut self, family: &str, key: &str, data: &Arc<Vec<u8>>) -> bool {
        // Asked at each layout for each font of the page: the answer comes
        // before anything is unpacked.
        let entry = (family.to_owned(), key.to_owned());
        if let Some(usable) = self.web_fonts.get(&entry) {
            return *usable;
        }
        let usable = self.add_web_font(family, data);
        self.web_fonts.insert(entry, usable);
        usable
    }

    fn add_web_font(&mut self, family: &str, data: &Arc<Vec<u8>>) -> bool {
        // Une police WOFF ou WOFF2 est d'abord remise sous forme sfnt.
        let unpacked;
        let data = if woff::is_woff(data) {
            let Some(sfnt) = woff::decode(data) else {
                return false;
            };
            unpacked = Arc::new(sfnt);
            &unpacked
        } else {
            data
        };
        let sfnt = matches!(
            data.get(..4),
            Some(
                [0, 1, 0, 0]
                    | [b'O', b'T', b'T', b'O']
                    | [b't', b'r', b'u', b'e']
                    | [b't', b't', b'c', b'f']
            )
        );
        if !sfnt {
            return false;
        }
        let info = FontInfoOverride {
            family_name: Some(family),
            width: None,
            style: None,
            weight: None,
            axes: None,
        };
        let added = self
            .fonts
            .collection
            .register_fonts(Blob::new(Arc::clone(data) as _), Some(info));
        if added.is_empty() {
            return false;
        }
        // A new font can change which face any text is shaped with.
        self.shaped.clear();
        self.fonts_version += 1;
        true
    }
}

impl std::fmt::Debug for TextContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextContext").finish_non_exhaustive()
    }
}

/// Construit la valeur CSS `font-family` correspondant à `families`, au format
/// attendu par Parley : noms entre guillemets, mots-clés génériques tels quels.
#[must_use]
pub fn css_font_family(families: &[String]) -> String {
    const GENERIC: &[&str] = &[
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
        "ui-rounded",
        "emoji",
        "math",
        "fangsong",
    ];
    let mut out = String::new();
    for family in families {
        if !out.is_empty() {
            out.push_str(", ");
        }
        let lower = family.to_ascii_lowercase();
        if GENERIC.contains(&lower.as_str()) {
            out.push_str(&lower);
        } else if lower == "-apple-system" || lower == "blinkmacsystemfont" {
            out.push_str("system-ui");
        } else {
            out.push('"');
            out.extend(family.chars().filter(|c| !matches!(c, '"' | '\\')));
            out.push('"');
        }
    }
    if out.is_empty() {
        out.push_str("serif");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_web_fonts_register() {
        let mut cx = TextContext::new();
        for (name, bytes) in [
            ("woff", &include_bytes!("essais/essai.woff")[..]),
            ("woff2", &include_bytes!("essais/essai.woff2")[..]),
        ] {
            let data = Arc::new(bytes.to_vec());
            assert!(cx.register_web_font(name, name, &data), "{name}");
            assert!(cx.fonts.collection.family_id(name).is_some(), "{name}");
        }
        let broken = Arc::new(b"wOF2 en miettes".to_vec());
        assert!(!cx.register_web_font("x", "x", &broken));
        // The answer is kept: the file is not read again.
        let version = cx.fonts_version;
        assert!(!cx.register_web_font("x", "x", &broken));
        assert!(cx.register_web_font("woff", "woff", &broken));
        assert_eq!(cx.fonts_version, version);
    }

    #[test]
    fn bundled_fonts_register_and_are_selected() {
        let mut fonts = FontContext::new();
        assert_eq!(
            register_bundled_fonts(&mut fonts),
            3,
            "une famille par fichier"
        );

        // Une police embarquée demandée par son nom est bien celle utilisée.
        let mut cx = TextContext::new();
        for family in ["Inter", "Space Grotesk", "JetBrains Mono"] {
            let css = css_font_family(&[family.to_owned()]);
            let style = parley::TextStyle {
                font_family: parley::FontFamily::from(css.as_str()),
                font_size: 16.0,
                font_weight: parley::FontWeight::new(600.0),
                ..parley::TextStyle::<TextBrush>::default()
            };
            let mut builder = cx.layouts.tree_builder(&mut cx.fonts, 1.0, true, &style);
            builder.push_text("Rutilium");
            let (mut layout, _) = builder.build();
            layout.break_all_lines(None);
            let line = layout.lines().next().expect("une ligne");
            let run = line.runs().next().expect("une suite de glyphes");
            let used = run.font().data.as_ref();
            assert!(
                BUNDLED_FONTS.contains(&used),
                "{family} doit venir des polices embarquées"
            );
        }
    }

    #[test]
    fn font_family_serialization() {
        let list = [
            "Inter".to_owned(),
            "Segoe \"UI".to_owned(),
            "Sans-Serif".to_owned(),
        ];
        assert_eq!(
            css_font_family(&list),
            "\"Inter\", \"Segoe UI\", sans-serif"
        );
        assert_eq!(css_font_family(&[]), "serif");
    }
}
