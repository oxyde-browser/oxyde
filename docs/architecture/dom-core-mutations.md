# DOM core: the single mutation path

Design for issue [#65](https://github.com/rutilium/oxyde/issues/65), which applies the golden
rule of the "Wasm extensions and native DOM API" specification (part 2.3): JavaScript,
WebAssembly extensions, the HTML parser and the editor modify the tree through the same
`rutilium-dom` functions, which implement the algorithms of the DOM Standard. A binding only
converts its arguments, calls the core and translates the result.

## Rule

- **The checks of the standard are in `rutilium-dom`.** A refusal is a `DomError` (kind +
  message). Each binding translates it: `DOMException` on the JavaScript side, `dom-error` on
  the Wasm side.
- **A refusal modifies nothing.** Functions check first, modify afterwards.
- **The core itself records** what a mutation entails: records for `MutationObserver`, live
  ranges and iterators. A binding has nothing to add for the page to see a mutation that came
  from elsewhere.
- **What runs page code stays outside the core**: inserted scripts, custom element callbacks,
  listeners. The core says what happened; the event loop decides when the code runs (issues
  #67, #68, #70).

The rule that forbids holding the document during a user call, and the reentrancy cases, are
in [`dom-reentrance.md`](dom-reentrance.md) (issue #67).

## Two levels in `rutilium-dom`

| Level | Functions | For whom |
|---|---|---|
| Algorithms of the standard, with checks | `pre_insert`, `replace`, `pre_remove`, `move_before`, `ensure_pre_insertion_validity`, `ensure_pre_move_validity` | The bindings (JS, Wasm), the editor |
| Algorithms of the standard, without checks | `insert`, `replace_all` | An algorithm of the core or of a binding that has already done the check (`Range`, `textContent`) |
| Arena primitives | `insert_before`, `append_child`, `detach`, `remove_children`, `insert_text` | The HTML parser, whose tree construction guarantees the shape of the result; the core itself |

The primitives already record mutations and keep ranges and iterators up to date: even the
parser therefore goes through the path that informs the page. They make no hierarchy check,
and eventually the bindings must no longer call them.

### Errors

`DomError { kind: DomErrorKind, message }`. `DomErrorKind::name()` returns the name of the
standard's `DOMException` (`HierarchyRequestError`, `NotFoundError`). Kinds are added batch
after batch: batch 2 brought `InvalidNodeTypeError`, `IndexSizeError`, `InvalidStateError`,
`WrongDocumentError` and `NotSupportedError`; batch 3, `InvalidCharacterError`,
`NamespaceError`, `InUseAttributeError` and `SyntaxError`.

### HTML or XML document

The document itself knows whether it is HTML or XML (`set_html_document`,
`is_html_document`): the case of attribute names depends on it, and an extension must get the
same answer as the page. The page's XML parser and the binding (documents created by script,
frames) set it; the rest of a document's nature (`contentType`, window) stays on the binding
side.

## Inventory: the DOM logic still in the JavaScript binding

Surveyed in `crates/rutilium-content/src/script/`, as of 16 December 2026.

| Batch | Module | What must move down | Status |
|---|---|---|---|
| 1 | `tree.rs` | Pre-insertion validity, "pre-insert", "replace", "replace all", "pre-remove", "move" | **done** |
| 2 | `range.rs` | `Range` algorithms: boundaries, comparisons, "insert", "extract", "clone", deletion, `surroundContents`, and their refusals (`range_ops` module) | **done** |
| 3 | `attrs.rs`, `tokens.rs` | Name validation, "validate and extract", attributes by name and by namespace, `Attr` nodes, `NamedNodeMap`, namespace lookup, token sets of `DOMTokenList` (`attr_ops` module) | **done** |
| 4 | `dom_ops.rs`, `documents.rs` | `isEqualNode`, `compareDocumentPosition`, `insertAdjacent…`, `adoptNode`, `importNode`, `CharacterData` operations, `wholeText`, checks at creation (`createCDATASection`, `createProcessingInstruction`, `createDocumentType`) (`node_ops` module) | **done**; `createDocument` and `createHTMLDocument` still build their tree with the primitives |
| 5 | `script.rs`, `tree.rs` | Accessors that modify the tree (`textContent`, `nodeValue`, `innerHTML`, `outerHTML`), `remove()`, "convert nodes into a node", check of `createElement` | **done**; markup parsing stays on the binding side (`rutilium-html` depends on `rutilium-dom`), the core receives the parsed fragment |
| 6 | `components.js`, `mutation.rs` | Custom element reactions (issue #68); delivery to observers stays on the binding side | **done**: the core enqueues reactions (`reactions` module), per element, as the standard does: the queue of an operation contains elements, each with its reaction queue, and a definition without a callback enqueues nothing; `script/reactions.rs` opens a queue around each DOM operation and runs them, `components.js` only keeps definitions and constructors. The content of a `<template>` is not upgraded and `content` belongs to a document without a window. Remaining: copying (`cloneNode`), the reactions of a frame modified from another window, and the content of a template put away as early as parsing (it stays under the element until a script has read `content`) |
| 7 | `events.rs` | Propagation path and dispatch, so that extensions receive and emit events | **partly**: the path and retargeting are in the core (`event_path`); the common loop has its single checkpoint and a single task queue per page (host tasks through `Page::queue_task`, network responses, sockets, timers; issue #70); the listener registry is common to scripts and the host (`Page::add_event_listener`, `Page::dispatch_event`). Dispatch stays in `events.rs`: it calls user code, which the core does not see. Remaining: targets other than nodes (window) for the host |

What legitimately stays in the binding: argument conversion ("convert nodes into a node"
creates nodes, but through the core's functions), object wrappers, execution of inserted
scripts (`scripts.rs`), and everything that belongs to HTML rather than to the DOM (focus,
forms, frames).

Each batch is measured on the Web Platform Tests (`dom/`, `custom-elements/`, `shadow-dom/`),
without regression: see issue #82.

## Architecture test

A binding module contains no DOM logic. Two signs that can be checked by searching
`crates/rutilium-content/src/script/`:

1. no hard-coded mutation `DOMException` name (`HierarchyRequestError`…): the name comes from
   `DomErrorKind::name()`;
2. no call to the arena primitives (`insert_before`, `detach`…): only to the algorithms of the
   standard.

After batch 5, both signs hold for `tree.rs`, `range.rs`, `attrs.rs`, `tokens.rs` and
`dom_ops.rs`. What remains, outside batches 6 and 7:

- `documents.rs` and `frames.rs` build the tree of a fresh document (`createDocument`,
  `createHTMLDocument`, `DOMParser`, content of a frame) with the primitives, like the parser;
- `script.rs` writes `document.title` with the primitives (HTML, not DOM) and itself throws
  `SyntaxError` for an invalid selector and `SecurityError` for `history`;
- `events.rs` and `storage.rs` each throw an exception specific to their API.
