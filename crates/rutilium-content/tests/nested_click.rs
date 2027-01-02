//! A click acts on the nearest element that it can act on, and only there.

use rutilium_content::{KeyInput, Page};
use url::Url;

/// What `body` says after `script`, run on `html`. `log` is there for it, and
/// every `click`, `input`, `change`, `popstate` and `hashchange` goes into it:
/// its name, the target, and `!` when it comes from the browser.
fn out(html: &str, script: &str) -> String {
    let html = format!(
        "<body>{html}<script>
           const log = [];
           const note = (e) => log.push(e.type + ':' + (e.target.id || 'window') + (e.isTrusted ? '!' : ''));
           for (const type of ['click', 'input', 'change']) document.addEventListener(type, note);
           for (const type of ['popstate', 'hashchange']) window.addEventListener(type, note);
           const at = (id) => document.getElementById(id);
           {script};
           log.push(location.hash);
           document.body.setAttribute('data-out', log.join(' '));
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    page.run_scripts();
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn what_acts_by_itself_in_a_link_keeps_the_click() {
    let link = |inside: &str| format!("<a href='#x'>{inside}</a>");
    for inside in [
        "<input type=checkbox id=t>",
        "<form onsubmit='return false'><button id=t>go</button></form>",
        "<label id=t>name <input id=field></label>",
    ] {
        let seen = out(&link(inside), "at('t').click()");
        assert!(
            seen.ends_with(' ') && seen.contains("click:t"),
            "{inside}: {seen}"
        );
    }
}

#[test]
fn what_does_nothing_by_itself_lets_the_link_have_the_click() {
    for inside in [
        "<button id=t>go</button>",
        "<input id=t>",
        "<label id=t>name</label>",
        "<b id=t>go</b>",
    ] {
        assert_eq!(
            out(&format!("<a href='#x'>{inside}</a>"), "at('t').click()"),
            "click:t popstate:window! #x",
            "{inside}"
        );
    }
}

#[test]
fn a_dispatched_click_follows_the_link_that_it_reaches() {
    let html = "<a href='#x'><b id=t>go</b></a>";
    let click =
        |init: &str| format!("at('t').dispatchEvent(new MouseEvent('click', {{ {init} }}))");
    assert_eq!(
        out(html, &click("bubbles: true")),
        "click:t popstate:window! #x"
    );
    assert_eq!(out(html, &click("bubbles: false")), "");
    let prevented = format!(
        "document.addEventListener('click', (e) => e.preventDefault()); {}",
        click("bubbles: true, cancelable: true")
    );
    assert_eq!(out(html, &prevented), "click:t ");
}

#[test]
fn a_link_in_a_label_keeps_the_click() {
    assert_eq!(
        out(
            "<label><input type=checkbox id=c> <a href='#x' id=t>terms</a></label>",
            "at('t').click(); log.push(at('c').checked)"
        ),
        "click:t popstate:window! false #x"
    );
}

#[test]
fn a_label_passes_its_click_to_the_field() {
    assert_eq!(
        out(
            "<label><input type=checkbox id=c> <b id=t>yes</b></label>",
            "at('t').click(); log.push(at('c').checked)"
        ),
        "click:t click:c input:c! change:c! true "
    );
}

#[test]
fn a_disabled_button_ignores_a_click_from_a_script() {
    assert_eq!(
        out(
            "<a href='#x'><button disabled id=t>go</button></a>",
            "at('t').click()"
        ),
        ""
    );
}

#[test]
fn enter_on_a_focused_link_opens_it() {
    for (listener, opened) in [("", 1), ("return false", 0)] {
        let html = format!(
            "<body><a id=a href='/next' onclick='{listener}'>go</a>
             <script>document.getElementById('a').focus()</script>"
        );
        let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
        page.run_scripts();
        let enter = KeyInput {
            key: "Enter",
            code: "Enter",
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
            repeat: false,
        };
        page.key_event(true, &enter);
        page.key_event(false, &enter);
        assert_eq!(page.take_navigations().len(), opened, "{listener}");
    }
}

#[test]
fn a_label_only_names_a_control() {
    for html in [
        "<label id=t for=t>x</label>",
        "<label id=t for=u>x</label><label id=u for=t>y</label>",
        "<label id=t for=u>x</label><input type=hidden id=u>",
        "<label id=t for=u>x</label><b id=u><input></b>",
    ] {
        assert_eq!(
            out(html, "at('t').click(); log.push(at('t').control)"),
            "click:t  ",
            "{html}"
        );
    }
}

#[test]
fn what_is_interactive_in_a_label_keeps_the_click() {
    for inside in [
        "<details id=t>x</details>",
        "<img usemap='#m' id=t>",
        "<object id=t></object>",
        "<video controls id=t></video>",
    ] {
        let html = format!("<label><input type=checkbox id=c>{inside}</label>");
        assert_eq!(out(&html, "at('t').click()"), "click:t ", "{inside}");
    }
}

#[test]
fn a_link_to_where_the_page_is_sends_popstate_alone() {
    assert_eq!(
        out(
            "<a href='#x' id=t>go</a>",
            "history.replaceState({n: 1}, '', '#x'); at('t').click(); log.push(history.state)"
        ),
        "click:t popstate:window!  #x"
    );
}

#[test]
fn a_label_passes_a_click_on_once() {
    for name in ["output", "meter", "progress"] {
        for html in [
            format!("<label id=t><{name} id=c></{name}></label>"),
            format!("<label id=t for=c>x</label><{name} id=c></{name}>"),
            // Each of the two labels holds the control of the other.
            format!(
                "<label id=t for=c><{name} id=d></{name}></label>
                 <label for=d><{name} id=c></{name}></label>"
            ),
        ] {
            let seen = out(&html, "at('t').click()");
            assert!(seen.starts_with("click:t click:c"), "{html}: {seen}");
            assert!(seen.matches("click").count() <= 3, "{html}: {seen}");
        }
        let html = format!("<label><{name} id=t></{name}></label>");
        assert_eq!(out(&html, "at('t').click()"), "click:t ", "{html}");
    }
}
