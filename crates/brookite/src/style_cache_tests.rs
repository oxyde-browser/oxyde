//! Styles computed with a cache are those computed without.

use std::sync::Arc;

use rutilium_dom::{Document, Namespace, NodeId};

use crate::animation::{Animator, ScriptAnimation};
use crate::container::ContainerSizes;
use crate::selector::PseudoElement;
use crate::style::{
    PARTIAL, StyleCache, StyleMap, compute_styles, compute_styles_at, compute_styles_cached,
};
use crate::stylesheet::{Stylesheet, Viewport, parse_stylesheet};

const VIEWPORT: Viewport = Viewport {
    width: 800.0,
    height: 600.0,
};

/// Rules of every kind that looks beyond the element it selects.
pub(crate) const SHEET: &str = "
    .a { color: red } .b .c { color: blue } .a > .b { width: 1px } #x .a { width: 2px }
    .a + p { margin-left: 1px } .b ~ .c { margin-left: 2px } .b ~ div .a { margin-left: 3px }
    p:first-child { height: 1px } div:last-child { height: 2px } :nth-child(2n+1) { top: 1px }
    span:only-child { top: 2px } p:nth-last-child(2) .c { top: 3px } p:first-of-type { left: 1px }
    div:last-of-type .a { left: 2px } :empty { right: 1px } div:empty + .c { right: 2px }
    .a:has(.b) { bottom: 1px } div:has(> .c) p { bottom: 2px } p:has(+ .a) { bottom: 3px }
    body:has(input:checked) .c { bottom: 4px } div:has(:empty) { bottom: 5px }
    :not(.a) > .c { min-width: 1px } :is(.b .a, #y) { min-width: 2px }
    p:not(.b .a, :first-child) { min-width: 3px } .c:not(:has(.a)) { min-width: 4px }
    [data-x] .c { min-height: 1px } [data-x='1'] + * { min-height: 2px } [class*=b] p { min-height: 3px }
    [title] { min-height: 4px } a:link .c { max-width: 9px } input:disabled { max-width: 8px }
    input:enabled ~ .a { max-width: 7px } fieldset:disabled .b { max-width: 6px }
    :lang(fr) { max-height: 9px } :lang(en) .a { max-height: 8px } :dir(rtl) { max-height: 7px }
    input:required + .b { padding: 1px } form:invalid .a { padding: 2px } input:invalid { padding: 3px }
    :focus { padding: 4px } div:focus-within .b { padding: 5px } dialog:modal + .c { padding: 6px }
    input:placeholder-shown { padding: 7px } input:read-only ~ p { padding: 8px }
    .a { --k: 3px } .b { --k: 4px } .c { border: var(--k) solid; font-size: 1.5em }
    .b > * { width: inherit; background-color: inherit } #x { font-size: 20px } #y { opacity: .5 }
    .a::before { content: 'a' attr(title); width: 2em } .b .c::after { content: 'c'; color: inherit }
    p:first-child::before { content: 'p' } .c { transition: opacity 1s }
    .b :has(.c) { z-index: 1 } .a > :last-child { z-index: 2 } :is(.a, .b .c):has(p) { z-index: 3 }
    .c :empty { z-index: 4 } .a.b > :focus-within { z-index: 5 } .a { &:first-child { order: 1 } .c & { order: 2 } }
    :where(.b, #x) + :is(p, .a) { order: 3 } .c .a > div > :not(:first-child) { order: 4 }
    div:has(.a + .b) { order: 5 } p:has(.a .c) { order: 6 } .a:has(:is(p, .c) > [title]) { order: 7 }
    span:has(input:has(+ p)) { order: 8 } .c:has(+ span) { order: 10 } #y:has(~ .b) { order: 11 } div:has(:focus) { order: 9 }
    .a:not(:has(.b)) .c { order: 12 } :is(.a:has(.c), #x) p { order: 13 } #x:has(:not(.a)) span { order: 14 }
    .b:has([title]:first-child) .a { order: 15 } .a:has(.b) .c:has(.a) { order: 16 } .a:has(.c) + p { order: 17 }
    div:not(:has(:not(:empty))) { order: 18 } .c:is(:has(.b), .a) > :has(:disabled) { order: 19 } *:has(.a:lang(fr)) { order: 20 }
    .a:focus .c { order: 21 } :focus ~ .b { order: 22 } .b:focus-within > .a { order: 23 } p:focus-within + .c { order: 24 }
    .a:not(:focus-within) .b { order: 25 } .c:modal p { order: 26 } .b:has(.a:focus-within) { order: 27 } .b :modal { order: 28 }
    :last-child .a { order: 29 } :first-child > .b { order: 30 } :only-child .c { order: 31 } .a:first-child ~ .b { order: 32 }
    :nth-child(2) .b { order: 33 } :nth-last-child(2) .a { order: 34 } .a + * .c { order: 35 } .b ~ * { order: 36 }
    p:last-of-type .b { order: 37 } span:first-of-type > .a { order: 38 } :nth-of-type(2) .c { order: 39 } p:only-of-type { order: 40 }
    .a:last-child ~ p { order: 41 } .c:not(:last-child) > * { order: 42 } .b:has(:last-child) { order: 43 } .b:has(> .a + .c) { order: 44 }
    .a + .b + .c { order: 45 } .a:nth-child(odd) + :last-child { order: 46 } :is(:disabled, .a) + .b { order: 47 }
    .a:hover { order: 48 } .b:hover .c { order: 49 } :hover > p { order: 50 } #x:hover + .a { order: 51 } div:hover ~ .b .a { order: 52 }
    .a:not(:hover) { order: 53 } .b:is(:hover, :active) > * { order: 54 } .a:has(.c:hover) { order: 55 } p:has(:active) .b { order: 56 }
    :is(.a:hover, .b:active) { order: 57 } .c:hover::before { content: 'h' } body:hover .a:active { order: 58 } .b:has(+ :hover) { order: 59 }
    :not(.a:hover) > span { order: 60 } .a:hover:not(.b) p { order: 61 }
    @media (min-width: 9000px) { .a .b { display: none } }
    @property --j { syntax: '<length>'; inherits: false; initial-value: 2px }
    .a { --j: 5px } .b { --j: inherit } * { letter-spacing: var(--j) }
";

/// A few rules of `sheet`: with all of them, some rule makes up for what
/// another one is forgotten for.
fn some_rules(sheet: &str, random: &mut Random) -> Stylesheet {
    let (mut kept, mut rule, mut depth) = (String::new(), String::new(), 0);
    for c in sheet.chars() {
        rule.push(c);
        depth += match c {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        if c == '}' && depth == 0 {
            if random.below(12) == 0 {
                // One time in two, in one of a few layers.
                let layer = ["a", "b", "b.a", "c"][random.below(4)];
                kept += &match random.below(6) {
                    0..3 => rule.clone(),
                    3 => format!("@layer c, {layer};{rule}"),
                    _ => format!("@layer {layer} {{ {rule} }}"),
                };
            }
            rule.clear();
        }
    }
    parse_stylesheet(&kept)
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).expect("in the test page")
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }
}

fn assert_same(doc: &Document, cached: &StyleMap, fresh: &StyleMap, step: &str) {
    for node in (0..doc.len()).filter_map(|i| doc.id_from_index(i)) {
        assert_eq!(cached.get(node), fresh.get(node), "{node:?} after {step}");
        for which in [PseudoElement::Before, PseudoElement::After] {
            assert_eq!(
                cached.pseudo(node, which),
                fresh.pseudo(node, which),
                "{node:?} {which:?} after {step}"
            );
        }
    }
}

/// One change taken at random; tells which.
fn mutate(doc: &mut Document, nodes: &mut Vec<NodeId>, random: &mut Random) -> String {
    const TAGS: [&str; 11] = [
        "p", "div", "span", "a", "input", "fieldset", "legend", "form", "table", "td", "slot",
    ];
    let node = nodes[random.below(nodes.len())];
    match random.below(15) {
        0..=2 => {
            let class = random.pick(&["", "a", "b", "c", "a b", "b c", "a c", "a b c"]);
            doc.set_attr(node, "class", class);
            format!("class {class:?} on {node:?}")
        }
        3 => {
            let id = random.pick(&["x", "y", "z"]);
            doc.set_attr(node, "id", id);
            format!("id {id} on {node:?}")
        }
        4..=5 => {
            let name = random.pick(&[
                "data-x",
                "title",
                "href",
                "disabled",
                "required",
                "value",
                "lang",
                "dir",
                "checked",
                "readonly",
                "placeholder",
                "slot",
                "name",
                "cellpadding",
                "width",
            ]);
            let value = random.pick(&["", "1", "fr", "en", "rtl", "ltr"]);
            doc.set_attr(node, name, value);
            format!("{name}={value:?} on {node:?}")
        }
        6 => {
            let name = random.pick(&[
                "class", "id", "data-x", "disabled", "lang", "style", "title",
            ]);
            doc.remove_attr(node, name);
            format!("no {name} on {node:?}")
        }
        7 => {
            let style = random.pick(&[
                "",
                "color: green",
                "font-size: 30px",
                "opacity: .2",
                "transform: translate(3px)",
                "width: 7px; --k: 9px",
            ]);
            doc.set_attr(node, "style", style);
            format!("style {style:?} on {node:?}")
        }
        8 => {
            let new = doc.create_element(random.pick(&TAGS), Namespace::Html, Vec::new());
            doc.set_attr(new, "class", random.pick(&["a", "b", "c", "b c"]));
            nodes.push(new);
            let before = doc.children(node).next().filter(|_| random.below(2) == 0);
            doc.insert_before(node, new, before);
            format!("{new:?} into {node:?}")
        }
        9 => {
            doc.detach(node);
            format!("{node:?} out")
        }
        10 | 11 => {
            let target = nodes[random.below(nodes.len())];
            if !doc.contains(node, target) {
                let before = doc.children(target).nth(random.below(3));
                doc.insert_before(target, node, before.filter(|b| *b != node));
            }
            format!("{node:?} moved to {target:?}")
        }
        12 => {
            let first = doc.children(node).find(|c| doc.text(*c).is_some());
            match first {
                Some(text) => doc.set_text(text, random.pick(&["", "t"])),
                None => doc.insert_text(node, None, "t"),
            }
            format!("text in {node:?}")
        }
        _ => {
            if random.below(2) == 0 {
                doc.set_focus(Some(node), 0);
            } else {
                let on = random.below(2) == 0;
                let states = rutilium_dom::STYLE_STATES;
                let state = [rutilium_dom::STATE_MODAL, states[0], states[1]][random.below(3)];
                doc.set_state(node, state, on);
            }
            format!("state of {node:?}")
        }
    }
}

#[test]
fn cached_styles_are_the_computed_ones() {
    for seed in 1..=200u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b><span class=c>t</span></p><p>u</p></div>\
             <form><input required><fieldset><legend><input></legend><input></fieldset></form>\
             <dialog></dialog><table><tr><td>c</table>",
        );
        let sheets = [
            some_rules(SHEET, &mut random),
            parse_stylesheet(".c .a { color: lime }"),
        ];
        let mut nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let mut cache = StyleCache::default();
        for step in 0..60 {
            let mut done = format!("seed {seed} step {step}:");
            for _ in 0..=random.below(4) {
                done += " ";
                done += &mutate(&mut doc, &mut nodes, &mut random);
            }
            // What is out of the tree is forgotten, now and then.
            if random.below(6) == 0 && nodes.iter().any(|n| doc.is_connected(*n)) {
                nodes.retain(|node| doc.is_connected(*node));
                doc.free_detached(&nodes.iter().copied().collect());
                done += " memory freed";
            }
            let fresh = compute_styles(&doc, &sheets, VIEWPORT);
            let cached = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
            assert_same(&doc, &cached, &fresh, &done);
        }
    }
}

