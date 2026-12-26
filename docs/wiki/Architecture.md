# Architecture

Rutilium follows Chromium's breakdown, one crate per block.

## The rendering pipeline

```
bytes ─ sagenite ─▶ rutilium-html ─▶ rutilium-dom ─▶ brookite ─▶ rutilium-layout ─▶ rutilium-paint ─▶ rutilium-gpu
```

1. `sagenite` fetches the bytes (HTTP/1.1, HTTP/2, TLS, cookies).
2. `rutilium-html` parses them according to the WHATWG standard and builds the tree.
3. `rutilium-dom` holds the tree, in an arena; scripts modify it.
4. `brookite` parses the style sheets and computes the cascade.
5. `rutilium-layout` lays the page out (block, flex, grid, tables, floats, positioning);
   `rutilium-text` shapes the text with Parley, HarfRust and ICU4X.
6. `rutilium-paint` produces a display list.
7. `rutilium-gpu` rasterizes it with Vello on wgpu (Direct3D 12); `rutilium-compositor`
   applies scrolling at compositing time, without waiting for the page.

`rutilium-content` orchestrates this pipeline for a page and exposes the DOM to scripts.

## JavaScript

`anatase` is written for Rutilium: parser, register-based bytecode, interpreter,
mark-and-sweep garbage collector, modules, regular expression engine. There is no
just-in-time compilation and no WebAssembly yet.

`rutilium-bindings` generates the DOM interfaces from Web IDL files.

## Processes

- The **browser process** holds the window, the interface (`rutilium-ui`), the profile
  (`rutilium-storage`) and compositing.
- One **renderer process per tab**, locked to a site, loads, scripts, lays out and paints the
  page. It opens neither file nor connection: it asks the browser for everything.
- A **network process** carries HTTP, TLS and the cookies.

They talk through `rutilium-ipc` (typed messages, every received message being treated as
hostile) and child processes are started by `rutilium-sandbox`: restricted token, low
integrity, job object. It is not yet an `AppContainer`, there is no GPU process, and frames
from another site live in the process of their page.

## Construction rules

- No compiled C or C++ dependency; only the system APIs get through, via `windows-rs` and
  `windows-sys`. `cargo deny check` verifies it.
- `unsafe` is forbidden everywhere, except in `rutilium-sandbox` and `rutilium-platform`,
  which call Win32 and where every block is justified.
- Each crate lists its gaps in its header, under "LIMITES CONNUES" (known limitations).

## Extensions

Rutilium's extensions will be WebAssembly modules that access the DOM through Rust host
functions, without a JavaScript layer. The specification is the document
`docs/architecture/wasm-extensions-dom.md` in the repository; `rutilium-ext` holds the first
piece of the host binding (node handles and error codes). No extension can be loaded yet.
