# Changelog

What changes for people who use Rutilium (called Oxyde up to version 0.1.0-alpha.1), version
by version. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
version numbers follow semantic versioning, with `alpha.N` pre-releases until the alpha
milestone of the [roadmap](docs/FEUILLE-DE-ROUTE.md) is reached.

The figures quoted are those of the reports in `conformance/` and `docs/BANCS.md` at the time
of the version.

## Unreleased

### Added

- Styles follow the user: `:hover` and `:active` match what is under the pointer, `:focus-visible` the focus
  that comes from the keyboard, and `:target` the place that the address names. Menus that open under the
  pointer do so, and buttons and links change when pointed at.
- Boxes turn in space: `rotateX`, `rotateY`, `rotate3d`, `translateZ`, `perspective()` and `matrix3d()` in
  `transform`, and the properties `perspective`, `perspective-origin`, `transform-style: preserve-3d` and
  `backface-visibility`. Cards that flip over show one side at a time, and the envelope of the animated logo
  of Outlook opens and closes.
- WebGL 1 and 2: 3D scenes and animated backgrounds show, like the character of the GitHub home page,
  which follows the mouse with its eyes. They are drawn by the processor, inside the isolated process
  of the tab, without access to the graphics card.
- `Response.body` and `Blob.stream()` give a stream, and a `Response` can be made from a
  `ReadableStream`: pages that load their files piece by piece, like the 3D models of three.js, work.
- Synchronous requests: `XMLHttpRequest` with `open(method, url, false)`, which was refused and left blank
  the pages that rely on it.
- Links to a place of the same page (`#section`) scroll to it, instead of loading the page again at its
  top. So do `location.hash` and `location.href = '#…'`, a page opens at the place its address names, and
  back and forward return to where the page was. `link.click()` in a script follows the link.
- `safe` and `unsafe` alignments (`justify-content: safe center`), and `first baseline` and
  `last baseline`: these declarations were ignored.
- `@import` in style sheets, with its layer, its `supports()` and its media conditions.
- Container queries: `@container` rules on the size of a container or on its custom properties
  (`style(--name: value)`), `container-type`, `container-name`, and the units `cqw`, `cqh`, `cqi`,
  `cqb`, `cqmin` and `cqmax`. The button of the sign-up form of GitHub stands beside its field.
- Logical shorthands and sizes: `margin-inline`, `margin-block`, `padding-inline`,
  `padding-block`, `inset-inline`, `inset-block` and their `inset-*-start`/`-end` longhands,
  `border-inline`, `border-block` with their `-width`, `-style` and `-color` forms, and
  `inline-size`, `block-size` with their `min-` and `max-` forms. They map to the physical
  properties of horizontal, left-to-right text.
- `border-radius` for each corner: one to four values, percentages (`50%` makes a disc), elliptical
  corners after a slash, the four `border-*-radius` properties and their logical names. Borders
  whose sides differ follow round corners, and share them by colour.
- `::placeholder` (and `::-webkit-input-placeholder`): the hint of a field takes the colour, the
  opacity and the font the page gives it. A field whose label stands in for the hint, like the
  e-mail field of the GitHub home page, no longer shows one over the other. An empty `<textarea>`
  shows its hint.
- Sizes of images, videos, frames and icons: a percentage `height` counts inside a line of text,
  `max-height` and `min-height` change the width along with the height, `aspect-ratio` applies to
  `<iframe>`, `<video>` and `<canvas>`, and an image in `width: 100%` no longer makes a grid column a
  million pixels wide.
- A flex or grid container that gets its height from `min-height` or `max-height` places its items
  within that height: a page centred in `min-height: 100vh` is centred, and so is the text of a
  button with a minimum height.
- A block inside an inline box, such as a `<div>` in a `<span>` or a link: its percentage height
  refers to the block around them, and the sizes, margins and padding of the inline box no longer
  apply to it. The first card of the Amazon home page fills its column.
- `object-fit` and `object-position`: a photo or a logo whose box has another shape is cropped or
  fitted instead of being stretched.
- Cascade layers: `@layer` blocks and statements are sorted by the order in which the sheets first
  name them, whatever the specificity of their rules, and `revert-layer` goes back to the layer
  below. A page such as the home page of LinkedIn shows the blocks that used to stay hidden.
- `filter`: blur, colour changes and `drop-shadow()` apply to a box and to what it holds, and animate.
- `disabled` on `<link rel=stylesheet>`, `<style>` and style sheets: a sheet turned off no longer
  applies. Style sheets wrapped in `<!-- -->` keep their first rule.
