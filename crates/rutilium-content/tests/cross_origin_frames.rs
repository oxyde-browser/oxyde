//! Frames of another origin than their page: they are loaded when the
//! embedder's filter accepts them, and each window only sees an opaque
//! object in place of the other.

use std::time::{Duration, Instant};

use rutilium_content::{FetchResponse, Navigation, Page};
use url::Url;

const PAGE: &str = "https://www.exemple.test/page.html";

/// Stands for the browser's rule: the frames of the page's site.
fn same_site(frame: &Url, page: &Url) -> bool {
    let site = |url: &Url| {
        url.host_str()
            .map(|host| host.rsplit('.').take(2).collect::<Vec<_>>().join("."))
    };
    site(frame) == site(page)
}

/// Loads `html` as the page, serves `frames` (address, document) to the
/// frames that ask for them, lets tasks run, and returns the page.
fn load(html: &str, frames: &[(&str, &str)]) -> Page {
    rutilium_content::set_frame_filter(same_site);
    let mut page = Page::from_html(Url::parse(PAGE).expect("url"), html);
    let serve = |page: &mut Page| {
        for url in page.pending_frames() {
            let document = frames
                .iter()
                .find(|(address, _)| *address == url.as_str())
                .map(|(_, document)| *document);
            page.set_frame(&url, document);
        }
    };
    serve(&mut page);
    page.run_scripts();
    for _ in 0..3 {
        serve(&mut page);
        page.load_ready_frames();
    }
    for round in 1..8 {
        // The network answers every request with a body that names its
        // address, and no `Access-Control-Allow-Origin`.
        for request in page.take_fetches() {
            let response = FetchResponse {
                url: request.url.clone(),
                status: 200,
                headers: Vec::new(),
                body: format!("body of {}", request.url.path()).into_bytes(),
                kind: rutilium_content::ResponseKind::Basic,
            };
            page.complete_fetch(request.id, Ok(response));
        }
        let _ = page.tick(Instant::now() + Duration::from_secs(round));
    }
    page
}

fn journal(page: &Page) -> String {
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

const NOTE: &str = "const note = (...words) => {
    document.getElementById('journal').textContent += words.map(String).join(' ') + ';';
  };
  const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };";

#[test]
fn a_frame_of_the_same_site_is_loaded_and_one_of_another_site_is_not() {
    let page = load(
        &format!(
            "<body><p id='journal'></p>
             <script>{NOTE} addEventListener('message', (e) => note(e.data, e.origin));</script>
             <iframe id='a' src='https://consent.exemple.test/a.html'></iframe>
             <iframe id='b' src='https://ailleurs.test/b.html'></iframe>"
        ),
        &[
            (
                "https://consent.exemple.test/a.html",
                "<script>parent.postMessage('a', '*')</script>",
            ),
            (
                "https://ailleurs.test/b.html",
                "<script>parent.postMessage('b', '*')</script>",
            ),
        ],
    );
    assert_eq!(journal(&page), "a https://consent.exemple.test;");
}

#[test]
fn windows_of_two_origins_only_exchange_messages() {
    let page = load(
        &format!(
            "<body><p id='journal'></p>
             <iframe id='cadre' src='https://consent.exemple.test/a.html'></iframe>
             <script>{NOTE}
               const cadre = document.getElementById('cadre');
               const secret = 'page secret';
               addEventListener('message', (e) => {{
                 note('page got', JSON.stringify(e.data), e.origin, e.source === cadre.contentWindow,
                   attempt(() => e.source.document), attempt(() => e.source.constructor));
                 if (e.data.ask) e.source.postMessage({{ answer: [1, undefined, new Date(5), new Map([[1, 'un']])] }},
                   'https://consent.exemple.test');
               }});
             </script>"
        ),
        &[(
            "https://consent.exemple.test/a.html",
            "<body><script>
               const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };
               const seen = [
                 attempt(() => parent.document), attempt(() => parent.secret), attempt(() => parent.location.href),
                 attempt(() => top === parent), attempt(() => parent.length), attempt(() => frameElement),
                 attempt(() => parent[0] === window), attempt(() => parent.frames === parent),
                 attempt(() => Object.keys(parent).length), attempt(() => { parent.secret = 1; }),
                 attempt(() => Object.getPrototypeOf(parent)), attempt(() => parent.postMessage.constructor === Function),
                 attempt(() => parent.postMessage(() => 1, '*')), attempt(() => parent.postMessage('x', 'not an origin')),
               ];
               addEventListener('message', (e) => {
                 const [one, hole, date, map] = e.data.answer;
                 parent.postMessage({ back: [one, hole === undefined, date.getTime(), map.get(1),
                   e.data instanceof Object, e.origin, e.source === parent] }, '*');
               });
               parent.postMessage({ ask: true, seen }, 'https://www.exemple.test');
               // Aimed at another origin than the page's: dropped.
               parent.postMessage('lost', 'https://autre.exemple.test');
             </script>",
        )],
    );
    let journal = journal(&page);
    let seen = "[\"SecurityError\",\"SecurityError\",\"SecurityError\",\"true\",\"1\",\"null\",\
                \"true\",\"true\",\"0\",\"SecurityError\",\"null\",\"true\",\"DataCloneError\",\"SyntaxError\"]";
    assert_eq!(
        journal,
        format!(
            "page got {{\"ask\":true,\"seen\":{seen}}} https://consent.exemple.test true SecurityError SecurityError;\
             page got {{\"back\":[1,true,5,\"un\",true,\"https://www.exemple.test\",true]}} \
             https://consent.exemple.test true SecurityError SecurityError;"
        )
    );
}

