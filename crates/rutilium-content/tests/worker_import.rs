//! `importScripts` of an address the worker computes: it could not be read
//! ahead of time, so the page reads it on the spot if the embedder allows.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rutilium_content::{FetchRequest, FetchResponse, Page};
use url::Url;

const PAGE: &str = "<body><p id='journal'></p><script>
    const noter = (mot) => { document.getElementById('journal').textContent += mot + ';'; };
    const source = `
      try {
        importScripts(location.origin + '/outil.' + ['j', 's'].join(''));
        postMessage('importé ' + double(21));
      } catch (erreur) { postMessage('refusé ' + erreur.name); }`;
    const worker = new Worker(URL.createObjectURL(new Blob([source])));
    worker.onmessage = (message) => noter(message.data);
  </script>";

fn journal(page: &mut Page) -> String {
    let start = Instant::now();
    for step in 1..=10 {
        // The read-ahead scan must not ask for the pieces of a computed
        // address: the page made no request of its own.
        let asked: Vec<String> = page
            .take_fetches()
            .iter()
            .map(|request| request.url.to_string())
            .collect();
        assert!(asked.is_empty(), "unexpected requests: {asked:?}");
        page.tick(start + Duration::from_millis(step * 10));
    }
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

fn page() -> Page {
    Page::from_html(Url::parse("https://exemple.test/").expect("url"), PAGE)
}

#[test]
fn a_computed_address_is_read_on_the_spot() {
    let mut p = page();
    p.set_blocking_fetcher(Arc::new(|request: &FetchRequest| {
        assert_eq!(request.url.as_str(), "https://exemple.test/outil.js");
        assert_eq!(request.method, "GET");
        Ok(FetchResponse {
            url: request.url.clone(),
            status: 200,
            headers: Vec::new(),
            body: b"function double(n) { return n * 2; }".to_vec(),
            kind: rutilium_content::ResponseKind::Basic,
        })
    }));
    p.run_scripts();
    assert_eq!(journal(&mut p), "importé 42;");
}

#[test]
fn an_error_answer_is_a_network_error() {
    let mut p = page();
    p.set_blocking_fetcher(Arc::new(|request: &FetchRequest| {
        Ok(FetchResponse {
            url: request.url.clone(),
            status: 404,
            headers: Vec::new(),
            body: b"<html>absent</html>".to_vec(),
            kind: rutilium_content::ResponseKind::Basic,
        })
    }));
    p.run_scripts();
    assert_eq!(journal(&mut p), "refusé NetworkError;");
}

#[test]
fn without_a_lent_fetcher_the_import_is_refused_as_before() {
    let mut p = page();
    p.run_scripts();
    assert_eq!(journal(&mut p), "refusé NetworkError;");
}
