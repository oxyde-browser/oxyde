//! Frames with a `sandbox` attribute: without `allow-scripts` nothing of
//! theirs runs, without `allow-same-origin` they are of no origin but
//! their own, even at the address of the page's site.

use std::time::{Duration, Instant};

use rutilium_content::{FetchResponse, Navigation, Page, RemoteWindow, Sandbox};
use url::Url;

const PAGE: &str = "https://www.exemple.test/page.html";

fn same_site(frame: &Url, page: &Url) -> bool {
    frame.domain().is_some_and(|d| d.ends_with("exemple.test"))
        && page.domain().is_some_and(|d| d.ends_with("exemple.test"))
}

/// Loads `html` as the page and lets it run; the frames, the scripts and
/// the requests get what `files` holds (address, body, allowed origin), or
/// a failure. Returns the page and the requests that it made.
fn load_page(mut page: Page, files: &[(&str, &str)], allowed: &str) -> (Page, Vec<String>) {
    rutilium_content::set_frame_filter(same_site);
    let find = |url: &Url| {
        files
            .iter()
            .find(|(path, _)| *path == url.path())
            .map(|(_, body)| (*body).to_owned())
    };
    let mut asked = Vec::new();
    let mut serve = |page: &mut Page| {
        for url in page.pending_frames() {
            page.set_frame(&url, find(&url).as_deref());
        }
        for url in page.pending_scripts() {
            asked.push(format!("script {}", url.path()));
            page.set_script(&url, find(&url));
        }
    };
    serve(&mut page);
    page.run_scripts();
    for round in 1..12 {
        serve(&mut page);
        page.load_ready_frames();
        for request in page.take_fetches() {
            let response = FetchResponse {
                url: request.url.clone(),
                status: 200,
                headers: vec![("access-control-allow-origin".to_owned(), allowed.to_owned())],
                body: find(&request.url).unwrap_or_default().into_bytes(),
                kind: rutilium_content::ResponseKind::Basic,
            };
            page.complete_fetch(request.id, Ok(response));
        }
        let _ = page.tick(Instant::now() + Duration::from_secs(round));
    }
    (page, asked)
}

fn load(html: &str, files: &[(&str, &str)]) -> Page {
    let page = Page::from_html(Url::parse(PAGE).expect("url"), html);
    load_page(page, files, "https://elsewhere.test").0
}

fn journal(page: &Page) -> String {
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

/// The start of a page that notes what it is told.
const HEAD: &str = "<body><p id='journal'></p><script>
  var secret = 'page secret';
  var note = (...words) => {
    document.getElementById('journal').textContent += words.map(String).join(' ') + ';';
  };
  const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };
  addEventListener('message', (e) => note(e.origin, e.data));
</script>";

/// What a frame's scripts use to speak: to the page if they can reach it,
/// by a message otherwise.
const SAY: &str = "<script>
  const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };
  const say = (...words) => parent.postMessage(words.map(String).join(' '), '*');
</script>";

#[test]
fn nothing_runs_without_allow_scripts() {
    let hostile = "<body onload=\"parent.note('BAD body')\">
        <script>parent.note('BAD inline')</script>
        <script src='/x.js'></script>
        <img id='i' src='x' onerror=\"parent.note('BAD error')\" onclick=\"parent.note('BAD click')\">
        <iframe srcdoc=\"<script>top.note('BAD nested')</script>\"></iframe>
        <iframe sandbox='allow-scripts allow-same-origin'
          srcdoc=\"<script>top.note('BAD nested allowed')</script>\"></iframe>";
    let srcdoc = hostile.replace('&', "&amp;").replace('"', "&quot;");
    for tokens in ["", "allow-same-origin", "allow-forms allow-popups"] {
        let html = format!(
            "{HEAD}<iframe id='a' sandbox='{tokens}' src='/a.html'></iframe>
             <iframe id='b' sandbox='{tokens}' srcdoc=\"{srcdoc}\"></iframe>
             <script>
               // One that a script makes.
               const late = document.createElement('iframe');
               late.sandbox = '{tokens}';
               late.src = '/a.html';
               document.body.append(late);
               addEventListener('load', () => {{
                 note('loaded', document.querySelectorAll('iframe').length);
                 for (const frame of document.querySelectorAll('iframe')) {{
                   const inner = frame.contentDocument;
                   if (inner === null) {{ note('closed'); continue; }}
                   // The page may reach in; what it puts there stays inert,
                   // but its own listeners are its own code.
                   const image = inner.getElementById('i');
                   if (image === null) continue;
                   image.addEventListener('click', () => note('listener of the page'));
                   image.click();
                   image.dispatchEvent(new Event('error'));
                   const script = inner.createElement('script');
                   script.textContent = \"parent.note('BAD inserted')\";
                   inner.body.append(script);
                   const far = inner.createElement('script');
                   far.src = '/x.js';
                   inner.body.append(far);
                 }}
               }});
             </script>"
        );
        let page = Page::from_html(Url::parse(PAGE).expect("url"), &html);
        let files = [
            ("/a.html", hostile),
            ("/x.js", "parent.note('BAD external')"),
        ];
        let (page, asked) = load_page(page, &files, "*");
        let seen = journal(&page);
        assert!(!seen.contains("BAD"), "{tokens}: {seen}");
        assert!(seen.starts_with("loaded 3;"), "{tokens}: {seen}");
        let open = tokens == "allow-same-origin";
        assert_eq!(seen.contains("closed"), !open, "{tokens}: {seen}");
        assert_eq!(seen.contains("listener of the page"), open, "{seen}");
        assert!(asked.is_empty(), "{asked:?}");
    }
}

