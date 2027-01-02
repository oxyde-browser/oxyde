//! What a request says of its mode and credentials, and what a script sees of
//! the answer of another origin.

use rutilium_content::{
    Credentials, FetchMode, FetchRequest, FetchResponse, Page, RedirectMode, ResponseKind,
    SocketCommand,
};
use url::Url;

fn page(script: &str) -> Page {
    let html = format!("<body><script>{script}</script>");
    let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    page.run_scripts();
    page
}

fn answer(request: &FetchRequest, headers: &[(&str, &str)], kind: ResponseKind) -> FetchResponse {
    FetchResponse {
        url: request.url.clone(),
        status: 200,
        headers: headers
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect(),
        body: b"secret".to_vec(),
        kind,
    }
}

/// What the script of `page` wrote in `data-out`.
fn out(page: &Page) -> String {
    let doc = page.document();
    doc.descendants(doc.root())
        .find_map(|node| doc.get_attribute(node, "data-out"))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn a_request_carries_its_mode_and_its_credentials() {
    let mut p = page(
        "fetch('/a');
         fetch('/b', { mode: 'same-origin', credentials: 'omit', redirect: 'error' });
         fetch('https://other.test/c', { mode: 'no-cors', credentials: 'include',
           method: 'POST', body: 'x', headers: { 'X-A': '1', Accept: 'a/b' } });
         for (const withCredentials of [false, true]) {
           const xhr = new XMLHttpRequest();
           xhr.open('GET', 'https://other.test/d');
           xhr.withCredentials = withCredentials;
           xhr.send();
           new EventSource('https://other.test/e', { withCredentials });
         }
         fetch('https://other.test/', { mode: 'no-cors', method: 'PUT' })
           .catch((error) => document.body.setAttribute('data-out', error.name));",
    );
    let requests = p.take_fetches();
    let said: Vec<_> = requests
        .iter()
        .map(|r| (r.mode, r.credentials, r.redirect))
        .collect();
    let follow = RedirectMode::Follow;
    assert_eq!(
        said,
        [
            (FetchMode::Cors, Credentials::SameOrigin, follow),
            (
                FetchMode::SameOrigin,
                Credentials::Omit,
                RedirectMode::Error
            ),
            (FetchMode::NoCors, Credentials::Include, follow),
            (FetchMode::Cors, Credentials::SameOrigin, follow),
            (FetchMode::Cors, Credentials::Include, follow),
        ]
    );
    // Nothing unusual goes to an origin that was not asked.
    let names: Vec<&str> = requests[2].headers.iter().map(|(n, _)| &**n).collect();
    assert_eq!(names, ["accept", "content-type"]);
    let streams: Vec<_> = p
        .take_socket_commands()
        .into_iter()
        .map(|command| match command {
            SocketCommand::Open { protocols, .. } => protocols,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(streams, [vec![], vec![String::new(), "include".to_owned()]]);
    let _ = p.tick(std::time::Instant::now());
    assert_eq!(out(&p), "TypeError");
}

#[test]
fn another_origin_shows_what_it_allows() {
    const READ: &str = "
        .then(async (r) => [r.type, r.status, r.ok, r.url, [...r.headers.keys()], await r.text()])
        .catch((error) => [error.name])
        .then((seen) => document.body.setAttribute('data-out', seen.join(' ')));";
    let seen = |options: &str, headers: &[(&str, &str)], kind| {
        let mut p = page(&format!("fetch('https://other.test/', {options}){READ}"));
        for request in p.take_fetches() {
            let answer = answer(&request, headers, kind);
            p.complete_fetch(request.id, Ok(answer));
        }
        out(&p)
    };
    let headers = [
        ("content-type", "text/plain"),
        ("x-a", "1"),
        ("x-b", "2"),
        ("access-control-allow-origin", "https://example.test"),
        ("access-control-expose-headers", "x-b"),
    ];
    // Whether the embedder has checked the steps, or says nothing of them.
    for kind in [ResponseKind::Cors, ResponseKind::Basic] {
        assert_eq!(
            seen("{}", &headers, kind),
            "cors 200 true https://other.test/ content-type,x-b secret"
        );
    }
    assert_eq!(seen("{}", &headers[..1], ResponseKind::Basic), "TypeError");
    assert_eq!(
        seen("{ credentials: 'include' }", &headers, ResponseKind::Basic),
        "TypeError"
    );
    for kind in [ResponseKind::Opaque, ResponseKind::Basic] {
        assert_eq!(
            seen("{ mode: 'no-cors' }", &headers, kind),
            "opaque 0 false   "
        );
    }
    assert_eq!(
        seen(
            "{ redirect: 'manual' }",
            &headers,
            ResponseKind::OpaqueRedirect
        ),
        "opaqueredirect 0 false https://other.test/  "
    );
}