- A page whose `<html>` or `<body>` has a fixed height (`height: 100%`) scrolls as far as its content
  goes, sideways too if a box overflows, and `overflow` on these two elements is that of the window:
  `hidden` keeps the page still under an open dialog, without hiding the dialog itself.
- A script that scrolls the window of a frame scrolls that frame, and no longer the whole page. Fixed
  and sticky boxes stay in place in a frame that scrolls.
- Scripts read the sizes, the positions and the computed styles of the elements of a frame, and the
  size of its window: these were zero, empty, or those of the page.
- Painting order: a float is no longer hidden by the background of the next block, an image or an
  inline block by that of a block over it; a `z-index` counts through a positioned box that has none;
  a menu or a dialog in `position: fixed` stays under what covers the box it is written in, and is as
  translucent as that box. Clicks follow the same order.
- Borders in every style: `dashed`, `dotted`, `double`, `groove`, `ridge`, `inset` and `outset`. Sides of
  two colours share the corner along a slant, so the arrows that pages make of borders are triangles.
- Old pages: `bordercolor`, `frameborder`, the `color`, `size` and `noshade` of a rule, colours without `#`.
  A frame has a border by default.
- `getComputedStyle` gives the `display` of the box that is made: `block` for a floating `span`, `flex`
  for an `inline-flex` item; and the width and height of such a box.
- `all`, `revert` and `transition-behavior: allow-discrete`. A transition no longer delays a change
  between keywords, and shadows change little by little.
- A box fitted to its content is no longer rounded up to a whole pixel: items that fit on a line no
  longer wrap. Edges and borders are painted on whole pixels, and are no longer blurred.
- Faster pages with many shadowed or blurred gradients of the same look: the picture of the blur is
  made once for all.
- The pointer reaches what is painted under it: a sticky header that has moved with the scrolling, a
  box above another one (`z-index`), the element that owns a `::before` or `::after`. It goes through
  hidden boxes and those with `pointer-events: none`. Scripts see sticky boxes where they are, and
  `elementFromPoint` finds the same element as a click.
- Vertical space: the margins of a box and of its first and last children are one when no border,
  padding or line separates them, instead of adding up; a `<br>` at the end of a block no longer
  adds an empty line, nor does an inline element without content.
- `@property`: a custom property has the initial value, the syntax and the inheritance that the page
  gives it. Style sheets made with Tailwind 4 depend on it for borders, shadows and transforms.
- `text-overflow: ellipsis` and `-webkit-line-clamp`: a title too long for its box, or for the
  lines it is given, ends with “…” instead of being sliced or taking all the room it wants.
  `display: -webkit-box` is understood.
- Text, blocks and positioned boxes placed directly in a `display: table`, a row or a row group: they
  share an anonymous cell, instead of being one column each (blocks) or missing (text and
  positioned boxes).
- Percentage heights in the cells of a table, when the cell or the table has a height of its own.
  What a table is higher than its rows goes to the rows that do not set a height.
- `stop-color` and `stop-opacity` of SVG gradients follow the style sheets, `var()` and the colour
  of the gradient. The background of the GitHub home page is light instead of black.
- Inner shadows (`box-shadow: inset …`), which many sites use to outline their buttons and fields.
- `text-indent`: indent of the first line of a block, as a length or a percentage, with
  `each-line`.
- Rutilium logo: icon of the executable and of the window on Windows, symbol in the title bar
  and on the welcome screen, replacing the temporary symbol.
- `stretch` and `-webkit-fill-available` as widths and heights, with their `min-` and `max-`
  forms: the box fills the room that its container leaves.
- Images and scripts: an `<img>` element receives `load` or `error`, `naturalWidth`,
  `naturalHeight` and `complete` report the real state of the image, and an image created
  with `new Image()` is loaded. A script that waits for these events to show an image gets
  them.
- Frames: the document of an `<iframe>` is drawn with its linked style sheets, its
  images, its background images and, when it is of the page's own origin, its web fonts.
  A frame held by a frame is drawn in its place. The pointer moving over a frame, and its
  buttons, reach the frame's document.
- Find in page reaches the documents of the frames that the page draws: their occurrences
  are counted and marked, and stepping to one scrolls its frame to it. A frame of another
  site, shown by a process of its own, is searched too: the browser adds up what each
  process finds and steps from the page's occurrences to those of each frame and back,
  and the page scrolls to the frame that holds the current one.
