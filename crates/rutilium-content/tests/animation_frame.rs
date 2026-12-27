//! `requestAnimationFrame` hands its callback the current time.

use rutilium_content::Page;
use url::Url;

#[test]
fn an_animation_frame_callback_receives_a_timestamp() {
    let mut page = Page::from_html(
        Url::parse("https://exemple.test/").expect("url"),
        "<body><script>
           const before = performance.now();
           requestAnimationFrame(function (time) {
             const now = performance.now();
             document.body.setAttribute('data-out', [
               arguments.length, typeof time, time >= before, time <= now,
             ].join(' '));
           });
           setTimeout(function () {
             document.body.setAttribute('data-timer', String(arguments.length));
           }, 0);
         </script>",
    );
    page.run_scripts();
    for _ in 0..4 {
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    let attr = |name| doc.element(body).and_then(|e| e.attr(name));
    assert_eq!(attr("data-out"), Some("1 number true true"));
    assert_eq!(attr("data-timer"), Some("0"));
}