#[test]
fn the_page_cannot_reach_into_a_frame_of_another_origin() {
    let page = load(
        &format!(
            "<body><p id='journal'></p>
             <iframe id='cadre' src='https://consent.exemple.test/a.html'></iframe>
             <iframe id='meme' src='/b.html'></iframe>
             <script>{NOTE}
               const cadre = document.getElementById('cadre');
               const early = cadre.contentWindow;
               early.marque = 1;
               addEventListener('load', () => {{
                 const w = cadre.contentWindow;
                 note(cadre.contentDocument, attempt(() => w.document), attempt(() => w.secret),
                   attempt(() => w.eval), w === window[0], w === early, attempt(() => early.secret),
                   w.closed, w.length, w.parent === window, w.top === window, w.window === w,
                   attempt(() => w.location.href), 'then' in w, typeof w.postMessage);
                 // The frame of the page's own origin is still an ordinary window.
                 const meme = document.getElementById('meme');
                 note(meme.contentDocument.body.textContent, meme.contentWindow.secret,
                   meme.contentWindow.parent === window, meme.contentWindow.frameElement === meme);
               }});
             </script>"
        ),
        &[
            (
                "https://consent.exemple.test/a.html",
                "<script>var secret = 'frame secret';</script>",
            ),
            (
                "https://www.exemple.test/b.html",
                "<body>meme<script>var secret = 'same origin';</script>",
            ),
        ],
    );
    assert_eq!(
        journal(&page),
        "null SecurityError SecurityError SecurityError true false undefined \
         false 0 true true true SecurityError false function;\
         memevar secret = 'same origin'; same origin true true;"
    );
}

#[test]
fn a_frame_of_another_origin_can_navigate_its_page() {
    let mut page = load(
        "<body><p id='journal'></p><iframe src='https://consent.exemple.test/a.html'></iframe>",
        &[(
            "https://consent.exemple.test/a.html",
            "<script>top.location.href = '/suite.html';</script>",
        )],
    );
    let navigations = page.take_navigations();
    assert!(
        matches!(navigations.as_slice(), [Navigation::Load { url, .. }]
            if url.as_str() == "https://consent.exemple.test/suite.html"),
        "{navigations:?}"
    );
}

#[test]
fn an_error_thrown_in_a_frame_of_another_origin_stays_there() {
    let page = load(
        &format!(
            "<body><p id='journal'></p>
             <script>{NOTE}
               addEventListener('error', (e) => note('page saw', e.message));
               addEventListener('message', (e) => note(e.data));
             </script>
             <iframe src='https://consent.exemple.test/a.html'></iframe>"
        ),
        &[(
            "https://consent.exemple.test/a.html",
            "<script>
               addEventListener('error', (e) => parent.postMessage('frame saw ' + e.error.message, '*'));
               setTimeout(() => { throw new Error('frame error'); }, 0);
               throw new Error('first error');
             </script>",
        )],
    );
    assert_eq!(
        journal(&page),
        "frame saw first error;frame saw frame error;"
    );
}

