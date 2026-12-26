# Conformance and measurements

Rutilium's goal is behavior identical to Chromium's. Progress is measured with the public
suites, not by eye, and every report is versioned in the repository.

## Where to read the figures

| Measurement | Report in the repository |
|---|---|
| test262 (ECMAScript) | `conformance/test262.md` |
| Web Platform Tests, `dom/` | `conformance/wpt.md` |
| Web Platform Tests, `html/` | `conformance/wpt-html.md` |
| Web Platform Tests, CSS layout | `conformance/wpt-css.md` |
| Web Platform Tests, reference tests (image comparison) | `conformance/wpt-reference.md` |
| Web Platform Tests, transforms and animations | `conformance/wpt-animations.md` |
| Web Platform Tests, `custom-elements/` and `shadow-dom/` | `conformance/wpt-composants.md` |
| Web Platform Tests, `url/` and `encoding/` | `conformance/wpt-url.md`, `conformance/wpt-encoding.md` |
| DOM coverage | `conformance/dom.md` |
| 50 common sites | `conformance/sites.md` |
| Internal performance, TLS, privacy | `docs/BANCS.md` |
| Comparison with other browsers (method; nothing is measured there yet) | `bench/comparaisons.md` |

The README of the repository gives the current summary.

## How to read these figures

- **test262**: a test only passes if it passes in both strict and non-strict mode. No test is
  excluded: those that require a missing feature fail.
- **Web Platform Tests**: two rates are published. The subtest rate overestimates
  conformance, because a file that crashes makes no subtest fail; the rate of fully passing
  files is the more honest one, and it is the one the README quotes.
- **Reference tests**: a pass says that the test and its reference are drawn the same way,
  not that the drawing is right. Passes on a single-color page are counted separately.
- **DOM coverage**: it says that a member exists, not that it conforms.
- **Reference sites**: the home page is loaded off-screen and judged by hand on a screenshot
  (readable, partial, empty, error, wall, timeout). Signing in and the main action of each
  site are not tried yet.

## Rules

- No figure is estimated or taken from elsewhere. A benchmark that does not run is recorded
  as such.
- A published rate does not regress: a change that loses a passing test is fixed before being
  merged.
- A roadmap item is only ticked with its measurement.