/// Rules of a shadow tree.
const INNER: &str = "
    :host { color: red } :host(.a) { width: 1px } :host(.b) .c { width: 2px } :host(:dir(rtl)) p { width: 3px }
    :host(:first-child) .a { height: 1px } :host(:has(.c)) .b { height: 2px } :host([title]) > div { height: 3px }
    ::slotted(.a) { left: 1px } .b::slotted(p) { left: 2px } .c ::slotted(*) { left: 3px }
    ::slotted(:last-child) { top: 1px } slot { display: contents } .a > .b { top: 2px } p + slot { top: 3px }
    :host(:focus-within) .b { z-index: 3 } :host(:focus) .a { z-index: 4 } .a:focus-within p { z-index: 5 }
    :host(:hover) .a { z-index: 6 } :host(.a:hover) p { z-index: 7 } .b:hover ::slotted(p) { z-index: 8 } ::slotted(.a:hover) { z-index: 9 }
    :host.b :first-child { z-index: 1 } :host(.a) :has(.c) { z-index: 2 }
    .c::before { content: 'c' } #x .b { right: 1px }
";

#[test]
fn cached_styles_follow_shadow_trees() {
    for seed in 1..=200u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b>t</p><p slot=1>u</p></div>\
             <div><span class=c></span></div><p>v</p>",
        );
        let hosts: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("div")))
            .collect();
        let mut nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let mut sheets = vec![some_rules(SHEET, &mut random)];
        let inner = some_rules(INNER, &mut random);
        let mut cache = StyleCache::default();
        for step in 0..60 {
            let mut done = format!("seed {seed} step {step}:");
            // The shadow trees come one after the other.
            if step == 5 || step == 40 {
                let host = hosts[usize::from(step == 40)];
                let root = doc.attach_shadow(host, true).expect("in the test page");
                for (tag, class) in [("div", "b"), ("slot", "b"), ("p", "c"), ("slot", "a")] {
                    let node = doc.create_element(tag, Namespace::Html, Vec::new());
                    doc.set_attr(node, "class", class);
                    doc.append_child(root, node);
                    nodes.push(node);
                }
                sheets.push(Stylesheet {
                    scope: Some(root),
                    ..inner.clone()
                });
                done += " new shadow tree";
            }
            // One without a sheet of its own.
            if step == 20 {
                let host = nodes[random.below(nodes.len())];
                if !hosts.contains(&host)
                    && let Some(root) = doc.attach_shadow(host, true)
                {
                    let slot = doc.create_element("slot", Namespace::Html, Vec::new());
                    doc.append_child(root, slot);
                    nodes.push(slot);
                    done += &format!(" new shadow tree on {host:?}");
                }
            }
            for _ in 0..=random.below(4) {
                done += " ";
                done += &mutate(&mut doc, &mut nodes, &mut random);
            }
            let fresh = compute_styles(&doc, &sheets, VIEWPORT);
            let cached = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
            assert_same(&doc, &cached, &fresh, &done);
        }
    }
}