#[test]
fn a_frame_without_allow_same_origin_is_of_another_origin_than_its_page() {
    let page = load(
        &format!(
            "{HEAD}<script>document.cookie = 'pc=PAGE'; localStorage.setItem('k', 'page');</script>
             <iframe id='a' sandbox='allow-scripts' src='/a.html'></iframe>
             <script>addEventListener('load', () => {{
               const a = document.getElementById('a');
               note(a.contentDocument, attempt(() => a.contentWindow.document),
                 attempt(() => a.contentWindow.mine), typeof a.contentWindow.postMessage);
               a.contentWindow.postMessage('for the site', location.origin);
               a.contentWindow.postMessage('for all', '*');
             }});</script>"
        ),
        &[(
            "/a.html",
            &format!(
                "{SAY}<script>
                   var mine = 1;
                   document.cookie = 'fc=FRAME';
                   say(origin, location.origin, attempt(() => top.document), attempt(() => top.location.href),
                     attempt(() => parent.secret), frameElement, JSON.stringify(document.cookie),
                     localStorage.getItem('k'));
                   addEventListener('message', (e) => say('got', e.data, 'from', e.origin));
                   postMessage('myself', '*');
                   try {{ new Worker('/w.js'); }} catch (error) {{ say('worker', error.name); }}
                   fetch('/secret.txt').then((r) => r.text()).then((t) => say('BAD', t), () => say('no answer'));
                   parent.postMessage('lost', '/');
                 </script>"
            ),
        )],
    );
    let seen = journal(&page);
    for expected in [
        "null null https://www.exemple.test SecurityError SecurityError SecurityError null \"\" null;",
        "null SecurityError SecurityError function;",
        "null worker SecurityError;",
        "null no answer;",
        "null got myself from null;",
        "null got for all from https://www.exemple.test;",
    ] {
        assert!(seen.contains(expected), "{expected}\nin {seen}");
    }
    for absent in ["BAD", "for the site", "lost"] {
        assert!(!seen.contains(absent), "{absent}\nin {seen}");
    }
}

#[test]
fn a_frame_that_allows_both_is_an_ordinary_one() {
    let page = load(
        &format!("{HEAD}<iframe sandbox='ALLOW-SCRIPTS allow-same-origin' src='/a.html'></iframe>"),
        &[(
            "/a.html",
            "<body onload=\"parent.note('load', parent.secret, origin)\">",
        )],
    );
    assert_eq!(journal(&page), "load page secret https://www.exemple.test;");
}

#[test]
fn what_a_sandboxed_frame_holds_is_sandboxed_too() {
    let page = load(
        &format!("{HEAD}<iframe sandbox='allow-scripts' src='/a.html'></iframe>"),
        &[
            (
                "/a.html",
                &format!(
                    "{SAY}<iframe src='/b.html'></iframe>
                     <iframe srcdoc=\"<script>top.postMessage('doc ' + origin, '*')</script>\"></iframe>
                     <iframe id='e'></iframe>
                     <script>addEventListener('load', () => say('blank', document.getElementById('e').contentDocument,
                       document.getElementById('e').contentWindow === undefined));</script>"
                ),
            ),
            (
                "/b.html",
                "<script>
                   const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };
                   top.postMessage(['b', origin, attempt(() => parent.document), attempt(() => top.document)].join(' '), '*');
                 </script>",
            ),
        ],
    );
    let seen = journal(&page);
    for expected in [
        "null b null SecurityError SecurityError;",
        "null doc null;",
        "null blank null false;",
    ] {
        assert!(seen.contains(expected), "{expected}\nin {seen}");
    }
}

