# Building

## What you need

- Windows (the only target today; macOS, Linux and mobile systems are on the roadmap).
- Rust 1.90 or later, installed through `rustup`.
- `cargo-deny` for the dependency check: `cargo install cargo-deny`.

No C or C++ compiler is needed: the project has no compiled C dependency.

## Build and run

```bash
cargo build --release -p rutilium
cargo run --release -p rutilium -- https://example.com
```

## Checks

The four commands a change must pass:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Conformance suites

The suites are not versioned in the repository: they are cloned into `vendor/`.

```bash
# test262, cloned into vendor/test262
cargo run -p anatase-test262 --release -- --publier

# Web Platform Tests, cloned into vendor/wpt
cargo run -p rutilium-wpt --release -- --publier dom
cargo run -p rutilium-wpt --release -- --ref --publier css
```

`--publier` ("publish") rewrites the corresponding report in `conformance/`. The WPT folders
that are needed and the `--journal` option, used to compare two runs, are described in
`conformance/README.md`.

## Benchmarks

```bash
cargo run -p rutilium-bench --release -- tout --publier
```

The report is written to `docs/BANCS.md`, the raw measurements to `bench/resultats/`.