#[test]
fn a_fetch_is_checked_against_the_origin_of_the_window_that_asks() {
    let page = load(
        &format!(
            "<body><p id='journal'></p>
             <script>{NOTE}
               addEventListener('message', (e) => note(e.data));
               fetch('/private').then((r) => r.text()).then((t) => note('page', t), (e) => note('page', e.name));
             </script>
             <iframe src='https://consent.exemple.test/a.html'></iframe>"
        ),
        &[(
            "https://consent.exemple.test/a.html",
            "<script>
               const tell = (what) => (value) => parent.postMessage(what + ' ' + (value.name || value), '*');
               fetch('https://www.exemple.test/private').then((r) => r.text()).then(tell('theirs'), tell('theirs'));
               fetch('/own').then((r) => r.text()).then(tell('own'), tell('own'));
               const xhr = new XMLHttpRequest();
               xhr.open('GET', 'https://www.exemple.test/private');
               xhr.onload = () => parent.postMessage('xhr read ' + xhr.responseText, '*');
               xhr.onerror = () => parent.postMessage('xhr refused', '*');
               xhr.send();
             </script>",
        )],
    );
    let journal = journal(&page);
    let mut lines: Vec<&str> = journal.split(';').filter(|l| !l.is_empty()).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "own body of /own",
            "page body of /private",
            "theirs TypeError",
            "xhr refused"
        ]
    );
}

#[test]
fn cookies_and_storage_are_not_shared_between_origins() {
    let mut page = load(
        &format!(
            "<body><p id='journal'></p>
             <script>{NOTE}
               document.cookie = 'pc=PAGE';
               localStorage.setItem('k', 'page local');
               sessionStorage.setItem('k', 'page session');
               addEventListener('message', (e) => {{
                 note(e.data);
                 note('page', document.cookie, localStorage.getItem('k'), localStorage.getItem('f'),
                   sessionStorage.getItem('k'), sessionStorage.getItem('f'), localStorage.length);
               }});
             </script>
             <iframe src='https://consent.exemple.test/a.html'></iframe>"
        ),
        &[(
            "https://consent.exemple.test/a.html",
            "<script>
               const before = [document.cookie, localStorage.getItem('k'), sessionStorage.getItem('k'),
                 localStorage.length];
               document.cookie = 'fc=FRAME';
               localStorage.setItem('f', 'frame local');
               sessionStorage.setItem('f', 'frame session');
               parent.postMessage('frame ' + JSON.stringify(before) + ' ' + JSON.stringify(document.cookie)
                 + ' ' + localStorage.getItem('f'), '*');
             </script>",
        )],
    );
    assert_eq!(
        journal(&page),
        "frame [\"\",null,null,0] \"\" frame local;page pc=PAGE page local null page session null 1;"
    );
    // The embedder is only told of the page's own cookie.
    assert_eq!(page.take_cookie_writes(), ["pc=PAGE"]);
}

#[test]
fn a_frame_cannot_navigate_the_frame_of_another() {
    let mut page = load(
        "<body><p id='journal'></p>
           <iframe id='a' src='https://consent.exemple.test/a.html'></iframe>
           <iframe id='b' src='https://player.exemple.test/b.html'></iframe>",
        &[
            (
                "https://consent.exemple.test/a.html",
                "<script>var mark = 'a';</script>",
            ),
            (
                "https://player.exemple.test/b.html",
                "<script>parent[0].location.href = 'https://player.exemple.test/evil.html';</script>",
            ),
        ],
    );
    assert!(
        page.pending_frames().is_empty(),
        "{:?}",
        page.pending_frames()
    );
    assert!(page.take_navigations().is_empty());
}

#[test]
fn the_focused_element_of_the_page_is_not_shown_to_a_frame() {
    let page = load(
        &format!(
            "<body><p id='journal'></p><input id='champ'>
             <script>{NOTE}
               document.getElementById('champ').focus();
               addEventListener('message', (e) => note(e.data, document.activeElement.id));
             </script>
             <iframe src='https://consent.exemple.test/a.html'></iframe>"
        ),
        &[(
            "https://consent.exemple.test/a.html",
            "<body><script>
               const active = document.activeElement;
               parent.postMessage([active && active.localName, active && active.ownerDocument === document,
                 String(document.currentScript && document.currentScript.ownerDocument === document)].join(' '), '*');
             </script>",
        )],
    );
    // `currentScript` is not set for the scripts of a frame yet.
    assert_eq!(journal(&page), "body true null champ;");
}

