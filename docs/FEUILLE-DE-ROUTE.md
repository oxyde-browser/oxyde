# Rutilium roadmap

Status as of 12 November 2026, `main` branch, after the merge of PR #8.

- `anatase` passes **48,501 test262 tests out of 48,795 (99.4%)**; 294 remain.
- Milestones 1 to 3 of the plan (foundation, first pixel, the interface of the design mock-up)
  are finished.
- Milestones 4 (JavaScript and DOM), 5 (multi-process), 6 (layout) and 7 (browser features)
  are **started and usable, none is finished**; what they still need is taken up in part 3.
- Milestones 8 to 10 have not been started.

**Rutilium is not yet a daily-driver browser.** Part 3 is the list of what it takes for it to
become one, in the order in which to do it; it is the one that serves as the task list.

The test counts of the steps, further down, date from the initial measurement (77.4%); they
are orders of magnitude, because fixing one area often makes tests filed under another pass.

### Progress of the steps

| Step | At the start | Remaining | Status |
|---|---:|---:|---|
| A and B — language, direct `eval` | 1,839 | 352 | almost finished |
| C — common built-ins | 1,743 | 217 | almost finished |
| D — shared buffers, typed arrays | 1,024 | — | finished |
| E — regular expressions | 855 | — | finished |
| F — recent proposals | 938 | — | finished |
| G — Temporal | 4,614 | 0 | finished |
| Realms (`$262.createRealm`) | — | 33 | mostly done (108 tests gained) |

What remains in A, B and C comes down to a few fundamental limitations:

- **UTF-8 strings**: a string cannot carry a lone surrogate (one half of a UTF-16 pair),
  which skews `codePointAt`, `isWellFormed`, `encodeURI` and `JSON.stringify` on those cases.
- **`this` captured by arrow functions** before `super()`: the arrow keeps the value seen
  when it was created.
- **Modules**: temporal dead zone of imported bindings, ambiguous exports, `import()` of a
  module that is still awaiting.
- **Sparse arrays** of more than 2^26 elements and live iterators of `Map` and `Set`.

## Part 1 — Reaching 100% of test262

The measured suite covers the `language`, `built-ins` and `annexB` folders. It contains
features that are recent or still at the proposal stage (Temporal, `using`, `import defer`,
ShadowRealm): aiming for 100% means implementing those too.

Chosen order: first what real sites use and costs little, Temporal last because it weighs
42% of the remainder on its own and blocks nothing else.

| Step | Content | Tests | Target rate |
|---|---|---:|---:|
| A | Long tail of the language | 1,617 | 80.7% |
| B | Direct `eval` | 222 | 81.2% |
| C | Common built-ins | 1,743 | 84.8% |
| D | Shared buffers and typed arrays | 1,024 | 86.9% |
| E | Regular expressions | 855 | 88.6% |
| F | Recent proposals | 938 | 90.5% |
| G | Temporal | 4,614 | 100% |

### A — Long tail of the language (1,617 tests)

These are scattered gaps, with no single piece of work behind them:

- **Classes** (418): private members installed before `super()` returns, shadowed private
  accessors, decorators, fields evaluated twice on a double `super()`.
- **Async generators** (96): `yield*` must forward `next(v)`, `throw()` and `return()` to the
  delegated generator, and await the values.
- **Rest of the language** (1,047): tagged templates (not supported), `arguments` object
  mapped to the parameters, naming of anonymous functions by `&&=`, completion values of
  statements, tail calls, distinct prototypes for generator and async functions.
- **Annex B** (56): remaining cases of functions in blocks.

### B — Direct `eval` (222 tests)

`eval` is currently always evaluated in the global scope. A direct `eval` must see and create
the caller's local variables. Local variables live in registers: functions that contain
`eval` need a dynamic scope, as for `with`.

### C — Common built-ins (1,743 tests)

- **Promise** (349): `Promise.allKeyed`, closing of iterators on error, promise capabilities
  built by a subclass.
- **Symbol.species** in `Array` (194), `Promise`, `Map`, `Set`, `ArrayBuffer`.
- **Function** (191): `toString` faithful to the source, `bind` on a bound target, prototypes
  of `GeneratorFunction` and `AsyncFunction`.
- **Array.fromAsync** (95), **Number / Math / BigInt / JSON** (182), **Object / Reflect /
  Proxy** (124), **Map / Set** (95), **String** (93), **Date** (27), miscellaneous (263).
- **WeakRef, FinalizationRegistry, WeakMap, WeakSet** (130): requires weak references in the
  garbage collector; today `WeakMap` and `WeakSet` keep their keys alive.

### D — Shared buffers and typed arrays (1,024 tests) — done

- **SharedArrayBuffer and Atomics** (495): `SharedArrayBuffer` is there (104 tests out of
  104), on storage whose bytes are shared between agents, as is `Atomics` for one agent and
  for several (389 out of 389): `add`, `and`, `compareExchange`, `exchange`, `load`, `or`,
  `store`, `sub`, `xor`, `isLockFree`, `wait`, `waitAsync`, `notify`, `pause`. The runner
  provides `$262.agent`: each agent is an engine on its own thread, and the tests check the
  memory that is really shared and the wake-up by `notify`. `waitAsync` registers a wait and
  returns a promise, settled between two tasks by the waiting agent; for this the runner has
  an event loop (`setTimeout`, pending waits).
- **TypedArray, ArrayBuffer, DataView** (529): species constructors are consulted (`slice`,
  `filter`, `map`, `subarray`, `from`, `of`), traversals read elements as they go,
  `toLocaleString` calls that of each element (TypedArray: 1,405 tests out of 1,453).
  `Uint8Array` reads and writes base64 and hexadecimal (`fromBase64`, `fromHex`, `toBase64`,
  `toHex`, `setFromBase64`, `setFromHex`: 68 tests out of 70). Immutable buffers are there
  (`immutable`, `transferToImmutable`, `sliceToImmutable`): every write to them is refused,
  by typed arrays, `DataView` and `Atomics` (61 dedicated tests out of 66; the other 5
  require import attributes). When `new.target` has no object `prototype`, the default
  prototype is taken from its realm, for all native constructors (80 tests, about fifty of
  them outside this step). Typed arrays, `ArrayBuffer`, `DataView` and `SharedArrayBuffer`
  now pass all their tests.

### E — Regular expressions (855 tests) — done

- **Unicode properties** `\p{…}` (464): done, on the ICU4X tables (general categories,
  scripts and their extensions, binary properties). 357 more tests. The tables are at
  Unicode 18 and the suite targets Unicode 17: 91 tests fail on characters whose properties
  changed. Properties of strings (`RGI_Emoji`…) come with the `v` flag. Along the way,
  repeating a single-character atom (`a*`, `\p{L}+`) no longer costs stack space per
  iteration.
- **Modifiers** `(?ims-ims:…)`: done (66 tests out of 70). The `i`, `m` and `s` flags are
  carried by each instruction; with `u`, case follows Unicode simple case folding. The 4
  remaining tests require that a `.` without `u` take only one half of a surrogate pair,
  which UTF-8 strings do not allow.
- **`v` flag**: done (184 tests). Nested classes, difference `--`, intersection `&&`,
  strings `\q{…}`, properties of strings (`Basic_Emoji`, `Emoji_Keycap_Sequence`,
  `RGI_Emoji_Modifier_Sequence`, `RGI_Emoji_Tag_Sequence`). `RGI_Emoji` and its flag and
  joiner sequences are missing, for lack of tables (14 tests).
- **Rest** (170): done, `RegExp.escape`, `RegExp.prototype.compile`, the inherited static
  properties (`RegExp.$1`, `lastMatch`…), the `d` flag (indices) and the constructor for
  objects that claim to be regular expressions (93 tests), then duplicate named groups
  (allowed in distinct alternatives) and Unicode group names, escapes included (27 tests).

115 failures remain in `RegExp`: 91 come from the Unicode version of the suite, 14 from the
emoji tables, and about ten from UTF-8 strings (lone half surrogates).

### F — Recent proposals (938 tests)

- **`using` and `DisposableStack`** (338): the built-ins are done (`Symbol.dispose`,
  `Symbol.asyncDispose`, `DisposableStack`, `AsyncDisposableStack`, disposal of iterators:
  236 tests), written in embedded JavaScript, as are the `using` and `await using`
  declarations (131 tests): in blocks, function and module bodies, and loop heads. A scope
  that declares one holds a stack of resources, emptied when it is left, by a jump as well as
  by an exception. Along the way, the names bound by the head of a `for…in` or `for…of` are
  in the temporal dead zone while the iterated object is evaluated.
- **`import defer`, `import source`, import attributes** (320): the call forms
  `import.source(x)` and `import.defer(x)` are parsed (149 tests). `import.source` loads the
  module and then rejects its promise, since a JavaScript module has no source to return.
  Import attributes are done (24 tests): `with { type: "json" }` and `with { type: "text" }`
  give a module whose only export, `default`, is the value of the file; `import()` receives
  them through its second argument. The `bytes` type is missing (5 tests): the module loader
  only provides text.
  `import defer * as ns` and `import.defer(x)` are done (95 tests): the module is loaded and
  linked, then evaluated on the first use of a property of its deferred namespace; its parts
  with top-level `await` are evaluated ahead of time. About ten tests remain on the
  evaluation order between asynchronous modules.
- **Module bindings**: the top-level `let`, `const` and classes of a module are in the
  temporal dead zone as soon as it is loaded, its `var`s are `undefined` (26 tests, 21 of
  which the runner was getting wrong by loading twice a module that imports itself). Early
  errors of modules (25 tests): a top-level function cannot be redeclared, an exported name
  must be declared, `export default function () {}` is a declaration. What remains: the
  functions, only created at evaluation, and the namespace object, which is not yet an exotic
  object.
- **Remaining `Iterator` helpers** (216): done, `zip`, `zipKeyed`, `chunks`, `windows`,
  `includes` and `join` (210 tests). 3 tests remain that write `length = 2^32 - 1` on an
  array: Rutilium's arrays are dense.
- **ShadowRealm** (64): done, all 64 tests pass. `evaluate` runs the code in a separate
  realm; only primitives and functions, wrapped, cross the boundary. A realm created this way
  lives as long as the engine instance.

### G — Temporal (4,614 tests)

Seven types (`Instant`, `PlainDate`, `PlainTime`, `PlainDateTime`, `PlainYearMonth`,
`PlainMonthDay`, `ZonedDateTime`), `Duration`, `Temporal.Now` and
`Date.prototype.toTemporalInstant`. **Done**: all 4,614 tests pass. The object is written in
embedded JavaScript (`crates/anatase/src/builtins/temporal/`) and is only built on its first
use in a realm.

Limitations, outside the scope of these tests (they belong to `intl402`):

- no **IANA time zone database**: only `UTC` and fixed offsets (`+01:00`) exist, and
  `Temporal.Now.timeZoneId()` is `UTC`;
- only the `iso8601` **calendar** exists;
- `toLocaleString` returns the ISO form, for lack of `Intl`.

### Rules kept at every step

- The rate never regresses: each block is compared test by test with the previous measurement.
- The gate stays green: `cargo fmt`, `clippy -D warnings`, tests, `cargo deny`.
- The report [conformance/test262.md](../conformance/test262.md) is republished at each
  milestone.

## Part 2 — The rest of the browser

The original plan remains the reference. What follows refines it in the light of the current
state.

### Finishing milestone 4 on the web side

The engine is only one half of the milestone; the other is what pages can do with it.
Branch `jalon-4-web`, stacked on `test262-conformite`.

Done:

- **DOM**: 241 members available out of 291 described by Rutilium's IDL (82.8%); conforming
  events (`Event`, `CustomEvent`, capture and bubbling, `dispatchEvent`), `MutationObserver`,
  document fragments, collections, `dataset`, one interface per tag (`HTMLInputElement`,
  `HTMLAnchorElement`…).
- **Page networking**: `fetch` with method, headers and body under CORS control (preflight
  included), `XMLHttpRequest`, `URL`, `URLSearchParams`, `Headers`.
- **Navigation**: complete `location`, `history` (`pushState`, `popstate`), form submission
  with GET and POST.
- **Miscellaneous**: `localStorage`, keyboard events, `AbortController`, `TextEncoder`,
  `structuredClone`, `matchMedia`, `FormData`.

Remaining:

- **Web Platform Tests**: the runner (`rutilium-wpt`) measures `dom/` — 309 fully passing
  test files out of 693 (44.6%). The measurement guided the standard's mutation algorithms,
  real `DOMException`s, multiple documents (`document.implementation`), `Range`,
  `NodeIterator`, `TreeWalker`, `Selection`, namespaces and `Attr` nodes, live collections,
  `classList`, passive listeners, named access on `window`, `moveBefore`, then frames. What
  remains, by decreasing gain: an XML parser (XML documents of frames, `DOMParser`), the
  tests driven by WebDriver (`testdriver.js`), `Observable`, `customElements`, then `url/`
  and `encoding/`.