- A capture with a renderer process (`--screenshot --page-only --multi-process`) no longer
  waits a minute and fails on a page that animates without end, and no longer renders a
  slow page before it has loaded: it waits two seconds from the page's last network
  request, fifteen seconds at most from the commit.
- The frames of all the pages together get sixty-four processes at most; past that a
  frame stays empty.
- A frame of another site held by a frame of another site is loaded and drawn too, in a
  process of its own, three deep at most and thirty-two for a page; it takes the pointer
  and the keyboard, and speaks with the frame that holds it. Before, it stayed empty.
- A frame of another site than its page has cookies again, kept apart for each site of the
  top page: it finds them under that site only, and does not see the cookies its own site
  has when visited as a page. Before, such a frame had no cookies at all.
- Text can be selected and copied in a frame of another site: a selection started in such a
  frame is its document's and gives it the keyboard, the context menu asks the frame under the pointer what to offer
  (its link, its selection, its field) and its entries act there, and what is pasted goes
  to the frame that has the keyboard.
- Frames: a frame of another site than its page now runs, in a renderer process of its own
  locked to its site, and exchanges messages with its page (`postMessage`). The browser
  draws it in the page at the size of the frame, and it takes clicks, the wheel and the
  keyboard.
- `--input click:X,Y`, `wheel:X,Y,DY` or `key:KEY`, with `--screenshot --page-only
  --multi-process`: plays a gesture on the page before it is rendered.
- Frames: a frame whose document is larger than its box scrolls with the wheel, and a click
  in a frame reaches its document; a link followed there navigates the frame.
- Certificate revocation: the revocation list (CRL) named by the server certificate is
  consulted before anything is sent, and a revoked certificate is refused
  (`NET::ERR_CERT_REVOKED`). It soft-fails; intermediates are not checked.
- Frames of another origin but of the same site as their page (a consent window on
  `consent.example.com`, a player on `player.example.com`) are now loaded. With
  `--single-process`, frames of another site stay empty.
- CSS masks: `mask-image`, `mask-position`, `mask-size`, `mask-repeat` and the `mask`
  shorthand (with their `-webkit-` prefixes), from images and gradients. Icons drawn by a
  mask over a background colour are no longer solid squares.
- Global Privacy Control: every request carries `Sec-GPC: 1` and
  `navigator.globalPrivacyControl` is `true`.
- Compressed web fonts: WOFF and WOFF2 files declared by `@font-face` are read. Icon fonts
  served in these formats no longer leave empty rectangles.
- Repository documentation: rewritten README, contribution guide, security policy, wiki pages
  in `docs/wiki/`, release process in `docs/RELEASES.md`.

### Changed

- Requests that scripts send to other origins follow the rules of the Fetch standard at every step. A
  redirection through another origin is no longer forgotten, and the preflight is asked again after it;
  cookies go to another origin only if the script asks for it, and the server must then accept this
  origin by name; scripts see only the headers that the server exposes. `mode`, `credentials` and
  `redirect` of `fetch`, and `withCredentials`, have an effect.
- A page no longer stops while its images, or the style sheets, fonts and frames its scripts add, are on
  their way: its timers, its requests and your clicks go on. The window fires `load` once they are in,
  those added by scripts included.
- A paragraph with thousands of words that each have a background is laid out ten times faster.
- A script that changes one thing and reads a position right away no longer has the whole page worked
  out again: the page that Outlook opens on shows about a sixth sooner.
- A script that asks the window or the document for a name that nothing bears no longer has the whole
  document searched after each change.
- Scripts are ready to run sooner: the ten megabytes of YouTube's main script take about a third less
  time to read and compile.
- A server that closes its HTTP/2 connections every few requests no longer makes Rutilium open more of
  them than it needs.
- Pages load sooner over a real network. A server gets at most six connections at a time, and a single
  one when it speaks HTTP/2, instead of up to sixteen handshakes at once; scripts, fonts, images and
  frames are asked for as soon as the page names them, instead of one kind after the other. Scripts
  no longer wait for the images.
- Reading a property that neither `window` nor `document` has no longer searches the whole page each
  time, which scripts do thousands of times on the Outlook page of microsoft.com and on YouTube.
