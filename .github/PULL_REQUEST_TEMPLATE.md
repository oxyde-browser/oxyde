## What changes

<!-- In a few lines: what, and why. Roadmap step or issue concerned. -->

## Measurements

<!-- Suites re-run and result before -> after (test262, WPT, sites, benchmarks). "Not applicable" if nothing measured is touched. -->

## Checks

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cargo deny check`
- [ ] No passing conformance test is lost
- [ ] Roadmap and `CHANGELOG.md` updated if needed

## What remains

<!-- Known limitations of this PR, deferred work. -->