- **Frames (`<iframe>`)**: each frame has its own JavaScript realm (global object and DOM
  interfaces of its own) and its document, in the same arena as the page; `contentWindow`,
  `contentDocument`, `parent`, `top`, `frameElement`, loading of `src` and `srcdoc`,
  attribute handlers (`onload="…"`). A frame of another origin but of the page's site
  (`consent.example.com` in `www.example.com`) is loaded in the page's process; each window
  then only holds an opaque object in place of the other (`postMessage`, the tree of frames,
  `closed`, a write-only `location`), and messages cross as text, so that no object of one
  origin reaches the scripts of the other. Limitations: a frame is painted with its
  linked style sheets, its images, its background images and, for a frame of the page's own origin, its web fonts; it scrolls,
  takes clicks (a link followed in a frame navigates the frame), pointer moves and buttons,
  and typing in its fields; a frame of another site runs in a process of its own (milestone 5)
  and exchanges messages with its page; the browser puts its picture in the page's, at the
  size of the frame, and sends it the clicks, the wheel and the keyboard (not yet text
  selection, the context menu or find in page); it stays empty
  without a renderer process; a frame of another origin has its own storage areas but no cookies yet;
  the `sandbox` attribute is enforced (scripts, origin, forms, navigation of the page), not
  the `sandbox` directive of a content security policy; transferable objects do not cross
  origins; `X-Frame-Options` and `frame-ancestors` are not enforced.
- **Tied to layout (milestone 6)**: painting of and typing into form controls and focus
  (done, step H), `getComputedStyle`, dimensions (`clientWidth`, `scrollTop`…),
  `IntersectionObserver`, `ResizeObserver`.
- **Storage and network**: done — constructible `Blob`, `File`, `FileReader`, `Request` and
  `Response`; cookies (RFC 6265 jar in `sagenite`, `Secure`, `HttpOnly`, `SameSite`,
  `__Host-` and `__Secure-` prefixes, no implicit third-party cookies, `document.cookie`).
  What remains: writing the jar and `localStorage` to disk (milestone 7, with history and
  bookmarks) and the public suffix list.
- **Realms**: done in `anatase` (108 test262 tests gained) and used by frames; what remains
  is `ShadowRealm` and the few tests that read the realm of a bound function or of a `Proxy`.

### Milestone 5 — Multi-process

Browser, network, per-site renderer and GPU processes; `rutilium-ipc`; Windows sandbox
(AppContainer, restricted tokens); site isolation; "Tab crashed" screen. It is also the time
for `SharedArrayBuffer` and workers, which need several threads.

Branch `jalon-5-multi-processus`, stacked on `jalon-6-mise-en-page`.

Done:

- **Messages between processes** (`rutilium-ipc`): binary codec written on the standard
  library (`Encode`, `Decode`, `ipc_struct!` and `ipc_enum!` macros), bounded frames, channel
  with a reader thread, launch of a child process connected through its standard input and
  output — so it needs no rights on the system to talk to its parent. A received message is
  treated as hostile: decoding checks every length before allocating and does not panic.

- **Display list on the wire** (`rutilium_paint::wire`): fonts and images travel only once;
  the recipient rejects any inconsistent list.
- **Renderer process per tab** (`rutilium --type=renderer`): each web page or local file is
  loaded, scripted, laid out and painted in its own process, which opens neither file nor
  connection — it asks the browser for its resources, and the browser only reads a file for
  a local document. The browser keeps the window, the network, the cookies and compositing:
  the wheel scrolls without waiting for the renderer process. If that process disappears,
  only its tab shows "This tab crashed"; if the browser disappears, its renderer processes
  stop. `--single-process` keeps everything in the browser; `about:crash` crashes the
  renderer process, to check. A `--screenshot --page-only --multi-process` capture goes
  through a renderer process: the integration tests compare it, pixel for pixel, with the
  rendering in the browser.

- **"This tab crashed" screen**: "Reload the page" starts a new renderer process, "Close the
  tab" closes the tab.
- **Windows sandbox** (`rutilium-sandbox`): the renderer process is started with a restricted
  token (privileges removed; access limited to what is open to everyone, to users or to the
  session, so neither the profile files nor the registry of the user), an access list that
  closes its memory to the other renderer processes, a low integrity level (no
  writes), a job object (it dies with the browser, starts no process, has neither clipboard
  nor system settings) and only the handles of its pipes. Its main thread starts with a wider
  token, as the window libraries of the system may not initialize otherwise, and gives it up
  before any content; no other renderer process can take that token. It then hardens itself: no code
  generated at run time, no extension points, no remote library. A test starts a probe in
  the sandbox and observes these refusals, with a control outside the sandbox to back it up.
  `--no-sandbox` gives it up, for diagnosis. It is the only crate of the project that
  contains `unsafe` code (Win32 calls), each block being justified.

- **Network process** (`rutilium --type=network`): HTTP, TLS and cookies leave the browser
  for a separate process, to which it sends its requests over a channel; requests are served
  in parallel. If that process disappears, the requests in flight fail and another one is
  started at the next request. Its sandbox is looser than the renderer's
  (`Policy::Networked`): privileges removed, low integrity, job object, but no restriction by
  SIDs, which name resolution refuses. Local files are still read by the browser.

- **Site isolation**: a renderer process is locked to a site. A navigation to another site —
  including through a redirect — goes through a fresh process. The browser holds this lock
  according to what it has itself requested and received from the network, never according
  to what the process claims: it only serves it a document for the navigation it entrusted to
  it, and resources, script requests or cookies only on behalf of a document of its site;
  the displayed address and address changes without a load stay on that site; a web page does
  not open a local file.

Limitations at this stage: frames of the page's site live in its process; a frame of
another site has a process of its own, locked to its site, and talks to its page through
the browser, but its picture and its input are still to come, and the frames of its own
document stay empty (see "Frames" in milestone 4; plan in
`docs/architecture/cross-site-frames.md`); two tabs of the same site each have their
process; a redirect to another site is requested twice from the server; accessibility
does not see the content of a remote page. The sandbox is not an `AppContainer`: the renderer
process can still read what is readable by everyone on the machine and open network
connections; the network process can read what the user can read; `win32k` is not locked
down. Cookies live in memory in the network process and are lost if it stops. No GPU process:
rasterization stays in the browser.

Remaining: workers (`SharedArrayBuffer` and `Atomics` are done, step D of test262); the GPU
process; frames from another site in their own process.

### Milestone 6 — Full layout and compositor

Flex, grid, tables, floats, positioning, transforms, animations and transitions, composited
layers, scrolling off the main thread. This is the milestone that takes most sites from
"readable" to "faithful". WPT dashboard for CSS and layout.

Branch `jalon-6-mise-en-page`, stacked on `jalon-4-web`.

Done:

- **Measurement**: the WPT runner executes the 2,267 `testharness.js` tests of `css-flexbox`,
  `css-grid`, `css-position`, `css-sizing`, `css-tables`, `css-box`, `css-display`,
  `css-align`, `CSS2` and `cssom-view`. Starting point: 213 fully passing files (9.4%),
  today 569 (25.1%); a read forces layout if the document has changed.
- **Positioning**: `position: relative`, `absolute`, `fixed`, `inset` offsets, containing
  blocks, percentage heights, `calc()`, Ahem test font (`@font-face`).
- **Flex and grid** (`rutilium_layout::flex`, `rutilium_layout::grid`): complete flex
  algorithm (lines, wrapping, `flex-grow`/`shrink`/`basis`, alignment, `order`, `gap`); grid
  with explicit and implicit tracks, `fr`, `minmax()`, `repeat()`, auto-placement, named
  areas, item alignment.
- **Painting**: stacking order (`z-index`), clipping (`overflow`), `opacity`, `visibility`.

- **Tables** (`rutilium_layout::table`): cell grid with `colspan`/`rowspan`, reordered header
  and footer, anonymous rows and tables; automatic layout (minimum and maximum content
  widths, pixel and percentage widths) and `table-layout: fixed`; `border-spacing`,
  `border-collapse` (approximated: a single border per edge), `caption-side`,
  `vertical-align` of cells; HTML attributes `cellspacing`, `cellpadding`, `border`,
  `valign`, `nowrap`. Remaining: `<col>`, baseline alignment, full conflict resolution of
  collapsed borders.

- **Floats** (`rutilium_layout::floats`): `float`, `clear`, text lines shortened alongside
  floats, boxes with their own context placed next to them, formatting contexts that contain
  their floats. Remaining: floats nested in an inline element, `shape-outside`.
- **Content-based sizes**: `width: min-content`, `max-content`, `fit-content`;
  `aspect-ratio` for block, floated and positioned boxes. Remaining: these keywords on
  `height`, `min-*` and `max-*`, `aspect-ratio` on flex and grid items.

- **Transforms**: `transform` in the plane and in space, `transform-origin`, `perspective`,
  `transform-style` and `backface-visibility` (a box in perspective stays a parallelogram); painting by transformed groups, hit testing by inverse
  transform, transformed `getBoundingClientRect`; a transformed box is a containing block and
  stacks like a positioned box. Measured separately
  ([wpt-animations.md](../conformance/wpt-animations.md)): 27 files out of 363 at the start.
- **Animations and transitions** (`brookite::animation`): `@keyframes`, `animation-*` and
  `transition-*` properties and their shorthands, timing functions (`cubic-bezier()`,
  `steps()`), interpolation of lengths, colors, numbers and transforms; animated values are
  inherited, `!important` wins over an animation. The page and its script engine share one
  animator and one clock; the `animationstart`/`iteration`/`end`/`cancel` and
  `transitionrun`/`start`/`end`/`cancel` events are dispatched, and a running animation
  requests a frame every 16 ms. Timers now follow the page's clock, which gives tests a
  consistent virtual time. Measurement: 57 files out of 363 (15.7%). Remaining: the Web
  Animations API, on which most of the tests depend, and interpolation of transforms by
  matrix decomposition.

- **Composited scrolling** (`rutilium-compositor`): painting designates each scrollable area
  (`overflow` other than `visible`) by an identifier and does not freeze its position; the
  offset is applied at compositing time, so scrolling the window or an element requires
  neither style, nor layout, nor painting again. The scroll tree clamps offsets, routes the
  wheel to the area under the pointer and then to those that contain it, and draws the
  scrollbars; `position: fixed` no longer follows the window. On the script side:
  `scrollTop`/`scrollLeft`, `scrollTo`/`scrollBy`/`scroll` (elements and window),
  `scrollIntoView`, `scrollX`/`scrollY`, `document.scrollingElement`, `scroll` event.
  Remaining: compositing off the main thread, cached layers, animations run by the
  compositor, smooth scrolling, `position: sticky`.

Rest of the milestone: the Web Animations API; the WPT reference tests (image comparison),
which cover the painting that `testharness.js` tests do not see; `<col>`, the baseline in
tables, vertical writing modes.

### Milestone 7 — Browser features

The remaining screens of the mock-up: settings, history, bookmarks, downloads, site info,
permissions, find in page, private browsing, command palette, passwords, first launch,
horizontal tabs, context menus, printing. Persistence is added to these.

Branch `jalon-7-fonctions`, stacked on `jalon-5-multi-processus`.

Done:

- **Profile** (`rutilium-storage`): one folder (`%LOCALAPPDATA%\Rutilium\Profil`, or
  `--profile`), one text file per kind of data, replaced in one go; the history is a log
  appended in place. Reading tolerates a truncated or damaged file and bounds what it accepts.
- **Session**: tabs, pinned tabs, spaces, split view and closed tabs come back at the next
  launch; only the displayed tab is reloaded, the others are when they are opened.
- **History**: each new successful navigation is recorded, with its title (going back and
  reloading are not). 20,000 visits at most.
- **Bookmarks**: Ctrl D adds or removes the page.
- **History and Bookmarks screens** (library, Ctrl H and Ctrl Shift O): visits grouped by day
  in local time, search as you type, removal of a line, clearing of the history after
  confirmation; a page opens in a new tab. Local time comes from `rutilium-platform` (Win32
  API; UTC elsewhere).

- **Settings screen** (Ctrl , or the sidebar button): accent color, session restore at
  startup, search engine, history retention, clearing of the history. Each setting has an
  effect and is kept in the profile; those of the mock-up that have no effect yet (tab
  layout, light theme, performance, trackers) are not shown.

