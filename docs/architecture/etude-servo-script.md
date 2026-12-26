# Study: Servo's `script` architecture

Issue #69 (tracking: #64). This note answers the request of the
[Wasm extensions and native DOM API](wasm-extensions-dom.md) specification: look at how Servo
handles reentrancy, borrows, rooting against the garbage collector and the custom element
reaction stack, before freezing the ownership model of the DOM core. It complements
[dom-reentrance.md](dom-reentrance.md), whose part 6 was written from memory.

## What was read

Sources of `servo/servo`, `main` branch, revision `cd0fd94` of 26 December 2026:

| File | Topic |
|---|---|
| `components/script_bindings/cell.rs` | `DomRefCell` |
| `components/script_bindings/root.rs` | `Dom<T>`, `Root<T>`, `DomRoot<T>`, `RootCollection` |
| `components/script_bindings/assert.rs` | thread assertions |
| `components/script_bindings/codegen/codegen.py` (method calls) | `[CEReactions]` |
| `components/script/dom/node/customelementregistry.rs` | reaction stack |
| `components/script/dom/element/element.rs` (`invoke_reactions`) | reaction queue of an element |
| `components/script/dom/mutationobserver/mutationobserver.rs` (structure) | observers |
| `support/crown/src/unrooted_must_root.rs` (header) | rooting lint |

**Not read**: `script_thread.rs`, the microtask queue, the task loop
(`tasks/task_queue.rs`) and the detail of delivery to mutation observers. What this note says
about Servo's event loop is therefore limited to what the files above show.

## 1. The ownership model

A Servo node is a Rust object whose lifetime belongs to SpiderMonkey's garbage collector.
Three types share the roles (`root.rs`):

- **`Dom<T>`**: traced reference, reserved for the fields of other DOM objects. The type's
  comment calls it "very dangerous": on the stack, it can designate freed memory if a
  collection happens.
- **`Root<T>` / `DomRoot<T>`**: rooted reference, for the stack. On creation it registers in
  a `RootCollection` and removes itself on destruction; the garbage collector walks this
  collection (`trace_roots`).
- **`StableTraceObject`**: `unsafe` trait that commits the author to tracing everything the
  object owns.

A node is therefore reachable through several paths at once (parent, children, JS wrapper,
roots on the stack). It cannot have a single owner in Rust's sense, hence the need for
interior mutability.

## 2. Borrows: `DomRefCell`

`DomRefCell<T>` wraps a `RefCell<T>` (`cell.rs`). The points that matter to us:

- `borrow` and `borrow_mut` check the borrow **at run time**: a second mutable borrow is a
  panic. They also check the thread, but only through `debug_assert!` (`assert.rs`).
- `unsafe` accesses bypass the borrow counter for layout (`borrow_for_layout`,
  `borrow_mut_for_layout`) and for deallocation.
- **`safe_borrow_mut(&NoGC)`** ties the duration of the borrow to a token that forbids
  collection. The type's documentation gives the rule: as long as the borrow lives, the
  caller only holds a `&JSContext`; anything that can trigger a collection, hence any script
  call, requires a `&mut JSContext`, which the compiler refuses. The `compile_fail` example
  in the file shows exactly this case.

Servo therefore has two levels of protection against reentrancy: a run-time panic
(`RefCell`), and, where `safe_borrow_mut` is used, a compile-time refusal through the
`&JSContext` / `&mut JSContext` interplay. The second is the same mechanism as ours
(`host(vm)` borrows `&mut Vm`, and so does `vm.call`), applied field by field instead of to
the whole document.

## 3. Rooting and the `crown` lint

The safety of `Dom<T>` does not rest on the compiler alone: Servo adds a home-made lint,
`unrooted_must_root` (`support/crown`). A type marked `must_root` can be neither a field of a
structure that is not itself `must_root`, nor a function argument, nor a value that is not
bound locally.

## 4. The custom element reaction stack

`CustomElementReactionStack` (`customelementregistry.rs`) follows the HTML standard to the
letter:

- `stack: DomRefCell<Vec<ElementQueue>>`, `backup_queue: ElementQueue`, and a "backup queue
  being processed" flag.
- **Queues contain elements, not reactions.** Each element carries its own reaction queue
  (`custom_element_reaction_queue`, in its rare data). `enqueue_element` adds the element to
  the queue at the top of the stack, or to the backup queue if the stack is empty; in that
  case it enqueues a microtask, only once as long as the flag is raised.
