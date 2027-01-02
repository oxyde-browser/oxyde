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
        // At the same `z-index`, the order of the document counts, and not
        // that of the boxes: `x` is laid out with the page, after the rest.
        (
            "<div style='height:40px'><section id=x class='a top'></section></div>
             <i id=y class=a style='position:relative;top:-40px'></i>",
            "y",
        ),
        (
            "<i id=y class=a style='position:relative'></i>
             <section><i id=x class='a top'></i></section>",
            "x",
        ),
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

#[test]
fn a_style_that_moves_nothing_changes_what_takes_the_pointer() {
    let html = "<i id=x class=a></i><i id=y class='a top'></i>";
    let script = "const say = () => console.log(at(10, 10));
         say(); y.style.pointerEvents = 'none'; say(); y.style.pointerEvents = ''; say();
         y.style.visibility = 'hidden'; say(); y.style.visibility = ''; say();";
    assert_eq!(said(html, script), ["y", "x", "y", "x", "y"]);
}

#[test]
fn generated_content_is_that_of_its_element_when_the_document_grows() {
    let html = "<style>b::before, p::after { content: 'generated' }</style>
         <p id=y><b id=x></b></p><i id=z class=a></i>";
    let script = "const y0 = y.getBoundingClientRect(), say = () => {
           const loose = made.filter(e => e.getBoundingClientRect().width > 0).length;
           console.log(at(5, y0.top + 5), loose);
         }, made = [];
         const grow = () => { for (let n = 0; n < 400; n++) made.push(document.createElement('u')); };
         say(); grow(); say(); z.style.color = 'red'; say(); grow();
         z.style.height = '50px'; say(); scrollTo(0, 1); scrollTo(0, 0); say();";
    assert_eq!(said(html, script), ["x 0"; 5]);
}
