//! `IntersectionObserver` and `ResizeObserver`.

use rutilium_content::Page;
use url::Url;

/// What `script` leaves in `data-out` once its observers have run.
fn run(script: &str) -> String {
    let mut page = Page::from_html(
        Url::parse("https://exemple.test/").expect("url"),
        &format!(
            "<body><div id=a style='height:50px'></div><div id=b style='height:50px'></div>\
             <script>const seen = []; {script}\n\
             setTimeout(() => document.body.setAttribute('data-out', seen.map(String).join(' ')), 250);\
             </script>"
        ),
    );
    page.run_scripts();
    for _ in 0..10 {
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
fn the_entries_carry_their_members_on_their_prototype() {
    // What polyfills look for before they replace `IntersectionObserver`.
    assert_eq!(
        run("for (const name of ['intersectionRatio', 'isIntersecting'])
               seen.push(name in IntersectionObserverEntry.prototype);
             seen.push('contentRect' in ResizeObserverEntry.prototype);
             new IntersectionObserver(([entry]) => {
               seen.push(entry instanceof IntersectionObserverEntry, entry.target.id,
                         typeof entry.isIntersecting, typeof entry.intersectionRatio);
             }).observe(a);"),
        "true true true true a boolean number"
    );
}

#[test]
fn every_observer_measures_before_a_callback_runs() {
    assert_eq!(
        run(
            "new ResizeObserver(([entry]) => {
               seen.push('a', entry.contentRect.height);
               b.style.height = '80px';
             }).observe(a);
             new ResizeObserver(([entry]) => seen.push('b', entry.contentRect.height)).observe(b);"
        ),
        "a 50 b 50 b 80"
    );
}

#[test]
fn the_records_that_wait_can_be_taken() {
    assert_eq!(
        run(
            "const late = new IntersectionObserver(() => seen.push('called'));
             new IntersectionObserver(() => seen.push(late.takeRecords().length)).observe(a);
             late.observe(b);
             seen.push(late.takeRecords().length);"
        ),
        "0 1"
    );
}
