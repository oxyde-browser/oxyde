//! A click dispatched by a script activates its target, as `click()` does.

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
fn a_dispatched_mouse_click_toggles_a_checkbox() {
    assert_eq!(
        out("<body><input type=checkbox id=c><script>
               const c = document.getElementById('c');
               const seen = [];
               c.addEventListener('click', (e) => seen.push('click:' + c.checked + ':' + e.isTrusted));
               c.addEventListener('input', () => seen.push('input'));
               c.addEventListener('change', () => seen.push('change'));
               const kept = c.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
               seen.push(kept, c.checked);
               document.body.setAttribute('data-out', seen.join(' '));
             </script>"),
        "click:true:false input change true true"
    );
}

#[test]
fn a_canceled_dispatched_click_restores_the_state() {
    assert_eq!(
        out("<body><input type=checkbox id=c><script>
               const c = document.getElementById('c');
               const seen = [];
               c.addEventListener('click', (e) => { seen.push(c.checked); e.preventDefault(); });
               c.addEventListener('change', () => seen.push('change'));
               const kept = c.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
               seen.push(kept, c.checked);
               document.body.setAttribute('data-out', seen.join(' '));
             </script>"),
        "true false false"
    );
}

#[test]
fn a_plain_event_named_click_does_not_activate() {
    assert_eq!(
        out("<body><input type=checkbox id=c><script>
               const c = document.getElementById('c');
               c.dispatchEvent(new Event('click', { bubbles: true, cancelable: true }));
               document.body.setAttribute('data-out', String(c.checked));
             </script>"),
        "false"
    );
}

#[test]
fn a_dispatched_click_on_a_submit_button_submits_the_form() {
    assert_eq!(
        out("<body><form id=f><button id=b>go</button></form><script>
               const seen = [];
               const f = document.getElementById('f');
               f.addEventListener('submit', (e) => { seen.push('submit:' + (e.submitter && e.submitter.id)); e.preventDefault(); });
               document.getElementById('b').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
               document.querySelector('button').firstChild.parentNode.click();
               document.body.setAttribute('data-out', seen.join(' '));
             </script>"),
        "submit:b submit:b"
    );
}

#[test]
fn a_dispatched_click_on_a_child_activates_the_enclosing_button() {
    assert_eq!(
        out("<body><form id=f><button><span id=s>go</span></button></form><script>
               const seen = [];
               document.getElementById('f').addEventListener('submit', (e) => { seen.push('submit'); e.preventDefault(); });
               document.getElementById('s').dispatchEvent(new MouseEvent('click', { bubbles: true }));
               document.getElementById('s').dispatchEvent(new MouseEvent('click', { bubbles: false }));
               document.body.setAttribute('data-out', seen.join(' '));
             </script>"),
        "submit"
    );
}