/// A script that a frame inserts, or a module it imports, runs in the
/// window of the frame, and not in that of the page.
#[test]
fn what_a_frame_loads_runs_in_its_own_window() {
    for (attribute, origin) in [
        ("sandbox='allow-scripts'", "null"),
        ("", "https://consent.exemple.test"),
    ] {
        let page = Page::from_html(
            Url::parse(PAGE).expect("url"),
            &format!(
                "{HEAD}<script type='module' src='/m.js'></script>
                 <script>import('/m.js').then((m) => {{ m.state.owner = 'page'; }});</script>
                 <iframe {attribute} src='https://consent.exemple.test/a.html'></iframe>"
            ),
        );
        let (page, _) = load_page(
            page,
            &[
                (
                    "/a.html",
                    &format!(
                        "{SAY}<script>
                           const inserted = document.createElement('script');
                           inserted.src = 'https://www.exemple.test/x.js';
                           document.body.append(inserted);
                           const module = document.createElement('script');
                           module.type = 'module';
                           module.src = 'https://www.exemple.test/n.js';
                           document.body.append(module);
                           setTimeout(() => import('https://www.exemple.test/m.js').then((m) => say('module', m.state.owner,
                             attempt(() => m.reach.constructor('return this')().secret)),
                             (e) => say('refused', e)), 3000);
                         </script>"
                    ),
                ),
                ("/x.js", "parent.postMessage('inserted ' + (self === top) + ' ' + typeof secret, '*');"),
                ("/n.js", "parent.postMessage('element ' + (self === top) + ' ' + typeof secret, '*');"),
                ("/m.js", "export const state = { owner: 'nobody' }; export function reach() {}"),
            ],
            "*",
        );
        let seen = journal(&page);
        for expected in [
            "inserted false undefined;",
            "element false undefined;",
            "module nobody undefined;",
        ] {
            let expected = format!("{origin} {expected}");
            assert!(seen.contains(&expected), "{expected}\nin {seen}");
        }
    }
}

#[test]
fn a_sandboxed_frame_does_not_navigate_its_page_nor_sends_forms() {
    let hostile = format!(
        "{SAY}<form id='f' action='/form' target='_top'><input name='a'></form>
         <form id='p' action='/post' method='post' target='_top'></form>
         <form id='s' action='/self'></form>
         <script>
           top.location = '/away.html';
           parent.location.replace('/away.html');
           document.getElementById('f').submit();
           document.getElementById('p').submit();
           document.getElementById('s').submit();
           history.back();
           say('done');
         </script>"
    );
    let run = |tokens: &str| {
        let mut page = load(
            &format!("{HEAD}<iframe sandbox='{tokens}' src='/a.html'></iframe>"),
            &[
                ("/a.html", &hostile),
                ("/self", "<script>parent.postMessage('sent', '*')</script>"),
            ],
        );
        let paths: Vec<String> = page
            .take_navigations()
            .iter()
            .map(|navigation| match navigation {
                Navigation::Load { url, .. } => url.path().to_owned(),
                other => format!("{other:?}"),
            })
            .collect();
        (journal(&page), paths)
    };
    assert_eq!(run("allow-scripts"), ("null done;".to_owned(), vec![]));
    assert_eq!(
        run("allow-scripts allow-forms"),
        ("null done;null sent;".to_owned(), vec![])
    );
    let (_, paths) = run("allow-scripts allow-top-navigation");
    assert_eq!(paths, ["/away.html", "/away.html", "Traverse(-1)"]);
}

/// The attribute counts when a document is loaded: taking it away later
/// frees the next document, not the one that is there.
#[test]
fn the_restrictions_stay_with_the_document() {
    let page = load(
        &format!(
            "{HEAD}<iframe id='a' sandbox='allow-scripts' src='/a.html'></iframe>
             <script>addEventListener('load', () => {{
               const a = document.getElementById('a');
               a.removeAttribute('sandbox');
               note('still', a.contentDocument);
               setTimeout(() => {{ a.src = '/b.html'; }}, 2000);
             }});</script>"
        ),
        &[
            (
                "/a.html",
                &format!(
                    "{SAY}<script>
                       const kept = parent;
                       setInterval(() => kept.postMessage('left ' + origin + ' ' + attempt(() => top.secret), '*'), 1000);
                     </script>"
                ),
            ),
            ("/b.html", "<script>parent.note('free', parent.secret, origin)</script>"),
        ],
    );
    let seen = journal(&page);
    assert!(seen.starts_with("still null;"), "{seen}");
    assert!(seen.contains("null left null SecurityError;"), "{seen}");
    assert!(
        seen.contains("free page secret https://www.exemple.test;"),
        "{seen}"
    );
    assert!(!seen.contains("left https"), "{seen}");
    assert!(!seen.contains("left null page"), "{seen}");
}

