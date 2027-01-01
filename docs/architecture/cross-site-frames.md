# Frames of another origin

Status: steps 1 and 2 done; the rest is planned. Decided on 2026-12-26.

## The problem

A page and its frames used to share one rule: a frame was loaded only if it had the same
origin as the page. Real sites put their consent window, their video player or their
anti-bot check in a frame of another origin, wait for it, and stay blank without it. In a
diagnostic of 17 sites that did not start, 10 were waiting for such a frame: 3 for a frame of
their own site (another sub-domain), 7 for a frame of another site.

## What decides: origin or site

A renderer process is locked to a *site* (the registrable domain, from the public suffix
list): the browser only serves it documents, resources and cookies of that site
(`crates/rutilium/src/renderer/host.rs`). `www.example.com` and `consent.example.com` are
two *origins* of one site, so a process may already hold both. Loading a same-site frame in
the page's process does not weaken that rule; loading a frame of another site does.

| Frame | Where it runs | What keeps it apart from the page |
| --- | --- | --- |
| Same origin | Page's process, ordinary window | Nothing: they may script each other |
| Same site, other origin | Page's process | The script engine: opaque windows, messages as text |
| Other site | A process of its own (not loaded with `--single-process`) | The operating system and the browser's site lock |

## The boundary between origins in one process

Realms of the script engine share a heap, and one object of another realm is enough to reach
its global (`object.constructor.constructor("return this")()`). The DOM is also largely
written in JavaScript that a page can tamper with in its own realm. So the rule is that **no
object of one origin is ever handed to code of another**, trusted or not:

- A window of another origin is known by the *number of its browsing context* (0 for the
  page, the rank of the `<iframe>` element plus one for a frame). The prelude builds, in the
  realm that looks, an opaque object from that number: `postMessage`, `parent`, `top`,
  `frames`, `length`, `closed`, indexed frames, a `location` that can only be written.
  Everything else throws a `SecurityError`.
- Every operation on such a window goes through one native function
  (`frames::foreign`), which answers with strings, numbers and windows as the calling realm
  may see them.
- A message is packed as text by the realm that sends it and rebuilt by the realm that
  receives it. The origin and the source of the message are filled in by the engine, not
  read from the sender.
- When a frame loads a document of another origin than the one its window held, it gets a
  new realm and a new document: references kept to the old ones lead to an empty window.
- `contentDocument` and `frameElement` are `null` across origins.

State that used to be kept once per page is kept per window or per origin:

| State | Rule |
| --- | --- |
| `fetch`, `XMLHttpRequest` | The response is checked against the origin of the window that asked, and built in its realm |
| `document.cookie` | The embedder keeps the cookies of the page only: a document of another origin reads an empty string and its writes are ignored |
| `localStorage`, `sessionStorage` | One pair of areas per origin |
| `document.activeElement` | The focused node only if it is in the asking document; the `<iframe>` that leads to it from above; nothing from elsewhere |
| `document.currentScript` | Only a script of the asking document |
| `BroadcastChannel`, selection, `elementFromPoint` | Already per window |
| Uncaught errors | Reported to the window whose code threw |
| Navigation | A window may navigate the page and its own descendant frames |

## Sandboxed frames

The `sandbox` attribute of an `<iframe>` restricts the document loaded in it
(`rutilium_content::Sandbox`). The restrictions are read when the document is asked for and
again when it arrives (either is enough to refuse something), added to those of the document
that holds the frame, and kept with the realm of its window: changing the attribute afterwards
counts for the next document, and a script that outlives its frame stays bound.

| Without | What is refused |
| --- | --- |
| `allow-scripts` | Every script of the document: inline, linked, modules, inserted later, `on…` attributes. The listeners that a page of the same origin adds from outside are the page's code and still run |
| `allow-same-origin` | The origin: it is opaque, equal to no other, even for two documents of one address. Nothing else is needed for windows, `contentDocument`, storage and cookies, which all ask `frames::origin_of`. Requests, event streams, WebSockets and workers go out in the name of `about:blank`: `Origin: null`, no `SameSite` cookie, and an answer only if the server allows it |
| `allow-forms` | Forms are not sent |
| `allow-top-navigation` | `top.location`, `target=_top`, `history.back()`; a link that the user follows is also let through by `allow-top-navigation-by-user-activation` |

