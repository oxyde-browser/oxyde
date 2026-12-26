# Reference sites

Fifty common sites, loaded by Rutilium at each milestone of step H of the
[roadmap](../docs/FEUILLE-DE-ROUTE.md). This is the measure of what matters to the
user: does the page display?

## Method

Each address is loaded off screen, without a profile, in a 1280 × 800 window:

```
rutilium --screenshot capture.png --page-only --size 1280x800 --no-profile ADDRESS
```

The page has 60 seconds to load; its scripts, requests and timers run for at most two
seconds of virtual time. The screenshot is then judged by eye:

| State | Meaning |
|---|---|
| **readable** | the main content is there and can be read, even with layout defects |
| **partial** | part of the page displays (header, skeleton), the main content is missing or broken |
| **blank** | blank page or nearly so |
| **error** | the page itself displays an error message |
| **wall** | the site refuses the browser before sending the page (403 response or anti-bot challenge) |
| **timeout** | loading exceeds 60 seconds |

LIMITS OF THE MEASURE: it only says whether the home page displays. Signing in to an
account and the main action of each site (searching, reading a message, paying) are not
tried yet: they require the real window and keyboard input. The judgment is made by hand on
a screenshot of the top of the page. Times depend on the load of the machine and of the
network at the time of the measure; a site close to 60 seconds can move from one state to
"timeout" from one measure to the next.

## Result

| | Start | 14 November 2026 | 15 November 2026 |
|---|---|---|---|
| readable | 14 | 20 | 19 |
| partial | 8 | 12 | 13 |
| blank | 13 | 9 | 9 |
| error | 3 | 1 | 2 |
| wall | 7 | 8 | 7 |
| timeout | 5 | 0 | 0 |

"Start": state before any work on step H (main branch on 14 November 2026).

The exit criterion of step H (40 readable pages out of 50) is not met: 19.
Between the two measures, eBay opened; Vimeo and X no longer display. Loading time went
down: 45 seconds at most (eBay), 33 for Le Figaro, less than 26 for all the others.

The 15 November column takes into account the fixes made the same day after the measure
(Mastodon, MDN, GitHub, BBC reloaded): Mastodon moves from "error" to "partial".

