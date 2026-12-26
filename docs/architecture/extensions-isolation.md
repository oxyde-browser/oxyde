# Extensions: isolation, `isTrusted` and simulated events

Issue #78, tracking #64. This document sets what an extension learns about the origin of an
event, what `isTrusted` is for an event it simulates, and what the page can see of the
extension.

## What an extension learns about an event

A host listener (`Page::add_event_listener`, and tomorrow the export of an extension)
receives `HostEvent::is_trusted`:

| Origin of the event | `is_trusted` |
|---|---|
| The browser, on a user gesture (click, key, implicit submission of a form) | true |
| A script of the page: `dispatchEvent`, `element.click()` | false |
| The host or an extension: `Page::dispatch_event` | false |

The value is read from the internal state of the event, which only the engine writes. A
script can redefine the `isTrusted` property on the object it holds; the extension sees none
of it.

`element.click()` used to return a trusted event, wrongly: the page could fabricate a "user
gesture". This is fixed together with this document.

## Decision: an event simulated by an extension is not trusted

For the page as for other extensions, an event an extension dispatches has `isTrusted` false,
with no exception and no permission that changes it.

Reasons:

- `isTrusted` means "emitted by the browser on a user gesture". Pages use it to refuse forged
  clicks (payment, consent). An extension that could set it would make the browser lie in the
  user's name.
- It is the behavior of content scripts in current browsers: an event they dispatch is seen
  as forged.
- Virtual DOM frameworks, the reason for simulation, listen to events without looking at
  `isTrusted`: a simulated `input` or `click` updates their state.

Consequences to document for extension authors:

- A page that filters on `isTrusted` will ignore the simulated event.
- What the browser reserves for a user gesture will not be triggered by a simulated event.
- The default actions of a simulated click (box checked, link followed, form submitted) do
  not happen today: see the limitations.

## What the page sees of the extension

- **Handles.** They live in the instance's table (`rutilium-ext`), outside the JavaScript
  heap. A handle of one instance gives nothing in another; all are refused after a
  navigation.
- **Listeners.** They are set in the native listener table, without going through
  `EventTarget.prototype.addEventListener`: a page that replaces this function does not see
  them and cannot remove them.
- **What the page sees anyway.** The effects: added nodes, written attributes, simulated
  events, and the records of its `MutationObserver`s. An extension that modifies the document
  is therefore detectable, as in other browsers.
- **What the page can prevent.** A page listener placed before the extension's can stop
  propagation (`stopImmediatePropagation`). An extension that wants to go first listens in
  capture, on the document.

## Tests

- `host_listeners_tell_browser_events_from_forged_ones` (`rutilium-content`): browser click,
  three clicks forged by the page (one of them with `isTrusted` redefined), click simulated
  by the host, page that spies on `addEventListener`.
- `a_handle_from_another_instance_gives_nothing_more` and
  `handles_do_not_survive_a_navigation` (`rutilium-ext`).

## Known limitations

- The WIT interface of events (issue #74) is not written: the field exists on the host side,
  not yet in a function offered to the Wasm module.
- An extension cannot yet listen to or simulate an event from the Wasm module; only the host
  does. The "simulated by the extension" test therefore goes through `Page::dispatch_event`,
  the path it will take.
- A `click` dispatched by `dispatchEvent` or by `Page::dispatch_event` does not trigger
  activation behavior (the standard requires it, and `dom/events/Event-dispatch-click.html`
  partly fails because of it); only `element.click()` does. An extension that wants to check
  a box will have to go through that as long as this is not fixed.
- `isTrusted` is carried by the prototype of `Event`, not by each event as the standard wants
  (`[LegacyUnforgeable]`): a script can therefore deceive another script of the same page.
  The WPT test `dom/events/Event-isTrusted.any.js` fails for this reason.
- No isolated worlds for extension JavaScript: extensions are in Wasm and have no JavaScript
  objects.
