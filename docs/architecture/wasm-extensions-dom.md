# Wasm extensions and native DOM API

Architecture specification: how Rutilium's extensions, written in WebAssembly, read and modify
the DOM of pages without going through JavaScript, and what this imposes on the DOM, the event
loop and the bindings.

The work is tracked in the GitHub issues listed in [part 4](#4-work-to-do). The state of the
repository at the time of writing, and what separates it from this target, is in
[part 5](#5-starting-point-in-the-repository).

## 1. Decisions made

- Extensions written in **WebAssembly** (Zed's model), not in JS as in Chrome/Edge.
- Embedded Wasm runtime, with a preference for **wasmi** on the extension side.
- **Home-made JS engine** (`anatase`, a rewrite of V8 in Rust), needed for compatibility with
  the existing web.
- DOM = **tree in Rust**, owned by the browser, with **two entry points**: JS (pages) and Wasm
  (extensions), plus the HTML parser and the editor.
- Extensions can read and modify the DOM of **any JS site**, like Chrome's content scripts,
  without an intermediate JS layer.

## 2. Target features

### 2.1 Native DOM API for Wasm

- Direct call `Wasm → Rust host function → DOM`, without JS glue (unlike wasm-bindgen in
  Chrome/Firefox).
- **UTF-8** strings without transcoding if the DOM stores UTF-8.
- `NodeId` **handles** (`u32` + generation) in a slab on the host side: no shared GC, stale
  handle detectable.
- Interface in **WIT / Component Model** (`resource node`, `borrow<node>`), with bindings
  generated for several languages.
- **Batch API**: command buffer in linear memory, applied in a single call.
- Errors exposed as `result<_, dom-error>`.

WIT example:

```wit
interface dom {
  resource node {
    query-selector: func(sel: string) -> option<node>;
    set-text: func(text: string);
    set-attribute: func(name: string, value: string);
    append-child: func(child: borrow<node>);
  }
  document: func() -> node;
}
```

### 2.2 Capability-based security

- An extension only accesses the interfaces provided at instantiation: without `network`, no
  request is possible, by construction.
- Fine-grained permissions, for example "read the DOM of domain X, without writing". This is
  stricter than Manifest V3.
- **Wasm ↔ JS engine bridge** (`window.*`, functions of the page): **separate** capability,
  opt-in.
- **Closed shadow DOM** accessible to extensions (equivalent of
  `chrome.dom.openOrClosedShadowRoot`), behind a permission.
- *Isolated world* style isolation; received events expose `isTrusted`.
- Installation from a public repository link.

### 2.3 JS + Wasm consistency

**Golden rule: a single mutation path.** JS, Wasm, the parser and the editor go through the
same functions of the core (`insert`, `remove`, `set_attribute`…), which implement the
algorithms of the DOM spec. Bindings never touch the tree.

| Layer | Guarantees |
|---|---|
| DOM core | Tree invariants (`HierarchyRequestError`…), `MutationRecord` queue, updating of `Range` / `NodeList` / live `HTMLCollection` / `NodeIterator`, custom element reactions, style/layout invalidation, event dispatch |
| Event loop | Order and atomicity; one Wasm task = one task; microtask checkpoint after each task; a single thread modifies the DOM |
| JS bindings | Wrapper cache (one node = one JS object), integration with the JS GC, exceptions |
| Wasm bindings | Handle slab + generations, permissions per extension and per domain, error conversion |

Architecture test: if a binding contains DOM logic, something has leaked from the core.

### 2.4 Runtimes

- **wasmi** (interpreter) for extensions: instant startup, lightweight.
- The **Wasm of web pages** requires a JIT/AOT runtime (Wasmtime/Cranelift style) or a tiered
  runtime.

## 3. Risks

| Risk | Countermeasure |
|---|---|
| **Reentrancy / `RefCell` panic**: a mutation triggers user code (`connectedCallback`…) that modifies the DOM | No active borrow during a user call: mutate, release, enqueue, run (*custom element reaction stack*). Study Servo's `script` |
| JS/Wasm races outside the event loop | All Wasm tasks go through the event loop, a single DOM thread |
| Mutations invisible to the page (silent `MutationObserver`s) | Single mutation path in the core |
| Identity of JS wrappers (`a !== a`) | Wrapper cache indexed by `NodeId` |
| Virtual DOM frameworks that overwrite modifications | Simulate real events; insert next to managed nodes; document for extension developers |
| Cost of boundary crossings | Batch API |
| Performance of wasmi | wasmi reserved for extensions; JIT/AOT for pages |
| Bridge to the JS engine = attack surface | Separate capability, opt-in, audited |
| Events forged by the page | `isTrusted` |
| Proprietary DOM API | Pages stay on the standard Web IDL APIs through the JS engine |

## 4. Work to do

Tracking issue: [#64](https://github.com/rutilium/oxyde/issues/64). Boxes are ticked there; this list serves as a table of contents.

**DOM architecture**

- [ ] [#65](https://github.com/rutilium/oxyde/issues/65) Design the DOM core as the only mutation path
- [ ] [#66](https://github.com/rutilium/oxyde/issues/66) Choose the representation of DOM strings (native UTF-8, UTF-16 interop for JS)
- [ ] [#67](https://github.com/rutilium/oxyde/issues/67) Ownership model of the tree with no active borrow during callbacks (reentrancy)
- [ ] [#68](https://github.com/rutilium/oxyde/issues/68) Implement the custom element reaction stack and the MutationRecord queue
- [ ] [#69](https://github.com/rutilium/oxyde/issues/69) Study Servo's `script` architecture

**Event loop**

- [ ] [#70](https://github.com/rutilium/oxyde/issues/70) Single event loop (tasks, microtasks, checkpoint) shared by JS and Wasm
- [ ] [#71](https://github.com/rutilium/oxyde/issues/71) Thread model of extensions (isolated instance + calls to the main thread, or messages)

**Bindings**

- [ ] [#72](https://github.com/rutilium/oxyde/issues/72) JS bindings: wrapper cache per NodeId, GC integration
- [ ] [#73](https://github.com/rutilium/oxyde/issues/73) Wasm bindings: slab of u32 handles + generation, error conversion
- [ ] [#74](https://github.com/rutilium/oxyde/issues/74) Write the `dom` WIT interface (node, document, events)
- [ ] [#75](https://github.com/rutilium/oxyde/issues/75) Design the batch API (command buffer format)

**Extensions & security**

- [ ] [#76](https://github.com/rutilium/oxyde/issues/76) Capability model (DOM read/write per domain, network, storage, JS bridge, closed shadow DOM)
- [ ] [#77](https://github.com/rutilium/oxyde/issues/77) Manifest format + installation from a public repository
- [ ] [#78](https://github.com/rutilium/oxyde/issues/78) Isolation: isTrusted, events simulated by the extension
- [ ] [#79](https://github.com/rutilium/oxyde/issues/79) Best practices guide for virtual DOM frameworks

**Runtimes**

- [ ] [#80](https://github.com/rutilium/oxyde/issues/80) Integrate wasmi for extensions
- [ ] [#81](https://github.com/rutilium/oxyde/issues/81) Choose the runtime for the Wasm of web pages (JIT/AOT or tiered)

**Tests**

- [ ] [#82](https://github.com/rutilium/oxyde/issues/82) Wire the web-platform-tests (WPT) to the core through the JS engine
- [ ] [#83](https://github.com/rutilium/oxyde/issues/83) Tests of Wasm bindings: stale handles, permissions, errors
- [ ] [#84](https://github.com/rutilium/oxyde/issues/84) Reentrancy and cross-consistency tests (Wasm mutation → JS MutationObserver, wrapper identity)

## 5. Starting point in the repository

Reading of 16 December 2026, to place each task relative to the existing code.

| Topic | Today | Gap with the target |
|---|---|---|
| Tree | `rutilium-dom`: `Vec<Node>` arena, links by `NodeId`, no `Rc<RefCell<_>>` | The `RefCell` panic risk does not arise in this form; reentrancy remains to be handled (user call while a `&mut Document` is held) |
| `NodeId` | `u32` alone; nodes never leave the arena, so an identifier never goes stale | The generation belongs in the handle slab of the Wasm bindings, not necessarily in `NodeId` |
| Strings | UTF-8 `String` in the core; UTF-16 offsets (`substringData`, `Range`) are converted on the fly | Matches the target; the cost of conversions on the JS side remains to be settled |
| Mutation path | `rutilium-dom` already records `Mutation`s and keeps `LiveRange` and iterators up to date | The checks of the spec (`HierarchyRequestError`…) are in `rutilium-content/src/script/`: DOM logic lives in the JS binding |
| Custom elements | Reactions written in JS (`script/components.js`), triggered by an observer at the end of the task | To be moved down into the core, with a real reaction stack |
| JS wrappers | `HashMap<u32, ObjId>` cache per node | Wrappers are never freed as long as the page lives: GC integration to be done |
| Event loop | Tasks and microtasks driven from `rutilium-content` (`run_microtasks` after each task) | To be isolated so that a Wasm task enters it on the same footing as a JS task |
| WPT | `rutilium-wpt` already runs on `dom/` through `anatase` ([conformance/wpt.md](../../conformance/wpt.md)) | Serves as a safety net while logic moves to the core |
| WebAssembly | No runtime in the workspace | Everything is to be done; every dependency must pass `cargo deny check` ("100% Rust" rule) |
| Roadmap | Step P plans "Extensions (WebExtensions, Manifest V3)", step L "WebAssembly" | Decision 1 replaces the WebExtensions model: [FEUILLE-DE-ROUTE.md](../FEUILLE-DE-ROUTE.md) is to be aligned |
