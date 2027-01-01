//! What a page puts on an element or on its prototype goes before what the
//! engine would serve under the same name, and a copied component is alive.

use rutilium_content::Page;
use url::Url;

fn run(script: &str) -> String {
    let html = format!(
        "<body><p id='log'></p><script>
           const seen = [];
           try {{ {script} }} catch (error) {{ seen.push('ERROR ' + error); }}
           document.getElementById('log').textContent = seen.map(String).join(' ');
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://example.test/").expect("url"), &html);
    page.run_scripts();
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("log"))
        .expect("log");
    doc.text_content(node)
}

#[test]
fn a_name_the_interface_does_not_have_is_free() {
    assert_eq!(
        run("const div = document.createElement('div'), value = {};
             for (const name of ['data', 'value', 'type', 'name', 'href', 'src', 'alt', 'rel']) {
               seen.push(name in div);
               div[name] = value;
               seen.push(div[name] === value);
             }
             seen.push(div.attributes.length);"),
        format!("{}0", "false true ".repeat(8))
    );
}

#[test]
fn an_interface_keeps_its_reflected_attributes() {
    assert_eq!(
        run("const input = document.createElement('input');
             input.type = 'radio'; input.name = 'n'; input.value = 'v'; input.title = 't';
             const link = document.createElement('a');
             link.href = '/x'; link.rel = 'next'; link.target = '_top';
             const text = document.createTextNode('a'), comment = document.createComment('b');
             text.data = 'c'; comment.data = 'd';
             seen.push(input.outerHTML, link.outerHTML, link.href, text.data, comment.data);"),
        "<input type=\"radio\" name=\"n\" value=\"v\" title=\"t\"> \
         <a href=\"/x\" rel=\"next\" target=\"_top\"></a> https://example.test/x c d"
    );
}

#[test]
fn accessors_of_a_component_built_from_a_function_are_called() {
    // Classes compiled to functions, as in many component libraries.
    assert_eq!(
        run(
            "function Card() { return Reflect.construct(HTMLElement, [], new.target); }
             Card.prototype = Object.create(HTMLElement.prototype, {
               constructor: { value: Card },
               title: { get() { return this.kept; }, set(v) { this.kept = v; } },
             });
             customElements.define('x-card', Card);
             const card = document.createElement('x-card'), value = {};
             card.title = value;
             card.id = 'c'; card.textContent = 'inside'; card.hidden = true;
             seen.push(card.title === value, card.getAttribute('title'), card.outerHTML);"
        ),
        "true null <x-card id=\"c\" hidden=\"\">inside</x-card>"
    );
}

#[test]
fn accessors_of_a_replaced_prototype_are_called() {
    // What a shadow tree polyfill does to a fragment.
    assert_eq!(
        run("function Root() {}
             Root.prototype = Object.create(DocumentFragment.prototype, {
               textContent: { get() { return 'mine'; }, set(v) { this.kept = v; } },
             });
             const fragment = document.createDocumentFragment();
             fragment.__proto__ = Root.prototype;
             fragment.textContent = 'a';
             fragment.appendChild(document.createElement('b'));
             seen.push(fragment.textContent, fragment.kept, fragment.childNodes.length,
               fragment.firstChild.localName, fragment instanceof Root);"),
        "mine a 1 b true"
    );
}

#[test]
fn a_copied_component_is_upgraded_while_detached() {
    assert_eq!(
        run("customElements.define('x-e', class extends HTMLElement {
               constructor() { super(); this.made = true; }
             });
             const made = (root) => root.querySelector('x-e').made;
             const template = document.createElement('template');
             template.innerHTML = '<div><x-e></x-e></div>';
             seen.push(made(document.importNode(template.content, true)));
             // The document of a template content has no registry.
             seen.push(made(template.content.cloneNode(true)));
             const outer = document.createElement('div');
             outer.appendChild(document.createElement('x-e'));
             seen.push(made(outer.cloneNode(true)));
             const nested = document.createElement('template');
             nested.innerHTML = '<div><template><x-e></x-e></template></div>';
             const copy = document.importNode(nested.content, true);
             seen.push(made(copy.querySelector('template').content));"),
        "true undefined true undefined"
    );
}

#[test]
fn document_all_is_there_and_says_it_is_not() {
    assert_eq!(
        run("const all = document.all, nothing = undefined;
             seen.push(typeof all, all ? 'yes' : 'no', !all, Boolean(all), all == null, all === undefined);
             // What a page compares a missing value with.
             seen.push(nothing === document.all, all === document.all, 'all' in document);"),
        "undefined no true false true false false true true"
    );
}

#[test]
fn document_all_is_a_live_collection() {
    assert_eq!(
        run("const all = document.all, before = all.length;
             const added = document.createElement('i');
             added.id = 'late';
             document.body.appendChild(added);
             seen.push(all.length - before, all[0].localName, all.item(1).localName);
             seen.push(all.late === added, all.namedItem('late') === added, all.item('late') === added);
             seen.push(all.item(9999), all.item(), Array.from(all).length === all.length);
             seen.push(Object.prototype.toString.call(all), all instanceof HTMLAllCollection);"),
        "1 html head true true true   true [object HTMLAllCollection] true"
            .replace("   ", " null null ")
    );
}

#[test]
fn the_computed_size_is_that_of_the_box_that_box_sizing_names() {
    assert_eq!(
        run("for (const sizing of ['border-box', 'content-box']) {
               const box = document.createElement('div');
               box.style.cssText = 'width:100px;height:50px;padding:5px;border:1px solid;box-sizing:' + sizing;
               document.body.appendChild(box);
               const style = getComputedStyle(box);
               seen.push(style.width, style.height, box.offsetWidth);
             }"),
        "100px 50px 100 100px 50px 112"
    );
}

#[test]
fn each_corner_of_a_box_has_its_computed_radius() {
    assert_eq!(
        run("const box = document.createElement('div');
             document.body.appendChild(box);
             const style = getComputedStyle(box);
             for (const css of [
                 'border-radius: 1px 2px 3px',
                 'border-radius: 50% / 10px',
                 'border-radius: 8px; border-top-right-radius: 0; border-end-start-radius: 4px 5px',
                 'border-radius: 8px; border-radius: 1px 2px 3px 4px 5px; border-top-left-radius: -1px',
             ]) {
               box.style.cssText = css;
               seen.push(style.borderRadius, '|', style.borderTopLeftRadius, style.borderTopRightRadius,
                 style.borderBottomRightRadius, style.borderBottomLeftRadius, ';');
             }"),
        "1px 2px 3px | 1px 2px 3px 2px ; \
         50% / 10px | 50% 10px 50% 10px 50% 10px 50% 10px ; \
         8px 0px 8px 4px / 8px 0px 8px 5px | 8px 0px 8px 4px 5px ; \
         8px | 8px 8px 8px 8px ;"
    );
}
