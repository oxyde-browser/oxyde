# DOM core: tree ownership and reentrancy

Design for issue [#67](https://github.com/rutilium/oxyde/issues/67). It complements
[`dom-core-mutations.md`](dom-core-mutations.md) (the single mutation path, issue #65) and
prepares issues #68 (custom element reactions), #70 (common event loop) and #73 (Wasm
binding).

The problem: a mutation can trigger code of the page or of an extension
(`connectedCallback`, listener, observer, inserted script), and that code in turn modifies
the DOM. The tree must always be in a consistent state when that code runs, and nothing may
hold an access to the tree during that time.

## 1. Who owns the document

- **The tree belongs to the page.** `rutilium-content` owns one `Document` per page: an arena
  (`Vec<Node>`) without `Rc<RefCell<_>>`. All the documents of a page (frames, documents
  created by script) live in that same arena.
- **It is lent to a task.** For the duration of a script task, the page lends its `Document`
  to the host of the engine (`ScriptEngine::run`: swap on entry, swap on exit). Outside a
  task, layout and painting read it without contention.
- **A single thread modifies it**, and only during a task of the event loop (#70).

This model does not change. It extends to extensions as follows: an extension task receives
the same loan, through the same path, and returns it at the end of the task. There are never
two loans at once, hence never a JavaScript engine and a Wasm instance holding the tree at
the same time.

## 2. How code accesses it

| Caller | Access | Can it call user code? |
|---|---|---|
| `rutilium-dom` (the core) | `&mut Document` received as an argument | **No, never** |
| JavaScript binding | `host(vm)`: the host is stored in the engine, `&mut Vm` is needed to reach it | Yes, through `vm.call`, which also requires `&mut Vm` |
| Wasm binding (#73) | The host state of the instance, reached through the call context | Yes, by handing control back to the instance |
| HTML parser, editor | `&mut Document` | No: they return the list of what must be run |

## 3. The rule

> **No access to the document spans a call into user code.**
> Mutate, release, enqueue, run.

It holds by three means, all verifiable.

### 3.1 The core cannot call user code

`rutilium-dom` depends on no engine (neither `anatase` nor a Wasm runtime) and keeps no
closure. A core function can therefore only run its algorithm to the end: it is never
interrupted in the middle, and the tree is consistent at each of its returns.

What the standard does "during" an algorithm (running an inserted script, calling a
callback) becomes, for us, **data returned by the core**: the list of connected scripts, the
enqueued reactions (#68), the mutation records. The binding runs them after the core returns.

*Verification*: a `rutilium-dom` test reads its own `Cargo.toml` and fails if the crate gains
a dependency. Adding a dependency to the core becomes a choice visible in review.

### 3.2 On the JavaScript side, the compiler refuses the borrow

The document is in the host, and the host is in the engine: `host(vm)` borrows `vm`
exclusively. Calling page code (`vm.call`, `vm.to_string`, `vm.get` on a page object) also
requires `&mut Vm`. Holding `&mut h.doc` or `&h.doc` across such a call is therefore a
compile error, not a convention.

A consequence to keep: **the document must never leave the host** in a form that escapes this
borrow (`Rc<RefCell<Document>>`, raw pointer, working copy). It is the equivalent, obtained
through ownership, of what Servo obtains through run-time checks (see part 6).

### 3.3 On the Wasm side, the same shape is required

Issue #73 must store the loan of the document in the host state of the instance, so that a
host function cannot hand control back to the instance while keeping a reference into the
tree. Handles (`u32` + generation) are the only link an extension keeps from one call to the
next. This is an acceptance criterion to add to #73.

### 3.4 What types do not see: stale copies

The borrow is released, but a binding can keep a **value** read before the user call: a
`NodeId`, an attribute index, a length. After the call, it may be wrong. Review rule for any
binding function that calls user code:

1. convert all the arguments first (`to_string` can run a `toString` of the page);
2. call the core once, for the whole mutation;
3. then run what the core returned, assuming nothing about the tree: read again what is
   needed.

A `NodeId` always stays valid (a node is never removed from the arena); what can change is
its place in the tree.

## 4. Where user code runs

| Point | When | Today | Target |
|---|---|---|---|
| Argument conversion (`toString`, `valueOf`, accessors of an options dictionary) | Before the mutation | Binding, before the call to the core | Unchanged |
| Inserted classic script | Right after the insertion that connects it to the document | `scripts::run_inserted`, after the core returns | Unchanged |
| Custom element reactions | On leaving the outermost `[CEReactions]` operation; backup queue at the microtask checkpoint | `components.js`: `attributeChangedCallback` during the call, the others through an observer at the end of the task | Reaction stack in the core, emptied by the binding (#68) |
| Event listeners | During `dispatchEvent` and the dispatch of browser events | `events.rs`; the path comes from the core (`event_path`) | Listener registry common to JS and Wasm (#70, batch 7) |
| `NodeIterator` / `TreeWalker` filter | During `nextNode()` and the like | `traversal.js`, with the standard's "active" flag | Unchanged |
| `MutationObserver` callbacks | Microtask checkpoint | `mutation.rs`: the core's log is collected, callbacks called in bounded rounds | Unchanged for JS; same collection for Wasm (#70) |
| Microtasks, timers, promises | Between tasks or at their end | `rutilium-content`'s loop | Common loop (#70) |

All these points are in a binding or in the loop. None is in the core.

## 5. Reentrancy cases

For each: what the standard requires, and what guarantees it here. The cases marked *(#68)*
will only conform with the reaction stack; they describe the target.

| Case | Expected behavior | Guarantee |
|---|---|---|
| An inserted script modifies the tree, or removes itself | The insertion is finished before it runs. A script of the same batch that is no longer connected to the document when its turn comes does not run. | The core returns first; `run_inserted` re-checks the connection to the document for each script |
| `appendChild` in a `connectedCallback` *(#68)* | The outer insertion is complete. The inner call opens its own reaction queue, emptied before it returns: reactions run depth first. | One queue per `[CEReactions]` operation, stacked in the core; the binding empties the top one |
| `setAttribute` in an `attributeChangedCallback` *(#68)* | Same rule: the inner callback fires before the inner `setAttribute` returns. The old and new values are those at the time of the mutation, not at the time of the call. | The reaction carries its values as data, frozen by the core at the mutation |
| A callback removes an element for which a reaction is waiting in the same queue *(#68)* | The reaction already enqueued runs anyway; the removal has enqueued its own reaction, which runs afterwards. | Queues are core data, not tree traversals |
| A listener removes the target, or an ancestor, during dispatch | The path is computed once, before the first listener. The remaining listeners of the path are called. | `event_path` is called before any invocation |
| A listener adds or removes a listener on the current target | The addition does not apply to this event; a listener removed before its turn is not called. | The list is copied before the calls; the removal must be re-checked before each call (to be verified in batch 7) |
| A listener dispatches another event (nested `dispatchEvent`) | The inner dispatch runs entirely, then the outer one resumes. Re-dispatching the event in progress throws `InvalidStateError`. | The dispatch state is carried by the event object |
| A `MutationObserver` callback modifies the document | The new mutations make new records, delivered in a later round, never during the callback in progress. | The core's log is collected at the start of each round; bounded rounds (`MAX_ROUNDS`) |
| The filter of a `NodeIterator` calls `nextNode()` on the same iterator | `InvalidStateError`. | "Active" flag of `traversal.js` |
| The filter of a `NodeIterator` removes the reference node | The iterator is adjusted on removal ("pre-removing steps"). | The core adjusts ranges and iterators on every removal |
| A mutation during a `Range` algorithm (`extractContents`…) | Impossible: the algorithm does not yield. | The whole algorithm is in the core |
| An extension modifies the DOM during a page task | Impossible: a Wasm task is a task. | A single loan of the document at a time (part 1, #70) |

Each line must have a test before issue #84 (reentrancy and cross-consistency tests) is
closed; several are already covered by the Web Platform Tests of
`custom-elements/reactions/` and `dom/events/`.

## 6. What we take from Servo

The full study is in [etude-servo-script.md](etude-servo-script.md) (issue #69), made from
the sources. It confirms the points below and adds a gap to fix: the standard and Servo
enqueue elements, each with its reaction queue, where our first version enqueues (element,
reaction) pairs.

- **Servo puts each node behind cells with run-time checked borrowing** (`DomRefCell`)
  because its nodes are objects managed by SpiderMonkey's garbage collector, reachable
  through several paths. A misplaced reentrancy there is a panic. Rutilium does not have this
  risk in this form: the arena has a single owner and the borrow is checked at compile time
  (3.2). This is the advantage not to lose.
- **Servo marks in signatures the functions that can run script**: they take
  `&mut JSContext`, and a borrow taken by `safe_borrow_mut` holds a `&JSContext` that makes
  them uncallable as long as it lives. We obtain the same marking: a function that can run
  user code takes `&mut Vm`; a function that takes `&mut Document` cannot.
- **Servo's custom element reaction stack follows the HTML standard**: a stack of element
  queues, pushed on entering a `[CEReactions]` operation and emptied on leaving it, plus a
  backup queue emptied at the microtask checkpoint. We take up this shape (part 7), with
  reactions as core data.
- **Servo's bindings are generated from Web IDL**, including the opening and closing of the
  `[CEReactions]` queue. Ours are written by hand: the `[CEReactions]` attribute of the
  `crates/rutilium-content/idl/` files must therefore serve as the checklist for knowing which
  methods open a queue.

## 7. What follows for #68 and #70

**Reaction stack (#68).** The core holds:

- the state of each custom element (undefined, to be upgraded, custom, failed), an opaque
  identifier of its definition and the attribute names it observes;
- a stack of queues. A reaction is data: `Connected`, `Disconnected`,
  `Adopted { ancien, nouveau }`, `AttributeChanged { nom, ancienne, nouvelle, espace }`,
  `Upgrade`;
- the core's mutations (`insert`, `remove`, `set_attribute`, adoption) enqueue the reactions
  themselves, for any caller.

The binding wraps each `[CEReactions]` operation: it pushes a queue, calls the core, pops the
queue and runs its reactions with the engine. Without an open queue (parser, editor),
reactions go to the backup queue, emptied at the microtask checkpoint. `components.js` only
keeps the definitions (`customElements.define`) and the constructors.

**Common loop (#70).** A task, whether it comes from JavaScript or from an extension, follows
the same sequence: loan of the document, execution, microtask checkpoint (backup queue of
reactions, then delivery to mutation observers, in bounded rounds), return of the document.
Mutation records are collected from the core's log, so a mutation by an extension is seen by
the page's observers at the end of the extension's task.

**Listeners (batch 7).** The listener registry becomes common: an entry designates its target
and an opaque callback (JavaScript function or export of a Wasm instance). Dispatch stays in
the loop, outside the core, since it calls user code; the core provides the path
(`event_path`).

## Open questions

- Exact order of reactions when a callback moves an element already enqueued: to be settled
  against the Web Platform Tests of `custom-elements/reactions/` during #68, not here.
- Can an extension receive reactions for custom elements it defines itself? Nothing in the
  project's specification requires it; out of scope as long as the capability model (#76)
  does not provide for it.