The browser carries the restrictions of a remote frame to its process
(`ToRenderer::Embed`), and adds those of the document that holds it itself: a renderer process
cannot give its frames more than it has. A process may send messages of origin `null`, which
speaks for no site.

Left out: `localStorage` and `document.cookie` of an opaque origin are empty instead of
throwing; the contents of `<noscript>` are not shown in a frame without scripts; a user's
gesture does not let a *script* navigate the page; pop-ups and dialogs have nothing to refuse
yet; style sheets, images and parser-inserted scripts are still requested in the name of the
page, as for any frame (see the known gaps); an attribute added while the document is on its
way already counts for it, where the standard keeps to the one in force at the start.

A module is loaded and evaluated once per window, not once per page, and a script or module
that a frame loads runs in the window of that frame.

Which frames are loaded at all is the embedder's choice
(`rutilium_content::set_frame_filter`); the browser accepts those of the page's site.

Known gaps: the style sheets and images of a frame are requested in the name of the page, not of the frame's document (the same site as long as only same-site frames are loaded; to be given their own initiator with step 4); a frame of another origin has no cookies of its own; transferable objects (ports, buffers) are
refused across origins; `X-Frame-Options` and `frame-ancestors` are not enforced; a script
that kept the window of a frame from before its load keeps the old, empty one.

## Steps

