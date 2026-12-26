# Conformance

This directory tracks the gap between Rutilium and the web standards. The goal is behavior
identical to Chromium; progress is measured with the public suites, not by eye.

## Test suites

| Suite | Target crate | Status |
|---|---|---|
| html5lib-tests (tokenizer, tree-construction) | `rutilium-html` | **not wired yet** — `--dump-dom` already produces the expected format |
| css-parsing-tests | `brookite` | not wired yet |
| Web Platform Tests, `dom/` directory | `rutilium-dom`, `rutilium-content` | **wired**: 540 fully passing test files out of 774 (69.8%); detail in [wpt.md](wpt.md); tracking of the DOM core migration in [wpt-dom-core.md](wpt-dom-core.md) |
| Web Platform Tests, `custom-elements/` and `shadow-dom/` directories | `rutilium-dom`, `rutilium-content` | **wired**: 65 fully passing files out of 599 (10.9%), 2,857 subtests out of 5,591; detail in [wpt-composants.md](wpt-composants.md) |
| Web Platform Tests, layout (flex, grid, positioning, tables, sizing, CSS 2, CSSOM View) | `brookite`, `rutilium-layout` | **wired** for `testharness.js` tests: 587 fully passing files out of 2,269 (25.9%); detail in [wpt-css.md](wpt-css.md) |
| Web Platform Tests, reference tests of `css/` (image comparison) | `brookite`, `rutilium-layout`, `rutilium-paint`, `rutilium-gpu` | **wired**: 3,485 tests passed out of 7,210 (48.3%), including 81 on a single-color page; 7 fail without having been compared, their reference not being in the local copy; detail in [wpt-reference.md](wpt-reference.md) |
| Web Platform Tests, transforms, transitions and animations | `brookite`, `rutilium-layout`, `rutilium-content` | **wired** for `testharness.js` tests: 70 fully passing files out of 363 (19.3%); detail in [wpt-animations.md](wpt-animations.md) |
| Web Platform Tests, `url/` directory | `rutilium-content` | **wired**: 16 fully passing files out of 34; detail in [wpt-url.md](wpt-url.md) |
| Web Platform Tests, `encoding/` directory | `rutilium-html`, `rutilium-content` | **wired**: 44 fully passing files out of 153 (all encodings are read; encoders other than UTF-8 are missing); detail in [wpt-encoding.md](wpt-encoding.md) |
| Web Platform Tests, `html/` directory | `rutilium-html`, `rutilium-content` | **wired**: 2,398 fully passing files out of 7,308 (32.8%); detail in [wpt-html.md](wpt-html.md) |
| Reference sites (50 common sites) | the whole browser | **measured** by hand on screenshots: 19 readable home pages and 13 partial out of 50 (15 November 2026); detail in [sites.md](sites.md) |
| test262 | `anatase` | **wired**: 48,501 tests passed out of 48,795 (99.4%), detail by directory in [test262.md](test262.md) |

For the suites that do not run yet, no pass rate can be announced: only the unit tests of
each crate (`cargo test --workspace`) cover them.

DOM coverage (members of the Web IDL interfaces actually available to scripts) is measured
by `cargo run -p rutilium -- --dom-coverage` and published in [dom.md](dom.md): 329 members
out of 342 (96.2%). It says that a member exists, not that it is conformant.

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

This list predates the recent work on styles, layout and scripts and has not been fully
reviewed since: some items below are no longer true. The [roadmap](../docs/FEUILLE-DE-ROUTE.md)
and the reports above are the reference for what works today.

### HTML parsing (`rutilium-html`)
- Named character references: about 300 names out of 2,231.
- "Script data escaped" states of the tokenizer missing.
- `<template>` treated as an ordinary element; `<frameset>` ignored.
- Quirks mode detection limited to the most common public identifiers.
- No depth limit when parsing (Blink: 512); layout, for its part, is bounded.
- Encodings: UTF-8, UTF-16 and the single-byte encodings of the standard (HTTP header, byte order mark, `<meta charset>`, `windows-1252` fallback); no multi-byte encodings (`Shift_JIS`, `EUC-JP`, `Big5`, `EUC-KR`, `GBK`, `gb18030`, `ISO-2022-JP`).

### Style (`brookite`)
- Supported properties: `display`, `color`, `background-color`, `font-*`, `line-height`,
  `text-align`, `white-space`, `text-decoration-line`, `margin`, `padding`, `border`,
  `border-radius` (uniform), `width`/`height` and their min/max, `box-sizing`, `list-style-type`.
- No `var()`, `calc()`, pseudo-elements, `@import`, `@font-face`, `@supports`, `@keyframes`.
- `:hover`, `:focus`, `:active` never match.
- No rule index: cost proportional to elements × rules.

### Layout (`rutilium-layout`)
- `flex` and `grid` laid out as blocks.
- Tables: cells of equal width.
- No floats or positioning.
- Margin collapsing between siblings only.
- No border or padding on inline boxes.
- Percentage heights treated as `auto`.

### Painting and rendering
- Images: `srcset`, `sizes` and `<picture>` choose the source for a screen of density 1; no `object-fit`, no AVIF; `currentSrc` returns the `src`; animated images reduced to their first frame.
- No gradients, shadows or `z-index`.
- Dotted and dashed borders painted solid.

### Network (`sagenite`)
- No HTTP/3, cache, cookies, connection reuse or decompression.
- DNS resolution by the system.

