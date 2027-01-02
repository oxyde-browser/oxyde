//! `disabled` on style sheets and on the elements that bring them, and the
//! parent that the offsets of a cell are read from.

use rutilium_content::Page;
use url::Url;

#[test]
fn scripts_turn_sheets_off_and_on() {
    let base = Url::parse("https://example.org/").expect("address");
    let mut page = Page::from_html(
        base,
        "<title></title>
         <link id=a rel=stylesheet href=/a.css>
         <link id=b rel=stylesheet href=/b.css disabled>
         <style id=c>p { width: 5px }</style><p id=p></p>
         <table><td id=d><td id=e style='position:relative'></table>
         <script>
           const seen = () => document.title += ' ' + p.offsetHeight + 'x' + p.offsetWidth
           + '/' + document.styleSheets.length;
           seen(); a.sheet.disabled = true; seen(); a.sheet.disabled = false; seen();
           c.disabled = true; document.title += p.offsetWidth === 5; c.disabled = false; seen();
           a.disabled = true; seen();
           document.title += ` ${d.offsetParent.tagName} ${e.offsetParent.tagName}`;
         </script>",
    );
    let pending = page.pending_stylesheets();
    assert_eq!(pending.len(), 1, "a sheet turned off is not fetched");
    assert!(page.set_stylesheet(&pending[0], "p { height: 9px }"));
    page.run_scripts();
    assert_eq!(
        page.title(),
        "9x5/2 0x5/2 9x5/2false 9x5/2 0x5/1 TABLE BODY"
    );
}
