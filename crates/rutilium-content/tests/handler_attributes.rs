//! Event handler attributes are accessors: present, `null` when unset.

use rutilium_content::Page;
use url::Url;

fn out(html: &str) -> String {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn handlers_are_present_and_null_until_set() {
    assert_eq!(
        out(
            "<body><p id=p onclick=\"seen.push('attr')\">x</p><b id=b></b><script>
             var seen = [];
             const p = document.getElementById('p'), b = document.getElementById('b');
             seen.push('onclick' in b, 'oninput' in document, 'onhashchange' in window,
               'onload' in window, 'onreadystatechange' in document, 'ontouchstart' in window,
               'ontouchstart' in b, b.onclick, document.onkeydown, window.onpopstate,
               'onfocusin' in window, 'onscrollend' in window, 'onpointerdown' in b);
             b.onclick = function (event) { seen.push('prop:' + event.type + ':' + (this === b)); };
             seen.push(typeof b.onclick);
             b.click();
             b.onclick = 5; seen.push(b.onclick);
             b.click();
             p.click();
             document.onkeydown = () => seen.push('key');
             document.dispatchEvent(new KeyboardEvent('keydown'));
             window.onhashchange = () => seen.push('hash');
             window.dispatchEvent(new Event('hashchange'));
             onpopstate = () => seen.push('pop');
             window.dispatchEvent(new Event('popstate'));
             seen.push(Object.keys(b).length, Object.getOwnPropertyNames(b).length);
             document.body.setAttribute('data-out', seen.map(String).join(' '));
           </script>"
        ),
        "true true true true true false false null null null false true true function \
         prop:click:true null attr key hash pop 0 0"
    );
}

#[test]
fn global_declarations_named_like_handlers_still_work() {
    assert_eq!(
        out("<body><script>
             var seen = [];
             function onmessage(event) { seen.push('declared:' + event.type); }
             var onresize = function () { seen.push('var'); };
             window.dispatchEvent(new Event('message'));
             window.dispatchEvent(new Event('resize'));
             window.onerror = function (message) { seen.push('onerror:' + message); return true; };
             window.dispatchEvent(new ErrorEvent('error', { message: 'boom', cancelable: true }));
             document.body.setAttribute('data-out', seen.join(' '));
           </script>"),
        "declared:message var onerror:boom"
    );
}

fn out_after_load(html: &str) -> String {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    for _ in 0..50 {
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn the_document_tells_its_progress() {
    assert_eq!(
        out_after_load(
            "<body onload=\"seen.push('body:' + event.type + ':' + (this === window)); show()\">
             <script>
             var seen = [document.readyState];
             var show = () => document.body.setAttribute('data-out', seen.join(' '));
             document.onreadystatechange = () => seen.push('prop:' + document.readyState);
             document.addEventListener('readystatechange', () => seen.push('heard:' + document.readyState));
             document.addEventListener('DOMContentLoaded', () => seen.push('ready:' + document.readyState));
             window.addEventListener('load', () => seen.push('load:' + document.readyState));
             </script>"
        ),
        "loading heard:interactive prop:interactive ready:interactive heard:complete \
         prop:complete load:complete body:load:true"
    );
}

#[test]
fn an_object_is_not_a_handler() {
    assert_eq!(
        out_after_load(
            "<body><b id=b></b><script>
             var seen = [];
             const b = document.getElementById('b');
             b.onmousedown = { handleEvent() { seen.push('wrong'); } };
             seen.push(b.onmousedown);
             b.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
             document.body.setAttribute('data-out', seen.map(String).join(' '));
             </script>"
        ),
        "[object Object]"
    );
}

#[test]
fn an_event_of_the_browser_survives_a_listener_that_fills_the_memory() {
    // Neither the frame, left by the tail call, nor `window.event` holds the
    // event while the memory is collected, and what the listener creates
    // takes the place of anything freed.
    assert_eq!(
        out_after_load(
            "<body><script>
             'use strict';
             const seen = [];
             function churn(rest) {
               const kept = [];
               for (let i = 0; i < 60000; i += 1) kept.push({ type: 'other', rest });
               return kept.length;
             }
             document.addEventListener('DOMContentLoaded', function () {
               window.event = null;
               return churn(1);
             });
             document.addEventListener('DOMContentLoaded', (event) => {
               seen.push(event.type, event.target === document, event instanceof Event);
               document.body.setAttribute('data-out', seen.join(' '));
             });
             </script>"
        ),
        "DOMContentLoaded true true"
    );
}
