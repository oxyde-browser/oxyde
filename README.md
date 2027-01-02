<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/rutilium/rutilium-logo-fond-sombre.svg">
    <img src="assets/logos/rutilium/rutilium-logo.svg" alt="Rutilium" width="300">
  </picture>
</h1>

A web browser written in Rust, from the HTML parser to the JavaScript engine: every block of
Chromium's architecture (Blink, V8, cc, //net…) is rewritten in Rust, using Rust libraries
only. Current target: Windows.

![Main window in split view](docs/fenetre-principale.png)

> **Rutilium is under development and is not yet a daily-driver browser.**
> Many real-world sites do not render correctly yet, cookies do not survive a restart and the
> sandbox is not finished. Do not use it for sensitive data. See
> [Where Rutilium stands](#where-rutilium-stands) and [Warnings](#warnings).

## What sets it apart

- **100% Rust**: no compiled C or C++ dependency. The only exceptions are the system APIs
  called through `windows-rs` / `windows-sys`. `cargo deny check` enforces the rule
  ([deny.toml](deny.toml)) for the Windows target.
- **`unsafe` forbidden** in 20 crates out of 22 (`unsafe_code = "forbid"`). The two
  exceptions, `rutilium-sandbox` and `rutilium-platform`, call Win32 and justify every block.
- **A home-grown JavaScript engine**, `anatase`: parser, register-based bytecode, interpreter,
  garbage collector, modules, regular expressions, `Temporal`.
- **One renderer process per tab**, locked to a site and started inside a Windows sandbox;
  a separate network process.
- **Measured figures, never estimates**: progress is read from the public test suites
  (test262, Web Platform Tests), not judged by eye. A benchmark that does not run is reported
  as such.

## Where Rutilium stands

Measurements published in this repository, as of the date of each report:

| Measurement | Result | Details |
|---|---|---|
| test262 (ECMAScript conformance) | 48,501 tests passed out of 48,795 (99.4%) | [conformance/test262.md](conformance/test262.md) |
| Web Platform Tests, `dom/` | 544 fully passing files out of 774 (70.3%) | [conformance/wpt.md](conformance/wpt.md) |
| Web Platform Tests, `html/` | 2,694 files out of 7,610 (35.4%) | [conformance/wpt-html.md](conformance/wpt-html.md) |
| Web Platform Tests, CSS layout | 612 files out of 2,364 (25.9%) | [conformance/wpt-css.md](conformance/wpt-css.md) |
| Web Platform Tests, `css/` reference tests (image comparison) | 5,696 tests out of 11,487 (49.6%) | [conformance/wpt-reference.md](conformance/wpt-reference.md) |
| Web Platform Tests, transforms, transitions, animations | 80 files out of 387 (20.7%) | [conformance/wpt-animations.md](conformance/wpt-animations.md) |
| Web Platform Tests, `custom-elements/` and `shadow-dom/` | 94 files out of 599 (15.7%) | [conformance/wpt-composants.md](conformance/wpt-composants.md) |
| Web Platform Tests, `url/` | 17 files out of 35 (48.6%) | [conformance/wpt-url.md](conformance/wpt-url.md) |
| Web Platform Tests, `encoding/` | 46 files out of 155 (29.7%) | [conformance/wpt-encoding.md](conformance/wpt-encoding.md) |
| DOM coverage (members of the interfaces described by Rutilium's IDL) | 336 out of 342 (98.2%) | [conformance/dom.md](conformance/dom.md) |
| 50 common sites, home page judged on a screenshot | 19 readable, 13 partial (15 November 2026) | [conformance/sites.md](conformance/sites.md) |
| TLS against badssl.com | 19 checks compliant out of 19 | [docs/BANCS.md](docs/BANCS.md) |
| Request headers sent (privacy) | 8 checks compliant out of 8 | [docs/BANCS.md](docs/BANCS.md) |

For the Web Platform Tests, the rate counts the files in which every subtest passes: it is the
stricter of the two published rates. Rutilium does not yet complete any of the public
performance benchmarks (Speedometer, JetStream, MotionMark); the planned comparison method is
described in [bench/comparaisons.md](bench/comparaisons.md).

What works today, in short:

- **Pages**: HTML, CSS, layout (block, flex, grid, tables, floats, positioning), SVG, PNG /
  JPEG / WebP / GIF images, forms, frames, classic scripts and modules, `fetch` and
  `XMLHttpRequest`. Fidelity is what the rates above measure.
- **Browser**: tabs, pinned tabs, spaces, split view, vertical or horizontal tabs, history,
  bookmarks, settings, command palette, find in page, private browsing, session restore,
  "This tab crashed" screen.
- **Network**: HTTP/1.1, HTTP/2, TLS, in-memory cookies.

What is missing, and in which order it will be done: [docs/FEUILLE-DE-ROUTE.md](docs/FEUILLE-DE-ROUTE.md),
part 3. It defines three milestones (alpha, beta, 1.0); alpha has not been reached yet.

## Try it

You need Windows and Rust 1.90 or later. From a checkout of this repository:

```bash
cargo run --release -p rutilium -- https://example.com
```

Split view and a pinned tab:

```bash
cargo run -p rutilium -- tests/pages/demo.html --split https://example.com --pin https://docs.rs
```

Off-screen rendering (a screenshot of the window, or of the page alone with `--page-only`):

```bash
cargo run -p rutilium -- --screenshot capture.png --size 1440x900 tests/pages/demo.html
```

Keyboard shortcuts, the other command-line options and the profile are described in the wiki:
[Usage](docs/wiki/Usage.md). Published versions, once there are any, are under the
[Releases](../../releases) tab; their notes are in [CHANGELOG.md](CHANGELOG.md).

| | |
|---|---|
| ![New tab](docs/nouvel-onglet.png) | ![Scripted page](docs/page-scriptee.png) |

## Architecture

One crate per Chromium block. The rendering pipeline of a page:

```
bytes ─ sagenite ─▶ rutilium-html ─▶ rutilium-dom ─▶ brookite ─▶ rutilium-layout ─▶ rutilium-paint ─▶ rutilium-gpu
        (//net)     (parser)         (tree)          (cascade)   (LayoutNG)         (display list)    (Vello, wgpu,
                                                                 + rutilium-text                       Direct3D 12)
                                                                   (Parley)
```

| Crate | Role | Chromium equivalent |
|---|---|---|
| `rutilium` | executable: window, tabs, spaces, loading, accessibility | `chrome/` |
| `rutilium-ui` | browser interface | Views |
| `rutilium-content` | page: from HTML to the display list, images, DOM exposed to scripts | `content/renderer` |
| `sagenite` | HTTP/1.1, HTTP/2, TLS, cookies | `//net`, BoringSSL |
| `rutilium-html` | WHATWG tokenizer and tree construction | Blink's HTML parser |
| `rutilium-dom` | arena-based node tree | Blink's DOM |
| `brookite` | syntax, selectors, cascade | Blink's style engine |
| `rutilium-layout` | layout | LayoutNG |
| `rutilium-text` | fonts, shaping, line breaking (Parley, HarfRust, ICU4X) | HarfBuzz, ICU |
| `rutilium-paint` | display list | Blink's paint |
| `rutilium-gpu` | rasterization (Vello on wgpu) | Skia, Dawn |
| `rutilium-webgl` | WebGL 1 and 2, drawn by the processor | ANGLE, SwiftShader |
| `rutilium-compositor` | scroll tree, compositing | cc, Viz |
| `anatase` | JavaScript engine | V8 (Ignition, Irregexp) |
| `rutilium-bindings` | Web IDL bindings generator | Blink's bindings |
| `rutilium-ext` | host binding for WebAssembly extensions: node handles and DOM errors | — |
| `rutilium-ipc` | typed messages between processes | Mojo |
| `rutilium-sandbox` | Windows sandbox for the renderer and network processes | `//sandbox/win` |
| `rutilium-storage` | on-disk profile: session, history, bookmarks, settings | `//components/sessions`, `history`, `bookmarks`, `prefs` |
| `rutilium-platform` | system abstraction | `//ui/base`, `//base` |
| `anatase-test262` | test262 runner | V8's `test262` |
| `rutilium-wpt` | Web Platform Tests runner | `wptrunner` |
| `rutilium-bench` | benchmarks and the published report | Telemetry |

More detail: [Architecture](docs/wiki/Architecture.md) in the wiki, and the header of each
crate ("LIMITES CONNUES", its known limitations).

## Warnings

- **Incomplete sandbox**: renderer processes run with a restricted token, low integrity and a
  job object, but not yet inside an `AppContainer`; frames of the page's site share its
  process, where only the script engine keeps their origins apart, and frames from another
  site are not loaded yet; there is no GPU process.
- **TLS**: the `rustls-rustcrypto` cryptography provider is an unaudited pre-release, chosen to
  stay in pure Rust. Revocation is checked through the certificate revocation list (CRL) for
  the server certificate only, not for its intermediates, and it soft-fails: if the list is
  missing, too slow or unreadable, the connection is accepted.
- **Nothing is encrypted on disk**: the profile (session, history, bookmarks, settings) is
  made of text files in `%LOCALAPPDATA%\Rutilium\Profil`. Two windows on the same profile
  overwrite each other. Cookies stay in memory and are lost on exit.
- **No automatic updates**: a pre-release does not fix itself.
- **Idle CPU with an AMD driver**: on Radeon (driver 26.10.1), an internal thread of the
  graphics driver keeps one core busy permanently after a few presented frames; the cause is
  not understood.

To report a vulnerability: [SECURITY.md](SECURITY.md).

## Contributing

The checks to pass before any PR:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

The way of working (branches, measurements, rules) is in [CONTRIBUTING.md](CONTRIBUTING.md).
The benchmarks are re-run with `cargo run -p rutilium-bench --release -- tout --publier`
([docs/BANCS.md](docs/BANCS.md)); the conformance suites, as described in
[conformance/README.md](conformance/README.md).

## Licenses

Rutilium is distributed under the 3-clause BSD license ([LICENSE](LICENSE)).

The Inter, Space Grotesk and JetBrains Mono fonts, embedded in the executable from
`assets/fonts/`, come from the `google/fonts` repository and are distributed under the SIL
Open Font License 1.1 (text in each folder, `OFL.txt`).