- **Command palette** (Ctrl K): laid over the pages, it searches at once in open tabs,
  history, bookmarks and browser commands, with filters (Tab); its last line opens the typed
  address or starts the search. Ctrl Shift S splits the view. The list does not scroll yet.

- **Private browsing** (Ctrl Shift N, or `--private`): a separate window, which is another
  process with its own network process. Neither session nor history is read or written
  there; its cookies, in memory, do not mix with those of the main window and disappear with
  it; only added bookmarks join the profile, without overwriting those of the other windows.
  The purple tint of the mock-up only covers the title bar and the "New tab" page.

- **Find in page** (Ctrl F): a floating bar at the top of the pane; matches are highlighted,
  the current one in another color, and the page scrolls to it; Enter and Shift Enter cycle
  through them. The search ignores case and crosses inline elements. It runs where the page
  lives: in the renderer process in multi-process mode, through two more messages.
  Limitations: a match does not span two blocks; inner scrollable areas do not scroll to the
  match; accents count.

- **First launch**: on a fresh profile, a two-step welcome — import the bookmarks of Chrome
  or Edge if they are installed (their `Bookmarks` file, read as untrusted input, folders
  flattened), then choose the accent color. The mock-up also offers history, passwords, tabs,
  layout and default browser: none of that exists yet, so none of it is offered.

- **Horizontal tabs**: the "Tab layout" setting. Tabs move into the title bar; a toolbar
  carries navigation, the address, split view, spaces and settings. The tab strip does not
  scroll and recently closed tabs are not listed there; the page keeps its margins and
  rounded corners, where the mock-up attaches it to the edges.

Remaining: bookmark folders; import from Firefox; the screens (downloads, site info,
permissions, passwords, context menus, printing); cookie persistence; a lock on the profile.

### Milestone 8 — JavaScript performance

The register interpreter is enough for conformance, not for speed. Baseline then optimizing
JIT, generational and concurrent garbage collector, inline caches for property accesses,
WebAssembly.

### Milestone 9 — Extended web platform

Storage (IndexedDB, quotas), audio and video, canvas, WebGL and WebGPU, WebRTC, service
workers, DevTools protocol and its screen, extensions (in WebAssembly, see step P), PDF,
installer and updates.

### Milestone 10 — Other systems

macOS, Linux, then mobile: Rustine OS, Android, iOS and iPadOS. Windows stays the only target
until then. Detail, starting state and order: step Q.

### Order followed so far

Steps A to C of test262, end of milestone 4 on the web side and Web Platform Tests, milestone
6 before milestone 5, then steps D to G of test262 and the start of milestone 7. What comes
next is the subject of part 3.

## Known debts not to forget

- A thread of the AMD graphics driver keeps one core busy at idle after a few frames; cause
  not understood.
- The `Array.prototype` methods that modify the array directly ignore a frozen length.
- A module with top-level `await` also blocks its sibling modules.
- Two windows open on the same profile overwrite each other: a lock is missing.
- `Temporal` only has the `iso8601` calendar and the `UTC` and fixed-offset time zones.
- Stacked PRs are merged in order, from the base to the top; otherwise, target `main`.

## Part 3 — Towards a fully usable version

Goal: that a person can make Rutilium their daily browser on Windows. "Fully usable" has a
verifiable definition, given step by step; as long as an item is not ticked **and measured**,
it is not done.

Three milestones, to be reached in order:

| Milestone | What it allows | Steps |
|---|---|---|
| **Alpha** | reading and using common sites, without spending the day on it | H, I, J |
| **Beta** | using it every day, handing it to testers | K, L, M, N |
| **1.0** | recommending it to someone, with figures to back it up | O, P, Q, R |
| ongoing | the repository can be understood and followed from the outside | S |

The order puts first what nothing else can be seen without: as long as common sites do not
load and one cannot type into them, neither the remaining screens nor speed matter.

### H — Everyday sites load (alpha)

The heaviest gap. Measurement: a **list of 50 reference sites**, kept in
`conformance/sites.md`, tried by hand and by screenshot at each milestone; for each one, does
the page display, can one sign in, can one perform the main action?

- [x] Draw up the list (search, encyclopedia, press, webmail, video, shopping, banking,
      public services, technical documentation, social networks) and record the starting
      state: [conformance/sites.md](../conformance/sites.md). Start: 14 readable pages out of
      50; on 14 November 2026: 20; on 15 November: 19 (eBay gained, Vimeo and X lost), 45
      seconds at most. Only the display of the home page is measured; signing in and the main
      action remain to be tried.
- [x] Layout of nested flex and grid containers in linear time (it doubled at each level:
      GitHub never displayed); script errors say where they originated (functions in
      progress, line and column of their definition, address of the script).
- [x] JavaScript engine: reading strings by index in linear time (it was quadratic: X, Vimeo
      and Mastodon never returned control), function return independent of the number of
      captured variables, fast path for simple instructions. Measurements against V8:
      [bench/moteur-js.md](../bench/moteur-js.md).
- [x] Why a page is slow: log of the steps of a load and of long scripts (`RUTILIUM_JOURNAL`
      variable). It showed that the time went mostly outside the JavaScript engine: style
      computation (every rule tried on every element; rules are now indexed by identifier,
      class and name), unanswered requests waited for until the capture timeout, a fresh
      connection per resource (HTTP/2 connections are now shared).
- [ ] Styles: the computation is still complete on every read that follows a write (no
      recomputation limited to the touched elements); a script that alternates writes and
      `getComputedStyle` reads pays for it on every iteration.
- [x] Network: HTTP/1.1 connections are reused (an idle connection serves the next `GET` or
      `HEAD` request to the same host; six idle per host, thirty seconds at most); in-memory
      HTTP cache (`200` responses to `GET`s that their server allows to be kept: `max-age`,
      `Expires`, freshness estimated from `Last-Modified`, `no-store`, `no-cache`, `Vary`,
      `Age`; revalidation with `If-None-Match` and `If-Modified-Since`, a `304` serves the
      kept body again), partitioned by the site of the requesting document. "Reload" forgets
      what is kept for the site of the page.
      Limitations: nothing on disk (the cache is emptied with the network process); 64 MiB in
      total, 8 MiB per response; neither redirects nor partial responses are kept; no
      `stale-while-revalidate`; "Reload" reloads the whole site instead of revalidating; a
      `POST` does not invalidate the response kept for the same address; the time saved has
      not been measured on real sites.
- [x] JavaScript engine: building a string with `s += …` no longer copies the whole string on
      each append (quadratic cost: 200,000 appends of two characters took 3.1 s, 38 ms now;
      an HTML list of 200,000 lines, 68 s, 0.18 s now). Applies to a local or captured
      variable of a function. LIMITATION: a string built in a property (`this.html += …`) or
      in a global variable is still copied on each append.
- [x] JavaScript engine, first interpreter optimizations: a call no longer builds the list of
      its arguments when the function only reads them through its parameters; `|`, `&`, `>>>`
      and `%` between integers no longer go through the remainder of a floating-point
      division; an assignment or an `i++` whose value is unused no longer copies it. `i++`
      and `s += x` on a local variable, when their value is unused, fit in one instruction
      that writes in place. On the `bench/moteur-js` tests: function calls −21%, property
      read −49%, `try`/`catch` −57%, arithmetic loop −33%. Profiler finding: the time goes
      into the number of instructions executed per loop iteration, not into property lookup
      (a slot cache per read site, tried, only gained 3%).
- [ ] JavaScript engine, what remains before the JIT of milestone 8: concatenation in a
      property or a global variable (still quadratic), lighter call frame, less naive
      compiler (fused compare and jump, fewer register copies), then object shapes and
      property access cache. Progress made on 26 December 2026, see the previous item. Goal:
      the order of magnitude of V8's interpreter; we are at nine times slower on calls and
      three times on property reads.
- [x] **Typing into pages**: focus (`focus()`, `blur()`, `document.activeElement`, `:focus`,
      `:checked`, `:disabled`, tabbing), editable text fields with a caret (arrows, Home,
      End, Backspace, Delete, `maxlength`, `readonly`, masked password, placeholder text),
      checkboxes, radio buttons, drop-down lists (arrows), `<textarea>`, submit button, Enter
      submitting the form, `input`, `change`, `focus`, `blur` events. Test page:
      `tests/pages/formulaires.html`.
      Checked by tests and by screenshots; not yet tried with the keyboard in the window on
      real sites (this will be done with the list of 50 sites).
- [x] Single-line fields: keyboard selection (Shift with the arrows, Home, End; Ctrl A),
      highlighted; Ctrl C copies, Ctrl X cuts, Ctrl V pastes in place of the selection
      (without line breaks, within the `maxlength` limit); a password cannot be copied; a
      click places the caret at the nearest character. The clipboard is only read on Ctrl V.
      A text area receives pasted text at its end.
      Limitations: no mouse selection in a field, no word-wise movement (Ctrl arrow), no
      `copy`, `cut`, `paste`, `select` events and no `selectionStart` / `setSelectionRange`
      connected to this selection.
      Checked by tests; not yet tried with the keyboard in the window.
- [x] Typing, continued: a text area (`<textarea>`) is edited at the caret (arrows, Up and
      Down, Home and End of line, Enter, Backspace and Delete in the middle of the text,
      keyboard selection, copy, cut, paste, click that places the caret, drawn caret); Tab
      follows the `tabindex` order (positive ones first, by value, then document order; a
      negative `tabindex` is left out); `autofocus` gives focus at the end of the load.
      Limitations: in a text area, Up and Down follow the lines of the text, not the
      displayed lines when it wraps; the selection is not highlighted there; it does not
      scroll to follow the caret. Not tried by hand in the window.
- [x] Drop-down list: a single-choice `<select>` opens on click, Enter or Space; its options
      are drawn over the page, the chosen one highlighted; a click on an option chooses it
      (`input`, `change`) and closes the list; a disabled option cannot be chosen; Escape, a
      click elsewhere or losing focus close it; the arrows choose, whether the list is open
      or not.
      Limitations: the list always opens downwards and does not scroll (a long list goes out
      of the window); it ignores transforms and the scrolling of inner areas; no type-ahead
      search by letter; `<optgroup>` has no title there; a `multiple` list or one of size
      greater than 1 does not open. Not tried by hand in the window.
- [ ] Typing, what remains: input through an input method (IME).
- [x] Text selection with the mouse and copy: dragging selects, a double click takes the
      word, Ctrl A the whole page, Ctrl C copies to the clipboard (a renderer process only
      writes there if the user has just copied). The copied text is the one that is read:
      whitespace collapsed outside `white-space: pre`, one line per block.
      Limitations: the selection follows document order, ignores `user-select`, transforms
      and the scrolling of inner areas; it is not visible to scripts (`getSelection()` stays
      empty, no `selectionchange`); no triple click, no Shift click and no automatic
      scrolling when dragging out of the pane.
      Checked by tests; not yet tried with the mouse in the window.
- [x] Page context menu (right click): open the link in a new tab, copy its address, copy,
      paste, select all, back, forward, reload. The link announced by a renderer process
      passes the same checks as a navigation requested by the page; its answer is only
      accepted if a menu was requested.
      Limitations: no actions on images (save, copy), no "Search for the selection", no
      "Inspect"; the `contextmenu` event is not dispatched (a page can neither see it nor
      cancel it); no keyboard navigation in the menu. Checked by tests; neither tried with
      the mouse nor compared with the mock-up on screen.
- [x] Mouse events in pages (they were all missing, except a `click` without coordinates):
      `mousedown`, `mouseup`, `click` and `dblclick` as trusted `MouseEvent`s (position,
      button, click count, held keys), `mousemove`, `mouseover` / `mouseout`, `mouseenter` /
      `mouseleave`, their `pointer…` equivalents, `contextmenu` (cancelling it holds the menu
      back) and `wheel` (with the old `mousewheel`). The wheel only waits for the page if a
      non-passive listener exists; otherwise the browser scrolls right away, as before.
      Limitations: `:hover` does not follow the pointer; the pointer leaving the page is not
      reported; cancelling `mousedown` prevents neither focus nor selection; cancelling
      `pointerdown` does not hold back the `mouse…` events; `offsetX` / `offsetY` equal
      `pageX` / `pageY` instead of being relative to the target; no pointer capture, no drag
      and drop, no touch events; a removed wheel listener is still counted. Checked by tests;
      not yet tried with the mouse in the window.
- [x] `testdriver.js` gestures in the Web Platform Tests runner: mouse, wheel and keyboard
      are played on the page as the window would (the role of WebDriver elsewhere); a touch
      or pen gesture makes the request fail instead of waiting for it. Along the way:
      `body.onload = …` (and the other window handlers set on `<body>`); a `position: fixed`
      box stays clickable outside a clipping ancestor (`body { overflow: hidden }` without a
      height: overlays and modal windows). `dom/`: 309 → 339 files (44.6 → 48.9%).