| No. | Site | Family | Start | 14 November | 15 November | Remark |
|---|---|---|---|---|---|---|
| 1 | google.com | search | blank | readable | readable | HTTP/2 was refused by Google's servers |
| 2 | bing.com | search | partial | partial | partial | search field on a gray background, without logo |
| 3 | duckduckgo.com | search | blank | partial | partial | on the first try the server closed the connection (curl too); judged on a second load |
| 4 | qwant.com | search | error | partial | partial | title and field without styling, in 8 s; `attachEvent` missing |
| 5 | fr.wikipedia.org | encyclopedia | readable | readable | readable | misaligned header |
| 6 | en.wikipedia.org | encyclopedia | readable | readable | readable | misaligned header |
| 7 | fr.wiktionary.org | encyclopedia | readable | readable | readable |  |
| 8 | lemonde.fr | news | partial | readable | readable | the consent window displays |
| 9 | lefigaro.fr | news | timeout | readable | readable | in 33 s, under the veil of the consent window; the site says it does not recognize the browser |
| 10 | francetvinfo.fr | news | partial | partial | partial | consent window readable; the page behind is black |
| 11 | bbc.com | news | partial | partial | partial | menu and cookie banner; a syntax error in a script added by the page, not located |
| 12 | theguardian.com | news | timeout | partial | partial | banner and title; the content is hidden by a blue block |
| 13 | nytimes.com | news | wall | wall | wall | 403 (DataDome) |
| 14 | mail.google.com | mail | blank | blank | blank |  |
| 15 | outlook.live.com | mail | error | blank | blank | a worker's script does not load (`importScripts`) |
| 16 | proton.me | mail | error | readable | readable | readable text on a plain background, without the illustrations |
| 17 | youtube.com | video | blank | partial | partial | page skeleton, without videos, in 18 s |
| 18 | twitch.tv | video | blank | blank | error | the application starts in 25 s then displays its error page |
| 19 | dailymotion.com | video | blank | blank | blank |  |
| 20 | vimeo.com | video | readable | readable | error | **regression**: the Cloudflare challenge exceeds the allotted run time, then the application displays its error; already the case on 14 November at the end of the day |
| 21 | amazon.fr | shopping | wall | wall | wall | anti-bot challenge |
| 22 | leboncoin.fr | shopping | wall | wall | wall | 403 (DataDome) |
| 23 | cdiscount.com | shopping | wall | wall | wall | anti-bot challenge |
| 24 | fnac.com | shopping | wall | wall | wall | 403 |
| 25 | ebay.fr | shopping | wall | wall | **readable** | in 45 s; the page is now served |
| 26 | credit-agricole.fr | banking | partial | partial | partial | readable content, covered by the notice of an unsupported configuration |
| 27 | boursobank.com | banking | readable | readable | readable |  |
| 28 | paypal.com | banking | blank | wall | wall | 403 |
| 29 | service-public.fr | government | readable | readable | readable | misplaced cookie banner |
| 30 | impots.gouv.fr | government | partial | partial | partial | black background, text hard to read |
| 31 | ameli.fr | government | readable | readable | readable | misplaced cookie banner |
| 32 | doctolib.fr | government | blank | blank | blank | the application does not display |
| 33 | developer.mozilla.org | documentation | readable | readable | readable | in 2 s; its components load, but the main style sheet does not apply |
| 34 | docs.rs | documentation | readable | readable | readable |  |
| 35 | doc.rust-lang.org | documentation | readable | readable | readable |  |
| 36 | stackoverflow.com | documentation | wall | wall | wall | Cloudflare challenge |
| 37 | github.com | documentation | timeout | readable | readable | in 20 s, without script error; styling still rough |
| 38 | crates.io | documentation | blank | blank | blank |  |
| 39 | x.com | social networks | readable | readable | blank | **regression**: the site serves a new application (a single module) that produces no content; cause not found |
| 40 | facebook.com | social networks | blank | blank | blank |  |
| 41 | instagram.com | social networks | timeout | readable | readable | sign-in page in 11 s; the cookie window overlaps the form |
| 42 | linkedin.com | social networks | readable | readable | readable | with its cookie banner |
| 43 | reddit.com | social networks | blank | blank | blank |  |
| 44 | mastodon.social | social networks | blank | error | **partial** | the application displays (menu, search); the message column stays empty; `indexedDB` missing |
| 45 | openstreetmap.org | tools | timeout | partial | partial | header; the map stays empty |
| 46 | deepl.com | tools | partial | partial | partial | text without styling |
| 47 | sncf-connect.com | tools | blank | blank | blank |  |
| 48 | meteofrance.com | tools | partial | partial | partial | consent window readable; the map is missing |
| 49 | allocine.fr | tools | readable | readable | readable | consent window |
| 50 | news.ycombinator.com | tools | readable | readable | readable |  |

At the start, three sites displayed the content of their `<noscript>` ("enable JavaScript"):
they are counted as "wall" (Amazon, Cdiscount, Stack Overflow) or "blank" (Mastodon).

## What blocks, by order of frequency

1. **Applications that do not start or display nothing** (Gmail, Outlook, Dailymotion,
   Doctolib, crates.io, X, Facebook, Reddit, SNCF Connect; YouTube stops at the skeleton).
   Most report no error. Those that do: Outlook (`importScripts` of a worker), YouTube (an
   exception in its dependency injection).
2. **Anti-bot walls** (NYTimes, Leboncoin, Fnac, PayPal: 403 response; Amazon, Cdiscount,
   Stack Overflow: JavaScript challenge; Vimeo: the challenge exceeds the allotted time).
   Rutilium announces itself under its own name and does not try to pass for another
   browser; these sites will open when their challenges run correctly.
3. **Application error pages**: Twitch and Vimeo (reading `length` on `undefined`).
4. **Gaps found in the logs**: `indexedDB` (Mastodon), `attachEvent` (Qwant), a syntax
   error in a script added by the page (BBC), MDN's main style sheet that does not apply.
5. **Layout**: misaligned headers, misplaced banners, missing backgrounds, blocks that hide
   the content (The Guardian, France Info, BBC).
