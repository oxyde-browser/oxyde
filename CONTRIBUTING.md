# Contributing to Rutilium

Thank you for wanting to help. Rutilium is a young project. Its documentation, pull requests
and discussions are in English.

## Before you start

- The task list is [docs/FEUILLE-DE-ROUTE.md](docs/FEUILLE-DE-ROUTE.md), part 3. Its items are
  listed in the order in which to do them.
- For work that takes more than a day, open an issue first to talk about it: this avoids two
  people working on the same item.
- For a security vulnerability, do not open a public issue: see [SECURITY.md](SECURITY.md).

## Setting up

Windows, Rust 1.90 or later, and `cargo-deny` (`cargo install cargo-deny`). No C compiler is
needed.

```bash
cargo run -p rutilium -- tests/pages/demo.html
```

## Code rules

- **100% Rust**: no dependency that compiles C or C++. `cargo deny check` rejects the others;
  a new dependency is justified in the PR.
- **No `unsafe`**, except in `rutilium-sandbox` and `rutilium-platform`, which call Win32 and
  where every block carries its justification.
- **Whatever comes from the network or from another process is hostile**: lengths are checked
  before allocating, malformed input never panics, recursion is bounded.
- **What has no effect is not shown**: no setting or button without an effect.
- The known gaps of a crate are recorded in its header, under "LIMITES CONNUES".

## Checks

Before each PR:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Measurements

A change that touches a measured area re-runs its suite and includes the regenerated report
from `conformance/`:

| Area | Command |
|---|---|
| `anatase` | `cargo run -p anatase-test262 --release -- --publier` |
| DOM, HTML | `cargo run -p rutilium-wpt --release -- --publier dom` (or `html`, `url`, `encoding`) |
| CSS, layout, painting | `cargo run -p rutilium-wpt --release -- --ref --publier css` |
| performance | `cargo run -p rutilium-bench --release -- tout --publier` |

The suites are cloned into `vendor/` (not versioned), as explained in
[conformance/README.md](conformance/README.md). Two rules:

- **no suite regresses**: a passing test that fails after the change is fixed before merging
  (`--journal` is there to compare two runs);
- **no figure is estimated**: what has not been measured is not written down.

## Branches, commits and PRs

- One branch per topic, named after the roadmap step: `etape-i-svg`, `etape-h-websocket`.
- Commits that say what changes, prefixed with the step or the area.
- One PR per branch, into `main`. Stacked PRs are merged in order, from the base to the top.
- The PR says what changes, what was measured before and after, and what remains. If a
  roadmap item is done, the PR ticks it, with its measurement.
- A user-visible change adds a line to [CHANGELOG.md](CHANGELOG.md), under "Unreleased".

## License

By contributing, you agree that your contribution is distributed under the project's license,
3-clause BSD ([LICENSE](LICENSE)).