fn style_ptr(map: &StyleMap, node: NodeId) -> *const crate::ComputedStyle {
    Arc::as_ptr(map.get(node).expect("in the test page"))
}

#[test]
fn only_what_a_change_touches_is_computed_again() {
    let mut doc = rutilium_html::parse_document(
        "<!doctype html><body><div id=one><p>t</p></div><div id=two><p class=k>u</p></div>",
    );
    let find = |doc: &Document, name: &str| {
        doc.descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some(name)))
            .expect("in the test page")
    };
    let (one, two) = (find(&doc, "one"), find(&doc, "two"));
    let (first, second) = (
        doc.children(one).next().expect("in the test page"),
        doc.children(two).next().expect("in the test page"),
    );
    let sheets = [parse_stylesheet(
        ".on .k { color: red } p { color: inherit }",
    )];
    let mut cache = StyleCache::default();
    let start = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);

    // A transform is not inherited: the child keeps its very style.
    doc.set_attr(one, "style", "transform: translate(4px)");
    let moved = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
    assert_ne!(style_ptr(&start, one), style_ptr(&moved, one));
    assert_eq!(style_ptr(&start, second), style_ptr(&moved, second));
    // The child of `one` reads its parent's colour, which has not moved.
    assert_eq!(start.get(first), moved.get(first));

    // The class matters to `.k` elements below, and to them only.
    doc.set_attr(two, "class", "on");
    let on = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
    assert_eq!(
        on.get(second).expect("in the test page").color,
        crate::Color::rgb(255, 0, 0)
    );
    assert_eq!(style_ptr(&moved, first), style_ptr(&on, first));

    // Other sheets, or another window: nothing is kept.
    let other = [parse_stylesheet(".k { color: blue }")];
    let blue = compute_styles_cached(&doc, &other, VIEWPORT, None, &mut cache);
    assert_eq!(
        blue.get(second).expect("in the test page").color,
        crate::Color::rgb(0, 0, 255)
    );
    let none: [Stylesheet; 0] = [];
    let plain = compute_styles_cached(&doc, &none, VIEWPORT, None, &mut cache);
    assert_eq!(
        plain.get(second),
        compute_styles(&doc, &none, VIEWPORT).get(second)
    );
}