- CSS variables cost less: an element keeps the ones it changes instead of a copy of all those it
  inherits, and an object of a script with twenty properties or less no longer carries a hash table.
  On recordings, the Outlook page of microsoft.com shows its content after about 25 s instead of
  28 s and peaks at 0.9 GB instead of 1.4 GB, and GitHub shows after 3.6 s instead of 4.3 s.
- Scripts run faster: reading a global variable, a getter or a method of an array or of a string,
  calling a built-in function, `try`, `push`, `apply` and `Array.from` on a list of the page. On the
  recording of the Outlook page of microsoft.com, the content shows about 3 s sooner.
- Scripts that call a function through `call`, as `hasOwnProperty.call(…)`, run it about 15 % faster.
- Scripts take less memory. What they no longer use is also freed while they wait for one another
  through `call`, `apply`, `bind`, `new Promise(…)`, `forEach`, `map`, `filter`, `reduce` and the
  like, however deeply these calls nest, and their source is kept in one byte for most characters
  instead of four. On the recording of the Outlook page of microsoft.com, the browser takes about
  160 MB less before the page is drawn.
- Pages with many script objects take less memory: what their scripts no longer use is freed sooner,
  and compiled scripts take no more room than they need. On recordings, before the page is drawn,
  Vimeo takes about 50 MB less, Twitch 40 and Outlook 20.
- A page kept open takes less memory. Objects made alike share the names of their properties, and the
  code of functions that were not called for ten seconds or more is given back, to be compiled again
  if they are called after all. On a recording of YouTube's search page in a window, scrolled for
  75 s, the scripts and the page take about 595 MB instead of 690. Each object of a script also takes
  a fifth less room.
- Pages take less memory again: the values and objects of scripts are smaller, elements with the same
  style share it, style sheets keep no spare room, and the boxes of a page are no longer copied for each
  level that moves them. On recordings, YouTube's search page takes about 500 MB in a window instead of
  585, Vimeo 395 at its peak instead of 475, GitHub 255 instead of 295 and the Outlook page of
  microsoft.com 220 instead of 260.
- Pages receive the data they ask the network for much faster: texts and bytes were converted one
  character at a time by a script, in `fetch`, `TextEncoder`, `TextDecoder`, `btoa`, `atob`,
  `WebSocket`, `crypto.subtle` and canvases. The memory of scripts is freed without going through the whole
  page each time, and copying objects (`Object.entries`, `Object.fromEntries`, `{ ...object }`) or
  taking a pair apart (`const [a, b] = pair`) costs less. On recordings, Vimeo is ready in 15 s
  instead of 20, and GitHub in 5 s instead of 6.5.
- The memory of scripts is freed while a script runs under a built-in function, such as a promise or
  `forEach`, and no longer only after it, and each object takes 120 bytes instead of 272. On the
  recording of the Outlook page of microsoft.com, the browser peaks at 1.4 GB instead of 2.4 GB.
- Styles are computed faster: a rule that waits for an ancestor that is not there is put aside at
  once, and the elements that did not change are left alone. On recordings, the Outlook page of
  microsoft.com shows its content after about 25 s instead of 29 s, and GitHub after 3.2 s instead
  of 3.8 s.
- Styles are computed about 20% faster on large pages: the names that a selector asks of an element
  and of its parent are compared before the selector is read, and an attribute is compared in place.
- Scripts run faster where they walk the whole page, as tests of components do: `instanceof`, lists
  of nodes, and the way from a node to its object.
- A page that changes thousands of elements at once, as the page shown before Outlook does, keeps
  the styles of the elements that the change does not reach, instead of computing all of them again.
- A script that takes less than 15 seconds may run five times more instructions, and comparing
  strings with `===` is about four times faster. Pages that check their visitor first, such as
  Stack Overflow or Amazon, were cut short and stayed blank.
- Layout is faster on pages that read their geometry while they change: a paragraph whose
  styles and text did not change is no longer shaped again at each layout, and a box nested
  in shrink-to-fit containers is no longer laid out again at each level. On a recording of
  the GitHub home page, the 48 layouts of the load take 7.3 s instead of 18.9 s.
- Scripts are read once: a module used to be compiled again at each step of the loading of a page.
  The modules and scripts of a page are compiled on several threads, and modules asked at the
  same time are downloaded together. On recordings, GitHub shows its content after 6.5 s instead
  of 8.9 s, and the Outlook page of microsoft.com after 36.5 s instead of 42.3 s.
