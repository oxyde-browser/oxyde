//! Members that scripts call without checking that they exist.

use rutilium_content::Page;
use url::Url;

fn out(body: &str) -> String {
    let mut page = Page::from_html(
        Url::parse("https://exemple.test/").expect("url"),
        &format!(
            "<body><form id=f><my-field id=m></my-field></form><p id=h style='display:none'><b id=inner>x</b></p>\
             <p id=v style='visibility:hidden'>y</p><script>const seen = [];
             const show = () => document.body.setAttribute('data-out', seen.map(String).join(' '));
             (async () => {{ {body} }})().catch((e) => seen.push('threw ' + e.name + ': ' + e.message)).then(show);</script>"
        ),
    );
    page.run_scripts();
    for _ in 0..20 {
        let Some(due) = page.next_wake() else { break };
        page.tick(due);
    }
    let doc = page.document();
    let body = doc.find_html_element(doc.root(), "body").expect("body");
    doc.element(body)
        .and_then(|e| e.attr("data-out"))
        .unwrap_or("nothing was shown")
        .to_owned()
}

#[test]
fn a_custom_element_attaches_internals_once() {
    assert_eq!(
        out("class MyField extends HTMLElement {
               static formAssociated = true;
               constructor() { super(); this.internals = this.attachInternals(); }
             }
             customElements.define('my-field', MyField);
             const m = document.getElementById('m'), i = m.internals;
             seen.push(i instanceof ElementInternals, i.form === document.getElementById('f'), i.shadowRoot,
               i.validity.valid, i.willValidate, i.checkValidity(), i.states instanceof CustomStateSet);
             i.setFormValue('abc'); i.ariaLabel = 'Field'; i.states.add('open');
             i.setValidity({ valueMissing: true }, 'required');
             m.addEventListener('invalid', () => seen.push('invalid'));
             seen.push(i.validity.valid, i.validity.valueMissing, i.validationMessage, i.reportValidity(), i.states.has('open'));
             i.setValidity({});
             seen.push(i.validity.valid);
             try { m.attachInternals(); } catch (e) { seen.push(e.name); }
             try { document.body.attachInternals(); } catch (e) { seen.push(e.name); }
             try { new ElementInternals(); } catch (e) { seen.push(e.name); }
             m.attachShadow({ mode: 'open' }); seen.push(i.shadowRoot === m.shadowRoot);"),
        "true true null true true true true invalid false true required false true true \
         NotSupportedError NotSupportedError TypeError true"
    );
}

#[test]
fn unsupported_features_answer_instead_of_throwing() {
    assert_eq!(
        out("const b = document.body;
             b.setPointerCapture(1);
             seen.push(b.hasPointerCapture(1), b.hasPointerCapture(2));
             b.releasePointerCapture(1);
             seen.push(b.hasPointerCapture(1));
             try { document.createElement('i').setPointerCapture(1); } catch (e) { seen.push(e.name); }
             seen.push(b.checkVisibility(), document.getElementById('h').checkVisibility(),
               document.getElementById('inner').checkVisibility(), document.getElementById('v').checkVisibility(),
               document.getElementById('v').checkVisibility({ visibilityProperty: true }),
               document.createElement('i').checkVisibility());
             seen.push(document.execCommand('copy'), document.queryCommandSupported('copy'),
               document.fullscreenEnabled, document.fullscreenElement, await document.hasStorageAccess());
             await b.requestFullscreen().catch((e) => seen.push(e.name));
             seen.push(Notification.permission, await Notification.requestPermission());
             const n = new Notification('hello');
             await new Promise((resolve) => { n.onerror = () => { seen.push('refused'); resolve(); }; });"),
        "true false false InvalidStateError true false false true false false false false false null true \
         TypeError denied denied refused"
    );
}

#[test]
fn named_elements_follow_the_document() {
    // Each name is read three times: the answer may come from a walk of the
    // page, or from the list made at the second question.
    assert_eq!(
        out("const read = (on, name) => { const r = [1, 2, 3].map(() => on[name]);
               if (r[0] !== r[1] || r[1] !== r[2]) seen.push('unstable ' + name);
               return r[0] === undefined ? '-' : r[0].tagName + (r[0].title || ''); };
             const both = (...names) => seen.push(names.map((n) => read(window, n) + '/' + read(document, n)).join());
             const box = document.createElement('div'); document.body.append(box);
             both('zz');
             box.innerHTML = '<p id=zz title=1></p><img name=zz title=2><img id=only><img id=pic name=q>' +
               '<object id=ob></object><a name=zz></a><embed name=em>';
             both('zz', 'only', 'pic', 'q', 'ob', 'em');
             box.firstChild.id = 'yy'; both('zz', 'yy');
             box.prepend(box.lastChild); box.querySelector('img').remove(); both('zz', 'em');
             box.remove(); both('zz', 'ob');
             document.zz = { tagName: 'own' }; both('zz');"),
        "-/- P1/IMG2,IMG/-,IMG/IMG,IMG/IMG,OBJECT/OBJECT,EMBED/EMBED IMG2/IMG2,P1/- \
         -/-,EMBED/EMBED -/-,-/- -/own"
    );
}
