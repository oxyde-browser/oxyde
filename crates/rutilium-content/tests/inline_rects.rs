//! Rectangles of inline elements, and places in the line that do not cut words.

use rutilium_content::Page;
use url::Url;

fn run(body: &str, script: &str) -> String {
    let html = format!(
        "<!doctype html><style>body {{ margin: 0; font: 20px/40px sans-serif }}
         .c {{ width: 200px; position: relative }}</style><body>{body}<script>
           const box = (e) => {{ const r = e.getBoundingClientRect();
             return [r.x, r.y, r.width, r.height].map(Math.round); }};
           const all = (q) => [...document.querySelectorAll(q)];
           const line = (e) => [...e.getClientRects()].map((r) => Math.round(r.y / 40));
           document.body.setAttribute('data-out', [{script}].join(' '));
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    page.run_scripts();
    let doc = page.document();
    doc.descendants(doc.root())
        .find_map(|node| doc.get_attribute(node, "data-out"))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn an_inline_element_is_as_high_as_its_font() {
    // Not as its line; its padding and borders count, its margins do not.
    let body = "<div class=c><b>a</b></div>
        <div class=c><b style='padding:3px 5px;border:1px solid;margin:0 7px'>a</b></div>
        <div class=c><b>a<i style='font-size:40px'>b</i></b></div>";
    let script = "...(() => { const [a, b, c] = all('.c > b').map(box);
        return [a[3] > 20 && a[3] < 30, a[1] > 4, b[0] - a[0], b[2] - a[2], b[3] - a[3],
          c[3] - a[3]]; })()";
    assert_eq!(run(body, script), "true true 7 12 8 0");
}

#[test]
fn an_element_on_several_lines_has_a_rectangle_on_each() {
    let body = "<div class=c>aaaa <b>bbbb cccccccccccc</b></div>";
    let script = "line(all('b')[0]).join(), box(all('b')[0])[0],
        all('b')[0].offsetLeft === Math.round(all('b')[0].getClientRects()[0].x)";
    assert_eq!(run(body, script), "0,1 0 true");
}

#[test]
fn an_element_with_nothing_has_a_place() {
    let body = "<div class=c>aa <b></b>aa</div><div class=c>aa <i>aa</i></div>";
    let script = "...(() => { const [b, i] = [box(all('b')[0]), box(all('i')[0])];
        return [b[0] === i[0], b[2], b[3] === i[3], b[1] < 40]; })()";
    assert_eq!(run(body, script), "true 0 true true");
}

#[test]
fn what_is_out_of_the_flow_does_not_cut_a_word() {
    for inside in [
        "<div style='position:absolute'>x</div>",
        "<b style='position:absolute'>x</b>",
        "<i></i>",
    ] {
        let body = format!("<div class=c style='width:60px'>aaaa{inside}aaaa</div>");
        assert_eq!(run(&body, "box(all('.c')[0])[3]"), "40", "{inside}");
        // After a space the line can break.
        let body = format!("<div class=c style='width:60px'>aaaa {inside}aaaa</div>");
        assert_eq!(run(&body, "box(all('.c')[0])[3]"), "80", "{inside}");
    }
}

#[test]
fn a_line_with_a_break_alone_in_an_element_keeps_its_height() {
    for (body, height) in [
        ("<b><br></b>", 40),
        ("<b><br></b><b><br></b>", 80),
        ("x<b><br></b><b><br></b>", 80),
        ("<br><b><br></b>", 80),
        ("<b></b><br><b></b><br>", 80),
        ("<b><i><br></i></b><b><br></b><b><br></b>", 120),
        ("<b><br></b><u style='position:absolute'></u>", 40),
    ] {
        let page = format!("<div class=c>{body}</div>");
        assert_eq!(
            run(&page, "box(all('.c')[0])[3]"),
            height.to_string(),
            "{body}"
        );
    }
}
