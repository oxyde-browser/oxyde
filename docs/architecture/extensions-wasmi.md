# Extensions: wasmi integration

Issue #80, tracking #64. This document says what is integrated, what wasmi
does not do, the fallback chosen for the Component Model, and what the
bench measures.

## What is integrated

The `rutilium-ext` crate embeds wasmi 2.0.6, without its default
features. Three are enabled:

| Feature | Why |
|---|---|
| `std` | Rutilium does not target platforms without a standard library. |
| `validate` | Without it, wasmi only offers `Module::new_unchecked`, which is `unsafe`: a module received from a third party must be validated. |
| `auto-dispatch` | Without it, wasmi chains its instructions through tail calls even in a debug build, where the compiler does not eliminate them: a Wasm loop then overflows the host's stack. With it, wasmi falls back to a loop in that case. |

Left aside: `wat` (WebAssembly text is only used in tests, through the
`wat` crate as a development dependency), `memory64`, `simd`.

Dependencies wasmi brings to `rutilium-ext`: `wasmi_core`, `wasmi_ir`,
`wasmi_collections`, `wasmparser`, `spin`, `libm`, `bitflags`. All in
Rust; `cargo deny check` accepts them (bans, licenses, sources).

An `Extension` is an instance: a wasmi store, a handle table, limits.

- **Fuel.** Each call (`Extension::call`) starts again with
  `Limits::fuel_per_call` (50 million by default). When it runs out, the
  call stops with `ExtensionError::OutOfFuel`; the instance stays usable.
- **Memory.** Linear memory does not grow beyond `Limits::memory_bytes`
  (16 MiB by default): `memory.grow` returns -1. A single memory, a
  single instance per store.
- **Document.** The host lends the document for the duration of the call,
  like the script engine: the extension keeps no reference, only handles,
  refused after a navigation.
- **Stopping midway.** What an extension modified before stopping stays
  in the document: each host function is a whole operation of the DOM
  core, so the tree stays consistent.

The fuel budget per task and what follows an overrun belong to the thread
model (`extensions-modele-thread.md`, issue #71): here, the budget is per
call.

## Component Model and WIT

**Status.** wasmi runs WebAssembly modules, not components. Its list of
supported proposals (README of version 2.0.6) does not mention the
Component Model, neither as done nor as planned, and a component is
refused at load (test `a_component_is_refused_at_load`). Interface types
(`resource`, `borrow<node>`, `string`, `result`) therefore do not exist
at the boundary: only integers and floats cross.

**Chosen fallback.** WIT remains the description of the interface (issue
#74), but the extension is a module, and the boundary is written by hand
in the terms the Component Model itself would use once lowered:

| WIT type | At the boundary |
|---|---|
| `resource node`, `borrow<node>` | handle, a positive `i64` (index and generation) |
| `string` | address and length in bytes, UTF-8, in the `memory` memory |
| `result<_, error>` | `i32`: 0, or the error code |
| `result<node, error>` | `i64`: the handle, or the negated error code |

Two deliberate deviations from the canonical lowering: the handle carries
a generation (a released handle never designates another node), and
results come back in the return value rather than through a return area
in memory, which avoids one write per call.

Consequences: the bindings on the extension side (Rust, then other
languages) are to be written or generated from the WIT by a tool of the
project, and a component produced by `wit-bindgen` does not load as is.
If wasmi supports components one day, or if another runtime is chosen,
the WIT does not change: only the binding layer is replaced.

## Measurements

`cargo run --release -p rutilium-bench -- extensions`, outside the
published report. Reading of 2026-12-26 on a development machine
(4 cores, Linux); orders of magnitude matter, not the figures.

| Startup (from bytes to the ready instance) | Size | Time |
|---|---|---|
| Bench module, 5 imports, 6 functions | 608 bytes | 13 µs |
| 1,000 functions | 20 kB | 0.25 ms |
| 10,000 functions | 211 kB | 2.6 ms |

| Boundary crossing | Per crossing | Per second |
|---|---|---|
| `release` of a refused handle (the shortest call) | 19 ns | 53 million |
| `document` then `release` (two calls) | 43 ns | 23 million |
| `set_attribute`, two strings read | 67 ns | 15 million |
| `create_element`, `append_child`, `release` (three calls) | 147 ns | 7 million |

Startup is proportional to the size of the module, around 12 ns per
byte. A boundary crossing costs about twenty nanoseconds before any work
on the DOM.

## Known limitations

- Six host functions, enough to prove the path; the rest of the
  interface is described in `crates/rutilium-ext/wit/dom.wit` (issue #74).
- Capabilities and per-document right: see `extensions-capacites.md`
  (#76). No batch API (#75), no events towards the extension.
- The wasmi engine is created per instance; sharing it between
  extensions is to be measured when there are several.
- Custom element reactions and observers run when the extension's call
  goes through a task of the page (`Page::queue_task`), at its
  checkpoint; the cross tests of
  `crates/rutilium-content/tests/extensions.rs` check it (issue #84).
  Callbacks therefore do not run between two host functions of the same
  call, as they would between two operations of a script.
- No measurement on Windows, the browser's target.
