# Compiler

## Ce qu'il faut

- Windows (seule cible aujourd'hui ; Linux, macOS et Android sont à la feuille de route).
- Rust 1.90 ou plus récent, installé par `rustup`.
- `cargo-deny` pour la vérification des dépendances : `cargo install cargo-deny`.

Aucun compilateur C ou C++ n'est nécessaire : le projet n'a pas de dépendance C compilée.

## Construire et lancer

```bash
cargo build --release -p rutilium
cargo run --release -p rutilium -- https://example.com
```

## Vérifications

Les quatre commandes qu'une modification doit passer :

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

Elles sont aujourd'hui lancées à la main : l'intégration continue est à la feuille de route.

## Suites de conformité

Les suites ne sont pas versionnées dans le dépôt : elles se clonent dans `vendor/`.

```bash
# test262, cloné dans vendor/test262
cargo run -p anatase-test262 --release -- --publier

# Web Platform Tests, clonés dans vendor/wpt
cargo run -p rutilium-wpt --release -- --publier dom
cargo run -p rutilium-wpt --release -- --ref --publier css
```

`--publier` réécrit le rapport correspondant dans `conformance/`. Les dossiers de WPT
nécessaires et l'option `--journal`, qui sert à comparer deux exécutions, sont décrits dans
`conformance/README.md`.

## Bancs d'essai

```bash
cargo run -p rutilium-bench --release -- tout --publier
```

Le rapport est écrit dans `docs/BANCS.md`, les mesures brutes dans `bench/resultats/`.
