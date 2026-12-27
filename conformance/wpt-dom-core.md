# Conformance safety net of the DOM core migration

Issue #82, tracking #64. The algorithms of the DOM standard move down from
the JavaScript binding to `rutilium-dom`, so that pages and WebAssembly
extensions go through the same path. The Web Platform Tests, run through
the JavaScript engine, check that nothing is lost on the way.

## Rule

Before and after each batch, the `dom/`, `custom-elements/` and
`shadow-dom/` directories are run with `--journal`; the two journals are
compared. No passing subtest may be lost, otherwise the description of the
PR names each case. For what touches the event loop, `html/webappapis/` is
measured the same way.

```
cargo build -p rutilium-wpt --release
target/release/rutilium-wpt --journal avant.journal dom custom-elements shadow-dom
# … the batch …
target/release/rutilium-wpt --journal apres.journal dom custom-elements shadow-dom
diff <(grep '^PASS' avant.journal | sort) <(grep '^PASS' apres.journal | sort)
```

## Readings

`web-platform-tests/wpt` suite at commit `632168c` (26 December 2026),
58,862 subtests reported on the three directories. The suite has grown
since the previous publication of [wpt.md](wpt.md) (736 files in `dom/`,
774 today): the rates of that file went down for this reason, not because
of a regression.

| Step | PR | Subtests passed | Lost |
|---|---|---:|---:|
| Baseline, before the move | | 49,549 | |
| Batches 1 to 3: tree mutations, `Range`, attributes | #86 | 49,549 | 0 |
| Batch 4: operations of `Node`, `CharacterData` and `Document` | #94 | 49,549 | 0 |
| Batch 5: accessors that modify the tree | #96 | 49,549 | 0 |
| Batch 7 in part: event propagation path | #97 | 49,549 | 0 |
| Batch 6: reaction stack in the core | #100 | 49,549 | 0 |
| JavaScript binding wired to the reaction stack | #103 | 49,733 | 3 |
| Content of `<template>` in a document without a window | #105 | 49,744 | 0 (the 3 came back) |
| Single checkpoint, host tasks | #106 | 49,744 | 0 |
| Host listeners and events | #107 | 49,744 | 0 |
| A single task queue per page | #109 | 49,744 | 0 |
| Element queues, reading of callbacks | #112 | 49,753 | 0 |
| Strings: ASCII fast path | #113 | 49,753 | 0 |
| `isTrusted`, `element.click()` | #121 | 49,753 | 0 |

`html/webappapis/`: 732 subtests passed out of 1,546, the same before and
after #109 and #121.

At the time of these readings, `dom/` stood at 46,896 subtests out of 53,271 and
`custom-elements/` with `shadow-dom/` at 2,857 out of 5,591. The current detail by
directory is in [wpt.md](wpt.md) and [wpt-composants.md](wpt-composants.md), which have
been regenerated since.

## The same path from WebAssembly

WPT cannot drive an extension. The cross tests of
`crates/rutilium-content/tests/extensions.rs` (issue #84) play this role:
each scenario is run by a script then by an extension, and the page must
keep the same journal (custom element callbacks, `MutationObserver`,
collections, `Range`, `NodeIterator`). They cover insertion, removal,
moving and attribute setting; the rest of the interface will enter them
with the host functions to come.

## Limitations

- The readings were taken on Linux, not on Windows.
- The directories of `html/` other than `webappapis/` are not rerun at
  each batch; yet they depend on the DOM.
- The subtest rate overestimates conformance, for the reason given at the
  top of [wpt.md](wpt.md).
