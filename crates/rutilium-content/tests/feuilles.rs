//! Feuilles de style vues par les scripts : `sheet` d'un élément `<style>`,
//! `document.styleSheets`, et l'effet de `insertRule` sur le rendu. C'est
//! le chemin des bibliothèques de style (styled-components, emotion).

use rutilium_content::Page;
use url::Url;

fn run(body: &str) -> Vec<String> {
    let html = format!(
        "<head><style id='s0'>p {{ color: rgb(1, 2, 3) }} @media (min-width: 1px) {{ b {{ top: 0 }} }}</style>\
         <link id='lien' rel='stylesheet' href='feuille.css'></head>\
         <body><p id='journal'></p><div id='cible' class='a'></div><script>
           const lignes = [];
           const noter = (nom, calcul) => {{
             try {{ lignes.push(nom + '=' + calcul()); }}
             catch (e) {{ lignes.push(nom + '!' + e.name); }}
           }};
           const couleur = () => getComputedStyle(document.getElementById('cible')).color;
           {body}
           document.getElementById('journal').textContent = lignes.join('|');
         </script>"
    );
    let mut page = Page::from_html(Url::parse("https://exemple.test/").expect("url"), &html);
    page.run_scripts();
    let doc = page.document();
    let journal = doc
        .descendants(doc.root())
        .find(|n| doc.get_attribute(*n, "id") == Some("journal"))
        .expect("journal");
    doc.text_content(journal)
        .split('|')
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_style_library_can_insert_its_rules() {
    // Ce que fait styled-components en production : un `<style>` vide,
    // retrouvé dans `document.styleSheets`, rempli par `insertRule`.
    let lines = run("
        const tag = document.createElement('style');
        noter('détaché', () => tag.sheet);
        document.head.appendChild(tag);
        tag.appendChild(document.createTextNode(''));
        noter('feuilles', () => document.styleSheets.length);
        noter('retrouvée', () => {
          for (let i = 0; i < document.styleSheets.length; i++)
            if (document.styleSheets[i].ownerNode === tag) return document.styleSheets[i] === tag.sheet;
          return 'non';
        });
        noter('vide', () => tag.sheet.cssRules.length);
        noter('avant', couleur);
        noter('rang', () => tag.sheet.insertRule('.a { color: rgb(0, 0, 255) }', tag.sheet.cssRules.length));
        noter('rang', () => tag.sheet.insertRule('@media (min-width: 1px) { .a { margin: 0 } }', 1));
        noter('règles', () => tag.sheet.cssRules.length + ' ' + tag.sheet.cssRules[0].selectorText
          + ' ' + tag.sheet.cssRules[0].type + ' ' + tag.sheet.cssRules[1].type);
        noter('après', couleur);
        noter('texte', () => JSON.stringify(tag.textContent));
        noter('hors rang', () => tag.sheet.insertRule('.b {}', 9));
        noter('retrait', () => { tag.sheet.deleteRule(0); return tag.sheet.cssRules.length; });
        noter('retiré', couleur);
    ");
    assert_eq!(
        lines,
        [
            "détaché=null",
            "feuilles=3",
            "retrouvée=true",
            "vide=0",
            "avant=rgb(0, 0, 0)",
            "rang=0",
            "rang=1",
            "règles=2 .a 1 4",
            "après=rgb(0, 0, 255)",
            "texte=\"\"",
            "hors rang!IndexSizeError",
            "retrait=1",
            "retiré=rgb(0, 0, 0)",
        ]
    );
}

#[test]
fn element_sheets_follow_their_elements() {
    let lines = run("
        const s0 = document.getElementById('s0');
        noter('règles', () => s0.sheet.cssRules.length + ' ' + s0.sheet.cssRules.item(1).type);
        noter('même', () => s0.sheet === s0.sheet && document.styleSheets[0] === s0.sheet);
        noter('propriétaire', () => s0.sheet.ownerNode === s0 && s0.sheet.href === null);
        // Une règle ajoutée par le CSSOM, puis le texte de l'élément change :
        // la feuille est refaite depuis le texte, la règle ajoutée disparaît.
        s0.sheet.insertRule('.a { color: rgb(9, 9, 9) }', 0);
        noter('ajoutée', couleur);
        const ancienne = s0.sheet;
        s0.textContent = '.a { color: rgb(7, 7, 7) }';
        noter('refaite', () => s0.sheet !== ancienne && s0.sheet.cssRules.length);
        noter('texte', couleur);
        // La feuille d'un lien existe, ses règles ne se lisent pas.
        const lien = document.getElementById('lien');
        noter('lien', () => lien.sheet.ownerNode === lien && lien.sheet.href.endsWith('feuille.css'));
        noter('illisible', () => lien.sheet.cssRules.length);
        noter('ordre', () => Array.from(document.styleSheets, f => f.ownerNode.id).join(','));
        // Les feuilles adoptées ne sont pas dans `styleSheets`.
        const adoptée = new CSSStyleSheet();
        adoptée.replaceSync('.a { color: rgb(5, 5, 5) }');
        document.adoptedStyleSheets = [adoptée];
        noter('adoptée', () => document.styleSheets.length + ' ' + couleur());
        noter('retirée', () => { s0.remove(); return s0.sheet + ' ' + document.styleSheets.length; });
        noter('div', () => document.createElement('div').sheet);
    ");
    assert_eq!(
        lines,
        [
            "règles=2 4",
            "même=true",
            "propriétaire=true",
            "ajoutée=rgb(9, 9, 9)",
            "refaite=1",
            "texte=rgb(7, 7, 7)",
            "lien=true",
            "illisible!SecurityError",
            "ordre=s0,lien",
            "adoptée=2 rgb(5, 5, 5)",
            "retirée=null 1",
            "div=undefined",
        ]
    );
}