- Styles: an element added to a page whose sheets use `:has()`, a focus that moves or a new shadow
  tree no longer have the whole page looked up again, only what these rules can reach. On
  recordings, GitHub shows its content after 3.7 s instead of 6.5 s, and the Outlook page of
  microsoft.com after about 32.5 s instead of 36.5 s.
- Styles: an element added among others only has the rules about places (`:last-child`, `+`…)
  looked up again for the siblings that change place; what a page prepares out of its tree costs
  nothing; and a style sheet in use is no longer parsed again because frames were read in between.
  An element removed then freed from memory is no longer forgotten by `:has()`.
- Fonts in WOFF and WOFF2 are unpacked once instead of at each layout that a script asks for, and
  the selectors that scripts give (`matches()`, `closest()`…) are read once. With the line above,
  the Outlook page of microsoft.com shows its content after about 29 s instead of 31.5 s, on a
  recording.
- The first pictures of a page opened with the window have its width, instead of none at all
  (GitHub showed a few icons on the background of the window for several seconds), and a window
  resized while a page loads is followed before the end of the load.
- A page appears before its scripts have run: as soon as its style sheets are there and it has
  something to read, then from time to time while the scripts run. On recordings, the first
  picture comes after 0.6 s instead of 35 s for the Outlook page of microsoft.com, and 0.5 s
  instead of 3.6 s for the GitHub home page. The page can be scrolled meanwhile; what is clicked
  or typed waits for the scripts. With `--single-process`, pages still appear once loaded.
- Pages that add style sheets while they load, as web components do, are faster: a sheet that
  comes or goes only has the styles of the elements it reaches computed again, and a page that
  has generated content is no longer copied whole at each layout. On a recording of the
  Outlook page of microsoft.com, which ends with 443 sheets, the load takes 49 s instead of 56 s.
- `IntersectionObserver` and `ResizeObserver` measure all their targets before any callback
  runs, `takeRecords()` returns the entries that wait, and the entries are instances of
  `IntersectionObserverEntry` and `ResizeObserverEntry`: pages that look for them no longer
  load a slower replacement of their own.
- The project is now called Rutilium. The executable becomes `rutilium`, the `User-Agent`
  header announces `Rutilium/0.1`, the logging variable becomes `RUTILIUM_JOURNAL` and the
  release archive `rutilium-<version>-windows-x86_64`. The JavaScript engine is called
  `anatase`, the style engine `brookite`, the network stack `sagenite`; the other crates take
  the `rutilium-` prefix.
- The profile is stored in `%LOCALAPPDATA%\Rutilium\Profil`. On first launch, the profile
  kept under the former name (`%LOCALAPPDATA%\Oxyde\Profil`) is copied there: session,
  history, bookmarks and settings are carried over, and the old folder stays in place,
  untouched. If the copy fails or if the old profile is still being written, the window opens
  without a profile and the migration is retried at the next launch.
- The public documentation of the repository is now in English.
- The interface is now in English by default: window, settings, command palette, menus,
  welcome screen and error pages. French stays available under Settings › Appearance ›
  Language; the choice is kept in the profile. An existing profile is read as before and
  opens in English until French is chosen.
- JavaScript error messages are now in English (`TypeError: cannot read property 'x' of
  undefined`, `ReferenceError: x is not defined`…), in the console as in `error.message`.
- The other messages read by pages and developers are in English too: DOM exceptions,
  console lines, command-line errors and logs, the default labels of submit and reset
  buttons. `--screen` takes `history`, `bookmarks`, `settings`, `palette` or `welcome`; the
  French names are still accepted.

### Fixed

- A click acts on the nearest thing that it can act on: a button with its own action, a box to check or the
  label of a field inside a link no longer also opens the link, and a link inside a label no longer checks
  the box. The click on a label reaches its field as a click of its own, which the scripts of many sites
  wait for. A disabled button ignores `click()`, and Enter on a focused link opens it.
- A link to a place of the same page sends `popstate`, as going back does, and the events that the browser
  sends by itself (`input`, `change`, `popstate`, `hashchange`) say so in `isTrusted`.
- Scripts get the right rectangle for an inline element (`getBoundingClientRect`, `offsetTop`…): as high
  as its font with its padding, not as its line, and without its margins. `getClientRects` gives one on
  each line, and an element with nothing in it has a place. Menus and tooltips that open beside a link
  are where they should be.
