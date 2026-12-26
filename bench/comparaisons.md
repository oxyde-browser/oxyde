# Rutilium against other browsers

This document will receive Rutilium's results on public benchmarks, next to those of the
established browsers and of the other independent engines, in particular those written in
Rust. **Nothing is measured in it yet**: today Rutilium does not run any of these benchmarks
to the end. Empty cells stay empty as long as a real measurement does not fill them; no
figure is estimated or taken from elsewhere.

The plan that leads there is step R of the [roadmap](../docs/FEUILLE-DE-ROUTE.md).

## Benchmarks selected

| Benchmark | What it measures | What it requires from Rutilium |
|---|---|---|
| [Speedometer 3](https://browserbench.org/Speedometer3.0/) | the responsiveness of real web applications (to-do lists, editors, charts): DOM, style, layout, JavaScript together | input in pages, custom elements, `canvas`, SVG, frames |
| [JetStream](https://browserbench.org/JetStream/) | the throughput of JavaScript and WebAssembly on heavy programs | WebAssembly, workers, JIT |
| [MotionMark](https://browserbench.org/MotionMark/) | graphics rendering: how many animated elements at 60 frames per second | 2D `canvas`, SVG, composited transforms and animations |
| [ApexMark](https://apexmark.tech/fr/) | the device as seen from the browser: processor, graphics card, WebGPU, memory | workers, WebAssembly, WebGL, WebGPU |
| [WebXPRT 4](https://www.principledtechnologies.com/benchmarkxprt/webxprt/) | everyday tasks (photo editing, spreadsheet, encryption) | `canvas`, WebAssembly, workers |
| [Basemark Web 3.0](https://web.basemark.com/) | an overview: DOM, CSS, `canvas`, WebGL | WebGL, `canvas` |

Speedometer is the benchmark that most resembles real use: it is the one that counts first.
ApexMark still calls itself experimental, and its method may change; its results will
therefore be dated and accompanied by its version.

## Browsers compared

Two groups, because they do not answer the same question.

**The established browsers** say where the bar is. Chrome, Edge, Opera, Brave and Vivaldi
share the same engine (Blink and V8, from Chromium): their scores are close, and the gap
between them mostly measures their settings and additions. Firefox has its own.

| Browser | Rendering engine | JavaScript engine |
|---|---|---|
| Chrome | Blink | V8 |
| Edge | Blink | V8 |
| Opera | Blink | V8 |
| Brave | Blink | V8 |
| Vivaldi | Blink | V8 |
| Firefox | Gecko (style and compositing in Rust: Stylo, WebRender) | SpiderMonkey |

Safari (WebKit, JavaScriptCore) does not exist on Windows: it will join the table with the
macOS port.

**The independent engines** are Rutilium's real competitors: projects that write an engine
instead of reusing Chromium. It is against them that the comparison says the most.

| Project | Language | What it is |
|---|---|---|
| [Servo](https://servo.org/) | Rust | rendering engine born at Mozilla, today at the Linux Foundation Europe; its JavaScript engine is SpiderMonkey, in C++ |
| [Verso](https://github.com/versotile-org/verso) | Rust | browser built on Servo |
| [Blitz](https://github.com/DioxusLabs/blitz) | Rust | HTML and CSS engine without JavaScript: comparable on layout only |
| [Gosub](https://gosub.io/) | Rust | complete engine, at an early stage |
| [Ladybird](https://ladybird.org/) | C++ | fully independent engine; not Rust, but the same ambition |

Rutilium seems to be the only one of these projects whose JavaScript engine is also written
in Rust and without C or C++ dependencies; this is to be checked project by project before
writing it anywhere other than in this document. The state of these projects changes fast:
the list is to be reviewed at each measurement, and an abandoned project leaves the table.

## Method

For a comparison to be worth something:

- **Same machine, same day** for all browsers; the model, the processor, the graphics card,
  the memory and the version of Windows are noted with the results.
- **On mains power**, with no other program open, window of the same size, fresh profile,
  without extensions; built-in blockers (Brave, Opera, Vivaldi) left at their original
  setting, and that setting noted.
- **Five runs** per benchmark and per browser; the median and the gap between the lowest and
  the highest are published.
- **Exact versions** of each browser and of each benchmark; for independent engines, the
  version or the commit of the pre-release tried.
- A benchmark that a browser does not finish is noted "does not finish", with the reason; a
  partial score is never published as a score. The rule applies to Rutilium as to the others.
- Previous results stay in `bench/resultats/`: a figure must not go back from one version
  to the next without an explanation.

## Results

Machine, date and versions: to be filled in at the first measurement. **No cell is
measured.**

### Against the established browsers

| Benchmark | Rutilium | Chrome | Edge | Opera | Brave | Vivaldi | Firefox | Rutilium / best |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Speedometer 3 | — | — | — | — | — | — | — | — |
| JetStream | — | — | — | — | — | — | — | — |
| MotionMark | — | — | — | — | — | — | — | — |
| ApexMark | — | — | — | — | — | — | — | — |
| WebXPRT 4 | — | — | — | — | — | — | — | — |
| Basemark Web 3.0 | — | — | — | — | — | — | — | — |

### Against the independent engines

| Benchmark | Rutilium | Servo | Verso | Gosub | Ladybird | Blitz |
|---|---:|---:|---:|---:|---:|---:|
| Speedometer 3 | — | — | — | — | — | not applicable |
| JetStream | — | — | — | — | — | not applicable |
| MotionMark | — | — | — | — | — | — |
| ApexMark | — | — | — | — | — | not applicable |
| WebXPRT 4 | — | — | — | — | — | not applicable |
| Basemark Web 3.0 | — | — | — | — | — | — |

Blitz does not run JavaScript: the benchmarks that depend on it do not concern it.

### Conformance, for the same engines

A fast engine that displays badly gains nothing: speed is read next to conformance.

| Suite | Rutilium | Servo | Gosub | Ladybird |
|---|---:|---:|---:|---:|
| test262 (JavaScript) | 99.4% | — | — | — |
| Web Platform Tests | see [conformance/](../conformance/README.md) | — | — | — |

Rutilium's figure is measured on its `language`, `built-ins` and `annexB` directories
([conformance/test262.md](../conformance/test262.md)). Those of the other projects will be
taken from their own public dashboards, with the date and the link, checking that they cover
the same scope; otherwise the cell will say so.

Rutilium does not run any of the speed benchmarks to the end today: this is a deduction
from what the engine lacks, not the result of a trial. The first task of step R is to launch
each benchmark in each browser and to note where it stops.

## Targets for version 1.0

| Benchmark | Target |
|---|---|
| Speedometer 3 | at least half the score of the best established browser on the same machine |
| JetStream | at least a third |
| MotionMark | at least half |
| ApexMark, WebXPRT 4, Basemark Web 3.0 | finished without error, scores published |

A relative target is added: **ahead of all the independent engines written in Rust** on
each benchmark that one of them finishes.

These thresholds are proposals. They are deliberately below parity: the engines on the other
side have more than fifteen years of optimization, and an honest figure that is kept is
worth more than a promise.
