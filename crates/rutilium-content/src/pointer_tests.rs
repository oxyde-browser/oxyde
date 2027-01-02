//! `:hover`, `:active`, `:focus-visible` and `:target` follow the user.

use brookite::{Color, Viewport};
use rutilium_text::TextContext;
use url::Url;

use crate::{KeyInput, MouseInput, Page};

const VIEWPORT: Viewport = Viewport {
    width: 400.0,
    height: 300.0,
};

const HTML: &str = "<!doctype html><style>
    body { margin: 0 } div, button, label, input { display: block; height: 20px; margin: 0; border: 0; padding: 0 }
    .menu { height: 20px } .menu > p { display: none; margin: 0 } .menu:hover > p { display: block }
    #b:active { color: rgb(1, 2, 3) } #b:focus-visible { background: rgb(4, 5, 6) }
    input:hover { color: rgb(7, 8, 9) } #t:target { color: rgb(9, 9, 9) }
  </style>
  <div class=menu><p id=p>open</p></div><div id=plain>plain</div><button id=b>b</button>
  <label for=i>l</label><input id=i type=checkbox><div id=t><a href='#t'>to</a></div>";

fn at(y: f32) -> MouseInput {
    MouseInput {
        x: 5.0,
        y,
        detail: 1,
        ..MouseInput::default()
    }
}

struct Test {
    page: Page,
    text: TextContext,
}

impl Test {
    fn new(script: &str) -> Self {
        let html = format!("{HTML}{script}");
        let address = Url::parse("https://example.test/").expect("an address");
        let mut page = Page::from_html(address, &html);
        page.run_scripts();
        let mut test = Self {
            page,
            text: TextContext::new(),
        };
        test.update();
        test
    }

    fn update(&mut self) -> bool {
        self.page.update(&mut self.text, VIEWPORT)
    }

    fn style(&mut self, id: &str) -> std::sync::Arc<brookite::ComputedStyle> {
        self.update();
        let doc = self.page.document();
        let node = doc
            .descendants(doc.root())
            .find(|node| doc.get_attribute(*node, "id") == Some(id))
            .expect("in the page");
        std::sync::Arc::clone(self.page.styles.get(node).expect("a style"))
    }

    fn shown(&mut self) -> bool {
        self.style("p").display != brookite::Display::None
    }
}

#[test]
fn a_menu_opens_under_the_pointer() {
    for script in ["", "<script>1</script>"] {
        let mut test = Test::new(script);
        assert!(!test.shown());
        assert!(test.page.mouse_move(&at(10.0)));
        assert!(test.shown());
        assert!(test.page.mouse_move(&at(30.0)));
        assert!(!test.shown());
        // No rule looks at the pointer there.
        assert!(!test.page.mouse_move(&at(50.0)));
        assert!(!test.update());
        test.page.mouse_move(&at(10.0));
        assert!(test.shown());
        assert!(test.page.mouse_leave(&at(0.0)));
        assert!(!test.shown());
        // The label stands for its control.
        test.page.mouse_move(&at(70.0));
        assert_eq!(test.style("i").color, Color::rgb(7, 8, 9));
    }
}

#[test]
fn a_button_is_active_while_it_is_held() {
    let mut test = Test::new("");
    test.page.mouse_button(true, &at(50.0));
    assert_eq!(test.style("b").color, Color::rgb(1, 2, 3));
    test.page.mouse_button(false, &at(50.0));
    assert_ne!(test.style("b").color, Color::rgb(1, 2, 3));
}

#[test]
fn the_focus_shows_when_it_comes_from_the_keyboard() {
    let shown = Color::rgb(4, 5, 6);
    let mut test = Test::new("<script>1</script>");
    test.page.click(5.0, 50.0);
    assert!(test.page.document().focus().is_some());
    assert_ne!(test.style("b").background_color, shown);
    let tab = KeyInput {
        key: "Tab",
        code: "Tab",
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
        repeat: false,
    };
    test.page.click(5.0, 30.0);
    test.page.key_event(true, &tab);
    assert_eq!(test.style("b").background_color, shown);
}

#[test]
fn the_address_names_the_target() {
    let mut test = Test::new("");
    test.page.click(5.0, 110.0);
    assert_eq!(test.style("t").color, Color::rgb(9, 9, 9));
}

#[test]
fn a_script_sees_what_is_under_the_pointer() {
    let mut test = Test::new(
        "<script>addEventListener('mousemove', () => {
           document.title = [...document.querySelectorAll(':hover')].map(e => e.id || e.localName).join(' ');
         })</script>",
    );
    test.page.mouse_move(&at(30.0));
    assert_eq!(test.page.title(), "html body plain");
}
