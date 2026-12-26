//! Accès nommé d'un formulaire (`document.f.q`, `document.forms.f`) et
//! minuteur dont le gestionnaire est donné en code.

use std::time::{Duration, Instant};

use rutilium_content::Page;
use url::Url;

fn page(body: &str, script: &str) -> Page {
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

const FORM: &str = "<form name='f' id='rech' action='/chercher'>
    <input name='q'><input id='z'><img name='logo'><button name='action'>ok</button>
    <fieldset><input name='dedans'></fieldset>
  </form><input name='dehors'><form id='autre'></form>";

#[test]
fn a_form_gives_its_controls_by_name_identifier_and_rank() {
    let p = page(
        FORM,
        "const f = document.f;
         noter(f.q === f.elements.q, f.z.id, f[0] === f.q, f[1] === f.z, f.logo.localName);
         noter(f.dedans.name, f.dehors, f.rien, f[99]);
         noter(typeof f.submit, f.action.endsWith('/chercher'), f.length);
         f.q.focus();
         noter(document.activeElement === f.q);
         f.q.remove();
         noter(f.q, f[0] === f.z);",
    );
    assert_eq!(
        journal(&p),
        "true z true true img;dedans undefined undefined undefined;function true 5;true;\
         undefined true;"
    );
}

#[test]
fn collections_give_their_elements_by_name() {
    let p = page(
        FORM,
        "noter(document.forms.f === document.f, document.forms.rech === document.f);
         noter(document.forms.autre.id, document.forms.rien, document.forms.length);
         noter(document.forms.namedItem('f') === document.f, Object.keys(document.forms).join(','));
         noter(document.images.logo.localName);",
    );
    assert_eq!(journal(&p), "true true;autre undefined 2;true 0,1;img;");
}

#[test]
fn a_timer_runs_a_handler_given_as_code() {
    let mut p = page(
        "",
        "var compte = 0;
         function suite(mot) { noter('suite', mot, compte); }
         setTimeout(\"compte += 1; suite('un')\", 0);
         const repete = setInterval('compte += 10', 5);
         setTimeout(() => { clearInterval(repete); noter('fin', compte > 10); }, 30);
         try { setTimeout('ceci n est pas ( du code', 0); } catch (erreur) { noter(erreur.name); }",
    );
    let start = Instant::now();
    for step in 1..=10 {
        p.tick(start + Duration::from_millis(step * 10));
    }
    assert_eq!(journal(&p), "SyntaxError;suite un 1;fin true;");
}
