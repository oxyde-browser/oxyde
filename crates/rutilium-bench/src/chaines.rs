//! Banc des chaînes du DOM (issue #66) : ce que coûte la conversion des
//! décalages UTF-16, que voit JavaScript, vers le texte UTF-8 que stocke le
//! DOM core, sur les opérations `CharacterData`.
//!
//! Trois façons de lire cinq unités près de la fin d'un nœud de texte :
//! l'opération du core telle qu'elle est écrite, une conversion par parcours
//! (sans transcodage ni allocation de tout le texte), et une tranche par
//! décalages en octets, comme le ferait une extension Wasm qui parle UTF-8.

use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

use rutilium_dom::Document;

/// Tailles de texte mesurées, en caractères.
const SIZES: [usize; 3] = [1_000, 64_000, 1_000_000];

/// Durée visée de chaque mesure, en nanosecondes.
const TARGET_NS: u128 = 60_000_000;

/// Temps médian d'un appel de `operation`, en nanosecondes.
pub(crate) fn time(mut operation: impl FnMut()) -> f64 {
    // Nombre de répétitions qui remplit la durée visée.
    let mut rounds: u32 = 1;
    loop {
        let start = Instant::now();
        for _ in 0..rounds {
            operation();
        }
        let elapsed = start.elapsed().as_nanos();
        if elapsed >= TARGET_NS / 5 || rounds >= 1 << 24 {
            break;
        }
        rounds = rounds.saturating_mul(4);
    }
    let mut samples: Vec<f64> = (0..5)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..rounds {
                operation();
            }
            start.elapsed().as_nanos() as f64 / f64::from(rounds)
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// Décalage en octets de l'unité UTF-16 `offset` de `text`, par parcours.
fn byte_offset(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, c) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += c.len_utf16();
    }
    text.len()
}

fn duration(ns: f64) -> String {
    if ns >= 1_000_000.0 {
        format!("{:.2} ms", ns / 1_000_000.0)
    } else if ns >= 1_000.0 {
        format!("{:.1} µs", ns / 1_000.0)
    } else {
        format!("{ns:.0} ns")
    }
}

/// Mesure et rend le rapport, en Markdown.
pub(crate) fn rapport() -> String {
    let mut out = String::from(
        "# Chaînes du DOM : coût des décalages UTF-16\n\n\
         Lecture de cinq unités, et insertion d'un caractère, dix unités avant la fin d'un \
         nœud de texte. Temps médian par appel.\n\n\
         | Texte | Caractères | `substringData` du core | Conversion par parcours | \
         Tranche par octets | `replaceData` du core | Insertion par octets |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for (label, unit) in [
        ("ASCII", "a"),
        ("accentué", "é"),
        ("hors du plan de base", "😀"),
    ] {
        for size in SIZES {
            let text = unit.repeat(size);
            let units = text.encode_utf16().count();
            let offset = units - 10;
            let mut doc = Document::new();
            let node = doc.create_text(&text);
            let core_read = time(|| {
                let _ = black_box(doc.substring_character_data(
                    node,
                    black_box(u32::try_from(offset).unwrap_or(u32::MAX)),
                    5,
                ));
            });
            let scan_read = time(|| {
                let start = byte_offset(&text, black_box(offset));
                let end = start + byte_offset(&text[start..], 5);
                black_box(text[start..end].to_owned());
            });
            let start = byte_offset(&text, offset);
            let end = start + byte_offset(&text[start..], 5);
            let byte_read = time(|| {
                black_box(text[black_box(start)..black_box(end)].to_owned());
            });
            // Insertion puis retrait, pour que le texte garde sa taille.
            let position = u32::try_from(offset).unwrap_or(u32::MAX);
            let core_write = time(|| {
                let _ = doc.replace_character_data(node, position, 0, "x");
                let _ = doc.replace_character_data(node, position, 1, "");
            }) / 2.0;
            let mut owned = text.clone();
            let byte_write = time(|| {
                owned.insert(black_box(start), 'x');
                owned.remove(black_box(start));
            }) / 2.0;
            let _ = writeln!(
                out,
                "| {label} | {size} | {} | {} | {} | {} | {} |",
                duration(core_read),
                duration(scan_read),
                duration(byte_read),
                duration(core_write),
                duration(byte_write),
            );
        }
    }
    out
}
