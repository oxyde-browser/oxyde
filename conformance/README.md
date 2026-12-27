# Conformance

This directory tracks the gap between Rutilium and the web standards. The goal is behavior
identical to Chromium; progress is measured with the public suites, not by eye.

## Test suites

| Suite | Target crate | Status |
|---|---|---|
| html5lib-tests (tokenizer, tree-construction) | `rutilium-html` | **not wired yet** — `--dump-dom` already produces the expected format |
| css-parsing-tests | `brookite` | not wired yet |
| Web Platform Tests, `dom/` directory | `rutilium-dom`, `rutilium-content` | **wired**: 544 fully passing test files out of 774 (70.3%); detail in [wpt.md](wpt.md); tracking of the DOM core migration in [wpt-dom-core.md](wpt-dom-core.md) |
| Web Platform Tests, `custom-elements/` and `shadow-dom/` directories | `rutilium-dom`, `rutilium-content` | **wired**: 94 fully passing files out of 599 (15.7%), 3,446 subtests out of 14,080; detail in [wpt-composants.md](wpt-composants.md) |
| Web Platform Tests, layout (flex, grid, positioning, tables, sizing, CSS 2, CSSOM View) | `brookite`, `rutilium-layout` | **wired** for `testharness.js` tests: 612 fully passing files out of 2,364 (25.9%); detail in [wpt-css.md](wpt-css.md) |
| Web Platform Tests, reference tests of `css/` (image comparison) | `brookite`, `rutilium-layout`, `rutilium-paint`, `rutilium-gpu` | **wired**: 5,696 tests passed out of 11,487 (49.6%), including 65 on a single-color page; 2 fail without having been compared, their reference not being in the local copy; the run covers the whole of `css/CSS2` and of the layout, transform, transition and animation directories; detail in [wpt-reference.md](wpt-reference.md) |
| Web Platform Tests, transforms, transitions and animations | `brookite`, `rutilium-layout`, `rutilium-content` | **wired** for `testharness.js` tests: 80 fully passing files out of 387 (20.7%); detail in [wpt-animations.md](wpt-animations.md) |
| Web Platform Tests, `url/` directory | `rutilium-content` | **wired**: 17 fully passing files out of 35; detail in [wpt-url.md](wpt-url.md) |
| Web Platform Tests, `encoding/` directory | `rutilium-html`, `rutilium-content` | **wired**: 46 fully passing files out of 155 (all encodings are read; encoders other than UTF-8 are missing); detail in [wpt-encoding.md](wpt-encoding.md) |
| Web Platform Tests, `html/` directory | `rutilium-html`, `rutilium-content` | **wired**: 2,694 fully passing files out of 7,610 (35.4%); detail in [wpt-html.md](wpt-html.md) |
| Reference sites (50 common sites) | the whole browser | **measured** by hand on screenshots: 19 readable home pages and 13 partial out of 50 (15 November 2026); detail in [sites.md](sites.md) |
| test262 | `anatase` | **wired**: 48,501 tests passed out of 48,795 (99.4%), detail by directory in [test262.md](test262.md) |

For the suites that do not run yet, no pass rate can be announced: only the unit tests of
each crate (`cargo test --workspace`) cover them.

DOM coverage (members of the Web IDL interfaces actually available to scripts) is measured
by `cargo run -p rutilium -- --dom-coverage` and published in [dom.md](dom.md): 336 members
out of 342 (98.2%). It says that a member exists, not that it is conformant.

The Web Platform Tests are launched with `cargo run -p rutilium-wpt --release -- --publier dom`
after cloning `web-platform-tests/wpt` into `vendor/wpt` (not versioned; the `resources`,
`common` and `dom` directories are enough; the reference tests of `css/` also require
`css/reference` and `css/CSS2/reference`). `--journal file` writes one line per subtest, to
compare two runs: no passing subtest may be lost. Reference tests are launched with `--ref`
(`cargo run -p rutilium-wpt --release -- --ref --publier css`): each page is drawn through
the screenshot path, with Vello's computation stages done by the processor so that two runs
give the same image. What is missing most: frames (`<iframe>`, one global object per
document), namespaces and `Attr` nodes, tests driven by WebDriver (`testdriver.js`),
`Observable`.

test262 is launched with `cargo run -p anatase-test262 --release -- --publier` after cloning
the suite into `vendor/test262` (not versioned). The published rate must never regress.

## Known gaps

Gaps are not listed by hand here any more: a hand-kept list went stale as fast as the code
moved. They are read from what is measured and from the roadmap.

- **What remains to be done**: the unticked items of the [roadmap](../docs/FEUILLE-DE-ROUTE.md),
  step by step. Its "Known debts not to forget" section lists the shortcuts taken on the way.
- **JavaScript**: 294 test262 tests out of 48,795 fail. The directories furthest from 100% are
  `built-ins/AbstractModuleSource` (0 out of 8), `built-ins/encodeURI` and
  `built-ins/encodeURIComponent` (26 out of 31 each) and `built-ins/RegExp` (1,773 out of
  1,879); every directory is in [test262.md](test262.md). The engine is an interpreter only:
  its speed is measured in [bench/moteur-js.md](../bench/moteur-js.md).
- **DOM**: the six members of the described interfaces that scripts do not find are named at
  the end of [dom.md](dom.md). Each `wpt*.md` report ends with the list of its files that do
  not fully pass, with the cause the harness gives.
- **Layout and painting**: about half of the `css/` reference tests run do not pass
  ([wpt-reference.md](wpt-reference.md)), and about a quarter of the layout `testharness.js`
  files fully pass ([wpt-css.md](wpt-css.md)).
- **Real sites**: 19 home pages out of 50 were readable at the last published measure;
  [sites.md](sites.md) says what blocks the others, by order of frequency.
- **Public benchmarks**: none runs to the end yet ([bench/comparaisons.md](../bench/comparaisons.md)).
