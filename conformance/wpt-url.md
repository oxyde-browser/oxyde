# Web Platform Tests

Produced by `cargo run --release -p rutilium-wpt -- --publier url`, on the
`web-platform-tests/wpt` suite placed in `vendor/wpt`. Only the `testharness.js` tests
meant for a window are run; a file is "fully passing" when the harness
completes and all its subtests pass.

**Subtests passed: 8046 / 10683 (75.3%)** — fully passing files: 17 / 35 (48.6%).

The subtest rate overestimates conformance: a file that crashes or that the harness
gives up on reports no subtest, so it makes none fail. The file rate is the more
honest of the two.

| Directory | Files passing | Subtests passed |
|---|---:|---:|
| `url` | 17 / 35 | 8046 / 10683 (75.3%) |

## Files not fully passing

| File | Subtests | Cause |
|---|---:|---|
| `url/IdnaTestV2.any.js` | 1919 / 2676 |  |
| `url/a-element-origin-xhtml.xhtml` | 464 / 471 |  |
| `url/a-element-origin.html` | 464 / 471 |  |
| `url/a-element-xhtml.xhtml` | 622 / 989 |  |
| `url/a-element.html` | 623 / 990 |  |
| `url/data-uri-fragment.html` | 0 / 1 | harness: harness timeout exceeded |
| `url/failure.html` | 487 / 1387 |  |
| `url/idlharness.any.js` | 0 / 1 |  |
| `url/javascript-urls.window.js` | 0 / 6 | harness: harness timeout exceeded |
| `url/percent-encoding.window.js` | 1 / 19 |  |
| `url/toascii.window.js` | 721 / 784 |  |
| `url/url-constructor.any.js` | 932 / 991 |  |
| `url/url-origin.any.js` | 465 / 472 |  |
| `url/url-setters-a-area.window.js` | 533 / 569 |  |
| `url/url-setters.any.js` | 264 / 285 |  |
| `url/urlencoded-parser.any.js` | 88 / 105 |  |
| `url/urlsearchparams-constructor.any.js` | 31 / 32 |  |
| `url/urlsearchparams-delete.any.js` | 6 / 8 |  |