| Step | Content | Size | State |
| --- | --- | --- | --- |
| 1 | Boundary between origins in scripts | medium | done |
| 2 | Frames of the page's site are loaded | small | done |
| 3 | Complete the painting of frames: linked style sheets and images (done), scrolling and clicks (done), background images (done), web fonts (done for a frame of the page's origin; the page and its frames share one set of font families, so a frame of another origin brings none), nested frames (drawn, four deep; they do not scroll nor take clicks of their own), pointer moves and buttons, typing (done). Left: the caret in a text field of a frame, the scroll position seen by a frame's scripts, `:hover` | medium | done |
| 4a | Remote windows in the engine: a frame the page may not hold, and the window that embeds a page, are opaque windows whose messages are queued for the embedder (`Page::remote_frames`, `set_embedded`, `take_remote_messages`, `deliver_remote_message`) | medium | done |
| 4b | A process per site of frame: the page's process names its remote frames, the browser starts a process for each, locked to its site, and carries the messages between processes after checking the sender's origin and the target's site | large | done |
| 5 | Picture of a remote frame: the page's picture keeps the place of the frame (`DisplayItem::Frame`), the browser gives the frame's process the size of that place and puts its picture there (`rutilium_paint::fill_frames`, `RemotePage::compose`) | medium | done |
| 6 | Input routed to a remote frame: the browser finds the frame under the pointer in the page's picture (`rutilium_paint::frame_at`) and sends the click, the mouse events, the hover and the wheel to its process at the point of its own window; the keyboard follows the last click; the frame's scroll positions are written in its picture | medium to large | done, see below |
| 7 | Find in page, selection, screenshots, accessibility, process limit, `--single-process`; a frame whose process stops (done: its place empties, the keyboard goes back to the page, the page goes on) | medium | started |

What step 4a gives a remote window, and what it leaves out: `postMessage` both ways,
`parent`, `top`, `length` (0), `closed`, a write-only `location`; `top` of an embedded page
is the window that embeds it, even when that one is itself embedded; a remote frame cannot
be navigated by its page other than through its `src`; only the frames of the page's own
document can be remote, not those of the documents of its frames. The page that sends a
message gives its own origin: in step 4b the browser must check it against the site the
sending process is locked to before it carries the message.

Find in page spans the processes: the browser asks the page's process and that of each
frame for the text, adds up what they find, and keeps one current occurrence among them.
A process is told whether it holds the current occurrence (`ToRenderer::FindHold`: none,
its first, its last); stepping past the last occurrence of a document hands it to the
next document that has some, the page first, then the frames by their numbers. What a
frame's process says it found is bounded by the browser and only moves the counter: a
process marks nothing outside its own picture. When a frame holds the current occurrence,
the browser scrolls the page's window to the frame's place (`rutilium_paint::frame_box`),
and the frame's process scrolls its own document to the occurrence. Left out: a scroll
zone of the page that holds the frame does not scroll, and the order is the page then the
frames, not the order of the text on the screen.

Text selection, the context menu and copy and paste reach a remote frame too. A selection
gesture that starts over a frame goes to its process, at the point of its own window, and
stays its own while it is extended, even past the frame's edge; the keyboard follows it,
as it follows a click, so that Ctrl C copies what was just selected; the document the selection
leaves is told to drop its own, so that one selection shows. The context menu asks the
frame under the pointer, and its entries (copy, select all) act on the document it was
opened on; a link the frame offers passes the same check as a navigation it would ask for.
What is pasted goes where the keyboard is. A process's copied text reaches the clipboard
only when the user has just copied in its document, by the keyboard that it holds or by
its own menu: a frame cannot write to the clipboard by itself, nor read it.

What step 6 leaves out: a selection does not span a frame and its page; the page's `<iframe>` element gets no focus and
the page's `document.activeElement` does not change when the frame takes the keyboard; a
mouse button pressed in a frame and released outside is seen as released by the page only;
the scroll bars of a frame's document are not drawn.

Who gets the pointer and the keyboard is decided against the frame in case of doubt, so
that what a user types for the page does not reach another site: a point where the page
paints anything after the frame (a dialog, a menu, a sticky header, a field) is the page's,
by the box of what is painted; and when an element of the page's own document takes the
focus, by a click or by a script, the page's process says so (`FromRenderer::Focused`) and
the keyboard goes back to the page. A frame never takes the keyboard by itself: only a
click of the user in it gives it. An element of the page that paints nothing at the point
(a transparent layer) does not hide the frame from the pointer.

A remote frame's own document may hold frames of other sites: they get processes too, one
in the other down to three (`MAX_FRAME_DEPTH`), and thirty-two for a whole page at all
depths (`MAX_TREE_FRAMES`); past either bound a frame stays empty. Each `RemotePage` looks
after its own frames as a page does: it puts their pictures in its own, carries their
messages to and from its document, and hands the pointer, the keyboard, the selection and
the context menu on to the frame under the point, level by level. Their cookies are kept
under the site of the page at the top, not of the frame in between (`RemotePage::embedding`).
For all the pages of the browser together, frames get sixty-four processes at most
(`MAX_FRAME_PROCESSES`, counted by `FrameSlot`): past it a frame stays empty, and is not
tried again when a place comes back, until its page announces its frames anew.
Left out: in a frame held by a remote frame, `top` is the window that holds it, not the
page at the top, so `top.postMessage` reaches the frame in between and never the page.
Left out: find in page does not search a frame held by a remote frame.

What steps 4b and 5 leave out: without a renderer process (`--single-process`) it stays empty;
the cookies sent when a frame opens a WebSocket do not follow the rule below.

The cookies of a remote frame are kept apart, by site of the page at the top
(`SiteLock::cookies` in `renderer/host.rs` is the one place that decides, and
`sagenite::HttpRequest::partition` carries it to the network client, which keeps one jar
per top site). A frame finds its cookies again under pages of the same site, starts
without any under another site, and never sees the cookies its own site has as a page,
nor the other way round: it cannot follow a user across the sites that embed it. This
holds for the cookies its requests send and receive, for `document.cookie`, and for the
cache of its answers. The name of the top site is the browser's own, taken from the page's
site lock: a frame's process cannot choose its jar. At most 256 jars are kept, the one
used longest ago going first; like all cookies, they are kept in memory only.

The picture of a remote frame alone (step 5 before step 4) was considered and set aside: the
frames that sites wait for talk to their page with `postMessage`, so the process and the
messages come first.

To try a remote frame by hand in the real window, `cargo run --release -p rutilium --example
two_sites` serves a page and its frame under two local names, which are two sites, and opens
it in the browser built next to it.

The `--cross-site-frames` option, which loaded such frames in the page's process to measure
real sites, is gone: with a process per frame, none of the six sites compared did worse
without it.