/// The attribute changes while the document is on its way: neither taking
/// it off nor adding it lets the document run.
#[test]
fn an_attribute_changed_during_the_load_frees_nothing() {
    let page = load(
        &format!(
            "{HEAD}<iframe id='fixed' sandbox src='/a.html'></iframe>
             <iframe id='added' src='/a.html'></iframe>
             <script>
               document.getElementById('fixed').removeAttribute('sandbox');
               document.getElementById('added').sandbox = '';
               const late = document.createElement('iframe');
               late.sandbox = '';
               late.src = '/a.html';
               document.body.append(late);
               Promise.resolve().then(() => setTimeout(() => note('end'), 3000));
             </script>
             <script>addEventListener('DOMContentLoaded', () => late.removeAttribute('sandbox'));</script>"
        ),
        &[("/a.html", "<body onload='parent.note(1)'><script>parent.note(2)</script>")],
    );
    assert_eq!(journal(&page), "end;");
}

/// Workers, event streams and requests go out in the name of nobody.
#[test]
fn a_sandboxed_frame_asks_in_the_name_of_no_site() {
    let mut page = Page::from_html(
        Url::parse(PAGE).expect("url"),
        &format!("{HEAD}<iframe sandbox='allow-scripts' src='/a.html'></iframe>"),
    );
    for url in page.pending_frames() {
        page.set_frame(
            &url,
            Some(
                "<script>
                   new EventSource('/stream');
                   new WebSocket('wss://www.exemple.test/socket');
                   fetch('/data', { method: 'POST', body: 'x' });
                   new Worker(URL.createObjectURL(new Blob([\"fetch('https://www.exemple.test/worker')\"])));
                 </script>",
            ),
        );
    }
    page.run_scripts();
    let mut requests = Vec::new();
    let mut sockets = Vec::new();
    for round in 1..6 {
        let _ = page.tick(Instant::now() + Duration::from_secs(round));
        requests.extend(page.take_fetches());
        sockets.extend(page.take_socket_commands());
    }
    let paths: Vec<&str> = requests.iter().map(|r| r.url.path()).collect();
    assert_eq!(paths, ["/data", "/worker"]);
    for request in &requests {
        assert_eq!(request.initiator.as_str(), "about:blank");
        assert_eq!(request.initiator.origin().ascii_serialization(), "null");
    }
    assert_eq!(sockets.len(), 2, "{sockets:?}");
    for command in &sockets {
        assert!(
            matches!(command, rutilium_content::SocketCommand::Open { document, .. }
                if document.as_str() == "about:blank"),
            "{command:?}"
        );
    }
}

/// The document of a sandboxed frame that another process shows.
#[test]
fn a_remote_frame_is_sandboxed_by_its_page() {
    rutilium_content::set_frame_filter(same_site);
    let outer = Page::from_html(
        Url::parse(PAGE).expect("url"),
        "<iframe sandbox='allow-scripts' src='https://autre.test/a.html'></iframe>
         <iframe src='https://autre.test/a.html'></iframe>",
    );
    let bits: Vec<Sandbox> = outer.remote_frames().iter().map(|f| f.2).collect();
    assert_eq!(
        bits,
        [
            Sandbox::of_attribute(Some("allow-scripts")),
            Sandbox::default()
        ]
    );

    let address = Url::parse("https://autre.test/a.html").expect("url");
    let document = format!(
        "{HEAD}<script>parent.postMessage('hello', '*');
           document.cookie = 'a=b'; note(origin, JSON.stringify(document.cookie));</script>
         <script src='/x.js'></script>
         <iframe src='https://tiers.test/b.html'></iframe>"
    );
    let inner = |sandbox: Sandbox| {
        let mut page = Page::from_html(address.clone(), &document);
        page.set_embedded();
        page.set_sandbox(sandbox);
        page.set_cookies("jar=full");
        load_page(page, &[("/x.js", "note('external')")], "")
    };
    let (mut page, _) = inner(bits[0]);
    assert_eq!(journal(&page), "null \"\";external;");
    let messages = page.take_remote_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].origin, "null");
    assert!(page.take_cookie_writes().is_empty());
    // What is meant for its address is not for it.
    page.deliver_remote_message(
        RemoteWindow::Parent,
        "",
        "https://autre.test",
        "https://x.test",
    );
    page.deliver_remote_message(RemoteWindow::Parent, "", "null", "null");
    let _ = page.tick(Instant::now() + Duration::from_secs(20));
    assert_eq!(journal(&page), "null \"\";external;");
    // The frames it holds inherit its restrictions.
    assert_eq!(page.remote_frames()[0].2, bits[0]);

    let (mut page, asked) = inner(Sandbox::of_attribute(Some("")));
    assert_eq!(journal(&page), "");
    assert!(page.take_remote_messages().is_empty());
    assert!(asked.is_empty(), "{asked:?}");
}
