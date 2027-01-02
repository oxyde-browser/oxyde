//! `XMLHttpRequest` with `async` at `false`: the script waits for the answer.

use std::sync::Arc;

use rutilium_content::{FetchRequest, FetchResponse, Page};
use url::Url;

fn run(script: &str, fetcher: bool) -> String {
    let html = format!(
        "<body><script>
           const log = [];
           const ask = (address, body) => {{
             const xhr = new XMLHttpRequest();
             xhr.open(body === undefined ? 'GET' : 'POST', address, false);
             for (const kind of ['loadstart', 'readystatechange', 'load', 'error', 'loadend']) {{
               xhr.addEventListener(kind, () => log.push(kind));
             }}
             try {{ xhr.send(body); }} catch (error) {{ log.push(error.name); }}
             log.push(xhr.readyState, xhr.status, xhr.responseText, xhr.getResponseHeader('x-a'));
           }};
           {script}
           document.body.setAttribute('data-out', log.join(' '));
         </script>"
    );
    let mut p = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    if fetcher {
        p.set_blocking_fetcher(Arc::new(|request: &FetchRequest| {
            assert_eq!(request.initiator.as_str(), "https://example.test/");
            if request.url.path() == "/none" {
                return Err("no answer".to_owned());
            }
            let body = [request.method.as_bytes(), b":", &request.body].concat();
            Ok(FetchResponse {
                url: request.url.clone(),
                status: 200,
                headers: vec![("x-a".to_owned(), "b".to_owned())],
                body,
                kind: rutilium_content::ResponseKind::Basic,
            })
        }));
    }
    p.run_scripts();
    assert!(p.take_fetches().is_empty());
    let doc = p.document();
    let body = doc
        .descendants(doc.root())
        .find(|node| doc.get_attribute(*node, "data-out").is_some())
        .expect("the script ran to its end");
    doc.get_attribute(body, "data-out")
        .expect("output")
        .to_owned()
}

#[test]
fn the_answer_is_there_when_send_returns() {
    assert_eq!(
        run("ask('/a'); ask('/b', 'x=1');", true),
        "readystatechange load loadend 4 200 GET: b readystatechange load loadend 4 200 POST:x=1 b"
    );
}

#[test]
fn a_failure_is_an_exception() {
    assert_eq!(run("ask('/none');", true), "NetworkError 4 0  ");
    // Another origin has to allow the page to read its answer.
    assert_eq!(
        run("ask('https://other.test/');", true),
        "NetworkError 4 0  "
    );
    assert_eq!(run("ask('/a');", false), "NetworkError 4 0  ");
}

#[test]
fn a_page_sets_no_type_for_a_synchronous_request() {
    let script = "const xhr = new XMLHttpRequest(); xhr.responseType = 'json';
                  try { xhr.open('GET', '/a', false); } catch (error) { log.push(error.name); }";
    assert_eq!(run(script, true), "InvalidAccessError");
}

#[test]
fn the_text_is_read_in_the_encoding_of_the_answer() {
    let html = "<body><script>
        const out = [];
        const ask = (address, now, type) => {
          const xhr = new XMLHttpRequest();
          xhr.open('GET', address, !now);
          if (type) xhr.overrideMimeType(type);
          xhr.onload = () => {
            out.push(xhr.responseText === 'caf\\u00e9');
            document.body.setAttribute('data-out', out.join(' '));
          };
          xhr.send();
        };
        for (const now of [true, false]) {
          ask('/latin', now); ask('/plain', now, 'text/plain; charset=\"windows-1252\"');
          ask('/utf8', now); ask('/plain', now);
        }
      </script>";
    let answer = |request: &FetchRequest| {
        let (kind, body): (&str, &[u8]) = match request.url.path() {
            "/latin" => ("text/plain;charset=windows-1252", b"caf\xe9"),
            "/utf8" => ("text/plain", "caf\u{e9}".as_bytes()),
            _ => ("text/plain", b"caf\xe9"),
        };
        FetchResponse {
            url: request.url.clone(),
            status: 200,
            headers: vec![("content-type".to_owned(), kind.to_owned())],
            body: body.to_vec(),
            kind: rutilium_content::ResponseKind::Basic,
        }
    };
    let mut p = Page::from_html(Url::parse("https://example.test/").expect("url"), html);
    p.set_blocking_fetcher(Arc::new(move |request: &FetchRequest| Ok(answer(request))));
    p.run_scripts();
    for request in p.take_fetches() {
        p.complete_fetch(request.id, Ok(answer(&request)));
    }
    let doc = p.document();
    let out = doc
        .descendants(doc.root())
        .find_map(|node| doc.get_attribute(node, "data-out"))
        .expect("output");
    assert_eq!(out, "true true true false true true true false");
}
