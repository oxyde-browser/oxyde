//! Banc des extensions WebAssembly (issue #80) : ce que coûtent, sur
//! wasmi, le démarrage d'une instance et le passage de la frontière entre
//! l'extension et le DOM core.

use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

use rutilium_dom::Document;
use rutilium_ext::{Access, Capabilities, Extension, Limits};

use crate::chaines::time;

/// Appels hôtes par mesure de débit.
const CALLS: u32 = 100_000;

/// Module du banc : `setup` crée un élément et le garde ; chaque autre
/// export passe `CALLS` fois la frontière.
fn module() -> String {
    format!(
        r#"(module
          (import "rutilium_dom" "document" (func $document (result i64)))
          (import "rutilium_dom" "create_element" (func $create (param i32 i32) (result i64)))
          (import "rutilium_dom" "append_child" (func $append (param i64 i64) (result i32)))
          (import "rutilium_dom" "set_attribute"
            (func $set (param i64 i32 i32 i32 i32) (result i32)))
          (import "rutilium_dom" "release" (func $release (param i64) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "div")
          (data (i32.const 16) "class")
          (data (i32.const 32) "ext")
          (global $kept (mut i64) (i64.const 0))
          (func (export "setup")
            (global.set $kept (call $create (i32.const 0) (i32.const 3)))
            (drop (call $append (call $document) (global.get $kept))))
          ;; La boucle seule, sans appel hôte : ce qu'il faut retrancher.
          (func (export "empty") (local $i i32)
            (loop $next
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $next (i32.lt_u (local.get $i) (i32.const {CALLS})))))
          ;; L'appel hôte le plus court : un handle refusé.
          (func (export "refused") (local $i i32)
            (loop $next
              (drop (call $release (i64.const -1)))
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $next (i32.lt_u (local.get $i) (i32.const {CALLS})))))
          ;; Un handle donné puis rendu.
          (func (export "handles") (local $i i32)
            (loop $next
              (drop (call $release (call $document)))
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $next (i32.lt_u (local.get $i) (i32.const {CALLS})))))
          ;; Une vraie mutation : deux chaînes lues, un attribut posé.
          (func (export "attributes") (local $i i32)
            (loop $next
              (drop (call $set (global.get $kept)
                (i32.const 16) (i32.const 5) (i32.const 32) (i32.const 3)))
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $next (i32.lt_u (local.get $i) (i32.const {CALLS})))))
          ;; Un nœud créé, inséré, son handle rendu.
          (func (export "nodes") (local $i i32) (local $el i64)
            (loop $next
              (local.set $el (call $create (i32.const 0) (i32.const 3)))
              (drop (call $append (global.get $kept) (local.get $el)))
              (drop (call $release (local.get $el)))
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $next (i32.lt_u (local.get $i) (i32.const {CALLS}))))))"#
    )
}

/// Module de `functions` fonctions qui ne servent pas, pour le démarrage.
fn large_module(functions: usize) -> String {
    let mut out = String::from("(module (memory (export \"memory\") 1)\n");
    for index in 0..functions {
        let _ = writeln!(
            out,
            "(func $f{index} (param i32) (result i32) \
             (i32.mul (i32.add (local.get 0) (i32.const {index})) (i32.const 3)))"
        );
    }
    out.push_str("(func (export \"run\")))");
    out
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
        "# Extensions WebAssembly sur wasmi\n\n\
         ## Démarrage\n\n\
         De l'octet reçu à l'instance prête : validation, traduction, liaison des fonctions \
         hôtes, instanciation. Temps médian.\n\n\
         | Module | Taille | Démarrage |\n|---|---|---|\n",
    );
    let limits = Limits::default();
    let mut modules = vec![("banc (5 imports, 6 fonctions)".to_owned(), module())];
    for functions in [1_000, 10_000] {
        modules.push((format!("{functions} fonctions"), large_module(functions)));
    }
    for (label, source) in &modules {
        let Ok(wasm) = wat::parse_str(source) else {
            let _ = writeln!(out, "| {label} | module refusé | |");
            continue;
        };
        let startup = time(|| {
            let _ = black_box(Extension::load(black_box(&wasm), limits, Capabilities::DOM));
        });
        let _ = writeln!(
            out,
            "| {label} | {} octets | {} |",
            wasm.len(),
            duration(startup)
        );
    }

    let _ = write!(
        out,
        "\n## Appels hôtes\n\n\
         {CALLS} passages de la frontière par appel de l'export ; la boucle vide est \
         retranchée du coût par passage.\n\n\
         | Export | Ce que fait un passage | Par passage | Passages par seconde |\n\
         |---|---|---|---|\n"
    );
    let Ok(wasm) = wat::parse_str(module()) else {
        return out;
    };
    let Ok(mut ext) = Extension::load(&wasm, limits, Capabilities::DOM) else {
        return out;
    };
    let mut doc = Document::new();
    let _ = ext.call(&mut doc, Access::ReadWrite, "setup");
    let mut once = |name: &str| {
        // Une mesure : `nodes` fait grossir le document à chaque appel.
        let start = Instant::now();
        let outcome = ext.call(&mut doc, Access::ReadWrite, name);
        let elapsed = start.elapsed().as_nanos() as f64;
        outcome.map(|()| elapsed / f64::from(CALLS))
    };
    let empty = (0..5)
        .filter_map(|_| once("empty").ok())
        .fold(f64::INFINITY, f64::min);
    for (name, what) in [
        ("refused", "`release` d'un handle refusé"),
        ("handles", "`document` puis `release`"),
        ("attributes", "`set_attribute`, deux chaînes lues"),
        ("nodes", "`create_element`, `append_child`, `release`"),
    ] {
        let best = (0..5)
            .filter_map(|_| once(name).ok())
            .fold(f64::INFINITY, f64::min);
        if best.is_finite() {
            let each = (best - empty).max(0.0);
            let _ = writeln!(
                out,
                "| `{name}` | {what} | {} | {:.1} millions |",
                duration(each),
                1_000.0 / each.max(0.001)
            );
        } else {
            let _ = writeln!(out, "| `{name}` | {what} | appel refusé | |");
        }
    }
    let _ = writeln!(
        out,
        "\nBoucle vide : {} par tour. Carburant par appel : {}.",
        duration(empty),
        limits.fuel_per_call
    );
    out
}
