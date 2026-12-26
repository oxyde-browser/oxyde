# Extensions: thread model

Issue #71 (tracking: #64). A single thread modifies the DOM of a page. What remains to be
said is where the Wasm instance of an extension acting on that page runs. This note carries
the decision; it builds on what exists since issues #68 and #70 (task queue of the page, host
tasks and listeners).

## 1. Decision

Validated on 26 December 2026.

**The instance of an extension runs on the page's thread, in the rendering process of that
page, inside a task of its event loop.** One instance per (extension, page) pair. Its time is
bounded by a fuel budget per task.

## 2. The options

| | A. On the page's thread | B. Isolated thread, synchronous calls to the page's thread | C. Isolated thread or process, messages |
|---|---|---|---|
| Latency of a DOM call | One host function call. | One round trip between threads per call: wake-up, wait, wake-up. | No synchronous call: every read becomes a question and a deferred answer. |
| Atomicity of a task | Given: the task holds the document from start to finish (`ScriptEngine::run`). | To be built: the page's thread must stay blocked during the whole task of the extension, otherwise JS slips in. | Lost: between two messages, the page may have changed. The extension works on a stale view. |
| Slow extension | Blocks the page. Countered by the budget (part 3). | Blocks the page too, since it must stay blocked for atomicity. | Does not block the page. |
| Multi-process | The instance lives in the rendering process and inherits its sandbox. Nothing crosses `rutilium-ipc`. | Same, with one more thread per instance. | The instance can live elsewhere; every operation crosses `rutilium-ipc`, which copies everything (no shared memory). |
| DOM API | That of the specification: handles, synchronous reads and writes. | The same. | Another API, asynchronous, to be designed. |
| Reentrancy | That of the `dom-reentrance.md` document: the core never calls user code, the task borrows the document. | The same rule, plus synchronization between threads. | Not applicable. |

**B brings nothing**: to keep atomicity it must block the page as A does, and it pays a
thread switch per call on top. **C changes the nature of the product**: the native,
synchronous DOM API is the reason Rutilium's Wasm extensions exist; a message-based API would
bring back the content script model we wanted to leave.

A has a single flaw, the slow extension, and it is handled by a budget. This is already what
the JavaScript engine does for the page's scripts.

## 3. Budget of an extension task

- **Measure**: wasmi's fuel (count of executed instructions), reset to its value at each
  task. No clock: a budget in instructions is deterministic and does not depend on the load
  of the machine. To be checked when integrating wasmi (#80): the exact name of the settings
  and the cost of counting.
- **Starting value**: to be calibrated by #80 to aim for the same order of time as the budget
  of a script task, which is 200 million instructions of the JavaScript engine
  (`TASK_BUDGET`, `rutilium-content/src/script.rs`). No value is set here: there is no
  runtime yet to measure it.
- **When exceeded**:
  1. The call in progress is interrupted; the extension's task stops there.
  2. What it has already modified stays: every operation of the core is atomic and leaves the
     document consistent, so there is nothing to undo, and undoing would require a journal
     that nothing else justifies.
  3. The task ends like any other, with the microtask checkpoint: the page's observers see
     the modifications made before the stop.
  4. The instance is considered corrupted (its internal state stopped in the middle of a
     computation): it is destroyed, its handles with it, and recreated at the next navigation
     of the page.
  5. Overruns are counted per extension. At the third on the same page, the extension is no
     longer restarted there and the interface reports it.
- **Memory**: a limit per instance, set at creation. Exceeding it is handled like running out
  of fuel.

## 4. Compatibility

- **Single event loop** (#70): an extension task is a host task. `Page::queue_task` puts it
  in the page's queue, at its rank; it ends with the checkpoint. An extension listener is a
  host listener (`Page::add_event_listener`), called during dispatch, at the same rank as
  those of scripts. In both cases the budget applies to the call.
- **Batch API** (#75): it remains useful. With A, a boundary crossing costs one host function
  call of an interpreter, not a thread switch; the batch serves to reduce the number of these
  calls, not to hide a latency. Its format can therefore stay simple.
- **Handles** (#73): one slab per instance, destroyed with it. Since the instance lives in
  the page's process, a handle never crosses `rutilium-ipc`.
- **Capabilities** (#76): checked in the Wasm binding, in the rendering process. This process
  is the one we assume can be compromised: a capability that protects something other than
  the page itself (network, storage, other tabs) must be checked on the other side of
  `rutilium-ipc`, by the browser process.

## 5. What this decision does not cover

- **Extension code that belongs to no page** (background task, state shared between tabs). It
  cannot live in a rendering process. If it exists one day, it will live in a separate
  process and talk to the page instances through messages: this is option C, but between two
  parts of the same extension, not between the extension and the DOM.
- **Frames**: one instance per frame document, or one instance that sees same-origin frames.
  To be settled with the capability model (#76).
- **Pages without a script engine**: `Page::queue_task` works there, but no event is
  dispatched there today. An extension must be able to listen to a page without scripts;
  event dispatch will have to stop depending on the JavaScript engine.