- An absolute box or an empty element in the middle of a word no longer lets the line break there.
- Linear gradients keep their direction in a box that is skewed or squashed by a `transform`.
- Boxes out of flow without `top` or `left` stand where they should: aligned in a flex or grid container as
  its only item would be, and under the line of text that they follow. The pieces of the animated logo of
  Outlook hold together, and menus that open under a link no longer cover it. Such a box no longer breaks
  the line either.
- `flex-wrap: wrap-reverse` aligns its items from the far side, `start`, `end`, `left` and `right` do not turn
  around with a reversed row or column, and `align-self: normal` is no longer `auto`.
- The `load` event of an image, a script or a frame no longer reaches the window: a script waiting
  for the whole page took each of them for it, and waited twice as many times after each. AlloCiné
  did nothing else for 90 seconds and stayed blank.
- A long page no longer leaves the window black (from about half a megabyte of text) nor stops the
  browser (from about one): what the window does not show is no longer sent to the graphics card,
  and a page that piles up more than the card can hold loses its last items only.
- An event of the browser could be freed from memory while its listeners ran, if the page had
  replaced `window.event`: the next listener received another object.
- Style sheets and images inside a `<template>` no longer count for the page.
- A box with an endless corner radius (`3.4e38px`, `calc(infinity * 1px)`) is a pill again
  and not a square: the buttons of Proton. `vmin`, `vmax` and their variants are understood,
  and so are `infinity`, `pi`, `e` and `nan` in `calc()`.
- Security: the `sandbox` attribute of an `<iframe>` is enforced. Without `allow-scripts` no
  script nor `on…` attribute of the frame runs; without `allow-same-origin` the frame has an
  origin of its own and reaches neither its page, its cookies nor its storage; without
  `allow-forms` and `allow-top-navigation` it does not send forms nor navigate the page. The
  frames it holds are restricted too, in one process or several.
- Security: an external script or a module that a frame loads runs in the window of the
  frame. It ran in that of the page, even for a frame of another origin.
- `iframe.sandbox = "…"` sets the attribute; it was ignored.
- Scripts with parentheses nested many levels deep, common in minified code, are read in a time
  that follows their size. It doubled at each level: Reddit loads one that never finished, and
  the page stayed blank.
- Markup that a script gives to `innerHTML`, `outerHTML`, `insertAdjacentHTML` or
  `createContextualFragment` is read as the content of the element it goes in: the rows and cells
  of a table and the shapes of an SVG drawing are no longer lost. A `<template>` can hold rows and
  cells, and ends at its end tag even when an element is left open inside.
- Modules written in their address (`data:text/javascript,…`) load, and
  `Range.createContextualFragment` exists: Reddit uses both.
- A menu, a toolbar or a button keeps room for its content: the smallest width of a flex row
  is the sum of its items and not its widest one, that of a grid the sum of its columns, and
  a form control sized in percent shrinks with its item.
- Frames: the document of an `<iframe>` is drawn with the rules its scripts add through the
  CSSOM (`insertRule`, as CSS-in-JS libraries do) and with its shadow trees, and a `<link>`
  of its receives `load` or `error`, so that a sheet put on once loaded applies.
- Windows: a compromised renderer process can no longer read the registry of the user, nor
  the memory of the other tabs and of the network process.
- The icons of YouTube's side menu show. `document.all` exists, with the behaviour that the
  standard gives it: a page that compares a missing value with it no longer takes every
  missing value for a suspicious one.
- `<center>` and the `align` attribute place the blocks they hold, and a table of a page
  without a doctype no longer inherits the text alignment and font around it: Hacker News
  reads as it should. `document.compatMode` tells such a page apart.
- A button centres its content in both directions, and the width and height given to it
  include its borders. Form controls no longer take the letter case, the spacing or the line
  height of the page around them.
- `getComputedStyle` gives the width and the height of a `box-sizing: border-box` element with
  its padding and borders, as it was specified.
- A script or a form in a frame navigates that frame instead of the whole tab, unless it
  targets `_top` or `_parent`: a hidden sign-in frame no longer replaces the page.
- The items of a flex or grid container stack by their `z-index` without being positioned:
  the dark header and the search field of Amazon are back.
- Windows: every tab could show "This tab crashed" on machines where the desktop is refused
  to the sandboxed renderer process. The process now starts with a wider access, which it
  gives up before any content. When a renderer process stops by itself, its exit code is
  written to the error output.
