//! A frame whose document the page may not hold is shown by another
//! process: the two pages only exchange messages, which the embedder
//! carries. Here two pages of one test stand for the two processes.

use std::time::{Duration, Instant};

use rutilium_content::{Page, RemoteMessage, RemoteWindow};
use url::Url;

const NOTE: &str = "const note = (...words) => {
    document.getElementById('journal').textContent += words.map(String).join(' ') + ';';
  };
  const attempt = (action) => { try { return String(action()); } catch (error) { return error.name; } };";

fn journal(page: &Page) -> String {
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

fn settle(page: &mut Page, round: u64) {
    let _ = page.tick(Instant::now() + Duration::from_secs(round));
}

/// The page, with a frame of another site, and the document of that frame
/// as the page of another process.
fn pair(outer_script: &str, inner_script: &str) -> (Page, Page, u32) {
    let mut outer = Page::from_html(
        Url::parse("https://www.exemple.test/page.html").expect("url"),
        &format!(
            "<p id=journal></p><iframe src='https://autre.test/cadre.html'></iframe>
             <script>{NOTE}{outer_script}</script>"
        ),
    );
    // The page does not ask for the document: it is not its to hold.
    assert!(outer.pending_frames().is_empty());
    let frames = outer.remote_frames();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].1.as_str(), "https://autre.test/cadre.html");
    let mut inner = Page::from_html(
        frames[0].1.clone(),
        &format!("<p id=journal></p><script>{NOTE}{inner_script}</script>"),
    );
    inner.set_embedded();
    outer.run_scripts();
    inner.run_scripts();
    (outer, inner, frames[0].0)
}

/// Carries the messages both ways until none is left, as the browser does
/// between two processes.
fn carry(outer: &mut Page, inner: &mut Page, frame: u32) -> Vec<RemoteMessage> {
    let mut carried = Vec::new();
    for round in 1..6 {
        for message in outer.take_remote_messages() {
            assert_eq!(message.window, RemoteWindow::Frame(frame));
            inner.deliver_remote_message(
                RemoteWindow::Parent,
                &message.text,
                &message.target_origin,
                &message.origin,
            );
            carried.push(message);
        }
        for message in inner.take_remote_messages() {
            assert_eq!(message.window, RemoteWindow::Parent);
            outer.deliver_remote_message(
                RemoteWindow::Frame(frame),
                &message.text,
                &message.target_origin,
                &message.origin,
            );
            carried.push(message);
        }
        settle(outer, round);
        settle(inner, round);
    }
    carried
}

#[test]
fn a_page_and_its_remote_frame_exchange_messages() {
    let (mut outer, mut inner, frame) = pair(
        "const frame = document.querySelector('iframe');
         addEventListener('message', (event) => {
           note('got', event.origin, event.data.n, event.source === frame.contentWindow);
           event.source.postMessage({ reply: event.data.n + 1 }, event.origin);
         });
         frame.contentWindow.postMessage({ hello: [1, 2] }, 'https://autre.test');",
        "addEventListener('message', (event) => {
           note('got', event.origin, JSON.stringify(event.data), event.source === parent);
         });
         parent.postMessage({ n: 41 }, '*');",
    );
    let carried = carry(&mut outer, &mut inner, frame);
    assert_eq!(carried.len(), 3);
    assert_eq!(journal(&outer), "got https://autre.test 41 true;");
    assert_eq!(
        journal(&inner),
        "got https://www.exemple.test {\"hello\":[1,2]} true;\
         got https://www.exemple.test {\"reply\":42} true;"
    );
}

#[test]
fn neither_side_sees_more_than_an_opaque_window() {
    let (mut outer, mut inner, frame) = pair(
        "const frame = document.querySelector('iframe');
         note(frame.contentDocument === null, attempt(() => frame.contentWindow.document),
              attempt(() => frame.contentWindow.location.href), frame.contentWindow.length,
              frames[0] === frame.contentWindow);",
        "note(parent !== window, parent === top, window.frameElement == null,
              attempt(() => parent.document), attempt(() => top.location.href),
              attempt(() => parent.eval('1')), parent.length);",
    );
    carry(&mut outer, &mut inner, frame);
    assert_eq!(journal(&outer), "true SecurityError SecurityError 0 true;");
    assert_eq!(
        journal(&inner),
        "true true true SecurityError SecurityError SecurityError 0;"
    );
}

#[test]
fn a_message_for_another_origin_is_dropped() {
    let (mut outer, mut inner, frame) = pair(
        "addEventListener('message', (event) => note('got', event.data));
         document.querySelector('iframe').contentWindow.postMessage('secret', 'https://ailleurs.test');",
        "addEventListener('message', (event) => note('got', event.data));
         parent.postMessage('for someone else', 'https://ailleurs.test');
         parent.postMessage('for the page', 'https://www.exemple.test');",
    );
    carry(&mut outer, &mut inner, frame);
    assert_eq!(journal(&outer), "got for the page;");
    assert_eq!(journal(&inner), "");
}

#[test]
fn a_message_from_a_window_the_page_does_not_know_is_dropped() {
    let (mut outer, mut inner, frame) = pair(
        "addEventListener('message', (event) => note('got', event.data));",
        "addEventListener('message', (event) => note('got', event.data));",
    );
    // A frame number that names no remote frame, the page itself, and a
    // parent for a page that has none.
    for source in [
        RemoteWindow::Frame(frame + 1000),
        RemoteWindow::Frame(0),
        RemoteWindow::Parent,
    ] {
        outer.deliver_remote_message(source, "[\"x\",[]]", "*", "https://autre.test");
    }
    // A frame for a page that has no remote frame.
    inner.deliver_remote_message(
        RemoteWindow::Frame(frame),
        "[\"x\",[]]",
        "*",
        "https://x.test",
    );
    carry(&mut outer, &mut inner, frame);
    assert_eq!(journal(&outer), "");
    assert_eq!(journal(&inner), "");
    // A page that is not embedded keeps itself as parent.
    let mut alone = Page::from_html(
        Url::parse("https://www.exemple.test/seule.html").expect("url"),
        &format!(
            "<p id=journal></p><script>{NOTE}note(parent === window, top === window);</script>"
        ),
    );
    alone.run_scripts();
    assert_eq!(journal(&alone), "true true;");
    assert!(alone.take_remote_messages().is_empty());
}

#[test]
fn an_embedded_page_navigates_itself() {
    let (_outer, mut inner, _frame) =
        pair("", "setTimeout(() => { location = '/suite.html'; }, 10);");
    settle(&mut inner, 1);
    // The embedder then loads that document in the frame's process.
    let navigations = inner.take_navigations();
    assert!(
        matches!(
            navigations.as_slice(),
            [rutilium_content::Navigation::Load { url, .. }]
                if url.as_str() == "https://autre.test/suite.html"
        ),
        "{navigations:?}"
    );
}
