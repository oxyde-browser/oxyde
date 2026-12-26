//! Enveloppes JavaScript des nœuds et ramasse-miettes (issue #72) : un
//! nœud a une seule enveloppe tant qu'on peut le vérifier, et une enveloppe
//! que rien ne retient est reprise.

use std::time::Instant;

use rutilium_content::Page;
use url::Url;

fn page(html: &str) -> Page {
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), html);
    page.run_scripts();
    page
}

fn journal(page: &Page) -> String {
    let doc = page.document();
    let node = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(node)
}

/// Lance `verifier()` dans la page, par un minuteur échu.
fn check(page: &mut Page) {
    page.tick(Instant::now() + std::time::Duration::from_secs(1));
}

const HEAD: &str = "<body><p id='journal'></p><script>
    const noter = (...mots) => {
      document.getElementById('journal').textContent += mots.join(' ') + ';';
    };
  </script>";

#[test]
fn unreferenced_wrappers_are_collected() {
    let mut p = page(&format!(
        "{HEAD}<div id='zone'></div><script>
           const zone = document.getElementById('zone');
           for (let i = 0; i < 2000; i++) zone.appendChild(document.createElement('span'));
           // Tous les nœuds sont lus, donc enveloppés, puis lâchés.
           let lus = 0;
           for (const enfant of zone.childNodes) lus += enfant.nodeType;
           noter(lus);
         </script>"
    ));
    assert_eq!(journal(&p), "2000;");
    let (wrappers, _) = p.collect_script_garbage();
    // Restent le document, ce que le script tient (`zone`), ce que la
    // liaison tient ; pas les deux mille `span`.
    assert!(wrappers < 50, "{wrappers} enveloppes vivantes");
    // Les nœuds, eux, sont toujours dans le document.
    let doc = p.document();
    let zone = doc.find_html_element(doc.root(), "div").expect("zone");
    assert_eq!(doc.children(zone).count(), 2000);
}

#[test]
fn what_a_script_can_tell_survives_collection() {
    let mut p = page(&format!(
        "{HEAD}<div id='zone'><b id='tenu'></b><i id='marque'></i><u id='ecoute'></u>\
         <x-perso id='perso'></x-perso><s id='libre'></s></div><script>
           class Perso extends HTMLElement {{ #secret = 7; lire() {{ return this.#secret; }} }}
           customElements.define('x-perso', Perso);
           // Tenu par une variable.
           const tenu = document.getElementById('tenu');
           // Marqué d'une propriété, puis lâché.
           document.getElementById('marque').marque = 'posée';
           // Écouteur et gestionnaire posés, puis lâché.
           document.getElementById('ecoute').addEventListener('ping', () => noter('ping'));
           document.getElementById('ecoute').onclick = () => noter('clic');
           // Détaché et tenu : le nœud reste vivant hors du document.
           const détaché = document.createElement('em');
           détaché.textContent = 'hors arbre';
           détaché.appendChild(document.createElement('q'));
           // Tenu par une table faible de la page.
           const table = new WeakMap();
           table.set(document.getElementById('libre'), 'rangé');
           setTimeout(() => {{
             noter(tenu === document.getElementById('tenu'));
             noter(document.getElementById('marque').marque);
             document.getElementById('ecoute').dispatchEvent(new Event('ping'));
             noter(typeof document.getElementById('ecoute').onclick);
             const perso = document.getElementById('perso');
             noter(perso instanceof Perso, perso.lire());
             noter(détaché.textContent, détaché.firstChild.nextSibling.localName,
                   détaché.lastChild.parentNode === détaché);
             noter(table.get(document.getElementById('libre')));
             const zone = document.getElementById('zone');
             noter(zone.firstChild === tenu, zone.firstChild === zone.firstChild);
           }}, 0);
         </script>"
    ));
    // Le ramasse-miettes passe entre le script et le minuteur.
    let (before, _) = p.collect_script_garbage();
    assert!(before > 0);
    check(&mut p);
    assert_eq!(
        journal(&p),
        "true;posée;ping;function;true 7;hors arbre q true;rangé;true true;"
    );
}

#[test]
fn memory_stays_flat_when_nodes_come_and_go() {
    // Une page qui crée puis lâche des nœuds, tâche après tâche.
    let mut p = page(&format!(
        "{HEAD}<div id='zone'></div><script>
           const zone = document.getElementById('zone');
           let tours = 0;
           const tour = () => {{
             for (let i = 0; i < 1000; i++) {{
               const el = document.createElement('div');
               el.setAttribute('data-i', i);
               zone.appendChild(el);
             }}
             zone.textContent = '';
             if (++tours < 20) setTimeout(tour, 0); else noter('fini');
           }};
           tour();
         </script>"
    ));
    let (_, first) = p.collect_script_garbage();
    let mut now = Instant::now();
    for _ in 0..40 {
        now += std::time::Duration::from_millis(50);
        p.tick(now);
    }
    assert_eq!(journal(&p), "fini;");
    let (wrappers, last) = p.collect_script_garbage();
    eprintln!(
        "objets JavaScript : {first} après le premier tour, {last} après vingt ; {wrappers} enveloppes"
    );
    // Vingt mille nœuds sont passés : sans reprise des enveloppes, autant
    // d'objets resteraient.
    assert!(wrappers < 50, "{wrappers} enveloppes vivantes");
    assert!(last < first + 2000, "{first} puis {last} objets");
}
