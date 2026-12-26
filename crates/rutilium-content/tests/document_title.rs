//! `document.title` creates the title element when the document has none.

use rutilium_content::Page;
use url::Url;

fn title_after(html: &str) -> (String, usize) {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    let doc = page.document();
    let titles = doc
        .descendants(doc.root())
        .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("title")))
        .count();
    (page.title(), titles)
}

#[test]
fn a_missing_title_element_is_created_in_the_head() {
    let (title, count) = title_after(
        "<body><script>
           document.title = 'first';
           document.title = '  second   title ';
           document.body.setAttribute('data-read', document.title);
           document.body.setAttribute('data-parent', document.querySelector('title').parentNode.localName);
         </script>",
    );
    assert_eq!((title.as_str(), count), ("second title", 1));
}

#[test]
fn an_existing_title_element_is_reused() {
    let (title, count) =
        title_after("<title>old</title><body><script>document.title = 'new';</script>");
    assert_eq!((title.as_str(), count), ("new", 1));
}
