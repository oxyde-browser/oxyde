//! Listes que les pages parcourent sans vérifier qu'elles existent :
//! `relList`, `sandbox`, `files`, `textTracks`, `DataTransfer`, et
//! l'énumération d'un style (`length`, rangs, `item`).

use rutilium_content::Page;
use url::Url;

/// Charge `body`, exécute `script` et rend ce que `noter` a écrit.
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
fn rel_list_reflects_the_rel_attribute() {
    let journal = run(
        "<link id='l' rel='preload stylesheet'><a id='a' href='#'>lien</a><div id='d'></div>",
        "const l = document.getElementById('l');
         noter(l.relList.length, l.relList.contains('preload'), l.relList === l.relList);
         noter(l.relList instanceof DOMTokenList, l.relList.supports('preload'), l.relList.supports('rien'));
         l.relList.add('icon'); l.relList.remove('preload');
         noter(l.getAttribute('rel'), l.relList[0], l.relList.value);
         const a = document.getElementById('a');
         a.relList.add('noopener');
         noter(a.rel, a.classList.length, document.getElementById('d').relList);
         l.classList.add('x');
         noter(l.className, l.getAttribute('rel'));",
    );
    assert_eq!(
        journal,
        "2 true true;true true false;stylesheet icon stylesheet stylesheet icon;\
         noopener 0 undefined;x stylesheet icon;"
    );
}

#[test]
fn an_iframe_exposes_its_sandbox_tokens() {
    let journal = run(
        "<iframe id='f' sandbox='allow-scripts'></iframe>",
        "const f = document.getElementById('f');
         noter(f.sandbox.length, f.sandbox.contains('allow-scripts'), f.sandbox.supports('allow-forms'));
         f.sandbox.add('allow-forms');
         noter(f.getAttribute('sandbox'));",
    );
    assert_eq!(journal, "1 true true;allow-scripts allow-forms;");
}

#[test]
fn a_file_input_has_an_empty_file_list() {
    let journal = run(
        "<input id='f' type='file'><input id='t' type='text'>",
        "const f = document.getElementById('f');
         noter(f.files.length, f.files instanceof FileList, f.files === f.files, f.files.item(0));
         noter(document.getElementById('t').files, [...f.files].length);",
    );
    assert_eq!(journal, "0 true true null;null 0;");
}

#[test]
fn media_elements_expose_empty_track_lists() {
    let journal = run(
        "<video id='v'></video><audio id='a'></audio>",
        "const v = document.getElementById('v');
         noter(v.textTracks.length, v.textTracks === v.textTracks, v.textTracks instanceof TextTrackList);
         noter(v.buffered.length, v.played.length, v.seekable.length, v.audioTracks.length, v.videoTracks.length);
         noter(typeof v.textTracks.addEventListener, document.getElementById('a').textTracks.length);
         try { v.buffered.start(0); } catch (erreur) { noter(erreur.name); }",
    );
    assert_eq!(journal, "0 true true;0 0 0 0 0;function 0;IndexSizeError;");
}

#[test]
fn a_data_transfer_keeps_strings_and_files() {
    let journal = run(
        "",
        "const d = new DataTransfer();
         noter(d.types.length, d.items.length, d.files.length, d.getData('text'));
         d.setData('text', 'bonjour'); d.setData('text/html', '<b>x</b>');
         noter(d.types.join(','), d.getData('text/plain'), d.items[0].kind, d.items[1].type);
         d.items.add(new File(['abc'], 'a.txt', { type: 'text/plain' }));
         noter(d.types.join(','), d.files.length, d.files[0].name, d.items.length);
         d.setData('text', 'bis'); d.clearData('text/html');
         noter(d.getData('text'), d.items.length, d.items[2]);
         const e = new DragEvent('drop', { dataTransfer: d });
         noter(e.dataTransfer === d, new ClipboardEvent('paste').clipboardData);",
    );
    assert_eq!(
        journal,
        "0 0 0 ;text/plain,text/html bonjour string text/html;\
         text/plain,text/html,Files 1 a.txt 3;bis 2 undefined;true null;"
    );
}

#[test]
fn styles_enumerate_their_properties() {
    let journal = run(
        "<div id='d' style='color: red; margin-top: 2px; color: blue'></div>",
        "const d = document.getElementById('d');
         noter(d.style.length, d.style[0], d.style.item(1), d.style.item(9) === '', d.style[9]);
         const c = getComputedStyle(d);
         noter(c.length > 50, typeof c[0], c.item(0) === c[0], c.item(9999) === '');
         noter([...Array(c.length).keys()].map((i) => c[i]).includes('color'), c.color);
         d.style.setProperty('width', '3px');
         noter(d.style.length, d.style[2], d.style.width, d.style.color);",
    );
    assert_eq!(
        journal,
        "2 color margin-top true undefined;true string true true;true rgb(0, 0, 255);3 width 3px blue;"
    );
}
