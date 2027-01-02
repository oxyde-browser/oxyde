//! The element under a point is the one painted there, for a click and for
//! `elementFromPoint`, and sticky boxes are where the scrolling puts them.

use brookite::Viewport;
use rutilium_content::Page;
use rutilium_text::TextContext;
use url::Url;

/// Lays out `html` and returns what `script` says in the console.
fn said(html: &str, script: &str) -> Vec<String> {
    let base = Url::parse("https://example.org/").expect("address");
    let html = format!(
        "<style>body {{ margin: 0 }} i, p, section {{ display: block; margin: 0 }}
         .a {{ width: 100px; height: 40px }} .top {{ position: absolute; top: 0; left: 0 }}
         </style>{html}<script>
           const at = (x, y) => document.elementFromPoint(x, y).id;
           setTimeout(() => {{ {script} }}, 0);
         </script>"
    );
    let mut page = Page::from_html(base, &html);
    page.run_scripts();
    let viewport = Viewport {
        width: 400.0,
        height: 300.0,
    };
    page.update(&mut TextContext::new(), viewport);
    let _ = page.tick(std::time::Instant::now() + std::time::Duration::from_secs(1));
    page.take_console().into_iter().map(|m| m.text).collect()
}

#[test]
fn what_is_painted_above_takes_the_pointer() {
    for (html, found) in [
        // `z-index` counts beyond the parent of the box.
        (
            "<div><i id=x class=a style='position:relative;z-index:2'></i></div>
             <i id=y class='a top'></i>",
            "x",
        ),
        ("<i id=x class=a></i><i id=y class='a top'></i>", "y"),
        // What the pointer goes through, and what it does not.
        (
            "<i id=x class=a></i><i id=y class='a top' style='pointer-events:none'></i>",
            "x",
        ),
        (
            "<i id=x class=a></i><i id=y class='a top' style='visibility:hidden'></i>",
            "x",
        ),
        (
            "<i id=x class=a></i><div id=y class='a top' style='pointer-events:none'>
             <i id=z class=a style='pointer-events:auto'></i></div>",
            "z",
        ),
        // The content of such a box inherits it.
        (
            "<i id=x class=a></i><div class='a top' style='pointer-events:none'>
             <p class=a id=y><b id=z>text</b></p></div>",
            "x",
        ),
        // A clipped part is not there.
        (
            "<div id=x class=a></div><div id=y class=top style='width:5px;height:5px;
             overflow:hidden'><i id=z class=a></i></div>",
            "x",
        ),
        // Generated content belongs to its element.
        (
            "<style>#x::after { content: ''; position: absolute; inset: 0 }</style>
             <div style='position:relative'><p id=y>text</p><a id=x>link</a></div>",
            "x",
        ),
    ] {
        assert_eq!(said(html, "console.log(at(10, 10))"), [found], "{html}");
    }
}

#[test]
fn elements_are_listed_from_the_top() {
    let list = said(
        "<i id=x class=a></i><p id=y class='a top'><b id=z>text</b></p>",
        "console.log(document.elementsFromPoint(5, 10).map(e => e.id || e.localName).join())",
    );
    assert_eq!(list, ["z,y,x,body,html"]);
}

#[test]
fn a_sticky_box_is_where_the_scrolling_puts_it() {
    let html = "<div id=s style='height:100px;overflow:auto;position:relative'>
         <i style='height:60px'></i>
         <section style='height:200px'>
           <p id=h style='position:sticky;top:5px;height:20px;margin-bottom:10px'>h</p>
           <i style='height:180px' id=c></i></section>
         <i style='height:400px'></i></div>";
    let script = "for (const y of [0, 100, 240]) {
           s.scrollTop = y;
           const top = h.getBoundingClientRect().top;
           console.log([top, h.offsetTop, top < 0 ? '' : at(50, top + 10)].join());
         }";
    // The margin stays in the section too.
    assert_eq!(said(html, script), ["60,60,h", "5,105,h", "-10,230,"]);
}