#[test]
fn a_copy_of_the_document_does_not_reuse_its_styles() {
    let mut doc = rutilium_html::parse_document("<!doctype html><body><p>t</p>");
    let p = doc
        .find_html_element(doc.root(), "p")
        .expect("in the test page");
    let sheets = [parse_stylesheet(".a { color: red } .b { color: blue }")];
    let mut cache = StyleCache::default();
    let mut copy = doc.clone();
    doc.set_attr(p, "class", "a");
    let _ = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
    copy.set_attr(p, "class", "b");
    let map = compute_styles_cached(&copy, &sheets, VIEWPORT, None, &mut cache);
    assert_eq!(
        map.get(p).expect("in the test page").color,
        crate::Color::rgb(0, 0, 255)
    );
}

/// Containers, and rules that ask about them.
const CONTAINERS: &str = "
    .a { container: one / inline-size } .b { container-type: size } .c { container-name: two one }
    #x { container: two / size } [title] { --k: yes } .b { --k: no } .c .a { --k: var(--w) }
    @container (width > 100px) { p { width: 1px } .c { container-type: size } }
    @container one (width < 200px) { .c { width: 2px } } @container two (height >= 5em) { * { width: 3px } }
    @container not (min-width: 150px) { .b { font-size: 30px } } @container two { span { height: 1px } }
    @container (100px <= width <= 200px) or (orientation: portrait) { .a { height: 2px } }
    @container (width > 50px) { @container two (height < 100px) { .b { height: 3px } } }
    @container style(--k: yes) { .c { top: 1px } } @container style(--k) { p { top: 2px; --w: yes } }
    @container (width > 5rem) and style(not (--k: no)) { .a { top: 3px } }
    @container (width > 100px) { .a::before { content: 'a'; width: 10cqw } }
    @container style(--k: yes) { .b::after { content: 'b' } } .c::after { content: 'c'; height: 5cqmin }
    .b > * { left: 10cqw } .c * { right: calc(1cqh + 1px) } #y { left: max(1cqi, 50px) } .a { font-size: 10cqw }
