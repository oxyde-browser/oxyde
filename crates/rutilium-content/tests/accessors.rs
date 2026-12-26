//! Node attributes seen as prototype accessors: a page can take them
//! through their descriptor and call them on a node.

use rutilium_content::Page;
use url::Url;

fn run(body: &str, script: &str) -> String {
    let html = format!(
        "<body><p id='journal'></p>{body}<script>
           const noter = (...mots) => {{
             document.getElementById('journal').textContent += mots.map(String).join(' ') + ';';
           }};
           try {{ {script} }} catch (erreur) {{ noter('ERREUR', erreur); }}
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), &html);
    page.run_scripts();
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

#[test]
fn node_attributes_have_descriptors_on_their_prototypes() {
    // What Svelte 5 does when it loads.
    let journal = run(
        "<div id='d' class='c'><b>un</b>deux</div>",
        "const lire = (proto, nom) => Object.getOwnPropertyDescriptor(proto, nom).get;
         const d = document.getElementById('d');
         noter(lire(Node.prototype, 'firstChild').call(d).localName);
         noter(lire(Node.prototype, 'nextSibling').call(d.firstChild).data);
         noter(lire(Node.prototype, 'textContent').call(d));
         noter(lire(Element.prototype, 'className').call(d), lire(Element.prototype, 'innerHTML').call(d));
         noter(typeof lire(HTMLElement.prototype, 'style').call(d));
         noter(lire(CharacterData.prototype, 'data').call(d.lastChild));
         noter(lire(Document.prototype, 'body').call(document) === document.body);",
    );
    assert_eq!(journal, "b;deux;undeux;c <b>un</b>deux;object;deux;true;");
}

#[test]
fn setters_write_through_and_read_only_attributes_have_none() {
    let journal = run(
        "<div id='d'></div>",
        "const d = document.getElementById('d');
         const texte = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
         texte.set.call(d, 'écrit');
         noter(d.textContent, d.firstChild.nodeType);
         Object.getOwnPropertyDescriptor(Element.prototype, 'className').set.call(d, 'x y');
         noter(d.getAttribute('class'));
         const premier = Object.getOwnPropertyDescriptor(Node.prototype, 'firstChild');
         noter(premier.set, premier.enumerable, premier.configurable, premier.get.name);
         noter('firstChild' in d, 'textContent' in Node.prototype, 'inconnu' in Node.prototype);",
    );
    assert_eq!(
        journal,
        "écrit 3;x y;undefined true true get firstChild;true true false;"
    );
}

#[test]
fn an_accessor_refuses_a_receiver_that_is_not_a_node() {
    let journal = run(
        "",
        "
         const lire = Object.getOwnPropertyDescriptor(Node.prototype, 'firstChild').get;
         try { lire.call({}); } catch (erreur) { noter(erreur.name); }
         try { noter(Node.prototype.firstChild); } catch (erreur) { noter(erreur.name); }",
    );
    assert_eq!(journal, "TypeError;TypeError;");
}

#[test]
fn ordinary_use_is_unchanged() {
    let journal = run(
        "<div id='d'><span></span></div>",
        "const d = document.getElementById('d');
         d.perso = 3; d.title = 'titre';
         noter(d.perso, d.title, d.getAttribute('title'), d.firstChild.localName);
         class Bouton extends HTMLElement { get textContent() { return 'remplacé'; } }
         customElements.define('x-bouton', Bouton);
         noter(document.createElement('x-bouton').textContent);
         noter(Object.keys(d).join(','), JSON.stringify(Object.keys(document.createElement('i'))));",
    );
    assert_eq!(journal, "3 titre titre span;remplacé;perso [];");
}
