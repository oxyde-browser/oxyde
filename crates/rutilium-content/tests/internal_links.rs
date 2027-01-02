//! Links to another place of the same page: the window scrolls, and no page is
//! loaded.

use brookite::Viewport;
use rutilium_content::{Navigation, Page};
use rutilium_text::TextContext;
use url::Url;

const VIEWPORT: Viewport = Viewport {
    width: 400.0,
    height: 300.0,
};

fn page(address: &str, script: &str) -> Page {
    let html = format!(
        "<!doctype html><style>body{{margin:0}}a{{display:block;height:20px}}</style>
         <a href='#caf%C3%A9'>there</a><a href='#old'>old</a><a href='/b#c'>away</a>
         <div style='height:1000px'></div><h2 id='café'>there</h2>
         <div style='height:1000px'></div><a name=old>old</a>
         <div style='height:1000px'></div>{script}"
    );
    let mut p = Page::from_html(Url::parse(address).expect("an address"), &html);
    p.run_scripts();
    p.update(&mut TextContext::new(), VIEWPORT);
    p
}

fn top(p: &Page) -> i32 {
    #[expect(clippy::cast_possible_truncation, reason = "a small length")]
    let top = p.scroll_offset().1.round() as i32;
    top
}

#[test]
fn a_link_to_a_place_of_the_page_scrolls_to_it() {
    let mut p = page("https://example.test/a", "");
    assert_eq!(p.click(5.0, 5.0), None);
    let there = top(&p);
    assert!((1060..1100).contains(&there), "{there}");
    assert_eq!(p.take_navigations().len(), 1);
    assert_eq!(p.url().as_str(), "https://example.test/a#caf%C3%A9");
    // The second link, which names an `<a name>`.
    assert_eq!(p.click(5.0, 25.0), None);
    assert!(top(&p) > there + 1000);
    // Another page is for the embedder to load.
    let away = p.click(5.0, 45.0).expect("a page to load");
    assert_eq!(away.as_str(), "https://example.test/b#c");
    // Back to the first place, then to the top.
    let first = Url::parse("https://example.test/a#caf%C3%A9").expect("an address");
    p.traverse(&first, -1);
    assert_eq!(top(&p), there);
    p.traverse(
        &Url::parse("https://example.test/a").expect("an address"),
        -1,
    );
    assert_eq!(top(&p), 0);
}

#[test]
fn a_page_opens_at_the_place_that_its_address_names() {
    for script in ["", "<script>document.title = 'x'</script>"] {
        let p = page("https://example.test/a#old", script);
        assert!(top(&p) > 2000, "{script}: {}", top(&p));
    }
    assert_eq!(top(&page("https://example.test/a#none", "")), 0);
}

#[test]
fn a_script_goes_to_a_place_of_the_page() {
    let mut p = page(
        "https://example.test/a",
        "<script>addEventListener('click', () => {
           const out = [];
           for (const go of [() => { location.hash = 'old'; }, () => { location.hash = 'top'; },
             () => { location.href = '#old'; }, () => { location.assign('#'); },
             () => document.links[1].click()]) { go(); out.push(scrollY > 2000); }
           document.title = out.join(' ') + ' ' + history.length + ' ' + location.hash;
         }, { once: true })</script>",
    );
    // Outside of the links.
    p.click(5.0, 200.0);
    assert_eq!(p.title(), "true false true false true 6 #old");
    let loads = p.take_navigations();
    assert_eq!(loads.len(), 5);
    assert!(
        loads
            .iter()
            .all(|asked| matches!(asked, Navigation::SameDocument { .. }))
    );
}