";

/// The cached styles are those of a first computation with the same sizes,
/// and the cache knows whether new sizes change them.
#[test]
fn cached_styles_follow_the_containers() {
    for seed in 1..=200u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b><span class=c>t</span></p><p>u</p></div>\
             <form><input required><fieldset><legend><input></legend></fieldset></form>\
             <div id=x><p><span>v</span></p></div>",
        );
        let sheets = [some_rules(SHEET, &mut random), parse_stylesheet(CONTAINERS)];
        let mut nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let mut cache = StyleCache::default();
        let mut sizes = ContainerSizes::new();
        for step in 0..40 {
            let mut done = format!("seed {seed} step {step}:");
            if step == 10 {
                let host = nodes[random.below(nodes.len())];
                if let Some(root) = doc.attach_shadow(host, true) {
                    let slot = doc.create_element("slot", Namespace::Html, Vec::new());
                    doc.append_child(root, slot);
                    nodes.push(slot);
                    done += &format!(" new shadow tree on {host:?}");
                }
            }
            for _ in 0..random.below(3) {
                done += " ";
                done += &mutate(&mut doc, &mut nodes, &mut random);
            }
            let fresh = |sizes: &ContainerSizes| {
                let mut cache = StyleCache::default();
                let none = StyleMap::default();
                assert!(!cache.containers_changed(&doc, &none, sizes.clone(), None));
                compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache)
            };
            let map = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
            assert_same(&doc, &map, &fresh(&sizes), &done);
            // The layout finds other sizes.
            for _ in 0..random.below(4) {
                let node = nodes[random.below(nodes.len())];
                done += &format!(" size of {node:?}");
                if random.below(4) == 0 {
                    sizes.remove(&node);
                } else {
                    let side = |random: &mut Random| [40.0, 120.0, 180.0, 300.0][random.below(4)];
                    sizes.insert(node, (side(&mut random), side(&mut random)));
                }
            }
            let changed = cache.containers_changed(&doc, &map, sizes.clone(), None);
            let map = if changed {
                compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache)
            } else {
                map
            };
            assert_same(&doc, &map, &fresh(&sizes), &done);
        }
    }
}

#[test]
fn transitions_run_on_kept_styles() {
    let mut doc = rutilium_html::parse_document("<!doctype html><body><p><b>t</b></p>");
    let p = doc
        .find_html_element(doc.root(), "p")
        .expect("in the test page");
    let b = doc
        .find_html_element(doc.root(), "b")
        .expect("in the test page");
    let sheets = [parse_stylesheet(
        "p { font-size: 10px; transition: font-size 1s linear } .big { font-size: 20px }",
    )];
    let mut cache = StyleCache::default();
    let mut animator = Animator::new();
    let mut at = |doc: &Document, now: f64| {
        let animation = Some((&mut animator, now));
        let map = compute_styles_cached(doc, &sheets, VIEWPORT, animation, &mut cache);
        (
            map.get(p).expect("in the test page").font_size,
            map.get(b).expect("in the test page").font_size,
        )
    };
    assert_eq!(at(&doc, 0.0), (10.0, 10.0));
    doc.set_attr(p, "class", "big");
    assert_eq!(at(&doc, 0.0), (10.0, 10.0));
    // The document does not change any more; time alone passes.
    assert_eq!(at(&doc, 500.0), (15.0, 15.0));
    assert_eq!(at(&doc, 2000.0), (20.0, 20.0));
}

#[test]
fn what_stands_between_siblings_counts_for_has() {
    let mut doc = rutilium_html::parse_document(
        "<!doctype html><body><p id=a></p><hr><p id=b></p><p id=c></p>",
    );
    let nodes: Vec<NodeId> = doc
        .descendants(doc.root())
        .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("p")))
        .collect();
    let between = doc
        .find_html_element(doc.root(), "hr")
        .expect("in the test page");
    let sheets = [parse_stylesheet("#a:has(+ #b) { top: 1px }")];
    let mut cache = StyleCache::default();
    let mut top = |doc: &Document| {
        let map = compute_styles_cached(doc, &sheets, VIEWPORT, None, &mut cache);
        map.get(nodes[0]).expect("in the test page").inset.top
    };
    assert_eq!(top(&doc), crate::Size::Auto);
    doc.detach(between);
    assert_eq!(top(&doc), crate::Size::Px(1.0));
    let body = doc.node(nodes[0]).parent.expect("in the test page");
    doc.insert_before(body, between, Some(nodes[1]));
    assert_eq!(top(&doc), crate::Size::Auto);
}

