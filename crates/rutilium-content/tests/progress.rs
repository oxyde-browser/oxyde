//! A page is shown while it loads, before and between its scripts.

use brookite::Viewport;
use rutilium_content::{Page, Progress};
use rutilium_text::TextContext;
use url::Url;

const VIEWPORT: Viewport = Viewport {
    width: 800.0,
    height: 600.0,
};

/// Notes the height of the page, and its title, each time it is shown.
struct Seen {
    text: TextContext,
    /// Shows one time out of that many.
    every: usize,
    asked: usize,
    pages: Vec<(f32, String)>,
}

impl Progress for Seen {
    fn is_due(&mut self) -> bool {
        self.asked += 1;
        self.asked.is_multiple_of(self.every)
    }

    fn show(&mut self, page: &mut Page) {
        page.update(&mut self.text, VIEWPORT);
        self.pages.push((page.content_size().1, page.title()));
    }
}

const HTML: &str = "<!doctype html><title>start</title>
    <style>body { margin: 0 } div { height: 1000px }</style>
    <div></div>
    <script>
      document.title = 'one';
      document.body.append(document.createElement('div'));
    </script>
    <script>
      document.title = 'two ' + document.body.scrollHeight;
      const style = document.createElement('style');
      style.textContent = 'div { height: 2000px }';
      document.head.append(style);
    </script>
    <script>document.title = 'three ' + document.body.scrollHeight;</script>";

fn load(every: usize) -> (Vec<(f32, String)>, Page) {
    let url = Url::parse("https://example.test/").expect("address");
    let mut page = Page::from_html(url, HTML);
    page.set_viewport(VIEWPORT);
    let mut seen = Seen {
        text: TextContext::new(),
        every,
        asked: 0,
        pages: Vec::new(),
    };
    seen.show(&mut page);
    page.run_scripts_showing(&mut seen);
    page.update(&mut seen.text, VIEWPORT);
    (seen.pages, page)
}

#[test]
fn each_picture_has_what_the_scripts_did_so_far() {
    let (pages, page) = load(1);
    let pages: Vec<(f32, &str)> = pages.iter().map(|(h, t)| (*h, t.as_str())).collect();
    assert_eq!(
        pages[..4],
        [
            (1000.0, "start"),
            (2000.0, "one"),
            (4000.0, "two 2000"),
            (4000.0, "three 4000"),
        ]
    );
    assert_eq!(page.content_size().1, 4000.0);
}

#[test]
fn a_page_shown_while_it_loads_ends_up_the_same() {
    let (_, shown) = load(1);
    let (pages, other) = load(1000);
    assert_eq!(pages.len(), 1);
    assert_eq!(shown.title(), other.title());
    assert_eq!(shown.content_size(), other.content_size());
}
