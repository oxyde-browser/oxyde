# Extensions: capability model

Issue #76, tracking #64. Proposal: what an extension can ask for, at what point it is
checked, what the user accepts and how they go back on it. The "DOM" part is implemented in
`rutilium-ext`; the rest is described in order to be discussed.

## Two levels

An extension only has what was linked to it at instantiation, and on each document only what
its origin allows.

1. **Capabilities**, set by the manifest and accepted at installation. They decide which
   functions are linked to the instance. A missing capability means missing imports: a module
   that asks for them does not load (`Capabilities`, test
   `a_missing_capability_is_a_missing_import`). Nothing to check at run time, nothing to
   bypass.
2. **Right on the document**, decided by the host at each task according to the origin of the
   document it lends: none, read, read and write (`Access`, test
   `access_to_a_document_is_decided_at_each_call`). A write under a read right returns the
   `not-allowed` error (104) and does not touch the document.

## List of capabilities

| Capability | Granularity | WIT interface | Status |
|---|---|---|---|
| Read the DOM | per origin (host patterns) | `rutilium:dom/read`, listening to `events` | implemented for `document` |
| Modify the DOM | per origin; assumes read on the same origins | `rutilium:dom/write`, emitting `events` | implemented for four functions |
| Network | per destination origin, independent of page origins | `rutilium:net/fetch` | to be designed |
| Storage | one space per extension, fixed quota; no access to the storage of pages | `rutilium:storage/kv` | to be designed |
| Closed shadow DOM | all or nothing, added to read | `shadow-root` function of `read`, linked separately | to be designed |
| JavaScript bridge | per origin, added to write | `rutilium:js/bridge` | to be designed, see the threat model |

Host patterns: `exemple.fr` (this host), `*.exemple.fr` (its subdomains), `*` (all). `https`
and `http` schemes only; never the browser's internal pages, nor `file:`. No deny rule in a
first version: the right on an origin is the broadest of those the patterns give it.

Stricter than Manifest V3 on two points: read and write are separate, and network does not
follow from access to pages.

## When the check happens

- **At each task.** The host computes the right from the origin of the lent document, then
  calls the extension. The right does not outlive the call. Without a right on a document,
  the extension is not called at all for it.
- **Navigation.** All handles are refused (`Extension::navigated`), and the right is
  recomputed for the new document, once the final address is known: a redirect does not
  inherit the right of the starting address.
- **Frames.** The right is computed on the origin of the frame's document, not on that of the
  page that contains it. A frame from another origin is another document, with its own right
  and its own handles; having the right on the page gives nothing on it. `about:blank` and
  `srcdoc` take the origin of their creator.
- **Handles.** A handle obtained under a right is not a right: every function checks again. A
  handle kept from a read-and-write task does not allow writing during a read task.

## What the user sees and accepts

At installation, a list in plain language, one line per requested capability: "Read the pages
of exemple.fr", "Modify the pages of all sites", "Send requests to api.exemple.fr". Broad
requests (`*`, JavaScript bridge, closed shadow DOM) are highlighted. An update that asks for
more is suspended until agreed to again.

Revocation, from the extensions page:

- **Removing an origin or switching to read-only** takes effect at the next task, since the
  right is computed on each call. The extension receives `not-allowed` and keeps working
  elsewhere.
- **Removing a whole capability** does not remove the imports, otherwise the module would no
  longer load: its functions stay linked and answer `not-allowed`. Missing imports are
  reserved for the capabilities the manifest does not ask for.
- **Disabling the extension** stops its instances at the end of the task in progress.

## Threat model of the JavaScript bridge

The bridge lets an extension read properties of the page and call its functions. It is the
only capability that makes page code run on behalf of the extension, and receive values
chosen by it.

| Threat | Countermeasure |
|---|---|
| The page sets a trap: accessor, `Proxy` or `toString` that runs during a read | Every read through the bridge is treated as a call of page code: same budget, same precautions; no "safe" read |
| The page returns hostile values (huge strings, cyclic objects) | Only copied values cross: numbers, booleans, strings of bounded size; no JavaScript object reference on the Wasm side in a first version |
| The page blocks the extension (endless loop in a called function) | The call counts in the task's budget; when exceeded, the task is abandoned |
| Reentrancy: the page's function modifies the DOM during the call | Handles stay valid or are refused cleanly; the extension keeps no direct reference |
| An extension uses the bridge to act with the page's rights (requests authenticated through the page's `fetch`) | The bridge requires write on the origin; installation says so in plain language ("act as you on this site") |
| The page detects or impersonates the extension | The bridge installs nothing in the page; calls come from the host |
| The page gets the extension called | No page-to-extension direction through the bridge: the page sees neither exports nor objects of the extension |

Absent by default. To be audited before any deployment.

## Known limitations

- The manifest (#77) does not exist: nothing yet computes the right from patterns and an
  origin. The tests pass the right by hand.
- Only one page calls an extension today, in tests; frames are not wired up.
- Read only offers `document`: the read / write separation is proven on few functions.
- Network, storage, closed shadow DOM and JavaScript bridge are proposals without code.
