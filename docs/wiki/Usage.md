# Usage

## Running

From a checkout of the repository, on Windows:

```bash
cargo run --release -p rutilium -- https://example.com
```

Input that is not an address starts a search; the engine is chosen in the settings (Ctrl ,).

## Command-line options

| Option | Effect |
|---|---|
| `ADDRESS` | opens the address or the local file in a tab |
| `--split ADDRESS` | opens the address in the second pane of the split view |
| `--pin ADDRESS` | opens the address in a pinned tab |
| `--private` | private browsing window |
| `--profile FOLDER` | uses another profile folder |
| `--no-profile` | reads and writes no profile |
| `--screenshot FILE.png` | off-screen rendering, then exit; `--size 1440x900` sets the size, `--page-only` only captures the page |
| `--dump-dom` | writes the DOM tree in the format of the html5lib tests |
| `--dom-coverage` | measures DOM coverage (see `conformance/dom.md`) |
| `--single-process` | keeps everything in the browser process |
| `--no-sandbox` | starts child processes without a sandbox, for diagnosis only |

`RUTILIUM_JOURNAL=1` writes the log of the steps and long scripts of a page: useful to see
where the time of a slow page goes.

`about:crash` crashes the renderer process of the tab, to check the "This tab crashed" screen.

## Shortcuts

| Shortcut | Action |
|---|---|
| Ctrl L | type an address or a search |
| Ctrl K | command palette: tabs, history, bookmarks, commands |
| Ctrl F | find in page; Enter and Shift Enter cycle through the matches |
| Ctrl V, Ctrl A | paste, select all (while typing) |
| drag, double click, Ctrl A, Ctrl C | select text in the page, a word, everything; copy |
| Shift arrows, Ctrl A, C, X, V | in a field of a page: select, copy, cut, paste |
| right click | page menu: link, copy, paste, back, forward, reload |
| Ctrl T / Ctrl W | new tab / close the tab |
| Ctrl Shift T | reopen the last closed tab |
| Ctrl Shift P | pin or unpin the tab |
| Ctrl D | add the page to the bookmarks, or remove it |
| Ctrl H / Ctrl Shift O | open the history / the bookmarks |
| Ctrl , | open the settings |
| Ctrl Shift S | split the view, or merge it back |
| Ctrl Shift N | new private browsing window |
| Ctrl Tab | next tab |
| Ctrl R, F5 | reload |
| Alt ← / Alt → | previous / next page |

## Profile

Tabs (pinned, spaces, closed tabs), history, bookmarks and settings are kept in
`%LOCALAPPDATA%\Rutilium\Profil`, as unencrypted text files. On return, only the displayed
tab is reloaded; the others wait to be opened.

Current limitations: cookies live in memory and are lost on exit; bookmarks have no folders;
two normal windows on the same profile overwrite each other. Private browsing neither reads
nor writes the session and the history.
