//! Tests croisés entre la page et une extension WebAssembly (issue #84) :
//! ce que l'extension modifie par le DOM core, les scripts de la page le
//! voient comme s'ils l'avaient fait eux-mêmes.
//!
//! Chaque scénario est joué deux fois sur la même page : une fois avec les
//! mutations faites par un script, une fois avec les mêmes mutations
//! faites par l'extension, chacune dans une tâche de l'hôte. Le journal
//! que la page tient (rappels, observateurs, lectures) doit être le même.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use rutilium_content::Page;
use rutilium_dom::{Document, NodeId};
use rutilium_ext::{Access, Capabilities, Extension, Limits};
use url::Url;

/// L'extension d'essai. `garder` retient un nœud ; les autres exports
/// agissent sur lui.
const EXTENSION: &str = r#"
    (module
      (import "rutilium_dom" "create_element" (func $create (param i32 i32) (result i64)))
      (import "rutilium_dom" "append_child" (func $append (param i64 i64) (result i32)))
      (import "rutilium_dom" "set_attribute" (func $set (param i64 i32 i32 i32 i32) (result i32)))
      (import "rutilium_dom" "remove" (func $remove (param i64) (result i32)))
      (import "rutilium_dom" "release" (func $release (param i64) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "x-temoin")
      (data (i32.const 16) "etat")
      (data (i32.const 32) "neuf")
      (data (i32.const 48) "span")
      (global $zone (mut i64) (i64.const 0))
      (func (export "garder") (param i64) (global.set $zone (local.get 0)))
      ;; Crée <x-temoin etat="neuf"> et l'ajoute à la fin de la zone.
      (func (export "ajouter_temoin") (local $el i64)
        (local.set $el (call $create (i32.const 0) (i32.const 8)))
        (if (call $set (local.get $el) (i32.const 16) (i32.const 4) (i32.const 32) (i32.const 4))
          (then unreachable))
        (if (call $append (global.get $zone) (local.get $el)) (then unreachable))
        (if (call $release (local.get $el)) (then unreachable)))
      ;; Ajoute <span> à la fin de la zone.
      (func (export "ajouter_span") (local $el i64)
        (local.set $el (call $create (i32.const 48) (i32.const 4)))
        (if (call $append (global.get $zone) (local.get $el)) (then unreachable))
        (if (call $release (local.get $el)) (then unreachable)))
      ;; Déplace le nœud reçu à la fin de la zone.
      (func (export "adopter") (param i64)
        (if (call $append (global.get $zone) (local.get 0)) (then unreachable))
        (if (call $release (local.get 0)) (then unreachable)))
      ;; Retire le nœud reçu de son parent.
      (func (export "retirer") (param i64)
        (if (call $remove (local.get 0)) (then unreachable))
        (if (call $release (local.get 0)) (then unreachable))))
"#;

/// Une mutation du scénario : le script qui la fait, et la même par
/// l'extension (export, et le nœud à lui passer s'il en prend un).
struct Step {
    script: &'static str,
    export: &'static str,
    node: Option<fn(&Document) -> NodeId>,
}

/// Le premier enfant de `#zone`.
fn first_in_zone(doc: &Document) -> NodeId {
    doc.children(by_id(doc, "zone")).next().expect("zone vide")
}

fn by_id(doc: &Document, id: &str) -> NodeId {
    doc.descendants(doc.root())
        .find(|node| doc.get_attribute(*node, "id") == Some(id))
        .unwrap_or_else(|| panic!("pas de nœud #{id}"))
}

fn page(html: &str) -> Page {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    page
}

/// Le journal de la page : le texte de `#journal`.
fn journal(page: &Page) -> String {
    let doc = page.document();
    doc.text_content(by_id(doc, "journal"))
}

/// L'arbre sous `#zone`, noms d'éléments et attributs.
fn outline(doc: &Document, node: NodeId, out: &mut String) {
    if let Some(element) = doc.element(node) {
        out.push('<');
        out.push_str(&element.name);
        for name in ["id", "etat"] {
            if let Some(value) = doc.get_attribute(node, name) {
                out.push_str(&format!(" {name}={value}"));
            }
        }
        out.push('>');
    }
    for child in doc.children(node) {
        // Chaque enfant connaît son parent : l'arbre est cohérent.
        assert_eq!(doc.node(child).parent, Some(node));
        outline(doc, child, out);
    }
    if doc.element(node).is_some() {
        out.push_str("</>");
    }
}

fn zone(page: &Page) -> String {
    let doc = page.document();
    let mut out = String::new();
    outline(doc, by_id(doc, "zone"), &mut out);
    out
}

/// Joue `steps` par des scripts, puis par l'extension, vérifie que la page
/// a tenu le même journal et que l'arbre est le même, et les rend.
fn both_ways(html: &str, steps: &[Step]) -> (String, String) {
    // Par des scripts : chaque mutation est un script de plus, donc une
    // tâche suivie de son point de contrôle.
    let mut with_scripts = html.to_owned();
    for step in steps {
        with_scripts.push_str(&format!("<script>{}</script>", step.script));
    }
    let by_script = page(&with_scripts);

    // Par l'extension : chaque mutation est une tâche de l'hôte.
    let mut by_wasm = page(html);
    let wasm = wat::parse_str(EXTENSION).expect("module d'essai");
    let extension = Arc::new(Mutex::new(
        Extension::load(&wasm, Limits::default(), Capabilities::DOM).expect("chargement"),
    ));
    {
        let extension = Arc::clone(&extension);
        by_wasm.queue_task(move |doc| {
            let zone = by_id(doc, "zone");
            let mut extension = extension.lock().expect("verrou");
            assert_eq!(
                extension.call_on(doc, Access::ReadWrite, "garder", zone),
                Ok(())
            );
        });
    }
    for step in steps {
        let extension = Arc::clone(&extension);
        let (export, node) = (step.export, step.node);
        by_wasm.queue_task(move |doc| {
            let mut extension = extension.lock().expect("verrou");
            let outcome = match node {
                Some(find) => {
                    let node = find(doc);
                    extension.call_on(doc, Access::ReadWrite, export, node)
                }
                None => extension.call(doc, Access::ReadWrite, export),
            };
            assert_eq!(outcome, Ok(()), "export {export}");
        });
    }
    by_wasm.tick(Instant::now());

    let (journal_wasm, zone_wasm) = (journal(&by_wasm), zone(&by_wasm));
    assert_eq!(journal(&by_script), journal_wasm, "journal de la page");
    assert_eq!(zone(&by_script), zone_wasm, "arbre");
    // L'extension n'a gardé que la zone.
    assert_eq!(extension.lock().expect("verrou").handles(), 1);
    (journal_wasm, zone_wasm)
}

/// Le début de chaque page : un journal, et de quoi y écrire.
const HEAD: &str = "<body><p id='journal'></p><script>
    const journal = document.getElementById('journal');
    const noter = (...mots) => { journal.textContent += mots.join(' ') + ';'; };
    const zone = () => document.getElementById('zone');
  </script>";

const ADD_WITNESS: Step = Step {
    script: "{ const t = document.createElement('x-temoin'); \
             t.setAttribute('etat', 'neuf'); zone().append(t); }",
    export: "ajouter_temoin",
    node: None,
};

const ADD_SPAN: Step = Step {
    script: "zone().append(document.createElement('span'));",
    export: "ajouter_span",
    node: None,
};

const REMOVE_FIRST: Step = Step {
    script: "zone().firstChild.remove();",
    export: "retirer",
    node: Some(first_in_zone),
};

#[test]
fn a_wasm_mutation_reaches_observers_and_custom_elements() {
    let html = format!(
        "{HEAD}<div id='zone'></div><script>
           class Témoin extends HTMLElement {{
             static observedAttributes = ['etat'];
             constructor() {{ super(); noter('construit'); }}
             connectedCallback() {{ noter('branché', this.isConnected); }}
             disconnectedCallback() {{ noter('débranché'); }}
             attributeChangedCallback(nom, avant, après) {{ noter(nom, avant, après); }}
           }}
           customElements.define('x-temoin', Témoin);
           new MutationObserver(liste => {{
             noter('vu', liste.map(m => m.type).join(','));
             Promise.resolve().then(() => noter('promesse'));
           }}).observe(zone(), {{ childList: true, attributes: true, subtree: true }});
         </script>"
    );
    let (journal, zone) = both_ways(&html, &[ADD_WITNESS, ADD_SPAN, REMOVE_FIRST]);
    // Chaque tâche de l'extension finit par son point de contrôle : rappels
    // de l'élément personnalisé, observateurs, puis promesses, avant la
    // tâche suivante.
    assert_eq!(
        journal,
        "construit;etat  neuf;branché true;vu childList;promesse;vu childList;promesse;débranché;vu childList;promesse;"
    );
    assert_eq!(zone, "<div id=zone><span></></>");
}

#[test]
fn a_node_touched_by_wasm_keeps_a_single_wrapper() {
    let html = format!(
        "{HEAD}<i id='a'></i><div id='zone'><b id='b'></b></div><script>
           const a = document.getElementById('a');
           a.marque = 'posée';
           new MutationObserver(liste => {{
             const ajouté = liste[0].addedNodes[0];
             noter(ajouté.localName,
                   ajouté === zone().lastChild,
                   zone().lastChild === zone().lastChild,
                   ajouté === zone().querySelector(ajouté.localName),
                   ajouté.parentNode === zone());
             noter(a === document.getElementById('a'),
                   document.getElementById('a').marque,
                   a.parentNode === zone());
           }}).observe(zone(), {{ childList: true }});
         </script>"
    );
    let adopt = Step {
        script: "zone().append(document.getElementById('a'));",
        export: "adopter",
        node: Some(|doc| by_id(doc, "a")),
    };
    let (journal, zone) = both_ways(&html, &[ADD_SPAN, adopt]);
    // Par nœud ajouté : l'enveloppe remise à l'observateur est celle que
    // rendent les lectures de l'arbre ; `a`, tenu par le script avant le
    // déplacement, garde son enveloppe et sa propriété.
    assert_eq!(
        journal,
        "span true true true true;true posée false;i true true true true;true posée true;"
    );
    assert_eq!(zone, "<div id=zone><b id=b></><span></><i id=a></></>");
}

#[test]
fn user_code_that_mutates_during_a_mutation_leaves_a_sound_tree() {
    // Le rappel de branchement ajoute un voisin ; celui de débranchement
    // remet l'élément dans l'arbre, une fois ; l'observateur écrit un
    // attribut sur ce qu'il voit arriver.
    let html = format!(
        "{HEAD}<div id='zone'></div><script>
           class Témoin extends HTMLElement {{
             connectedCallback() {{
               noter('branché');
               this.parentNode.append(document.createElement('span'));
             }}
             disconnectedCallback() {{
               noter('débranché');
               if (!this.revenu) {{ this.revenu = true; zone().append(this); }}
             }}
           }}
           customElements.define('x-temoin', Témoin);
           new MutationObserver(liste => {{
             for (const m of liste)
               for (const n of m.addedNodes)
                 if (n.localName === 'span') n.setAttribute('etat', 'vu');
             noter('vu', liste.length, zone().children.length);
           }}).observe(zone(), {{ childList: true }});
         </script>"
    );
    let (journal, zone) = both_ways(
        &html,
        &[ADD_WITNESS, REMOVE_FIRST, ADD_WITNESS, REMOVE_FIRST],
    );
    assert_eq!(
        journal,
        "branché;vu 2 2;débranché;branché;vu 3 3;branché;vu 2 5;vu 1 4;"
    );
    assert_eq!(
        zone,
        "<div id=zone><x-temoin etat=neuf></><span etat=vu></><x-temoin etat=neuf></><span etat=vu></></>"
    );
}

#[test]
fn live_objects_held_by_scripts_follow_wasm_mutations() {
    let html = format!(
        "{HEAD}<div id='zone'><b id='b1'></b><b id='b2'></b><b id='b3'></b><b id='b4'></b></div>
         <script>
           const enfants = zone().children;
           const spans = zone().getElementsByTagName('span');
           const plage = document.createRange();
           plage.setStart(zone(), 1);
           plage.setEnd(zone(), 3);
           const parcours = document.createNodeIterator(zone(), NodeFilter.SHOW_ELEMENT);
           parcours.nextNode();
           parcours.nextNode();
           noter(parcours.referenceNode.id);
           new MutationObserver(() => {{
             noter(enfants.length, spans.length, enfants[0].id,
                   plage.startOffset, plage.endOffset,
                   parcours.referenceNode.id, parcours.pointerBeforeReferenceNode);
           }}).observe(zone(), {{ childList: true }});
         </script>"
    );
    let adopt = Step {
        script: "zone().append(document.getElementById('b2'));",
        export: "adopter",
        node: Some(|doc| by_id(doc, "b2")),
    };
    let (journal, zone) = both_ways(&html, &[REMOVE_FIRST, ADD_SPAN, adopt]);
    // Enfants, `span`, premier enfant, bornes de la plage, nœud de
    // référence du parcours : `b1` retiré, la plage recule et le parcours
    // se replie sur la zone ; `b2` déplacé à la fin, la plage rétrécit.
    assert_eq!(
        journal,
        "b1;3 0 b2 0 2 zone false;4 1 b2 0 2 zone false;4 1 b3 0 1 zone false;"
    );
    assert_eq!(
        zone,
        "<div id=zone><b id=b3></><b id=b4></><span></><b id=b2></></>"
    );
}