#[test]
fn a_document_left_behind_by_a_frame_that_became_remote_is_cut_off() {
    // The frame holds a document of the page's site, which keeps posting
    // to its parent; then the page points the frame at another site, whose
    // document another process would show.
    let mut page = load(
        &format!(
            "<p id=journal></p><iframe src='https://consent.exemple.test/c.html'></iframe>
             <script>{NOTE}
               const frame = document.querySelector('iframe');
               addEventListener('message', (event) => {{
                 note(event.data, event.source === frame.contentWindow);
                 event.source.postMessage('answer to ' + event.data, '*');
               }});
               setTimeout(() => {{ frame.src = 'https://autre.test/x.html'; note('switched'); }}, 2500);
             </script>"
        ),
        &[(
            "https://consent.exemple.test/c.html",
            "<script>setInterval(() => parent.postMessage('old', '*'), 1000);</script>",
        )],
    );
    // The old document spoke before the switch, and not after: nothing it
    // says may pass for the remote frame, nor draw an answer meant for it.
    let journal = journal(&page);
    assert!(journal.starts_with("old true;"), "{journal}");
    assert!(journal.ends_with("switched;"), "{journal}");
    assert_eq!(page.remote_frames().len(), 1);
    assert!(page.take_remote_messages().is_empty());
}

#[test]
fn a_frame_of_another_origin_brings_no_font_to_the_page() {
    // The page and its frames share one set of font families: a frame of
    // another origin that declared one could change what the page's own
    // text shows.
    let page = load(
        "<p style='font-family: Shared'>text of the page</p>
         <iframe src='https://cadre.exemple.test/inner.html'></iframe>",
        &[(
            "https://cadre.exemple.test/inner.html",
            "<style>@font-face { font-family: Shared; src: url(glyphs.woff2) }</style>
             <p style='font-family: Shared'>text of the frame</p>",
        )],
    );
    assert!(
        page.pending_fonts().is_empty(),
        "{:?}",
        page.pending_fonts()
    );
}

const SILENT: &str = "https://login.exemple.test/silent";
const RELAY: &str = "<body><script>parent.postMessage('there ' + location.pathname, '*');</script>";
const LISTENS: &str = "<body><p id=journal></p><script>onmessage = (e) => {
    document.getElementById('journal').textContent += e.data + ';'; };</script>
    <iframe src='https://login.exemple.test/silent'></iframe>";

#[test]
fn the_scripts_of_a_frame_navigate_the_frame_and_not_the_page() {
    for step in [
        "location.href = '/next'",
        "location = '/next'",
        "location.replace('/next')",
        "document.forms[0].submit()",
        "history.replaceState(null, '', '/next'); location.reload()",
    ] {
        let frame =
            format!("<body><form action='/next' target=_self></form><script>{step}</script>");
        let mut page = load(
            LISTENS,
            &[
                (SILENT, &frame),
                ("https://login.exemple.test/next", RELAY),
                ("https://login.exemple.test/next?", RELAY),
            ],
        );
        assert_eq!(page.take_navigations(), Vec::new(), "{step}");
        assert_eq!(page.url().as_str(), PAGE, "{step}");
        assert_eq!(journal(&page), "there /next;", "{step}");
    }
}

#[test]
fn a_form_posted_by_a_frame_leaves_the_page_in_place() {
    let form = |target: &str| {
        format!(
            "<body onload='document.forms[0].submit()'>\
             <form action='/token' method=post target={target}><input name=a value=1></form>"
        )
    };
    let mut page = load(LISTENS, &[(SILENT, &form("_self"))]);
    assert_eq!(page.take_navigations(), Vec::new());
    let mut page = load(LISTENS, &[(SILENT, &form("_top"))]);
    let asked = page.take_navigations();
    assert!(
        matches!(&asked[..], [Navigation::Load { url, post: Some(_), .. }]
            if url.as_str() == "https://login.exemple.test/token"),
        "{asked:?}"
    );
}

#[test]
fn a_frame_does_not_leave_for_a_document_the_page_may_not_hold() {
    for address in ["https://ailleurs.example/x", "file:///etc/passwd", PAGE] {
        let frame = format!("<body><script>location.href = '{address}'</script>");
        let mut page = load(LISTENS, &[(SILENT, &frame)]);
        assert_eq!(page.take_navigations(), Vec::new());
        assert_eq!(page.pending_frames(), Vec::new(), "{address}");
    }
}

#[test]
fn stop_cancels_the_navigation_of_a_frame() {
    let frame = "<body><script>location.search = '?1'; stop();</script>";
    let mut page = load(
        LISTENS,
        &[
            (SILENT, frame),
            ("https://login.exemple.test/silent?1", RELAY),
        ],
    );
    assert_eq!(page.pending_frames(), Vec::new());
    assert_eq!(journal(&page), "");
}