### Browser
- A single process, no sandbox.
- JavaScript: see the dedicated section below.
- Address bar: no partial selection or cursor placement with the mouse.
- Pinned tabs, spaces and closed tabs are not kept between two sessions.
- The fonts embedded for the interface (Inter, Space Grotesk, JetBrains Mono) are also visible to web pages; Chromium reserves its own for the interface.
- Accessibility: only the chrome is exposed; a web page appears as a document without a detailed tree.
- The Settings button is inactive (screen planned for milestone 7).

### JavaScript (`anatase`) and scriptable DOM
- Missing from the language: dynamic `import()`,
  `Proxy`, tagged templates, `with`. Unsupported syntax is
  refused with an explicit error.
- `eval` and `Function` always evaluate in the global scope: `eval` does not see the
  caller's local variables. Strict mode (`"use strict"`) is not distinguished.
- Modules: `import` and `export` in all their static forms, live bindings,
  cycles, `import.meta.url`. No top-level `await` or import attributes;
  assigning to an imported binding is ignored instead of throwing `TypeError`; two `export *`
  that provide the same name are not reported as ambiguous. In a page, the whole graph is
  loaded before execution, without CORS checks, and a "bare" specifier (`"lodash"`) is not
  resolved (no import map).
- `BigInt`: arbitrary-precision arithmetic written for Rutilium, bounded to 2^22 bits
  (beyond that, `RangeError`).
- Typed arrays, `ArrayBuffer` (resizable, transferable, immutable), `DataView`,
  `SharedArrayBuffer` and `Atomics` pass all their tests. In a page, the promise of
  `Atomics.waitAsync` settles at the end of the next task: nothing wakes an idle page yet,
  and there are no workers to share a buffer with.
- `Array`: generic methods (any object with a length); `Symbol.species` and
  `Symbol.isConcatSpreadable` are not consulted.
- `Symbol`: `Symbol.toPrimitive` and `Symbol.hasInstance` exist but are not consulted by
  conversions or by `instanceof`.
- Iteration: `for…of`, destructuring and `...` follow `Symbol.iterator`, except for arrays,
  `Map` and `Set`, walked directly (redefining their `Symbol.iterator` has no effect); an
  iterator abandoned in the middle of a loop does not receive a call to `return()`.
- Generators: `return()` does not run pending `finally` blocks; `yield*` does not pass the
  values of `next(v)` or `throw()` to the delegated generator; default arguments are
  evaluated at the first `next()`; recursive generators nested beyond about sixty levels
  throw `RangeError`.
- Regular expressions: backtracking engine written for Rutilium (named groups, including
  with the same name in distinct alternatives, backreferences, lookahead and lookbehind
  assertions, `(?ims-ims:…)` modifiers, flags `d g i m s u v y`). `\p{…}` relies on the
  ICU4X tables, in Unicode 18, whereas the test262 suite used targets Unicode 17: 91 of its
  tests fail on characters whose properties changed between the two versions. With `v`, the
  string properties `RGI_Emoji`, `RGI_Emoji_Flag_Sequence` and `RGI_Emoji_ZWJ_Sequence` are
  missing (no tables). Text is walked by code points even without `u`: a `.` takes a whole
  surrogate pair there. Case insensitivity in Unicode mode approximates simple case folding
  by the lowercase of the uppercase. A search that is too costly (pattern with exponential
  cost) throws `RangeError`.
- Async generators and `for await`: same limits as generators for `return()` and `yield*`;
  an iterator abandoned by `break` does not receive a call to `return()`.
- `Promise`: `then`, `catch`, `finally`, `resolve`, `reject`, `all`, `allSettled`, `any`,
  `race`; no subclasses (static methods ignore `this`), nor `withResolvers`, nor `try`. A
  rejection without a handler is reported in the console at the end of the task.
- Strings stored in UTF-8: lengths and indexes counted in UTF-16 units, but a lone
  surrogate cannot be represented.
- `Date`: the local time zone is not consulted (local time is UTC time,
  `getTimezoneOffset()` is 0); `Date.parse` only recognizes the ISO format and the formats
  of `toString` and `toUTCString`. No `Intl`.
- Interpreter only (no just-in-time compilation); non-generational mark-and-sweep garbage
  collector. A script is interrupted after 200 million instructions.
- DOM: `getElementById`, `querySelector(All)`, creation/insertion/removal of nodes,
  `textContent`, `innerHTML`, attributes, `classList`, `style`, events with propagation
  (`click`, `load`), `setTimeout`/`setInterval`. The interfaces (prototypes, constructors
  `Node`, `Element`…, constants, arity and dispatch of operations) are generated by
  `rutilium-bindings` from the Web IDL files of `crates/rutilium-content/idl/`; the body of
  operations and the attributes remain written by hand, without converting arguments
  according to their IDL types. The IDL files are partial transcriptions of the standards:
  specific HTML elements (`HTMLAnchorElement`…) and `Window` are not in them yet, so that
  all HTML elements are plain `HTMLElement`s.
- `fetch`: `GET` only, without request headers or body; the response is read in one block
  (`status`, `ok`, `headers.get/has`, `text()`, `json()`). Same-origin policy: a response
  from another origin is only handed to the script if it carries
  `Access-Control-Allow-Origin: *` or the page's origin; the request carries no `Origin`
  header, there is neither a preflight request (`OPTIONS`) nor cookies. Protocols other
  than `http` and `https` are refused to scripts.
- No `XMLHttpRequest`, no navigation through `location`, no `getBoundingClientRect`, no
  keyboard events or forms.
- `type=module` scripts run after classic scripts; `defer` and `async` run in document
  order, like classic scripts.
