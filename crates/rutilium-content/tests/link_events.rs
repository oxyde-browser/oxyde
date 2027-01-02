//! `load` on links whose sheet arrived before the scripts ran, and on
//! `<link rel=preload>`.

use rutilium_content::Page;
use url::Url;

fn settle(page: &mut Page) {
    for _ in 0..6 {
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
}

fn page(html: &str) -> Page {
    Page::from_html(Url::parse("https://exemple.test/").expect("url"), html)
}

#[test]
fn a_static_link_fetched_before_the_scripts_hears_load() {
    let mut p = page(
        "<title>start</title>
         <link rel=stylesheet href=/a.css onload=\"document.title += ' load-a'\">
         <link rel=stylesheet href=/b.css onerror=\"document.title += ' error-b'\">
         <script>document.title += ' script';</script>",
    );
    // The loader answers before the scripts run.
    let pending = p.pending_stylesheets();
    assert_eq!(pending.len(), 2);
    assert!(p.set_stylesheet(&pending[0], "p { color: red }"));
    assert!(p.fail_stylesheet(&pending[1]));
    p.run_scripts();
    settle(&mut p);
    assert_eq!(p.title(), "start script load-a error-b");
    // Nothing is fired twice.
    settle(&mut p);
    assert_eq!(p.title(), "start script load-a error-b");
}

#[test]
fn a_preload_link_switched_to_a_stylesheet_on_load_is_requested() {
    let mut p = page(
        "<title>start</title>
         <link rel=preload as=style href=/late.css onload=\"this.onload = null; this.rel = 'stylesheet'\">
         <script>
           const link = document.createElement('link');
           link.rel = 'preload'; link.href = '/font.woff2';
           link.onload = () => { document.title += ' preload'; };
           document.head.appendChild(link);
         </script>",
    );
    assert!(p.pending_stylesheets().is_empty());
    p.run_scripts();
    settle(&mut p);
    assert_eq!(p.title(), "start preload");
    let pending = p.pending_stylesheets();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].path(), "/late.css");
}

#[test]
fn a_print_sheet_applies_once_its_media_becomes_all() {
    // The pattern that loads a sheet without holding back the first paint,
    // next to a sheet that is really meant for printing.
    let mut p = page(
        "<title>start</title><style>p { height: 10px; margin: 0 }</style>
         <link rel=stylesheet media=print href=/paper.css>
         <link rel=stylesheet media=print href=/late.css
               onload=\"note(); this.media = 'all'; note()\">
         <p id=p>x</p>
         <script>
           function note() { document.title += ' ' + document.getElementById('p').offsetHeight; }
         </script>",
    );
    let pending = p.pending_stylesheets();
    assert_eq!(pending.len(), 2, "a print sheet is fetched too");
    assert!(p.set_stylesheet(&pending[0], "p { height: 99px !important }"));
    assert!(p.set_stylesheet(&pending[1], "p { height: 30px }"));
    p.run_scripts();
    settle(&mut p);
    assert_eq!(p.title(), "start 10 30");
}

#[test]
fn a_script_turns_a_style_element_on_by_its_media() {
    let mut p = page(
        "<title>start</title><style>p { height: 10px; margin: 0 }</style>
         <style id=s media=print>p { height: 30px }</style><p id=p>x</p>
         <script>
           const height = () => document.getElementById('p').offsetHeight;
           const style = document.getElementById('s');
           document.title += ' ' + style.media + ' ' + height();
           style.media = 'all';
           document.title += ' ' + style.getAttribute('media') + ' ' + height();
         </script>",
    );
    p.run_scripts();
    assert_eq!(p.title(), "start print 10 all 30");
}

#[test]
fn imported_sheets_come_before_the_one_that_imports_them() {
    let mut p = page(
        "<title>start</title>
         <link rel=stylesheet href=/css/main.css onload=\"document.title += ' ' + note()\">
         <style>@import 'own.css'; @import 'paper.css' print;</style>
         <p id=p style='position: relative'>x</p>
         <script>
           const style = getComputedStyle(document.getElementById('p'));
           const note = () => ['width', 'height', 'marginTop', 'paddingTop', 'top']
             .map(name => parseInt(style[name])).join();
         </script>",
    );
    let paths = |p: &Page| -> Vec<String> {
        let pending = p.pending_stylesheets();
        pending.iter().map(|url| url.path().to_owned()).collect()
    };
    let give = |p: &mut Page, path: &str, css: &str| {
        let url = Url::parse("https://exemple.test/").expect("url");
        assert!(
            p.set_stylesheet(&url.join(path).expect("path"), css),
            "{path}"
        );
    };
    assert_eq!(paths(&p), ["/css/main.css", "/own.css", "/paper.css"]);
    give(
        &mut p,
        "/css/main.css",
        "@charset 'utf-8'; @layer low, high;
         @import url(a.css) layer(high); @import url('b.css') layer(low);
         @import 'c.css' supports(display: block) screen; @import 'no.css' supports(nope: 1);
         p { width: 30px } @import 'late.css';",
    );
    assert_eq!(
        paths(&p),
        [
            "/css/a.css",
            "/css/b.css",
            "/css/c.css",
            "/own.css",
            "/paper.css"
        ]
    );
    give(&mut p, "/css/a.css", "p { height: 11px; width: 1px }");
    give(&mut p, "/css/b.css", "p { height: 22px; width: 2px }");
    give(&mut p, "/own.css", "p { top: 7px }");
    give(&mut p, "/paper.css", "p { top: 9px !important }");
    p.run_scripts();
    settle(&mut p);
    assert_eq!(p.title(), "start", "c.css is not there yet");
    // A sheet that leads back to itself is not asked for again.
    give(
        &mut p,
        "/css/c.css",
        "@import 'main.css'; @import 'deep/d.css'; p { width: 3px; margin: 5px }",
    );
    assert_eq!(paths(&p), ["/css/deep/d.css"]);
    assert_eq!(p.title(), "start");
    give(&mut p, "/css/deep/d.css", "p { margin: 9px; padding: 6px }");
    assert!(paths(&p).is_empty());
    assert_eq!(p.title(), "start 30,11,5,6,7");
}