#[test]
fn a_slot_that_moves_changes_what_it_shows() {
    let mut doc = rutilium_html::parse_document("<!doctype html><body><div><p>t</p></div>");
    let host = doc
        .find_html_element(doc.root(), "div")
        .expect("in the test page");
    let slotted = doc
        .find_html_element(doc.root(), "p")
        .expect("in the test page");
    let root = doc.attach_shadow(host, true).expect("in the test page");
    let add = |doc: &mut Document, tag: &str| {
        let node = doc.create_element(tag, Namespace::Html, Vec::new());
        doc.append_child(root, node);
        node
    };
    let (around, slot) = (add(&mut doc, "div"), add(&mut doc, "slot"));
    doc.set_attr(around, "class", "c");
    let sheets = [Stylesheet {
        scope: Some(root),
        ..parse_stylesheet(".c ::slotted(*) { left: 3px }")
    }];
    let mut cache = StyleCache::default();
    let mut left = |doc: &Document| {
        let map = compute_styles_cached(doc, &sheets, VIEWPORT, None, &mut cache);
        map.get(slotted).expect("in the test page").inset.left
    };
    assert_eq!(left(&doc), crate::Size::Auto);
    doc.append_child(around, slot);
    assert_eq!(left(&doc), crate::Size::Px(3.0));
}

#[test]
fn a_change_of_the_media_of_a_sheet_is_seen() {
    let doc = rutilium_html::parse_document("<!doctype html><body><p class=a>t</p>");
    let sheet = parse_stylesheet("p { color: red } .a::before { content: 'x' }");
    let mut cache = StyleCache::default();
    for media in ["print", "all", "(max-width: 1px)", "screen", "print"] {
        let sheets = [Stylesheet {
            media: crate::stylesheet::parse_media_list(&crate::syntax::tokenize(media)),
            ..sheet.clone()
        }];
        let fresh = compute_styles(&doc, &sheets, VIEWPORT);
        let cached = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
        assert_same(&doc, &cached, &fresh, media);
    }
}

/// A sheet comes, goes, or is replaced: what the others give is kept, and
/// the result is still the one of a computation from scratch.
#[test]
fn a_registered_property_reaches_every_element() {
    let doc = rutilium_html::parse_document("<p id=p><b id=b>x</b>");
    let b = doc.find_html_element(doc.root(), "b").expect("b");
    let base = parse_stylesheet("* { width: var(--w) } p { --w: 3px }");
    let rule = |initial: &str, media: &str| {
        parse_stylesheet(&format!(
            "@media {media} {{ @property --w {{ syntax: '<length>'; inherits: false; \
             initial-value: {initial} }} }}"
        ))
    };
    let mut cache = StyleCache::default();
    let mut width = |sheets: &[Stylesheet]| {
        let styles = compute_styles_cached(&doc, sheets, VIEWPORT, None, &mut cache);
        assert_same(
            &doc,
            &styles,
            &compute_styles(&doc, sheets, VIEWPORT),
            "sheets",
        );
        styles.get(b).expect("style").width
    };
    let px = crate::Size::Px;
    assert_eq!(width(std::slice::from_ref(&base)), px(3.0));
    assert_eq!(width(&[base.clone(), rule("7px", "all")]), px(7.0));
    assert_eq!(width(&[base.clone(), rule("9px", "all")]), px(9.0));
    assert_eq!(width(&[base.clone(), rule("9px", "print")]), px(3.0));
}

