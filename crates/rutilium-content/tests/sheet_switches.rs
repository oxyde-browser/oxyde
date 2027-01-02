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

#[test]
fn a_link_turned_on_again_or_changed_has_a_new_sheet_and_hears_of_it() {
    let base = Url::parse("https://example.org/").expect("address");
    let mut page = Page::from_html(
        base,
        "<title></title><link id=a rel=stylesheet href=/a.css><p id=p></p>
         <script>
           const link = a;
           link.onload = () => { document.title += ' load' + p.offsetHeight; next(); };
           const steps = [
             () => { a.disabled = true; a.disabled = false; },
             () => { a.sheet.disabled = true; a.href = '/b.css'; },
             () => { a.sheet.disabled = true; const up = link.parentNode; link.remove(); up.append(link); },
           ];
           const next = () => steps.shift()?.();
         </script>",
    );
    let sheets = ["p { height: 1px }", "p { height: 2px }"];
    assert!(page.set_stylesheet(&page.pending_stylesheets()[0], sheets[0]));
    page.run_scripts();
    for _ in 0..12 {
        if let Some(url) = page.pending_stylesheets().first() {
            assert!(url.path() == "/b.css" && page.set_stylesheet(url, sheets[1]));
        }
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
    assert_eq!(page.title(), "load1 load1 load2 load2");
}