- [x] Scripts inserted by a script: an inline script runs as soon as it is inserted
      (`appendChild`, `append`, `replaceChild`, `textContent`…), in the middle of the script
      that inserts it, and no longer at the end of the task; an empty script runs when it
      receives its text, only once. Table API (`rows`, `cells`, `tBodies`, `caption`,
      `tHead`, `tFoot`, `insertRow`, `deleteRow`, `insertCell`, `deleteCell`, `rowIndex`,
      `cellIndex`…), `window.event`, `MutationRecord` for `instanceof`.
      Limitations: table collections are frozen when read; a script set through `innerHTML`
      still runs at the end of the task (it should not run).
- [x] Uncaught exceptions: `error` event (a cancelable `ErrorEvent`) on the window,
      `window.onerror(message, file, line, column, error)` which cancels by returning `true`,
      `reportError()`; promises rejected without a handler: `unhandledrejection` event
      (`PromiseRejectionEvent`). An attribute handler cancels the event by returning `false`.
      Nothing reached the page until then: only the console received the error.
      Limitations: `lineno` and `colno` are 0 (compiled code does not keep positions); no
      `rejectionhandled`; the error of a frame is reported to the window of the last
      initialized realm.
- [x] `AbortSignal` according to the standard: abort algorithms, dependent signals of
      `AbortSignal.any()` notified in order after their source, `abort` event from the
      browser (`isTrusted`), `signal` option of `addEventListener`.
      Limitation: a dependent signal stays held by its sources until it is aborted.
- [x] `Observable` (WICG proposal): `Observable`, `Subscriber`, producer shared between
      subscribers, `map`, `filter`, `take`, `drop`, `takeUntil`, `flatMap`, `switchMap`,
      `inspect`, `catch`, `finally`, `toArray`, `forEach`, `every`, `some`, `find`, `first`,
      `last`, `reduce`, `Observable.from()` (observable, iterable, async iterable, promise),
      `EventTarget.when()`.
      Limitation: no "fully active document" check (detached frame).