#[test]
fn cached_styles_follow_the_sheets() {
    for seed in 1..=300u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b>t</p><p slot=1>u</p></div>\
             <div><span class=c></span></div><p>v</p>",
        );
        let hosts: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("div")))
            .collect();
        let mut nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let mut scopes = vec![None];
        let mut sheets = vec![some_rules(SHEET, &mut random)];
        let mut cache = StyleCache::default();
        for step in 0..60 {
            let mut done = format!("seed {seed} step {step}:");
            if step == 5 || step == 30 {
                let host = hosts[usize::from(step == 30)];
                let root = doc.attach_shadow(host, true).expect("in the test page");
                for (tag, class) in [("div", "b"), ("slot", "b"), ("p", "c"), ("slot", "a")] {
                    let node = doc.create_element(tag, Namespace::Html, Vec::new());
                    doc.set_attr(node, "class", class);
                    doc.append_child(root, node);
                    nodes.push(node);
                }
                scopes.push(Some(root));
                done += " new shadow tree";
            }
            for _ in 0..random.below(3) {
                done += " ";
                done += &mutate(&mut doc, &mut nodes, &mut random);
            }
            for _ in 0..random.below(3) {
                let at = random.below(sheets.len() + 1);
                let scope = scopes[random.below(scopes.len())];
                let rules = if scope.is_some() { INNER } else { SHEET };
                match random.below(6) {
                    0..=2 => {
                        let sheet = some_rules(rules, &mut random);
                        sheets.insert(at, Stylesheet { scope, ..sheet });
                        done += &format!(" sheet {at} in");
                    }
                    3 if at < sheets.len() => {
                        sheets.remove(at);
                        done += &format!(" sheet {at} out");
                    }
                    4 if at < sheets.len() => {
                        // The same rules a second time.
                        sheets.push(sheets[at].clone());
                        done += &format!(" sheet {at} again");
                    }
                    5 if at < sheets.len() => {
                        sheets.swap(0, at);
                        done += &format!(" sheet {at} first");
                    }
                    _ => {}
                }
            }
            let fresh = compute_styles(&doc, &sheets, VIEWPORT);
            let cached = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
            assert_same(&doc, &cached, &fresh, &done);
        }
    }
}

#[test]
fn a_new_sheet_only_counts_for_what_it_reaches() {
    let doc = rutilium_html::parse_document("<!doctype html><body><p>t</p><p class=k>u</p>");
    let found: Vec<NodeId> = doc
        .descendants(doc.root())
        .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("p")))
        .collect();
    let mut sheets = vec![parse_stylesheet("p { margin: 1px }")];
    let mut cache = StyleCache::default();
    let start = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
    sheets.push(parse_stylesheet(".k { color: blue }"));
    let after = compute_styles_cached(&doc, &sheets, VIEWPORT, None, &mut cache);
    assert_eq!(style_ptr(&start, found[0]), style_ptr(&after, found[0]));
    assert_eq!(
        after.get(found[1]).expect("in the test page").color,
        crate::Color::rgb(0, 0, 255)
    );
}

/// Effects that start, stop and replace one another with the classes.
const MOVING: &str = "
    @keyframes grow { from { width: 1px } to { width: 9px; color: red } }
    @keyframes fade { from { opacity: 0 } 50% { opacity: .3 } }
    .a { transition: width 40ms, color 30ms 10ms; width: 30px } .b { animation: grow 50ms 2 }
    .c { animation: fade 30ms infinite alternate; font-size: 20px } .b .c { transition: all 20ms }
    p { transition: font-size 25ms; width: 3em } .a .c { animation: none } #x { animation: grow 20ms forwards }
    .a > * { width: 50px; color: blue } .b::before { content: 'b'; width: 2em }
";

#[test]
fn animated_styles_computed_on_a_few_elements_are_the_full_ones() {
    PARTIAL.with(|count| count.set(0));
    for seed in 1..=200u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b><span class=c>t</span></p><p>u</p></div>\
             <form><input required><fieldset><legend><input></legend></fieldset></form>\
             <div id=x><p><span>v</span></p></div>",
        );
        let sheets = [some_rules(SHEET, &mut random), parse_stylesheet(MOVING)];
        let mut nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let mut cache = StyleCache::default();
        let (mut kept, mut full) = (Animator::default(), Animator::default());
        let mut now = 0.0;
        for step in 0..60 {
            let mut done = format!("seed {seed} step {step}:");
            // A script builds an element, and may not show it at once.
            if random.below(4) == 0 {
                doc.create_element("p", Namespace::Html, Vec::new());
            }
            for _ in 0..random.below(3) {
                done += " ";
                done += &mutate(&mut doc, &mut nodes, &mut random);
            }
            let passed = [0.0, 3.0, 11.0, 30.0][random.below(4)];
            now += passed;
            let cached =
                compute_styles_cached(&doc, &sheets, VIEWPORT, Some((&mut kept, now)), &mut cache);
            let fresh = compute_styles_at(&doc, &sheets, VIEWPORT, &mut full, now);
            assert_same(&doc, &cached, &fresh, &done);
            // While time stands still, an effect that ends still counts: one
            // more frame tells.
            for (kept, full) in [
                (kept.needs_frames(), full.needs_frames()),
                (kept.is_effective(), full.is_effective()),
            ] {
                assert!(kept == full || (kept && passed == 0.0), "{done}");
            }
            let sorted = |animator: &mut Animator| {
                let events = animator.take_events();
                let mut events: Vec<_> = events.iter().map(|e| format!("{e:?}")).collect();
                events.sort();
                events
            };
            assert_eq!(sorted(&mut kept), sorted(&mut full), "{done}");
        }
    }
    let partial = PARTIAL.with(std::cell::Cell::get);
    assert!(partial > 2_000, "{partial} computations on a few elements");
}