- **`ElementQueue::invoke_reactions`** takes the elements one by one, in order, and calls
  `Element::invoke_reactions`, which empties the **whole** queue of the element, in a loop: a
  reaction added by a callback of the same element is run before moving on to the next
  element.
- **`pop_current_element_queue`** takes the whole stack out of its cell (`mem::swap`) before
  running the reactions, then puts it back. No borrow of the stack is active during a
  callback: this is the rule "mutate, release, enqueue, run".
- A reaction is data: `Upgrade(definition)` or `Callback(function, arguments)`. The arguments
  of a callback (old and new attribute values) are frozen when it is enqueued.
- **The opening and closing of the queue are generated**: `codegen.py` wraps the call of any
  operation marked `[CEReactions]` in Web IDL with `push_new_element_queue()` and
  `pop_current_element_queue(cx)`.

## 5. What carries over to a `NodeId` arena without `unsafe`

| Servo mechanism | Here |
|---|---|
| Reactions as data, arguments frozen when enqueued | **Adopted** (`rutilium_dom::reactions::Reaction`). |
| Stack of queues, backup queue, emptying at the checkpoint | **Adopted** (`push_reaction_queue`, `pop_reaction_queue`, `take_backup_reactions`). |
| Taking the queue out of its cell before running | **Obtained differently**: `pop_reaction_queue` returns the queue by value, the document is no longer borrowed when the binding runs. |
| Compile-time refusal of a script call during a borrow (`&JSContext` versus `&mut JSContext`) | **Equivalent**: exclusive `&mut Vm`. Our guarantee covers the whole document, not one field. |
| Opening of the queue generated from `[CEReactions]` | **Can be carried over**: our bindings are written by hand and open a queue around all DOM operations. Reading the attribute in `crates/rutilium-content/idl/` to open one only where needed remains to be done. |
| Element queues, one reaction queue per element | **To be adopted** (see 6.1). |

**Does not carry over, and is not needed**:

- `Dom<T>`, `Root<T>`, `RootCollection` and the `crown` lint answer a problem the arena does
  not have: a `NodeId` is an index, it cannot designate freed memory, and nodes do not leave
  the arena. The price is known: a detached and forgotten node is never given back (issue #72
  for JS wrappers).
- `DomRefCell` and its `unsafe` accesses for layout: the document has a single owner, layout
  reads it between two tasks. `unsafe` is forbidden in the workspace and nothing here
  requires it.
- Thread assertions: the document is lent to one task at a time, through `&mut`.

## 6. Recommendations

### 6.1 Element queues rather than reaction queues (issue #68)

This is the gap this study brings to light. `rutilium_dom::reactions` enqueues (element,
reaction) pairs and runs them in enqueue order. The standard, and Servo, enqueue **elements**
and empty the queue of each element entirely before moving on to the next. The difference
shows when an operation touches two elements alternately:

| Enqueued | Order of the standard | Current order in Rutilium |
|---|---|---|
| A connected, B connected, attribute of A | A connected, attribute of A, B connected | A connected, B connected, attribute of A |

It also shows when a callback of A enqueues a reaction for A while B is waiting: the standard
runs it before B. Recommendation: keep reactions as data, but store them per element in the
core, the queue of an operation containing only elements. The effect is to be measured on
`custom-elements/reactions/` of the Web Platform Tests; it is also the first of the open
questions of `dom-reentrance.md`.

### 6.2 Reading `[CEReactions]` from the IDL (issue #68)

Opening a queue around all operations is correct as long as the queue is empty, but it is not
what the standard says for operations that do not carry the attribute: their reactions must
go to the backup queue and wait for the checkpoint. Servo derives the list from the IDL; we
have the same files.

### 6.3 Keeping single ownership (issue #67)

Nothing in Servo invites introducing interior mutability into the core. Its most recent
mechanism (`safe_borrow_mut`) tries to obtain at compile time what single ownership already
gives us. The rule of `dom-reentrance.md` is confirmed as it stands.

### 6.4 A microtask for the backup queue (issue #70)

Servo processes the backup queue through a microtask enqueued at the first element, hence at
its rank among the other microtasks. Our checkpoint collects it first, then empties the
microtasks. The order differs if a promise is resolved before the first backup reaction. No
measured effect today; to be fixed with 6.1.