- [x] Frames: the `load` event of an `<iframe>` no longer propagates up to the window
      (`<body onload>` and the page's `load` listeners ran once per loaded frame); a frame
      inserted while another one is loading gets its content in the same task; an `<img>`
      inserted or cloned by a script immediately takes the size of an image already received.
- [x] Touch events: `Touch`, `TouchList`, `TouchEvent`, `touchstart`, `touchmove`,
      `touchend`, `touchcancel` on the element where the contact started; `touchstart` and
      `touchmove` are only cancelable if a non-passive listener is waiting for them; a brief
      press that nothing cancels ends with the mouse events and the click. Touch gestures of
      `testdriver.js` played by the WPT runner.
      Limitations: no `pointer…` events of type `touch`; the browser window does not yet
      forward the touch screen (nor finger scrolling).
- [x] Mutation observers notified by a microtask, queued as soon as the first record that
      interests an observer appears, in its place among promise reactions (they used to wait
      for the end of the task). The callbacks of custom elements, which depend on it,
      therefore fire earlier. `moveBefore()` crosses the boundary of a shadow tree of the
      same document and moves a comment within a document.
- [x] Writable `outerHTML` (it was missing: the assignment had no effect); `innerHTML` and
      `outerHTML` give a single mutation record; an invalid selector throws a "SyntaxError"
      `DOMException`; mandatory arguments of `appendData`, `substringData`…;
      `textContent = undefined` empties the node; `initUIEvent`, `initMouseEvent`,
      `initKeyboardEvent`, `initCompositionEvent`; `StaticRange`; `Symbol.unscopables` for
      the methods of `ChildNode` and `ParentNode`; `isEqualNode` compares prefixes, attribute
      namespaces and processing instructions; `window.event` is an own property, intact for a
      shadow tree listener; legacy names `webkitAnimationEnd`, `webkitTransitionEnd`…; a
      script of a shadow tree runs when its host joins the document; `performance.now()` and
      `Event.timeStamp` have a resolution of 0.1 ms.
      Limitations: `outerHTML` parses its text as the content of a `<body>`; an identifier
      `#-123` is still accepted in a selector.
- [x] DOM collections: the indices and names of an `HTMLCollection`, of a live `NodeList` and
      of a `NamedNodeMap` cannot be written, redefined or deleted (error in strict mode);
      they appear in `Object.keys` (the indices) and `Object.getOwnPropertyNames` (indices
      and names); a property set by a script comes before a name that appeared afterwards;
      `dataset` enumerates its keys and `delete` removes the attribute from it. `NodeList`
      and `HTMLCollection` no longer inherit from `Array.prototype`: `NodeList` keeps
      `forEach`, `keys`, `values`, `entries` and iteration; `HTMLCollection` iteration only.
      Limitations: a static `NodeList` (`querySelectorAll`) is still an array
      (`Array.isArray` true); `length` read on an object that inherits from a collection does
      not throw.
- [x] `element.style = "…"` writes the `style` attribute (assigning a string had no effect).
      `scrollend` event: an area that has scrolled and no longer moves on the next frame
      receives it (`onscrollend` on the window and elements); scroll events come before the
      timers and `requestAnimationFrame` of the same frame; an area removed from the document
      receives nothing.
      Limitations: no smooth scrolling (`behavior: "smooth"` jumps to the target) and no
      snapping (`scroll-snap`); `scrollIntoView` on the window and keyboard scrolling of a
      field do not trigger these events.
- [x] Web Animations API, in a reduced version: `Element.animate()` (keyframes as a list or
      per property; duration, delay, iterations, direction, fill, timing), `Animation`
      (`play`, `pause`, `finish`, `cancel`, `currentTime`, `playState`, `finished`, `ready`,
      `onfinish`, `oncancel`), `KeyframeEffect`, `AnimationPlaybackEvent`,
      `document.timeline`, `getAnimations()`. These animations go through the animator of CSS
      animations and follow the same clock.
      Limitations: no `playbackRate`, `reverse()`, `commitStyles()` or `setKeyframes()`;
      `composite`, `iterationStart`, `endDelay` and per-keyframe timing are ignored;
      `getAnimations()` does not return CSS animations and transitions.
- [x] `overscroll-behavior` (and `-x`, `-y`): outside `auto`, a scroll that has reached the
      end does not propagate to the enclosing area. The WPT runner scrolls the page under a
      sliding finger, as a touch window would.
- [x] Named access: `window.identifier` (and `typeof identifier`) designates the element with
      that identifier; `document.name` designates the `embed`, `form`, `iframe`, `img` or
      `object` element with that name. Only a bare variable (`identifier`) used to reach it.
      `:lang()` and `:dir()` selectors; `:disabled` and `:enabled` take an enclosing
      `<fieldset disabled>` into account. A custom element moved by `moveBefore()` receives
      `connectedMoveCallback`, failing that `disconnectedCallback` then `connectedCallback`.
      Limitations: `document.name` returns the first element, never a collection, and comes
      after the properties of the prototype; each named access walks the document;
      `dir=auto` is read as `ltr`.
- [x] Declarative shadow trees: `<template shadowrootmode="open|closed">` gives its parent a
      shadow tree as soon as the document is parsed, even without script. A radio button
      group is that of its tree (document or shadow tree); `slotchange` also fires when the
      fallback content of a slot changes.
      Limitations: not in frames nor through `setHTMLUnsafe`; the options
      (`shadowrootdelegatesfocus`, `shadowrootclonable`…) are ignored.
- [x] HTML parser: the attributes of SVG and MathML elements get their case back (`viewBox`,
      `preserveAspectRatio`…) and their namespace (`xlink:href`, `xml:lang`, `xmlns`).
      Selectors: `*|name`, `[*|attribute]`; outside HTML, an attribute name is compared as
      written. `String(classList)` returns the attribute as is; `item(index)` never returns a
      named element; `namedItem` only reads `name` on an HTML element; `document.location` is
      `null` for a document without a window; `createEvent` knows the interfaces of the
      standard; `offsetX` and `offsetY` are relative to the target during dispatch.
      Limitation: `[viewbox]` no longer finds an `<svg viewBox>` (as in browsers); no
      declared namespace prefix (`ns|name`).
- [x] `createElement` in an XML document creates an element without a namespace (an
      `Element`, not an `HTMLElement`); `attributeNamespace` of mutation records;
      `normalize()` according to the standard, live ranges included; a node removed from an
      observed subtree stays tracked until the next delivery; `observe()` and `disconnect()`
      no longer receive earlier modifications; `defaultView` is `null` for a document created
      by a script.
- [x] Web Platform Tests `dom/`: 70% of the files reached (486 / 693, 70.1%). The largest
      remaining batches: `moveBefore` (33), `events/scrolling` (25: smooth scrolling,
      snapping, frames), `ranges/tentative` (19), static `NodeList` (6),
      `Document-contentType` (12), realms of frames (~15).
- [x] Text encodings: a page, a style sheet or a script that is not in UTF-8 is decoded
      according to the HTTP `Content-Type` header, its byte order mark, its `<meta charset>`,
      and failing that as UTF-8 if it is valid UTF-8, otherwise as `windows-1252` (everything
      used to be read as UTF-8). Encodings read: UTF-8, UTF-16, the 28 single-byte encodings
      of the standard, `x-user-defined`. `TextDecoder` reads them too, UTF-16 streams
      included.
      Limitations: the search for `<meta charset>` reads the first 1024 bytes without
      following the prescan algorithm of the standard; no `TextEncoder` other than UTF-8 (as
      the standard requires); form encoding remains UTF-8.
- [x] Base address: `a.href`, `img.src` and `baseURI` resolve against the document's
      `<base href>`, even when set by a script; `URLSearchParams` is iterated while following
      deletions made along the way.
      Limitation: links followed by a click keep the base recorded at load time.
- [x] Web Platform Tests `url/` (16 files out of 32) and `encoding/` (18 out of 153) wired up
      and measured.
- [x] Multi-byte encodings: `Shift_JIS`, `EUC-JP`, `ISO-2022-JP`, `EUC-KR`, `Big5`, `GBK`
      and `gb18030` are read (pages, style sheets, scripts, `TextDecoder`), as is
      `replacement`; all the encodings of the standard are therefore read. `TextDecoder`
      follows `stream: true` for all of them, UTF-8 included (a character cut between two
      chunks of a response became U+FFFD): byte order mark in several chunks, unfinished
      character kept for what follows. A same-origin frame without a declared encoding
      inherits that of the page. Web Platform Tests `encoding/`: 18 -> 44 files out of 153,
      11,559 -> 88,371 subtests.
      The WPT runner now grants its timeout in CPU time of the test's thread, no longer in
      wall-clock time: the measurement depends less on the load of the machine (tests that
      measure real time themselves remain sensitive to it). It decodes tests and their frames
      as the browser does (`Content-Type` of the `.headers` file, byte order mark,
      `<meta charset>`, inheritance).
      Limitations: no encoder other than UTF-8 (forms and URLs of a page in `Shift_JIS` are
      sent as UTF-8; 71 `encoding/` files depend on it); `document.characterSet` is always
      `UTF-8`; a document without a declared encoding but valid as UTF-8 is read as UTF-8
      (the standard wants `windows-1252`); 18 decoding files of more than ten thousand
      subtests exceed the runner's timeout (speed: step L); `TextDecoderStream` remains
      incomplete.
- [x] Web Platform Tests `html/` wired up and measured: 711 files out of 7,254 (9.8%) at the
      first measurement. Largest batches: `canvas` (2,426 files), embedded content (759),
      scripts (525), forms (514), navigation (343), focus (206), `document.write` (159).
      Three very long files (`svg-in-iframe-*`) sometimes reach the runner's timeout in a
      full measurement.
- [x] Form validation: `validity` (`valueMissing`, `typeMismatch`, `patternMismatch`,
      `rangeUnderflow`, `rangeOverflow`, `stepMismatch`, `customError`), `willValidate`,
      `validationMessage`, `checkValidity()`, `reportValidity()`, `setCustomValidity()`,
      `invalid` event; an invalid form is no longer submitted (except with `novalidate` and
      `formnovalidate`); `:invalid` and `:valid`.
      Limitations: `tooLong`, `tooShort` and `badInput` are always `false`;
      `reportValidity()` gives focus to the offending field without showing a bubble;
      `:invalid` only judges `required`.
- [x] `<dialog>`: hidden as long as it is not open (it was displayed as an ordinary block),
      `show()`, `showModal()`, `close()`, `requestClose()`, `returnValue`, `cancel` and
      `close` events, Escape key, `<form method=dialog>`, focus returned on close, `:modal`
      and `:open`. Popovers: `popover` attribute, `showPopover()`, `hidePopover()`,
      `togglePopover()`, `popovertarget` buttons, closing on a click elsewhere and on Escape,
      `beforetoggle` and `toggle`, `:popover-open`.
      Limitations: no `::backdrop`; a modal dialog does not make the rest of the page inert;
      no `closedby`, no `hint` popover and no anchoring to the button; dialogs and popovers
      come to the front through a maximal `z-index`, not through a real top layer.
- [x] The activation state of a click (checked box, button) is protected from the garbage
      collector while the event is dispatched: it could be recycled before being read again.
- [x] `document.write()`, `writeln()`, `open()`, `close()`: during a script, the written text
      is inserted right after that script (in `<body>` for content written from `<head>`),
      and the scripts it contains run; outside a script, the document is replaced. A
      `<script for=… event=…>` only runs for `for=window event=onload`.
      Limitations: each call is parsed on its own (a tag opened by one call and closed by
      another is closed as early as the first); an external script written this way does not
      block what follows; `open()` does not remove listeners.
- [x] Web Platform Tests `html/`: 30% of the files reached (2,275 fully passing files out of
      7,308, that is 31.1%), the 2D canvas bringing nearly 1,400 of them. What remains, by
      number of files: the rest of the canvas (text, shadows, filters, layers), embedded
      content, scripts, forms, navigation.
- [x] XML 1.0 parser with namespaces (`rutilium_html::parse_xml`): well-formed documents only
      (first error reported with its line and column), DOCTYPE and internal entities of its
      subset, HTML entities for XHTML DOCTYPEs, bounded entity expansion. It serves
      `DOMParser` (in place of the reduced parser written in JavaScript),
      `XMLHttpRequest.responseXML` and the `document`, `arraybuffer` and `blob`
      `responseType`s, and pages and frames served as XML (`.xhtml`, `.svg`, `.xml`): their
      document is an `XMLDocument` whose `contentType` gives the type, and `createElement`
      does not lowercase names there. A malformed document gives way to a page that states
      the error. Importing a node from one document into another translates its namespaces.
      The WPT runner also executes `.xhtml`, `.xht` and `.svg` tests: `dom/` goes from 489
      files out of 693 to 533 out of 736 (72.4%), `html/` from 826 out of 7,254 to 847 out of
      7,308 (11.6%).
      Limitations: no external resource (DTD, external entity); default values of
      `<!ATTLIST>` ignored; no validation; the browser recognizes an XML document by the
      extension of its address, not by its `Content-Type` header (which does not reach the
      renderer process); a malformed page does not display the beginning of the document;
      the display of an SVG or XML document without an HTML element has not been checked;
      `XMLHttpRequest` sends its header names in lowercase.
- [x] Shadow DOM: `attachShadow` (open or closed), `ShadowRoot` (`host`, `mode`,
      `innerHTML`, `getElementById`, `activeElement`), named and default `<slot>`s with
      fallback content, `assignedSlot`, `assignedNodes`, `assignedElements`, `slotchange`,
      `getRootNode({ composed })`, `isConnected` across trees. Styles and layout follow the
      flattened tree; a sheet only applies in its tree, with `:host`, `:host(...)` and
      `::slotted(...)` (the document wins over them). Composed events leave the shadow tree
      and are retargeted to the host; keys aim at the element that really has focus; nested
      custom elements are upgraded and connected.
      Limitations: no `adoptedStyleSheets` (libraries fall back to `<style>`), no declarative
      shadow tree (`<template shadowrootmode>`), no `slot.assign()`, no `:host-context()` and
      no `::part()`; `<link rel=stylesheet>` ignored in a shadow tree; `relatedTarget` and
      `composedPath()` not retargeted for a closed tree; `delegatesFocus` has no effect; a
      host dragged into its own shadow tree is not refused; slot distribution is recomputed
      on every read (to be revisited in step L). The `shadow-dom/` folder of Web Platform
      Tests is not in the local copy: not measured. YouTube stays on its skeleton (another
      script error holds it back).
- [x] `IntersectionObserver`, `ResizeObserver`, `requestIdleCallback`: done, by sampling the
      geometry every 100 ms (not on every frame); the intersection does not take the clipping
      of scrolling ancestors into account.
- [x] Scripts inserted by scripts (`createElement("script")`), `document.currentScript`,
      images and style sheets added after the load, inert `<noscript>`, `gzip` and `deflate`
      decompression, `:has()`, `:scope`, `:nth-of-type` selectors, `crypto.getRandomValues`,
      `MessageChannel`, `postMessage` (to the window itself).
- [x] Reduced `Intl` (French and English: numbers, dates, plurals, lists, relative durations,
      collation, segmentation), `String.prototype.normalize`, modules loaded on demand
      (`import()`, module inserted by script), import maps (`imports` table).
- [x] `DOMParser` (HTML and XML), `template.content`, custom elements (`customElements`,
      classes that extend `HTMLElement`; callbacks at the end of the task), streams
      (`ReadableStream`, `WritableStream`, `TransformStream`), `document.elementFromPoint`,
      `Window`, `Navigator`, `SVGElement`… interfaces; error messages name the offending
      method or value.
- [x] `crypto.subtle`: `digest` (SHA-1, SHA-256, SHA-384, SHA-512); HMAC (`generateKey`,
      `importKey`, `exportKey`, `sign`, `verify`); AES-GCM with a 128- or 256-bit key
      (`encrypt`, `decrypt`); PBKDF2 and HKDF (`deriveBits`, `deriveKey`); keys in the `raw`
      and `jwk` formats; `CryptoKey` (usages, extractability). Computations by the RustCrypto
      crates already present (`sha2`, `hmac`, `aes-gcm`), checked against the published
      vectors.
      Limitations: no public-key cryptography (RSA, ECDSA, ECDH, Ed25519), nor AES-CBC,
      AES-CTR, AES-KW; AES-GCM only with a 12-byte nonce and a 128-bit tag; neither `wrapKey`
      nor `unwrapKey`; also exposed outside a secure context; the `WebCryptoAPI/` folder of
      Web Platform Tests is not in the local repository, so nothing is measured.
- [x] 2D canvas: `canvas.getContext('2d')` draws, through `tiny-skia` (a rasterizer in Rust,
      already in the lock file). Rectangles, paths (lines, curves, arcs, `arcTo`, ellipses,
      rounded rectangles, `Path2D` and SVG paths), fill and stroke (width, caps, joins,
      dashes), clipping, transforms and the state stack, CSS colors, linear and radial
      gradients, patterns, global alpha, the twenty-six blend modes, `drawImage` (canvas,
      `<img>`, `ImageBitmap`), `getImageData`, `putImageData`, `ImageData`, `isPointInPath`,
      `toDataURL`, `toBlob`; `OffscreenCanvas` and `createImageBitmap` (canvas, image,
      `ImageData`, `Blob`). The canvas is displayed in the page.
      Text: `fillText`, `strokeText` and `measureText` shape the text on one line (`font`,
      `textAlign`, `textBaseline`, maximum width) and draw it through the outline of its
      glyphs.
      Limitations: left-to-right text only, without `letterSpacing` or color glyphs; no
      shadows, filters or layers; `isPointInStroke` returns false; no conic gradient; a
      radial gradient with a non-zero start circle is approximated; a pattern always repeats
      in both directions; neither video nor SVG image as a source; no
      `bitmaprenderer`; an `OffscreenCanvas` cannot be passed to a worker; PNG only as
      output; colors in 8-bit sRGB. Not tried by hand in the window.
- [x] `postMessage` between windows (a page, its frames, their parent): the event carries
      the window that called (`source`) and its origin (`origin`), so one can answer with
      `e.source.postMessage(…)`; the target origin is compared with that of the targeted
      window (message ignored if it differs, `SyntaxError` if it is invalid); transfer list
      and `ports`.
      Limitations: only between windows that live in the same renderer process; no
      `window.open`; checked by a page ↔ `srcdoc` frame test.
- [x] Canvas shadows (`shadowColor`, `shadowBlur`, `shadowOffsetX`, `shadowOffsetY`) for
      fills, strokes, text and images: the shape is redrawn, offset, on a layer wider than
      the surface (a shape outside the canvas still casts its shadow onto it), its silhouette
      is blurred and tinted, then blended before the shape, with the same opacity, the same
      blending and the same clipping.
      Limitations: the Gaussian blur is approximated by three box blurs; standard deviation
      capped at 100 pixels; `currentColor` is not read from the element. The image-based WPT
      tests cannot pass: the `images/` folder of WPT is not in the local repository.
- [x] Loading resources in parallel: already in place, in batches of sixteen, for each kind
      of resource (style sheets, fonts, images, frames, scripts). What remains — all kinds at
      once, module graph — is a matter of speed, tracked in step L.
- [x] Workers: `new Worker(address)` runs its script in a JavaScript realm of its own
      (neither `window` nor `document`; `self`, `postMessage`, `onmessage`, `close`,
      `importScripts`, `name`, `WorkerGlobalScope`, plus `fetch`, timers, `URL`…), uncaught
      errors propagate to the `Worker` object. `blob:` addresses (`URL.createObjectURL`,
      `revokeObjectURL`), readable by `fetch`, `XMLHttpRequest` and `Worker` (inline
      workers). `structuredClone` clones between realms (kind read from the object's tag),
      keeps buffers shared by several arrays, refuses what is not cloneable and transfers
      `ArrayBuffer` (the original is detached) and `MessagePort`; the `postMessage` of ports
      and workers takes a transfer list and the event carries `ports`.
      Limitations: a worker shares the thread of the page (a long computation freezes it,
      within the budget of one task); `importScripts` only returns the scripts whose address
      is written out literally in the source (read ahead of time); no module worker,
      `SharedWorker` or service worker; `terminate()` does not free the realm (32 workers at
      most per page); a cloned `Blob` is the same object; a `blob:` address cannot be read by
      `<img src>`; the `.worker.js` WPT tests are not run by the runner.
- [x] `WebSocket`: RFC 6455 client in `sagenite` (HTTP/1.1 handshake over TCP or TLS, frames,
      masking, fragments, ping and pong, orderly closing, cookies of the site,
      subprotocols); `WebSocket` class of pages (`send` of text, buffers and `Blob`,
      `binaryType`, `close`, `open`, `message`, `error`, `close` events), also in frames and
      workers. Connections are opened by the network service: the page gives its orders
      (`Page::take_socket_commands`), the renderer process passes them to the browser, which
      checks that they do come from the displayed site, then to the network process; news
      comes back the same way. A page that is left loses its connections.
      Limitations: no extension (no `permessage-deflate` compression); no WebSocket over
      HTTP/2; `bufferedAmount` is always 0; screenshots (`--screenshot`) and the WPT runner
      open no connection; the complete chain between processes has no end-to-end test (each
      link has its own, against a local server) and has not been tried on a real site.
- [x] `EventSource`: `sagenite` can read a response as a stream (`Client::stream`: header,
      body chunks decompressed as they come, end or failure, possible abandonment of a silent
      stream). The `EventSource` class of pages splits the stream (`data`, `event`, `id`,
      `retry` fields, comments, CR, LF and CR LF line endings, characters cut between two
      chunks), reconnects after an interruption with `Last-Event-ID`, and gives up if the
      response is not an event stream (status other than 200, type other than
      `text/event-stream`, other origin not allowed). It goes through the channel of
      `WebSocket` connections.
      Limitations: `withCredentials` has no effect; the reconnection delay does not grow
      after repeated failures; each stream occupies a thread of the network service; only
      `gzip` and `deflate` are decompressed as a stream; `Response.body` of `fetch` gives its
      pieces once the whole response has come; as for `WebSocket`, no end-to-end
      test between processes and no trial on a real site.
- [x] Public suffix list (publicsuffix.org, version of 14 November 2026, ICANN and private
      sections, embedded in `sagenite`): it sets the registrable domain of a host, hence the
      boundary of sites (`SameSite` cookies, partitioning of the HTTP cache, site lock of
      renderer processes) and the domains for which a cookie is refused (`co.uk`,
      `github.io`…). Wildcard rules and exceptions included.
      Limitation: the list is that of the day of compilation, with no update in service.
- [x] Brotli: `Content-Encoding: br` responses are decompressed (`brotli-decompressor` crate,
      all in Rust), including when read as a stream; `br` is announced in `Accept-Encoding`.
      Limitations: no Zstandard; checked on a test vector, not on a real site.
- [x] test262, first batch of causes (67 tests, 48,139 → 48,206): early errors (`??` mixed
      with `||` or `&&` without parentheses, parenthesized literal taken for a pattern,
      `import.meta` taken for a target, head names of a `for (let …;;)` redeclared as `var`,
      private names as object or pattern keys or outside `#x in object`), Annex B
      (`f() = 1` is only an error at run time, outside strict mode), `%ThrowTypeError%`
      (`callee` accessor of unmapped `arguments` objects), `Math.sumPrecise`, `Math.hypot`
      and `Math.min`/`max` (all arguments converted).
- [x] test262, second batch (58 tests, 48,206 → 48,264): `Date` (an invalid date is not
      rewritten by `setHours` and its kin, negative years on four digits in `toString`),
      `String` (`isWellFormed`, `toWellFormed`, start position of `lastIndexOf`, length of
      `padStart`/`padEnd`), `Array` (`Symbol.unscopables`, per-element `toLocaleString`,
      read order of `toReversed` and `toSpliced`), and a real defect: appending at the end of
      an array (`push`, `unshift`, `a[a.length] = v`) ignored a setter or a frozen element
      placed at the same index on a prototype.
      Limitation: a string never carries a lone surrogate, so `isWellFormed` always returns
      true.
- [x] test262, third batch (48 tests, 48,264 → 48,312): iterating a `Map` or a `Set`
      (`for…of`, `forEach`, `keys`, `values`, `entries`) follows the additions and removals
      made along the way, instead of walking a frozen copy — a real defect, common in
      queue-based algorithms; per-kind iterator prototypes (`Array Iterator`,
      `Map Iterator`, `Set Iterator`, `String Iterator`); `super[key]` (`this` checked first,
      base read before the key conversion, `TypeError` without a prototype) and `super()`
      (parent constructor read at call time); `Object.fromEntries` closes the iterator on an
      error.
      Limitation: beyond 4096 removals between two steps of the same traversal, it may skip
      or revisit entries.
- [x] test262, fourth batch (36 tests, 48,312 → 48,348): a wrapper object (`new Number(1)`)
      is converted through its `valueOf`, even when redefined — a real defect; a parameter
      named `arguments` takes the place of the object; a `finally` that completes normally
      does not change the completion value; a `var` evaluated by `eval` does not redeclare a
      `let` of the calling function; `eval(...list)` stays direct; `await` becomes an
      identifier again in the functions of a `static` block.
- [x] Sites, first batch after the measurement of 15 November: `\p{RGI_Emoji}` and the other
      properties of strings (flags, joiner sequences); constructed style sheets
      (`new CSSStyleSheet()`, `adoptedStyleSheets`); `attributeChangedCallback` during
      `setAttribute`; an accessor of a custom element class comes before the reflected
      attribute of the same name (MDN was looping); iterable `attributes` and style
      declarations; `performance.measure` with options; 512 requests in flight instead of 64
      (the modules of an application caused its `fetch`es to be refused); call stack of the
      errors written to the console. test262 48,348 → 48,357, `html/` 2391 → 2398 files.
      Sites: still 19 readable; Mastodon goes from "error" to "partial".
- [x] test262, fifth batch (73 tests, 48,358 → 48,431, `main` re-measured at 48,358): an
      arrow function shares `this`, `new.target` and `super()` with the derived class
      constructor that surrounds it, even when created before `super()` — a real defect,
      `() => super()` failed; `for…in` skips a key deleted before being visited; `x > y` and
      `x <= y` convert the left operand first; `null[key]` fails before converting the key;
      `decodeURI` keeps reserved characters and malformed `%XX` sequences throw `URIError`; a
      generator `return()` during an array destructuring closes the iterator (25 tests);
      `new` on a class derived from `Object` no longer returns the object received as an
      argument, whose prototype was modified — a real defect; `message` of native error
      prototypes, `Number.parseFloat === parseFloat`. The runner recognizes an expected
      `Test262Error` by its constructor (14 tests that already passed in the engine).
- [x] test262, sixth batch, modules (45 tests, 48,431 → 48,476): a name provided by two
      `export *` with different bindings is ambiguous — importing it is a `SyntaxError`, and
      it does not appear in the namespace; `import { a }` followed by `export { a }`
      designates the original binding; the namespace presents its exports as data
      (`getOwnPropertyDescriptor`, `defineProperty`, `Object.keys`) and refuses to read an
      uninitialized export; the top-level functions of a module, anonymous default export
      included, exist as soon as it is linked — a real defect: in an import cycle, the
      dependency could not call a function of the module that imports it; a top-level `const`
      can no longer be reassigned; `import { eval }` is refused.
- [x] test262, seventh batch (17 tests, 48,476 → 48,493): `for await…of` closes its iterator
      when it is left through `break`, `return` or an exception (it awaits `return()`) — a
      real defect: it never closed it, so the `finally` of an abandoned async generator did
      not run; `Array.isArray` and what depends on it (`concat`, `JSON.stringify`) throw
      `TypeError` on a revoked proxy; assigning a captured `let` before its initialization
      throws `ReferenceError`; `await` is refused in the parameters of an async arrow; an
      unknown or repeated regular expression flag is an error at parse time.
- [x] test262, eighth batch (8 tests, 48,493 → 48,501): module evaluation follows the
      specification's algorithm for top-level `await` — a real defect: a module that was
      awaiting blocked its neighbors, because the importer waited for it by draining the task
      queue. Now a module that is awaiting lets the modules that do not depend on it run,
      those that import it resume in order when it resumes, a failure propagates to all those
      that were waiting for it, and `import()` of a module that is awaiting follows the same
      promise. An `await` in an arrow function no longer makes the module asynchronous; a
      module imported by `import defer` and then normally is evaluated at the second import.
- [ ] The 294 remaining test262 tests: Unicode tables of regular expression properties (94:
      the tables of the `icu_properties` 2.4 crate are more recent than the test262 revision
      of the repository, at Unicode 17 — to be settled by updating test262, which requires a
      download), UTF-16 strings (lone surrogates), dense arrays,
      modules (about a dozen: `source` phase, `AbstractModuleSource`; import of bytes,
      which the loader, returning text, cannot provide), decorators and auto-accessors
      (`accessor`, 27), tail calls (6), `yield*` returning the iterator's result object as
      is, `for (let in …)` outside strict mode, and a long tail of isolated cases.

Finished when 40 of the 50 sites display correctly and 25 allow their main action.

### I — The page is faithful (alpha)

Started on 16 November 2026 while step H remains open: 19 readable pages out of 50, for 40
required; what blocks it is listed in [conformance/sites.md](../conformance/sites.md).

End of milestone 6. Measurement: the WPT reference tests (image comparison) of `css/`,
published in [conformance/wpt-reference.md](../conformance/wpt-reference.md).

- [x] Runner for the WPT reference tests (`rutilium-wpt --ref`); starting point:
      **3,356 tests passed out of 7,210 (46.5%)**, the same on two runs in a row (2,448
      before the shared references `css/reference/` and `css/CSS2/reference/` were added to
      the local copy).
- [x] Painting of frames (`<iframe>`): the document of the frame is laid out at the size of
      its content box and painted in its place in the page, clipped to that box; a page
      without script also loads its frames. Reference tests: 3,356 → 3,355 (three gained;
      four lost, which only passed because no frame was painted, neither in the test nor in
      its reference). Remaining: linked style sheets, images and nested frames inside a
      frame; click and scrolling in a frame.
- [ ] Frames from another site in their own process.
- [x] `position: sticky`: the box is held in the visible part of its scrollable area (or of
      the window) without leaving its containing block, the offset being computed at
      compositing time; a sticky cell or row has the table as its containing block.
      `css-position/sticky` tests: 20 → 37 out of 75.
- [x] Stacking order at the scale of the context: a positioned box is painted in the layer of
      its stacking context, wherever it is in the tree, in document order (the one given by
      `order` in a flex or grid container). Reference tests: 3,355 → 3,393.
- [x] `translate`, `rotate` and `scale` properties: applied in that order before `transform`,
      interpolated by transitions and animations, returned by `getComputedStyle`. A cell
      outside a table aligns its content (`vertical-align`). Reference tests: 3,393 → 3,406.
      Limitation: a rotation around an axis other than z has no effect.
- [x] Main thread stack raised to 16 MiB (1 MiB by default on Windows): a page of 300 nested
      elements overflowed the stack during layout and killed the process; the maximum depth
      (512) requires a little more than 2 MiB.
- [ ] The search for the box under a point still follows the old stacking order, and sees a
      sticky box at its place in the flow.
- [x] Tables: `<col>` and `<colgroup>` (width, `span`, `width` attribute; a declared column
      with neither cell nor width disappears in automatic layout);
      `vertical-align: baseline` aligns cells on the baseline of their row. Layout
      `testharness.js` tests: 579 → 582 files, `css-tables` 481 → 507 subtests. Remaining:
      background and borders of a column, `visibility: collapse`.
- [ ] Vertical writing modes.
- [ ] Web Animations API; animations and smooth scrolling run by the compositor, off the main
      thread; cached layers.
- [ ] Layout Web Platform Tests: from 24% to 60% of the files (25.9% on 16 November 2026).
- [x] SVG: an `<svg>` is a replaced element, rendered to pixels (`tiny-skia`) then painted as
      an image. Shapes, paths (arcs included), groups, `use` and `symbol`, linear and radial
      gradients, patterns, `viewBox`, transforms (`transform-origin`, `transform-box`), group
      opacity, clipping (`clipPath`), masks, text (`text`, `tspan`); `fill`, `stroke` and
      their companions in the style engine; an SVG file loads through `<img>`. Reference
      tests: 3,406 → 3,485.
- [ ] SVG, continued: `image`, markers, filters, `textPath`, `objectBoundingBox` units of
      clips and masks, `transform-box` of a group, exact inheritance through `use`, SVG image
      without dimensions or with text loaded through `<img>`, rendering at the screen's
      density, SVG DOM interfaces (`getBBox`…).
- [ ] `contain` and `contain-intrinsic-size` (two `css-sizing` subtests that passed by
      accident are waiting for them).
- [ ] Fonts: fallback by script, color emoji, `font-display`, `unicode-range`.
- [x] Responsive images: `srcset` (`x` and `w` descriptors), `sizes` and `<picture>`
      (`media`, `type`) choose the source of the `<img>`; the intrinsic size of the image is
      divided by its density; the choice is made again when the window changes. Measurement:
      unit tests (`srcset`, `responsive_images_pick_their_source`). Limitations: screen
      density taken as 1; `currentSrc` returns the `src`; an image already loaded is replaced
      when the window shrinks.
- [x] Nested rules (CSS Nesting): `&`, relative selectors, `@media`, `@layer` and `@supports`
      inside a rule; `@supports` follows its condition (its rules were all discarded). A
      custom property accepts an empty value. `testharness.js` WPT of `css/` (folders of the
      report, plus `css-nesting`, `css-conditional`, `css-values`, `css-color`,
      `css-cascade`, `selectors`): 24,368 → 24,413 subtests, on Linux.
      Limitations: `&` outside any rule designates nothing; CSSOM of
      nested rules (`cssRules`) missing.
- [x] Comparison functions `min()`, `max()` and `clamp()`, alone or inside a `calc()`, for
      lengths and numbers. Between different units (`min(100%, 600px)`,
      `clamp(1rem, 2.5vw, 2rem)`), the comparison is kept until the computed value, and until
      layout if it depends on a percentage. `font-size` accepts a `calc()` with a percentage.
      `testharness.js` WPT (same folders): 24,413 → 24,625 subtests, none lost. Limitations:
      angles, durations and colors are not compared; no `round()`, `mod()`, `rem()` or
      trigonometric functions; no animated interpolation of a comparison; the expression
      table does not release its entries.
- [x] CSS Color 4 and 5 colors: `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color()`
      (`srgb`, `srgb-linear`, `display-p3`, `xyz`), `color-mix()` in all its spaces and
      `light-dark()`. A color outside the sRGB gamut is brought back into it by chroma
      reduction. `testharness.js` WPT (same folders): 24,625 → 24,694 subtests; two passes
      due to chance lost in `css-values/attr-all-types.html` (`attr()` does not exist).
      Limitations: everything is converted to 8-bit sRGB at parse time (computed values do
      not keep their space); no relative syntax (`rgb(from …)`); no `currentcolor` in
      `color-mix()`; `light-dark()` always returns the light color.
- [ ] Images: animated GIF, AVIF, lazy loading.
- [ ] 2D `<canvas>`.

Finished when the 50 reference sites are visually close to their rendering in Chromium, with
the differences recorded one by one.

### J — Nothing gets lost (alpha)

- [ ] **Cookies on disk** (jar of the network process), `localStorage` and `sessionStorage`
      on disk: without them, no sign-in to a site survives closing the browser.
- [ ] **Downloads**: recognize a response to be saved (`Content-Disposition`, type that
      cannot be displayed), cancel the navigation without losing the displayed page, write
      into the Downloads folder under a sanitized name that is never overwritten, panel and
      section of the library (`Panels` mock-up), progress and cancellation — which requires
      `sagenite` to deliver the body as a stream.
- [ ] HTTP cache on disk (validation, expiry, quota).
- [ ] Lock on the profile: a single normal window writes to it.
- [ ] Recovery after a hard stop: the written session can always be read back.
- [ ] Bookmark folders; import from Firefox.

### K — It can be trusted (beta)

End of milestone 5. A browser reads hostile content: without this block, no testers.

- [ ] **`AppContainer`** sandbox for renderer processes; `win32k` locked down; the network
      process deprived of what it does not need.
- [ ] Separate GPU process.
- [ ] One process per site, frames included; two tabs of the same site share theirs.
- [ ] Complete certificate errors (revocation, HSTS, preload list); mixed content blocked;
      "HTTPS only" mode.
- [ ] **Content Security Policy (CSP)**. GAP observed on 26 December 2026: nothing is
      enforced. The `Content-Security-Policy` header is not read, nor is the
      `<meta http-equiv>` tag, and neither `eval` nor inline scripts are checked: a page that
      protects itself this way against script injection is not protected in Rutilium. Split
      into batches, in the recommended order (each batch is measured on the
      `content-security-policy` folder of WPT):
  - [ ] **Batch 1 — Reading the policy.** Parsing of the header (several headers, several
        policies separated by commas) into directives and source lists; the policy is
        attached to the document and passed to the renderer process. No blocking yet: the
        batch cannot break any site.
  - [ ] **Batch 2 — Scripts.** `script-src` falling back to `default-src`: sources by host
        and scheme, `'self'`, `'none'`, `'nonce-…'`, `'sha256-…'` hashes, `'strict-dynamic'`;
        inline scripts, event attributes (`onclick=`) and `javascript:` addresses refused
        without `'unsafe-inline'`. This is the batch that carries the protection: to be done
        first.
  - [ ] **Batch 3 — `eval`.** `eval`, `Function`, `setTimeout` and `setInterval` with text
        refused without `'unsafe-eval'`; `'wasm-unsafe-eval'` for WebAssembly. Requires from
        `anatase` a hook that the host consults before compiling text.
  - [ ] **Batch 4 — `<meta http-equiv="Content-Security-Policy">` tag**, applied to what
        follows in the document; `frame-ancestors`, `sandbox` and `report-uri` are ignored
        there.
  - [ ] **Batch 5 — Other resources.** `style-src` (sheets, `<style>`, `style` attribute),
        `img-src`, `font-src`, `connect-src` (`fetch`, `XMLHttpRequest`, WebSocket,
        `EventSource`), `media-src`, `worker-src`, `object-src`, `base-uri`, `form-action`.
        The check is made at a single point, where a page request is issued.
  - [ ] **Batch 6 — Frames.** `frame-src`, `child-src`, `frame-ancestors` (which replaces
        `X-Frame-Options`) and `sandbox`; builds on the frames (`<iframe>`) already in place.
  - [ ] **Batch 7 — Reports.** `securitypolicyviolation` event, message in the console,
        `Content-Security-Policy-Report-Only`, `report-uri` and `report-to`.
  - [ ] **Batch 8 — Hardening.** `upgrade-insecure-requests`, `require-trusted-types-for`
        and `trusted-types`.
- [ ] `X-Frame-Options`, `Referrer-Policy`, CORP, COOP and COEP.
- [ ] Per-site permissions (location, notifications, camera, microphone, clipboard), with
      the "Site info" screen of the mock-up.
- [ ] **Fuzzing** of the parsers that read the network (HTML, CSS, JavaScript, images, fonts,
      HTTP, IPC); Miri on the crates that have `unsafe` code.
- [ ] Dependency audit (`cargo audit`, `cargo vet`) in the check of every commit.
- [ ] Continuous integration on the repository: the check is currently only run by hand.

### L — It is fast enough (beta)

ORDER: decided on 14 November 2026, this step is done **after step P**. Steps H to K then M
to P come first: that nothing is missing from the browser any more, then speed. A defect that
prevents a page from loading (quadratic cost, endless loop) is fixed in the current step;
speed tuning waits.

Milestone 8. Measurement: `rutilium-bench`, then the public benchmarks of step R as soon as
the engine runs them; figures published, never regressing.

- [ ] Inline caches for property accesses; hidden shapes of objects.
- [ ] UTF-16 or dual-representation strings (also settles a cause of test262 failures).
- [ ] Baseline JIT, then optimizing JIT.
- [ ] Generational, then concurrent garbage collector.
- [ ] WebAssembly.
- [ ] Incremental style, layout and painting: only redo what has changed.
- [ ] Streaming HTML parsing; loading resources in parallel; HTTP/2 and HTTP/3 checked on the
      reference sites.
- [ ] Memory: suspending inactive tabs, cap per renderer process.
- [ ] Understand the core kept busy at idle with the AMD driver.

Finished when the 50 reference sites load in less than twice the time of Chromium on the same
machine.

### M — The rest of the browser (beta)

End of milestone 7: the screens of the mock-up that are missing.

- [ ] Site info and permissions (with K).
- [ ] Context menus (page, link, image, tab) and prompts (`alert`, `confirm`, `prompt`,
      `beforeunload`, file picker).
- [ ] **Passwords**: saving at sign-in, filling, management screen, encryption through DPAPI,
      unlocking through Windows Hello before any display or copy.
- [ ] **One-time codes (TOTP)**, next to the password (mock-ups "Passwords, codes and
      passkeys" and "Proposal · Sign-in"):
  - computation according to RFC 6238 (HMAC-SHA-1, SHA-256 and SHA-512; 6 or 8 digits;
    30 s period by default), checked against the RFC's test vectors;
  - saving a secret: `otpauth://` address, setup QR code spotted in the page, or manual
    entry;
  - **typing in the user's place**: the code field is recognized
    (`autocomplete="one-time-code"`, six-box fields) and filled, with a bubble that says what
    was typed and when the code expires;
  - the code is only typed on the site where it was saved, never on another one nor in a
    frame from another site;
  - the secret is encrypted like passwords and does not leave the browser process: the
    renderer process only receives the current code;
  - "Ask for Windows Hello before typing a code" setting, off by default: keeping the code
    next to the password reduces the two factors to a single vault, and this setting is the
    way to keep a distinct gesture;
  - export and import of the secrets with the passwords.
- [ ] **Passkeys**:
  - WebAuthn API of pages (`navigator.credentials.create` and `get`, `PublicKeyCredential`,
    conditional fill), measured by the `webauthn/` Web Platform Tests;
  - first through the Windows authenticator (Windows Hello, USB and NFC security keys),
    whose keys stay in the security module of the machine;
  - then a vault of Rutilium's own (ES256 keys, encrypted like passwords), which will allow
    synchronization between devices;
  - a key is only offered for the site that created it: this is what makes it immune to
    phishing, and the check is made in the browser process;
  - prompts of the mock-up: choose a key to sign in, create a key in place of the password;
    management in the passwords screen (details, deletion).
- [ ] Printing: pagination, preview, sending to the Windows spooler, PDF export.
- [ ] Settings still missing: light theme and "same as Windows", per-site zoom, language,
      default font, home page.
- [ ] Zoom (Ctrl +, Ctrl −), full screen (F11), drag and drop of tabs, scrolling of the tab
      strip and of the palette.
- [ ] Full purple tint of the private window.
- [ ] **Site icons**: download the icon declared by the page (`<link rel="icon">`, otherwise
      `/favicon.ico`), keep it in the profile, display it in tabs, history, bookmarks and the
      palette in place of the initial; derive the dominant color from it.
- [ ] **Loading screen** (mock-up "Proposal · Loading a page"): when a page is slow, the pane
      shows the site's icon surrounded by an animated ring, its name, its host with the
      padlock and the current step, on a background tinted by the icon, rather than a white
      screen. Depends on site icons. Rules:
  - the old page stays displayed during the first 400 milliseconds: a fast site never shows
    the screen;
  - the screen disappears at the first content of the page, not at the end of the load;
  - it is a browser surface: the real host always appears on it, and a page can neither draw
    it nor modify it;
  - it occupies the pane of the page, not the window: one can still switch tabs or stop
    (Escape); the tab carries the same ring, "Reload" becomes "Stop";
  - first visit: the initial and the color of the tab, replaced by the icon as soon as it
    arrives;
  - after 8 seconds: "This site is taking a long time to respond", with "Keep waiting" and
    "Stop";
  - reduced animations in Windows: static icon and progress bar.

  The 400 ms and 8 s thresholds are proposals, to be tuned in use.
- [ ] **Site names in the Windows Task Manager**: under Rutilium, each child process carries
      the name of its site (`youtube.com`) instead of "Rutilium", to see at a glance which
      site uses the processor and the memory. Each renderer process is already locked to one
      site, so the name is known:
  - first find out how to do it: Microsoft Edge does it on Windows 11, but Microsoft's
    announcement names no interface open to other programs. By default, all our processes
    share one executable, hence one description. Try the possible ways on a small program,
    without loosening the sandbox;
  - the name follows the site when a tab changes process; a frame that has its own process
    says so ("Frame: …"), and the network process is named "Network";
  - a private window never gives the name of its sites: "Private tab";
  - the browser process chooses the name, from the site it locked the process to, never from
    what the page claims;
  - if Windows leaves no reliable way, a task manager of Rutilium's own: site, processor,
    memory and "End process" for each process. Useful on the other systems too.
- [ ] Accessibility of page content (AccessKit tree of remote pages), contrast and keyboard
      navigation of the whole interface.
- [ ] IANA time zones and calendars for `Temporal`, `Date` in local time, `Intl`.

### N — It can be distributed (beta)

- [ ] Signed Windows **installer**; clean uninstall.
- [ ] Signed **automatic updates**, with rollback: without them, a vulnerability discovered
      at the testers' cannot be fixed.
- [ ] Becoming the default browser (file and protocol associations).
- [ ] Crash reports, sent only with the user's consent.
- [ ] Channels (nightly, beta, stable) and a real version number.
- [ ] Privacy policy and "About" page with the licenses of the dependencies.

**Beta** when H to N are ticked and one person has lasted a week with Rutilium alone.

### O — Media (1.0)

- [ ] `<audio>` and `<video>`: MP4 and WebM containers, AV1 and VP9 (Rust decoders), H.264
      through the Windows decoder, AAC and Opus, subtitles, full screen.
- [ ] Web Audio; `MediaSource` (adaptive playback); capture (`getUserMedia`).
- [x] WebGL 1 and 2 (`crates/rutilium-webgl`): drawn by the processor, in Rust, inside the process
      of the page, which gets no access to the graphics card; the same code will serve the mobile
      version. Fifteen scenes of three.js r148 (shadows, reflections, skinning, morphing, instancing,
      transparency, render targets) match Chromium: 0.01 to 1.1 levels of difference per component on
      average, on outlines mostly. Replayed home page of GitHub: the character shows and looks at the
      mouse, at 22 frames a second on four cores without a graphics card, of which 21 ms a frame for
      WebGL.
      Limitations: no compressed textures; a video uploads as one transparent pixel; all the images of
      a framebuffer have the same size; a shader that runs too long loses its context; each frame of a
      canvas lays the whole page out again. The Khronos conformance tests have not been run.
- [ ] WebGPU.
- [ ] WebRTC.
- [ ] Protected content (EME): to be decided, there is no free module.

### P — Extended platform (1.0)

- [ ] IndexedDB, Cache API, quotas; service workers and notifications.
- [ ] DevTools protocol and DevTools screen of the mock-up.
- [ ] **WebAssembly extensions** and their screen. Decided on 16 December 2026: Rutilium's
      extensions are WebAssembly modules that access the DOM of pages through Rust host
      functions, without a JavaScript layer, with capability-based security; this choice
      replaces the WebExtensions (Manifest V3) planned until then. Specification:
      [architecture/wasm-extensions-dom.md](architecture/wasm-extensions-dom.md); tracking:
      issue #64 and its tasks #65 to #84. The foundation (DOM core in `rutilium-dom`, the
      single mutation path shared by JavaScript, WebAssembly and the HTML parser) is being
      done right now, without waiting for this step.
- [ ] PDF reader.
- [ ] Synchronization of bookmarks and tabs between devices ("Tabs from other devices" of the
      mock-up).

### Q — Other systems (1.0 and after)

Milestone 10, extended on 1 January 2027. Windows comes first and stays the only published
version until then. Order: the foundation shared by all ports (Q1), macOS (Q2), Linux (Q3),
then mobile, whose first target is [Rustine OS](https://github.com/Mister6mik/rustine) (Q4),
Android (Q5), and iOS and iPadOS (Q6). Rustine OS depends on Q1 only: it does not have to
wait for the desktop ports.

A system is supported when its build is checked on every commit, the conformance suites lose
nothing on it, and the 50 reference sites have been measured on it.

Starting state, tried on 1 January 2027 (`cargo check` of the `rutilium` crate from Linux;
nothing has been linked or run on a real machine of these systems):

| Target | Result |
|---|---|
| `aarch64-apple-darwin` | compiles |
| `aarch64-apple-ios` | compiles; no mobile interface exists |
| `aarch64-linux-android` | fails: an `android-activity` backend must be chosen, and it brings C code |
| `armv7-unknown-linux-musleabihf` | fails on fontconfig alone; details in Q4 |

#### Q1 — Foundation shared by all ports

- [ ] **Engine separated from the window.** `winit` is already confined to
      `crates/rutilium/src/app.rs`, but the browser is an executable that owns its window.
      Turn it into a library that a host drives through a small interface: the host provides
      a surface (GPU, or a plain buffer of 32-bit pixels with its width, height, stride and
      channel order), sends touch, scrolling, keyboard and text input, and learns which
      rectangle has changed. The Windows application becomes the first host.
- [ ] **Rendering by the processor alone**, without a graphics card. `rutilium-gpu` always
      needs a wgpu device, even with its compute stages on the processor. Add a second
      painter of the same `DisplayList`, in pure Rust; candidates: `vello_cpu`, or
      `tiny-skia`, which already draws the canvas and SVG. Checked by the reference tests
      against the GPU painter.
- [ ] `rutilium-platform` carries what depends on the system: local time and processor time
      (UTC and nothing outside Windows today), clipboard, system fonts, default paths.
- [ ] A **sandbox per system**: `rutilium-sandbox` starts processes without any protection
      outside Windows. No port is published without one.
- [ ] `cargo deny` and continuous integration extended to each ported target, so that the
      "100% Rust" rule holds there too.

#### Q2 — macOS

- [ ] Window, Metal rendering, menu bar, Cmd shortcuts, trackpad gestures, input methods.
- [ ] Sandbox of the renderer and network processes; passwords in the Keychain, Touch ID.
- [ ] Signed and notarized application, Apple silicon first; updates.

#### Q3 — Linux

- [ ] Wayland then X11, Vulkan rendering, desktop portals (files, theme), input methods.
- [ ] Remove the C code that `wayland-backend` compiles; decide how system fonts are found
      without linking fontconfig.
- [ ] Sandbox through namespaces, seccomp and, where the kernel has it, Landlock.
- [ ] Packages: Flatpak first, then an archive.

#### Q4 — Mobile version, first target: Rustine OS

Rustine is a small Linux system whose first program is written in Rust, for a 32-bit ARM
phone with 1 GB of memory and a screen 720 pixels wide. It has no
graphics driver so far: programs write their pixels to `/dev/fb0`. What
runs within these limits leaves room on a more powerful phone.

Starting state, tried on 1 January 2027: with the system font lookup of `parley` turned off,
the engine (`rutilium-content`, `sagenite`, `rutilium-ui`, `rutilium-storage`) compiles for
`armv7-unknown-linux-musleabihf` and links into a static executable with `rust-lld`, without
a C compiler. Under QEMU, it parses `tests/pages/demo.html`, runs a script and lays out the
page 360 pixels wide. Nothing was painted, no site was loaded, and no phone was involved.

- [ ] **Static build** for `armv7-unknown-linux-musleabihf`, kept green by continuous
      integration. To do: make system fonts an option of `rutilium-text` (fontconfig is the
      only C library in the way), leave `winit` and wgpu out of this build, run the test
      suites in 32 bits under QEMU (the page generator of `rutilium-bench` already overflows
      a 32-bit `usize`).
- [ ] **Host for Rustine**: engine and processor painter of Q1, output to the framebuffer,
      touch read from the kernel (`/dev/input`), on-screen keyboard.
- [ ] **Fonts**: only the three bundled families (Inter, Space Grotesk, JetBrains Mono) are
      available without system fonts; choose a fallback for emoji and the other scripts, and
      count its weight.
- [ ] **360 logical pixels wide**: `<meta name="viewport">` (not read today), browser
      interface for a narrow screen, tabs and address bar within reach of the thumb.
- [ ] **Touch**: scrolling with inertia, tap, long press, **two-finger zoom** that magnifies
      the page without laying it out again. Pages already receive `touchstart` and the
      events that follow; the window does not forward the touch screen yet, and pointer
      events of type `touch` are missing.
- [ ] **Memory: less than 300 MB per page**, out of 1 GB for the whole system. This is the
      heaviest item. Peaks measured on recorded pages, in 64 bits and a single process:
      Reddit 557 MB, GitHub 881 MB, YouTube home page 1,003 MB, the Microsoft page that
      Outlook redirects to about 2,200 MB. First measure where it goes (DOM, styles,
      JavaScript heap, decoded images, display list), then reduce: images decoded at their
      displayed size and released off screen, compact styles, a cap per page, inactive tabs
      unloaded. Shared with the "Memory" item of step L, and useful on every system.
- [ ] **Number of processes**: decide, figures in hand, what one process per site costs on
      1 GB, without giving up the isolation of hostile content. The phone runs a 4.19 kernel,
      which has seccomp and namespaces but not Landlock.
- [ ] **HTTPS in pure Rust**: already the case, `rustls` with `rustls-rustcrypto`, and root
      certificates are bundled. Remaining: check it on ARM against the sites of step K,
      measure the handshake on the phone's processor, and follow `rustls-rustcrypto`, still
      published as a pre-release.
- [ ] **Speed without JIT**: the interpreter must stay usable on this processor; the JIT of
      step L will target ARM after x86-64.
- [ ] **Asked of Rustine OS**: a network connection with name resolution
      (`/etc/resolv.conf`), a correct clock (certificates are refused otherwise), touch
      events, a writable folder for the profile, entropy at startup.

Order: static build, processor painter, a local page on the phone's screen, touch, then a
real site over HTTPS; memory is measured from the first page on.

Finished when, on the phone itself, a Wikipedia article loads over HTTPS, scrolls and zooms
with the fingers, and stays under 300 MB; then the reference sites are measured one by one.

#### Q5 — Android

- [ ] Host in an Android activity, reusing the mobile interface, touch and memory work of Q4;
      GPU rendering when the device allows it.
- [ ] Settle the C code brought by `android-activity`.
- [ ] Isolated processes of the system for the renderers; Android keyboard, share menu,
      permissions, default browser.
- [ ] 64-bit ARM first; signed package, then a store.

#### Q6 — iOS and iPadOS

Apple only accepts an engine other than WebKit in certain regions and under conditions
(checked on 1 January 2027, to be read again when the time comes):

- the [European Union](https://developer.apple.com/support/alternative-browser-engines), from
  iOS 17.4 and iPadOS 18, and
  [Japan](https://developer.apple.com/support/alternative-browser-engines-jp), from iOS 26.2,
  iPhone only;
- 80% of test262, which `anatase` exceeds (99.4%, to be confirmed on an Apple processor), and
  90% of Web Platform Tests relative to the best browser, which is far off; both also hold
  without JIT;
- a memory-safe language for what reads web content, separate processes, third-party cookies
  blocked by default, vulnerabilities fixed quickly and published.

- [ ] Port to an iPhone or iPad for development, on top of Q2 and Q4.
- [ ] Measure the distance to the 90% of Web Platform Tests, over the whole suite.
- [ ] Decide then: request the entitlement for these regions, or wait.

### R — Public benchmarks (1.0)

Version 1.0 is not content with working: it must hold its rank on the benchmarks that anyone
can run. The comparison is published in [bench/comparaisons.md](../bench/comparaisons.md),
with its method, against two groups:

- the **established browsers** — Chrome, Edge, Opera, Brave, Vivaldi (all on Chromium's
  engine) and Firefox —, which say where the bar is;
- the **independent engines**, Rutilium's real competitors — Servo, Verso, Gosub and Blitz,
  written in Rust, and Ladybird, in C++.

Chosen benchmarks: [Speedometer 3](https://browserbench.org/Speedometer3.0/) (responsiveness
of real web applications, the closest to actual use), JetStream (JavaScript and WebAssembly),
MotionMark (graphics rendering), [ApexMark](https://apexmark.tech/) (processor, graphics
card, WebGPU and memory as seen from the browser), WebXPRT 4 (everyday tasks) and Basemark
Web 3.0 (overview).

- [ ] Run each benchmark in Rutilium and record where it stops: this is the starting state,
      and the list of what is missing follows from it (it overlaps H, I, L, O and P).
- [ ] Measure the established browsers on the reference machine, following the method of the
      document (same day, five passes, median, exact versions).
- [ ] Measure the independent engines in the same way, recording the pre-release tried and
      the benchmarks they do not complete; quote their published conformance (test262, Web
      Platform Tests) next to ours.
- [ ] **Ahead of all the independent engines written in Rust** on every benchmark that one of
      them completes.
- [ ] **Speedometer 3 completes**, then reaches half of the best score.
- [ ] **JetStream completes** (WebAssembly and JIT, step L), then reaches a third.
- [ ] **MotionMark completes** (`canvas`, SVG, compositor, step I), then reaches half.
- [ ] **ApexMark completes** (workers, WebGL and WebGPU, step O); score published with the
      version of the benchmark, which still calls itself experimental.
- [ ] WebXPRT 4 and Basemark Web 3.0 complete; scores published.
- [ ] Every published version re-runs the benchmarks; a score that drops is explained or
      fixed before the release.

The thresholds are proposals, deliberately below parity: an honest figure that is kept is
worth more than a promise. A benchmark that does not complete is recorded as such, never by a
partial score.

**1.0** when O to R are ticked.

### S — The repository and its showcase (ongoing, from alpha on)

Added on 26 December 2026. This work depends on no other step and moves forward alongside
them: someone who discovers the repository must understand in one page what Rutilium is,
where it stands, and how to try it.

- [x] **README** rewritten: what Rutilium is, its real state and its figures, taken from
      `conformance/` and `docs/BANCS.md` and never estimated; the detail goes to the wiki.
- [x] **Repository files**: `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, PR and issue
      templates.
- [x] **Wiki**: pages written in `docs/wiki/`, reviewed like the code.
- [x] Wiki published: first page created by hand in the Wiki tab of GitHub, then automatic
      copy of `docs/wiki/` on every merge into `main` (`.github/workflows/wiki.yml`).
- [ ] **Public documentation in English** (decided on 26 December 2026): README and root
      files, this roadmap, the wiki, the architecture documents, then the generated reports
      together with the code that writes them. File names stay as they are for now, so that
      no link breaks; code comments and interface strings are a separate decision.
- [ ] **Releases**: dated pre-releases (`v0.1.0-alpha.N`), each with its notes taken from
      `CHANGELOG.md` and its conformance figures of the day; process in `docs/RELEASES.md`.
      First an archive of the unsigned Windows executable, marked "pre-release"; the signed
      installer and updates are step N.
- [ ] First pre-release published.
- [ ] **Project page** (GitHub Pages): presentation, screenshots, status, link to the
      releases. The name of the repository and of the organization may still change: the
      address is set at that point, and the internal links of the repository stay relative so
      that renaming breaks nothing.
- [ ] Description, topics and page address filled in on the repository's GitHub page.
- [ ] Branch clean-up, **to be done with the first pre-release** (decided on 26 December
      2026): delete the branches already contained in `main`, after re-checking the list on
      that day (53 on 26 December) and that no open PR uses them; decide the fate of the old
      milestone branches; enable automatic deletion of merged branches in the repository
      settings.
- [ ] PRs and issues closed or labeled; `conformance/README.md` ("Known gaps") and the table
      of public benchmarks in `docs/BANCS.md` brought up to date, several lines dating from
      before milestone 4.
- [ ] The header of this document ("Status as of 12 November 2026") brought up to date at
      each milestone.

Continuous integration is step K; it will also be used to build the releases.

### Rules kept to the end

- An item is only ticked with its measurement: public suite, reference site, or test.
- No suite regresses; the check (`fmt`, `clippy`, tests, `cargo deny`) stays green.
- Each milestone ends with a trial by hand, recorded in `conformance/`: what the tests do not
  see shows up there.
- What has no effect is not shown: no setting or button without an effect.