#[test]
fn a_hidden_slot_that_leaves_gives_its_place_to_the_next() {
    let mut doc = rutilium_html::parse_document("<!doctype html><body><div><p>t</p></div>");
    let find = |doc: &Document, name: &str| {
        doc.descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|e| e.is_html(name)))
            .expect("element")
    };
    let (host, shown) = (find(&doc, "div"), find(&doc, "p"));
    let root = doc.attach_shadow(host, true).expect("shadow tree");
    let add = |doc: &mut Document, parent, tag| {
        let node = doc.create_element(tag, Namespace::Html, Vec::new());
        doc.append_child(parent, node);
        node
    };
    // What this one holds is not shown: its own shadow tree has no slot.
    let inner = add(&mut doc, root, "section");
    doc.attach_shadow(inner, true).expect("shadow tree");
    let held = add(&mut doc, inner, "div");
    let first = add(&mut doc, held, "slot");
    add(&mut doc, root, "slot");
    let mut cache = StyleCache::default();
    let map = compute_styles_cached(&doc, &[], VIEWPORT, None, &mut cache);
    assert!(map.get(shown).is_none(), "the first slot takes it, hidden");
    doc.detach(first);
    let map = compute_styles_cached(&doc, &[], VIEWPORT, None, &mut cache);
    assert!(map.get(shown).is_some());
    assert_same(&doc, &map, &compute_styles(&doc, &[], VIEWPORT), "slot out");
}

#[test]
fn cached_styles_follow_the_animations_of_scripts() {
    for seed in 1..=100u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut doc = rutilium_html::parse_document(
            "<!doctype html><body><div class=a><p class=b><span class=c>t</span></p><p>u</p></div>\
             <div class=b><p class=a><span>v</span></p></div>",
        );
        let sheets = [
            some_rules(SHEET, &mut random),
            parse_stylesheet("p { transition: color 90ms } span { opacity: inherit }"),
        ];
        let nodes: Vec<NodeId> = doc
            .descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| !e.is_html("html")))
            .collect();
        let (mut cached, mut fresh) = (Animator::new(), Animator::new());
        let mut cache = StyleCache::default();
        let (mut now, mut ids) = (0.0, Vec::new());
        for step in 0..80 {
            // Most of the time, a task goes on and its time stands still.
            if random.below(4) == 0 {
                now += 20.0;
            }
            let node = nodes[random.below(nodes.len())];
            let spec = ScriptAnimation {
                frames: vec![
                    (0.0, "opacity: 0; color: red".to_owned()),
                    (1.0, "opacity: 1; color: blue".to_owned()),
                ],
                duration: [0.0, 50.0, 100.0][random.below(3)],
                delay: 0.0,
                iterations: 1.0,
                direction: "normal".to_owned(),
                fill: random.pick(&["none", "both"]).to_owned(),
                easing: "linear".to_owned(),
            };
            let id = ids.get(random.below(ids.len() + 1)).copied();
            let (action, to) = (random.below(8), [0.0, 30.0, 200.0][random.below(3)]);
            for animator in [&mut cached, &mut fresh] {
                match (action, id) {
                    (0 | 1, _) => {
                        let id = animator.add_script_animation(node, &spec, now);
                        ids.extend(id.ok().filter(|id| !ids.contains(id)));
                    }
                    (2, Some(id)) => _ = animator.seek_script_animation(id, to, now),
                    (3, Some(id)) => _ = animator.cancel_script_animation(id),
                    (4, Some(id)) => _ = animator.pause_script_animation(id, now),
                    (5, Some(id)) => _ = animator.play_script_animation(id, now),
                    (6, Some(id)) => _ = animator.finish_script_animation(id, now),
                    _ => {}
                }
                animator.advance_script_animations(now);
            }
            if action == 7 {
                doc.set_attr(node, "class", random.pick(&["a", "b", "c", ""]));
            }
            let plain = compute_styles_at(&doc, &sheets, VIEWPORT, &mut fresh, now);
            let kept = Some((&mut cached, now));
            let kept = compute_styles_cached(&doc, &sheets, VIEWPORT, kept, &mut cache);
            let step = format!("seed {seed} step {step} action {action} {node:?} at {now}");
            assert_same(&doc, &kept, &plain, &step);
        }
    }
}