- YouTube shows its header and its consent dialog instead of a grey skeleton. Three causes,
  which reach other sites built from components:
  - a name that the interface of an element does not have (`data`, `value`, `type`,
    `target`… on a `<div>` or a component) is free: the page can keep any object under it;
  - the accessors of a prototype given by a page are called whatever built that prototype, a
    class compiled to a function included, and not only a `class`;
  - a custom element copied by `cloneNode` or `importNode` is upgraded at once, while still
    detached from the document.
- Inline elements paint their background and borders over their whole box, padding included,
  with rounded corners and background images, line by line when they wrap: labels, badges,
  inline code and bordered links no longer show as a flat colour behind the letters only.
- An image, a frame or a form control given `display: inline` by a page stays one box in the
  line.
- The `media` attribute of `<link rel=stylesheet>` and `<style>` is honoured: a sheet meant for
  printing no longer applies on screen, where it erased the backgrounds of a page.
- A `position: fixed` element inside an absolutely positioned or fixed box is drawn: it was
  dropped at layout, so a fixed menu or dialog declared in such a box never showed.
- An inline-block or a form control whose width is a percentage no longer stretches the box
  that is sized to its content: a flex item holding a `width: 100%` button took a million
  pixels and pushed its neighbours off the page.
- An image or a form control as wide as its container (`width: 100%`, `max-width: 100%`) no
  longer stretches the flex item, grid column or table cell that holds it to the image's own
  size.
- A flex item that grows from a small width (`width: 0; flex-grow: 1`) no longer gives a grid
  column a width of a million pixels.
- Only the root element and `<body>` give their background to the whole page: the first
  absolutely positioned or fixed box with a background no longer colours it.
- A script that writes a `data-*` or `aria-*` attribute and then reads a position or a size
  (`getBoundingClientRect`, `offsetWidth`, `scrollTo`…) no longer makes the whole document
  be styled and laid out again when no style sheet reads that attribute: on a page of
  18,000 elements each such read cost about 60 ms, and 200 of them now take 64 ms in all. This
  holds however many such attributes a page writes: only the 64 changed last are tracked, and
  a cached geometry older than a forgotten change is computed again.
- A positioned `::before` or `::after` is stacked at its place in the document: it no longer
  covers the content that follows it at the same `z-index`.
- A read of a position or a size no longer parses and copies every style sheet of the page:
  the parsed sheets are kept from one read to the next while the document names the same
  `<style>` texts and style sheet links.
- After a change to the page, only the elements that the change can reach have their style
  computed again, instead of the whole document; the others keep the style they had. A page
  that writes and reads its geometry in turn (GitHub, YouTube) appears much sooner.
- Only the boxes that hold something that changed are laid out again; the others are taken
  from the last layout. On a page of 31,000 nodes that reads its geometry between two
  changes, each layout takes about 7 ms instead of 290 ms.
- A style sheet linked twice keeps its place in the order of the sheets each time the styles
  are computed.
- Styles are computed faster on pages with large style sheets: a rule whose selector ends
  with an attribute test (`[data-mode=dark]`) or with `:root` is tried only on the elements
  that carry the attribute or have no parent, and generated content only tries the rules
  written for `::before` and `::after`.
- Find in page marked occurrences under a box that hides its overflow, over the rest of the
  page. They are still found and counted, and only what the box shows is marked.
- A document that held a frame at its own address, or at that of a document around it, was
  loaded again and again. Such a frame now stays empty.
- A page loaded from the network could show a local file (`file:///…`) as an image, a
  background, a style sheet or a frame when the browser loaded it itself (`--single-process`,
  captures). Refused, as it already was with a renderer process.
- In the same loads, a page from the network could send its tab to a local file (`location`,
  a form, a link). Refused as well.
- With a renderer process, a background image named by a style sheet that arrives after the
  page is loaded is now asked for. A font declared by such a sheet is now loaded, in every
  mode.
- A frame of another site whose process stops no longer keeps the keyboard: what is typed
  next goes to the page.
- The margins, borders and padding of an inline element stay on the line of its text: a line
  no longer breaks between a padded word and its padding, and a box sized to its content
  with `white-space: nowrap` counts them.
- A script that writes `location = address` navigates, as `location.href = address` does.
- Horizontal margins, borders and padding of an inline element (a `<span>`, a link) take
  their room in the line: the text that follows no longer touches or overlaps it.
- Recently closed tabs are no longer forgotten at startup when the previous session had no
  open tab left: Ctrl Shift T still reopens them.
- Background and mask images of `::before` and `::after` are loaded: an icon or an
  illustration drawn this way no longer leaves an empty box.
