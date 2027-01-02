//! The window scrolls as far as the content of the page goes, and takes the
//! `overflow` of the root element, or of the `<body>`.

use brookite::Viewport;
use rutilium_content::Page;
use rutilium_paint::{DisplayItem, ROOT_SCROLLER};
use rutilium_text::TextContext;
use url::Url;

/// Lays out a page of this style with `body` inside.
fn page(style: &str, body: &str) -> Page {
    let base = Url::parse("https://example.org/").expect("address");
    let html = format!("<!doctype html><style>body{{margin:0}}{style}</style>{body}");
    let mut page = Page::from_html(base, &html);
    page.run_scripts();
    page.load_ready_frames();
    let viewport = Viewport {
        width: 400.0,
        height: 300.0,
    };
    page.update(&mut TextContext::new(), viewport);
    page
}

const LONG: &str = "<div style='height:2000px'></div>";

#[test]
fn a_page_taller_than_its_root_scrolls() {
    for style in [
        "",
        "html, body { height: 100% }",
        "html, body { height: 100% } body { overflow: auto }",
        "html { height: 100%; overflow: auto }",
        "body { overflow-x: hidden }",
    ] {
        let mut page = page(style, LONG);
        assert_eq!(page.content_size(), (400.0, 2000.0), "{style}");
        assert!(page.wheel(10.0, 10.0, 0.0, 50.0), "{style}");
    }
}

#[test]
fn only_what_can_be_reached_counts() {
    for (style, size) in [
        ("position:absolute;left:500px;width:100px", (600.0, 2000.0)),
        (
            "position:absolute;left:400px;width:100px;transform:translateX(-100%)",
            (400.0, 2000.0),
        ),
        (
            "position:absolute;left:-500px;top:3000px;width:100px",
            (400.0, 2000.0),
        ),
        (
            "position:fixed;left:500px;top:3000px;width:100px",
            (400.0, 2000.0),
        ),
    ] {
        let page = page(
            "",
            &format!("{LONG}<div style='height:9px;top:0;{style}'></div>"),
        );
        assert_eq!(page.content_size(), size, "{style}");
    }
}

#[test]
fn a_hidden_overflow_holds_the_window_for_the_user_only() {
    for style in ["html { overflow: hidden }", "body { overflow: hidden }"] {
        let mut page = page(style, LONG);
        assert!(!page.wheel(10.0, 10.0, 0.0, 50.0), "{style}");
        assert!(page.set_scroll(ROOT_SCROLLER, 0.0, 40.0), "{style}");
    }
}

#[test]
fn a_root_without_height_does_not_hide_a_dialog() {
    let page = page(
        "html, body { overflow: hidden }",
        "<div style='position:fixed;inset:0;background:red'></div>",
    );
    let items = &page.display_list().items;
    let dialog = items
        .iter()
        .position(|item| matches!(item, DisplayItem::Rect { color, .. } if color.g == 0));
    // The clip of the `<body>` is closed again before the dialog.
    let open = items[..dialog.expect("the dialog is painted")]
        .iter()
        .fold(0, |open, item| match item {
            DisplayItem::PushClip { .. } => open + 1,
            DisplayItem::PopClip => open - 1,
            _ => open,
        });
    assert_eq!(open, 0, "{items:?}");
}

#[test]
fn a_fixed_box_stays_in_place_when_its_frame_scrolls() {
    let frame = |style: &str| {
        format!(
            "<iframe style='width:200px;height:100px;border:0' srcdoc=\"<style>{style}</style>
             <i style='position:fixed;width:9px;height:9px;background:red'></i>{LONG}\"></iframe>"
        )
    };
    let mut free = page("", &frame("html { height: 100% }"));
    let list = free.display_list();
    let held = list.items.iter().find_map(|item| match item {
        DisplayItem::PushSticky(sticky) => Some(sticky.offset((0.0, 50.0))),
        _ => None,
    });
    assert_eq!(held, Some((0.0, 50.0)));
    assert!(free.wheel(10.0, 10.0, 0.0, 50.0));

    let mut still = page("", &frame("html { overflow: hidden }"));
    assert!(!still.wheel(10.0, 10.0, 0.0, 50.0));
}

#[test]
fn a_frame_scrolls_its_own_window() {
    let frame =
        "<iframe style='width:200px;height:100px;border:0' srcdoc=\"<div style='height:900px'>
        </div><script>scrollTo(0, 30)</script>\"></iframe>";
    let script = "<script>onload = () => {
        const inner = document.querySelector('iframe').contentWindow;
        document.title = scrollY + ' ' + inner.scrollY
          + ' ' + inner.document.scrollingElement.scrollTop;
      }</script>";
    let mut page = page("", &format!("{frame}{LONG}{script}"));
    page.finish_load();
    assert_eq!(page.title(), "0 30 30");
}
