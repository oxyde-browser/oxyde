//! `<details>` opens and closes, and the markers of list items.

use rutilium_content::{KeyInput, Page};
use url::Url;

fn load(body: &str, script: &str) -> Page {
    let html = format!(
        "<!doctype html><style>body {{ margin: 0; width: 600px; font: 20px/40px sans-serif }}</style>
         <body>{body}<script>
           const at = (id) => document.getElementById(id);
           const log = [];
           const say = () => document.body.setAttribute('data-out', log.join(' '));
           const height = (id) => Math.round(at(id).getBoundingClientRect().height);
           const left = (id) => Math.round(at(id).getBoundingClientRect().x);
           document.addEventListener('toggle', (e) => {{
             log.push(e.target.id + ':' + e.oldState + '>' + e.newState + e.isTrusted); say();
           }}, true);
           {script}; say();
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    page.run_scripts();
    page
}

fn out(page: &Page) -> String {
    let doc = page.document();
    doc.descendants(doc.root())
        .find_map(|node| doc.get_attribute(node, "data-out"))
        .unwrap_or_default()
        .to_owned()
}

fn run(body: &str, script: &str) -> String {
    let mut page = load(body, script);
    page.tick(std::time::Instant::now() + std::time::Duration::from_millis(50));
    out(&page)
}

#[test]
fn a_click_on_the_summary_opens_and_closes() {
    let body = "<details id=d>text<summary id=s><b id=b>S</b> <button id=k type=button>k</button>
        <a id=a>a</a></summary><p id=p>more</p></details>";
    let script = "log.push(height('d'), at('p').checkVisibility());
        at('b').click(); log.push(at('d').open, height('d') > 100, at('p').checkVisibility());
        at('k').click(); log.push(at('d').open);
        at('a').click(); log.push(at('d').open, height('d'));
        at('s').addEventListener('click', (e) => e.preventDefault());
        at('s').click(); log.push(at('d').open)";
    assert_eq!(
        run(body, script),
        "40 false true true true true false 40 false d:closed>closedtrue"
    );
}

#[test]
fn details_of_one_name_close_each_other() {
    let body = "<details id=a name=n open><summary>A</summary></details>
        <details id=b name=n><summary>B</summary></details>
        <details id=c open><summary>C</summary></details>";
    assert_eq!(
        run(
            body,
            "at('b').open = true; log.push(at('a').open, at('c').open)"
        ),
        "false true c:closed>opentrue b:closed>opentrue a:closed>closedtrue"
    );
}

#[test]
fn the_keyboard_opens_the_summary_that_has_the_focus() {
    let body = "<details id=d><summary id=s>S</summary>text</details>";
    for key in ["Enter", " "] {
        let mut page = load(body, "at('s').focus(); log.push(document.activeElement.id)");
        let input = KeyInput {
            key,
            code: "",
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
            repeat: false,
        };
        page.key_event(true, &input);
        page.key_event(false, &input);
        page.tick(std::time::Instant::now() + std::time::Duration::from_millis(50));
        assert_eq!(out(&page), "s d:closed>opentrue");
    }
}

#[test]
fn a_marker_inside_takes_its_place_in_the_text() {
    let body = "<style>ul, ol { margin: 0; padding: 0; list-style-position: inside }
          .none::marker { content: none } .text::marker { content: '' } .big::marker { font-size: 40px }</style>
        <details><summary><i id=a>x</i></summary></details>
        <details><summary class=none><i id=b>x</i></summary></details>
        <details><summary class=text><i id=c>x</i></summary></details>
        <details><summary class=big><i id=d>x</i></summary></details>
        <ul><li><i id=e>x</i></ul><ol><li><li><i id=f>x</i></ol>
        <ul style='list-style: none'><li><i id=g>x</i></ul>
        <ul style='list-style: disc'><li><i id=h>x</i></ul>
        <ul style='list-style: inside \"ab \"'><li id=k><i id=j>x</i></ul>";
    let script =
        "log.push(...[...'abcdegh'].map(left), left('f') > 15, left('f') < 35, left('j') > 15,
        getComputedStyle(at('k')).listStyleType === '\"ab \"',
        getComputedStyle(at('a').parentNode).listStyleType)";
    // 0.66 em and 0.4 em for the triangle.
    assert_eq!(
        run(body, script),
        "21 0 0 42 27 0 0 true true true true disclosure-closed"
    );
}