- Borders without `border-radius` have square outer corners again: they were drawn rounded,
  which showed on any border more than a few pixels thick.
- A script that puts an element into its own shadow tree, or a `<template>` into its own content, gets
  an error, as the standard asks. The page froze for good.
- The background images of `@media` rules are chosen for the width of the window from the start: those
  of a narrow screen were downloaded first, whatever the window, and the others came after them.
- A line break in the text of a flex or grid item stays in that text: the entries of the menu of
  service-public.fr were cut into pieces set side by side.
- An SVG picture that only has a `viewBox`, as wide as a container that fits its content, is 300 pixels
  wide: the logo of service-public.fr did not show.
- Elements in `display: table-cell` or `table-row` without a table around them stand side by side, in a
  table of their own: each one took a line. The cookie banner of microsoft.com had its icon above its
  text.
- `position: relative` moves the text of inline elements (`<sup>`, icons beside a label), inline blocks,
  floats, and the cells and rows of tables: their `top` and `left` had no effect. A box out of flow in
  an inline block, without `top` or `left`, stands where it is written.
- An absolute box goes by the inline element in `position: relative` that holds it: the badge of a link or
  the icon of a button stood at the edge of the block around. A bubble hidden under a link no longer
  doubles the height of its line.
- `vertical-align` applies to what stands in a line (images, icons, inline blocks, `<sub>` and `<sup>`): it
  only did in the cells of tables.
- The bottom of an inline block that scrolls or hides what overflows is on the baseline, and a line that
  holds only an empty inline block has its height.
- The `alt` of an image that failed, or that has no address, stands in its place even if the page
  gives a size to the image, which left an empty box. It no longer shows while the image loads.
- Transitions and animations go through the values in between for the tracks of a grid, the position and the
  size of backgrounds and masks, `object-position`, the spacing of letters and words, `text-indent` and the
  paint of SVG (`stroke-dashoffset`, `fill`…), which jumped halfway. Panels that open from `0fr` to `1fr`
  unfold.
- A script that starts, moves or stops an animation reads the new style at once, and not the one it read
  before.
- `getComputedStyle` gives the properties of backgrounds and masks, `box-shadow`, the spacing of text,
  `vertical-align`, `text-transform` and `word-break`, which were `undefined`.
- A float that comes after content in a line stands beside it, or under that line if it does not fit: the
  name of a GitHub profile stood above the photo and pushed it over the buttons. What goes under a float
  counts in the height of the block.
- A box too wide for its line adds no empty line after it. A `<button>` is as wide as its content, even as a
  block or a flex container.
- `min-width` and `max-width` take `min-content`, `max-content` and `fit-content`, which were ignored. The
  three buttons of the cookie banner of microsoft.com stand side by side.

## 0.1.0-alpha.1 — unreleased

State of the main branch on 16 November 2026. First planned pre-release; Windows only.

### Pages

- HTML parsing according to the WHATWG standard; CSS with the cascade, transforms, transitions
  and animations (`@keyframes`).
- Layout: block, inline flow, flex, grid, tables, floats, positioning (including `sticky`),
  painted frames (`<iframe>`), SVG.
- PNG, JPEG, WebP and GIF images.
- JavaScript through the home-grown `oxyde_js` engine: classic scripts and modules, `Temporal`.
- Scriptable DOM, forms, `fetch`, `XMLHttpRequest`.

### Browser

- Tabs, pinned tabs, spaces, split view, vertical or horizontal tabs.
- History, bookmarks, settings, command palette, find in page.
- Private browsing; session restore; first launch with import of Chrome or Edge bookmarks.
- One renderer process per tab, locked to a site, inside a Windows sandbox; separate network
  process; "This tab crashed" screen.

### Measurements

- test262: 48,501 tests passed out of 48,795 (99.4%).
- Web Platform Tests: `dom/` 544 fully passing files out of 774 (70.3%); `html/` 2,694 out of
  7,610 (35.4%); `css/` reference tests 5,696 out of 11,487 (49.6%).
- Reference sites: 19 readable home pages and 13 partial ones out of 50.
- TLS (badssl.com): 19 checks compliant out of 19.

### Known limitations

- Many common sites do not render correctly yet.
- In-memory cookies only; no downloads, passwords or printing.
- Sandbox without `AppContainer`; certificate revocation not checked.
- No `<audio>` or `<video>`, no WebAssembly, no extensions.
- Unsigned executable, with no installer and no automatic updates.
