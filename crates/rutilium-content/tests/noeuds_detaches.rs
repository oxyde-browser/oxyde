//! Nœuds détachés : ceux que plus rien ne désigne rendent leur mémoire,
//! les autres restent entiers.

use std::time::{Duration, Instant};

use rutilium_content::Page;
use url::Url;

fn page(body: &str) -> Page {
    let html = format!(
        "<body><p id='journal'></p><script>
           const noter = (...mots) => {{
             document.getElementById('journal').textContent += mots.map(String).join(' ') + ';';
           }};
         </script>{body}"
    );
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), &html);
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

/// Fait échoir les minuteurs de la page.
fn later(page: &mut Page, millis: u64) {
    page.tick(Instant::now() + Duration::from_millis(millis));
}

#[test]
fn a_removed_tree_without_reference_is_freed() {
    let mut p = page(
        "<div id='zone'><ul><li>un</li><li>deux</li></ul></div><script>
           setTimeout(() => document.getElementById('zone').firstChild.remove(), 10);
         </script>",
    );
    // The nodes the page created while it set itself up go first.
    p.free_detached_nodes();
    later(&mut p, 50);
    let before = p.document().freed_count();
    // ul, deux li et leurs deux textes.
    assert_eq!(p.free_detached_nodes(), 5);
    assert_eq!(p.document().freed_count(), before + 5);
    assert_eq!(p.free_detached_nodes(), 0);
}

#[test]
fn a_tree_a_script_still_holds_stays_whole() {
    let mut p = page(
        "<div id='zone'><ul id='liste'><li class='a b'>un</li></ul></div><script>
           const item = document.querySelector('li');
           const style = document.getElementById('liste').style;
           document.getElementById('liste').remove();
           var enfants = document.createElement('section').childNodes;
           var classes = document.createElement('i').classList;
           setTimeout(() => {
             noter(item.parentNode.id, item.textContent, item.className);
             document.getElementById('zone').append(item.parentNode);
             style.setProperty('color', 'red');
             noter(document.getElementById('liste').getAttribute('style'));
             noter(enfants.length, classes.length);
           }, 10);
         </script>",
    );
    // La liste est tenue par `item` et par `style` ; les deux éléments
    // créés à part, par leur collection et leur liste de classes.
    // The first pass only frees what the page created while setting up.
    p.free_detached_nodes();
    assert_eq!(p.free_detached_nodes(), 0);
    later(&mut p, 50);
    assert_eq!(journal(&p), "liste un a b;color: red;0 0;");
}

#[test]
fn listeners_of_a_freed_node_are_released() {
    let mut p = page(
        "<div id='zone'></div><script>
           const zone = document.getElementById('zone');
           for (let rang = 0; rang < 200; rang += 1) {
             const bouton = document.createElement('button');
             const charge = new Array(50).fill(rang);
             bouton.addEventListener('click', () => noter(charge.length));
             zone.append(bouton);
           }
           setTimeout(() => zone.replaceChildren(), 10);
         </script>",
    );
    p.free_detached_nodes();
    later(&mut p, 50);
    let (_, objects_before) = p.collect_script_garbage();
    // Les 200 boutons, et le fragment de passage de `replaceChildren()`.
    assert_eq!(p.free_detached_nodes(), 201);
    let (_, objects_after) = p.collect_script_garbage();
    // Chaque écouteur retenait une fonction et son tableau.
    assert!(
        objects_before - objects_after >= 400,
        "{objects_before} objets avant, {objects_after} après"
    );
}

#[test]
fn an_element_that_references_itself_from_its_listener_is_kept() {
    // LIMITE : l'écouteur retient sa fonction, qui retient l'élément.
    let mut p = page(
        "<script>
           const bouton = document.createElement('button');
           bouton.addEventListener('click', () => noter(bouton.localName));
           setTimeout(() => bouton.dispatchEvent(new Event('click')), 10);
         </script>",
    );
    p.free_detached_nodes();
    assert_eq!(p.free_detached_nodes(), 0);
    later(&mut p, 50);
    assert_eq!(journal(&p), "button;");
}

#[test]
fn the_page_frees_detached_nodes_by_itself_as_the_arena_grows() {
    let mut p = page(
        "<div id='zone'></div><script>
           const zone = document.getElementById('zone');
           let tours = 0;
           const tour = () => {
             zone.replaceChildren();
             for (let rang = 0; rang < 1000; rang += 1) {
               const ligne = document.createElement('p');
               ligne.textContent = 'ligne ' + rang;
               zone.append(ligne);
             }
             tours += 1;
             if (tours < 20) setTimeout(tour, 1);
           };
           tour();
         </script>",
    );
    let start = Instant::now();
    for step in 1..=40 {
        p.tick(start + Duration::from_millis(step * 5));
    }
    let doc = p.document();
    // 20 tours de 2 000 nœuds : sans libération, 40 000 nœuds vivants.
    assert!(doc.len() > 40_000, "{} nœuds créés", doc.len());
    let live = doc.len() - doc.freed_count();
    assert!(live < 12_000, "{live} nœuds vivants");
    assert_eq!(
        doc.descendants(doc.root())
            .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("p")))
            .count(),
        1001
    );
}
