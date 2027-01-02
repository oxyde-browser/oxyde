//! Lanceur de la suite Web Platform Tests pour `rutilium_content`.
//!
//! Chaque fichier de test est chargé comme une page (`Page::from_html`), ses
//! scripts sont servis depuis la copie locale de la suite, et
//! `testharnessreport.js` est remplacé par un rapporteur qui rend les
//! résultats par la console. Un fichier s'exécute dans un processus fils :
//! un plantage ou une boucle sans fin n'emporte que lui.
//!
//! ```text
//! rutilium-wpt [--suite vendor/wpt] [--filtre texte] [--publier] [--echecs N]
//!           [--journal fichier] [dossier…]
//! rutilium-wpt --un dom/nodes/Node-appendChild.html
//! rutilium-wpt --ref [--publier] css/CSS2
//! rutilium-wpt --un-ref css/CSS2/floats/floats-001.xht
//! ```
//!
//! Avec `--ref`, ce sont les tests de référence (comparaison d'images)
//! qui sont exécutés : voir [`reftest`].

mod reftest;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rutilium_content::encoding::Encoding;
use rutilium_content::{
    FetchResponse, KeyInput, MouseInput, Page, TouchPhase, Url, Viewport, decode_image,
};
use rutilium_text::TextContext;

/// Origine fictive sous laquelle les tests sont servis.
const ORIGIN: &str = "https://web-platform.test";
/// Rapporteur substitué à `/resources/testharnessreport.js`.
const REPORT_JS: &str = include_str!("report.js");
/// Substitué à `/resources/testdriver-vendor.js` : remet au lanceur les
/// gestes que les tests demandent par `testdriver.js`.
const VENDOR_JS: &str = include_str!("vendor.js");
/// Fenêtre dans laquelle les tests s'exécutent.
const VIEWPORT: Viewport = Viewport {
    width: 800.0,
    height: 600.0,
};
/// Temps processeur accordé au fil d'exécution du test dans le processus
/// fils (temps réel si le système ne dit pas le temps processeur) : la
/// mesure ne dépend ainsi pas de la charge de la machine, où les fichiers
/// s'exécutent côte à côte.
const CHILD_BUDGET: Duration = Duration::from_secs(10);
/// Temps réel au bout duquel le processus père tue un fils muet : un
/// garde-fou, large parce que le fils compte en temps processeur.
const KILL_AFTER: Duration = Duration::from_secs(60);
/// Instructions accordées à chaque tâche de script : certains fichiers
/// enchaînent des dizaines de milliers de sous-tests dans un seul script.
const TASK_BUDGET: u64 = 2_000_000_000;
/// Nombre maximal de réveils de minuteurs par fichier.
const MAX_TICKS: usize = 50_000;

/// Résultat d'un sous-test.
#[derive(Clone, Debug)]
struct Subtest {
    /// Réussi (`PASS`).
    pass: bool,
    /// Nom donné par le test.
    name: String,
    /// Message d'échec, vide en cas de réussite.
    message: String,
}

/// Issue d'un fichier de test.
#[derive(Clone, Debug)]
enum Outcome {
    /// Le harnais est allé au bout (état `OK`).
    Done(Vec<Subtest>),
    /// Le harnais a signalé une erreur globale ou un délai dépassé.
    HarnessError(Vec<Subtest>, String),
    /// Aucun résultat : plantage, boucle sans fin ou harnais jamais terminé.
    NoResult(String),
}

fn main() -> ExitCode {
    let mut suite = PathBuf::from("vendor/wpt");
    let mut filter: Option<String> = None;
    let mut single: Option<String> = None;
    let mut publish = false;
    let mut reference = false;
    let mut single_ref: Option<String> = None;
    let mut shown = 40usize;
    let mut journal: Option<PathBuf> = None;
    let mut dirs: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--suite" => suite = PathBuf::from(args.next().unwrap_or_default()),
            "--filtre" => filter = args.next(),
            "--un" => single = args.next(),
            "--publier" => publish = true,
            "--ref" => reference = true,
            "--un-ref" => single_ref = args.next(),
            "--journal" => journal = args.next().map(PathBuf::from),
            "--echecs" => shown = args.next().and_then(|n| n.parse().ok()).unwrap_or(shown),
            _ => dirs.push(arg),
        }
    }
    if let Some(path) = single {
        return run_child(&suite, &path);
    }
    if let Some(path) = single_ref {
        return reftest::run_child(&suite, &path);
    }
    if !suite.join("resources/testharness.js").is_file() {
        eprintln!(
            "suite introuvable dans {} (attendu : resources/testharness.js)",
            suite.display()
        );
        return ExitCode::FAILURE;
    }
    if dirs.is_empty() {
        dirs.push("dom".to_owned());
    }
    let mut tests = Vec::new();
    for dir in &dirs {
        collect(&suite, &suite.join(dir), reference, &mut tests);
    }
    tests.sort();
    if let Some(f) = &filter {
        tests.retain(|t| t.contains(f.as_str()));
    }
    let results = run_all(&suite, &tests, if reference { "--un-ref" } else { "--un" });
    if let Some(path) = journal
        && let Err(e) = std::fs::write(&path, journal_text(&results))
    {
        eprintln!("journal non écrit dans {} : {e}", path.display());
    }
    print!("{}", render(&dirs, &results, publish, shown, reference));
    ExitCode::SUCCESS
}

// ---------------------------------------------------------------------------
// Recensement des tests
// ---------------------------------------------------------------------------

/// Ajoute à `out` les tests trouvés sous `dir` (`testharness`, ou de
/// référence si `reference`), en chemins relatifs à la suite, séparés
/// par `/`.
fn collect(suite: &Path, dir: &Path, reference: bool, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(
                name.as_str(),
                "support" | "resources" | "crashtests" | "tools" | "reference"
            ) {
                collect(suite, &path, reference, out);
            }
            continue;
        }
        let Ok(rel) = path.strip_prefix(suite) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let wanted = if reference {
            std::fs::read(&path).is_ok_and(|bytes| reftest::is_reftest(&name, &bytes))
        } else {
            is_test(&path, &name)
        };
        if wanted {
            out.push(rel);
        }
    }
}

/// Vrai si le fichier est un test `testharness` exécutable dans une fenêtre.
fn is_test(path: &Path, name: &str) -> bool {
    if [
        "-manual.",
        "-ref.",
        "-notref.",
        "-crash.",
        ".tentative-ref.",
    ]
    .iter()
    .any(|m| name.contains(m))
    {
        return false;
    }
    if name.ends_with(".any.js") {
        // Portée par défaut : fenêtre et worker dédié.
        return std::fs::read_to_string(path).is_ok_and(|s| {
            meta(&s, "global").is_none_or(|g| g.split(',').any(|p| p.trim() == "window"))
        });
    }
    if name.ends_with(".window.js") {
        return true;
    }
    if [".html", ".htm", ".xhtml", ".xht", ".svg"]
        .iter()
        .any(|extension| name.ends_with(extension))
    {
        return std::fs::read(path)
            .is_ok_and(|b| String::from_utf8_lossy(&b).contains("testharness.js"));
    }
    false
}

/// Valeur de la première ligne `// META: key=…` de l'en-tête d'un test.
fn meta<'a>(source: &'a str, key: &'a str) -> Option<&'a str> {
    metas(source, key).next()
}

/// Valeurs des lignes `// META: key=…` de l'en-tête d'un test.
fn metas<'a>(source: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    source
        .lines()
        .take_while(|l| l.starts_with("//") || l.trim().is_empty())
        .filter_map(move |l| {
            let rest = l.strip_prefix("// META:")?.trim();
            let (k, v) = rest.split_once('=')?;
            (k.trim() == key).then_some(v.trim())
        })
}

// ---------------------------------------------------------------------------
// Processus fils : un fichier
// ---------------------------------------------------------------------------

/// Joue sur la page les gestes que `vendor.js` remet par la console, comme
/// le ferait la fenêtre du navigateur : c'est le rôle que WebDriver tient
/// pour les autres navigateurs.
#[derive(Default)]
struct Driver {
    /// Mise en forme du texte, pour la mise en page que les gestes visent.
    text: Option<TextContext>,
    /// Position du pointeur, dans le repère de la fenêtre.
    pointer: (f32, f32),
    /// Dernière position de chaque doigt posé, dans le repère de la fenêtre.
    fingers: std::collections::HashMap<u32, (f32, f32)>,
    /// Touches de modification tenues.
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
}

impl Driver {
    /// Pointeur courant, dans le repère de la page.
    fn input(&self, page: &Page, button: u8, detail: u8) -> MouseInput {
        let (scroll_x, scroll_y) = page.scroll_offset();
        MouseInput {
            x: self.pointer.0 + scroll_x,
            y: self.pointer.1 + scroll_y,
            button,
            buttons: 0,
            detail,
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
            meta: self.meta,
        }
    }

    /// Joue le geste `line` (champs séparés par des tabulations) ; un geste
    /// mal formé est ignoré.
    fn play(&mut self, page: &mut Page, line: &str) {
        let mut fields = line.split('\t');
        let kind = fields.next().unwrap_or("");
        let rest: Vec<&str> = fields.collect();
        let number = |index: usize| -> Option<f32> {
            rest.get(index)
                .and_then(|text| text.parse::<f32>().ok())
                .filter(|value| value.is_finite())
        };
        let button = || -> Option<u8> { rest.first().and_then(|text| text.parse::<u8>().ok()) };
        // Les gestes visent la page telle qu'elle est mise en page maintenant.
        page.update(self.text.get_or_insert_with(TextContext::new), VIEWPORT);
        match kind {
            "move" => {
                let (Some(x), Some(y)) = (number(0), number(1)) else {
                    return;
                };
                self.pointer = (x, y);
                page.mouse_move(&self.input(page, 0, 0));
            }
            "down" => {
                let Some(button) = button() else { return };
                page.mouse_button(true, &self.input(page, button, 1));
            }
            "up" => {
                let Some(button) = button() else { return };
                let input = self.input(page, button, 1);
                page.mouse_button(false, &input);
                match button {
                    0 => {
                        page.click(input.x, input.y);
                    }
                    2 => {
                        page.context_menu_event(input.x, input.y);
                    }
                    _ => {}
                }
            }
            "wheel" => {
                let (Some(x), Some(y), Some(dx), Some(dy)) =
                    (number(0), number(1), number(2), number(3))
                else {
                    return;
                };
                self.pointer = (x, y);
                let input = MouseInput {
                    x,
                    y,
                    ..self.input(page, 0, 0)
                };
                // La page défile si aucun script n'a annulé la molette.
                if !page.wheel_event(&input, dx, dy) {
                    page.wheel(x, y, dx, dy);
                }
            }
            "touch" => {
                let phase = match rest.first().copied() {
                    Some("start") => TouchPhase::Start,
                    Some("move") => TouchPhase::Move,
                    Some("end") => TouchPhase::End,
                    _ => return,
                };
                let id = rest.get(1).and_then(|text| text.parse::<u32>().ok());
                let (Some(id), Some(x), Some(y)) = (id, number(2), number(3)) else {
                    return;
                };
                let (scroll_x, scroll_y) = page.scroll_offset();
                let prevented = page.touch(phase, id, x + scroll_x, y + scroll_y);
                // Comme une fenêtre tactile : un doigt qui glisse fait défiler
                // la zone qu'il touche, sauf si un script l'a refusé.
                match phase {
                    TouchPhase::Start => {
                        self.fingers.insert(id, (x, y));
                    }
                    TouchPhase::Move => {
                        if let Some(last) = self.fingers.insert(id, (x, y))
                            && !prevented
                        {
                            page.wheel(x, y, last.0 - x, last.1 - y);
                        }
                    }
                    TouchPhase::End | TouchPhase::Cancel => {
                        self.fingers.remove(&id);
                    }
                }
            }
            "key" => {
                let (Some(state), Some(key)) = (rest.first(), rest.get(1)) else {
                    return;
                };
                let down = *state == "down";
                match *key {
                    "Control" => self.ctrl = down,
                    "Shift" => self.shift = down,
                    "Alt" => self.alt = down,
                    "Meta" => self.meta = down,
                    _ => {}
                }
                page.key_event(
                    down,
                    &KeyInput {
                        key,
                        code: "",
                        ctrl: self.ctrl,
                        shift: self.shift,
                        alt: self.alt,
                        meta: self.meta,
                        repeat: false,
                    },
                );
            }
            _ => {}
        }
    }
}

/// Lit la console de la page : joue les gestes demandés (`WPT-A`) et recopie
/// les lignes de résultat. Renvoie `true` si le harnais a terminé.
fn drain_console(page: &mut Page, driver: &mut Driver) -> bool {
    let mut finished = false;
    for message in page.take_console() {
        if let Some(gesture) = message.text.strip_prefix("WPT-A\t") {
            driver.play(page, gesture);
        } else if message.text.starts_with("WPT-") {
            println!("{}", message.text);
            finished |= message.text.starts_with("WPT-H");
        } else if std::env::var_os("RUTILIUM_WPT_CONSOLE").is_some() {
            // Diagnostic : toute la console de la page, à la demande.
            println!("console : {}", message.text);
        }
    }
    finished
}

/// Exécute le test `rel` et écrit ses lignes de résultat sur la sortie.
fn run_child(suite: &Path, rel: &str) -> ExitCode {
    let Some((mut page, encoding)) = open(suite, rel) else {
        println!("WPT-X\tunreadable file");
        return ExitCode::FAILURE;
    };

    let started = Instant::now();
    let mut finished = false;
    let mut driver = Driver::default();
    for _ in 0..MAX_TICKS {
        // Les gestes demandés d'abord : les scripts servis ensuite peuvent
        // en annoncer la fin.
        finished |= drain_console(&mut page, &mut driver);
        let loaded = serve(suite, &mut page, encoding);
        finished |= drain_console(&mut page, &mut driver);
        let spent = rutilium_platform::thread_cpu_time().unwrap_or_else(|| started.elapsed());
        if finished || spent > CHILD_BUDGET {
            break;
        }
        // Un cadre vient d'être chargé, ou des cadres et des scripts sont
        // demandés : ils sont servis avant que le temps n'avance.
        if loaded || !page.pending_frames().is_empty() || !page.pending_scripts().is_empty() {
            continue;
        }
        // Temps virtuel : on saute directement à l'échéance suivante.
        match page.next_wake() {
            Some(due) => {
                page.tick(due);
            }
            None => break,
        }
    }
    if finished {
        ExitCode::SUCCESS
    } else {
        println!("WPT-X\tthe harness did not finish");
        ExitCode::FAILURE
    }
}

/// Sert à la page les feuilles de style, les polices et les images qu'elle
/// attend. Renvoie `true` si quelque chose a été servi.
fn serve_resources(suite: &Path, page: &mut Page) -> bool {
    let mut served = false;
    loop {
        // A sheet that arrives may import others.
        let sheets = page.pending_stylesheets();
        if sheets.is_empty() {
            break;
        }
        for url in sheets {
            match read_url(suite, &url) {
                Some(css) => page.set_stylesheet(&url, &css),
                None => page.fail_stylesheet(&url),
            };
        }
        served = true;
    }
    for url in page.pending_fonts() {
        let data = read_url_bytes(suite, &url);
        page.set_font(&url, data);
        served = true;
    }
    for url in page.pending_images() {
        let image = read_url_bytes(suite, &url).and_then(|bytes| decode_image(&bytes));
        page.set_image(&url, image);
        served = true;
    }
    served
}

/// Charge la page du test `rel` : ses ressources sont servies depuis la
/// suite et ses scripts exécutés. Renvoie la page et son encodage.
fn open(suite: &Path, rel: &str) -> Option<(Page, Encoding)> {
    let (url, html, encoding) = load_test(suite, rel)?;
    let mut page = Page::from_source(url, &html, Some(content_type(rel)));
    page.set_task_budget(TASK_BUDGET);
    page.set_viewport(VIEWPORT);
    serve_resources(suite, &mut page);
    for url in page.pending_frames() {
        let html = read_document(suite, &url, encoding);
        page.set_frame_typed(&url, html.as_deref(), Some(content_type(url.path())));
    }
    for url in page.pending_scripts() {
        let source = read_url(suite, &url);
        page.set_script(&url, source);
    }
    // Les modules importés se découvrent de proche en proche.
    for _ in 0..64 {
        let pending = page.pending_modules();
        if pending.is_empty() {
            break;
        }
        for url in pending {
            let source = read_url(suite, &url);
            page.set_module(&url, source);
        }
    }
    page.run_scripts();
    Some((page, encoding))
}

/// Sert à la page les requêtes, les cadres et les scripts qu'elle demande.
/// Renvoie `true` si un cadre vient d'être chargé.
fn serve(suite: &Path, page: &mut Page, encoding: Encoding) -> bool {
    for request in page.take_fetches() {
        let result = match read_url_bytes(suite, &request.url) {
            Some(body) => Ok(FetchResponse {
                url: request.url.clone(),
                status: 200,
                headers: vec![(
                    "content-type".to_owned(),
                    content_type(request.url.path()).to_owned(),
                )],
                body,
                kind: rutilium_content::ResponseKind::Basic,
            }),
            None => Ok(FetchResponse {
                url: request.url.clone(),
                status: 404,
                headers: Vec::new(),
                body: Vec::new(),
                kind: rutilium_content::ResponseKind::Basic,
            }),
        };
        page.complete_fetch(request.id, result);
    }
    // Cadres créés par les scripts : documents et scripts servis de même.
    for url in page.pending_frames() {
        let html = read_document(suite, &url, encoding);
        page.set_frame_typed(&url, html.as_deref(), Some(content_type(url.path())));
    }
    for url in page.pending_scripts() {
        let source = read_url(suite, &url);
        page.set_script(&url, source);
    }
    page.load_ready_frames()
}

/// Adresse et source HTML du test `rel` ; les tests `.any.js` et
/// `.window.js` sont enveloppés dans une page générée.
fn load_test(suite: &Path, rel: &str) -> Option<(Url, String, Encoding)> {
    let bytes = std::fs::read(suite.join(rel)).ok()?;
    let wrapped = rel
        .strip_suffix(".any.js")
        .map(|stem| format!("{stem}.any.html"))
        .or_else(|| {
            rel.strip_suffix(".window.js")
                .map(|stem| format!("{stem}.window.html"))
        });
    let Some(page_path) = wrapped else {
        // Un test HTML est décodé comme le navigateur décoderait la page.
        let url = Url::parse(&format!("{ORIGIN}/{rel}")).ok()?;
        let encoding = rutilium_content::encoding::from_bom(&bytes)
            .or_else(|| declared_encoding(suite, rel))
            .unwrap_or_else(|| {
                if rutilium_content::xml_content_type(content_type(rel)).is_some() {
                    rutilium_content::encoding::sniff_xml(&bytes)
                } else {
                    rutilium_content::encoding::sniff_document(&bytes)
                }
            });
        return Some((url, encoding.decode(&bytes), encoding));
    };
    let source = String::from_utf8_lossy(&bytes).into_owned();
    let mut html = String::from(
        "<!doctype html>\n<meta charset=utf-8>\n\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n",
    );
    if let Some(title) = meta(&source, "title") {
        let _ = writeln!(html, "<title>{}</title>", title.replace('<', "&lt;"));
    }
    for script in metas(&source, "script") {
        let _ = writeln!(
            html,
            "<script src=\"{}\"></script>",
            script.replace('"', "&quot;")
        );
    }
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let _ = writeln!(html, "<div id=log></div>\n<script src=\"{file}\"></script>");
    let url = Url::parse(&format!("{ORIGIN}/{page_path}")).ok()?;
    Some((url, html, rutilium_content::encoding::UTF_8))
}

/// Encodage qu'annonce l'en-tête `Content-Type` du fichier `.headers`
/// voisin de la ressource `rel`.
fn declared_encoding(suite: &Path, rel: &str) -> Option<Encoding> {
    let headers = std::fs::read_to_string(suite.join(format!("{rel}.headers"))).ok()?;
    headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-type")
            .then(|| rutilium_content::encoding::from_content_type(value))
            .flatten()
    })
}

/// Document de cadre `url`, servi depuis la suite et décodé comme le ferait
/// le navigateur : l'encodage qu'annonce l'en-tête `Content-Type` du
/// fichier `.headers` voisin, sinon celui que le document déclare
/// lui-même, sinon `parent`, celui de la page du test.
fn read_document(suite: &Path, url: &Url, parent: Encoding) -> Option<String> {
    let bytes = read_url_bytes(suite, url)?;
    let rel = url.path().trim_start_matches('/');
    // Une marque d'ordre d'octets l'emporte sur l'en-tête.
    let encoding = rutilium_content::encoding::from_bom(&bytes)
        .or_else(|| declared_encoding(suite, rel))
        .unwrap_or_else(|| {
            if rutilium_content::xml_content_type(content_type(rel)).is_some() {
                rutilium_content::encoding::sniff_xml(&bytes)
            } else {
                rutilium_content::encoding::sniff_document_in(&bytes, Some(parent))
            }
        });
    Some(encoding.decode(&bytes))
}

/// Contenu texte de la ressource `url`, servie depuis la suite.
fn read_url(suite: &Path, url: &Url) -> Option<String> {
    read_url_bytes(suite, url).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Contenu de la ressource `url`, servie depuis la suite. Seule l'origine des
/// tests est servie, et jamais un chemin qui sort de la suite.
fn read_url_bytes(suite: &Path, url: &Url) -> Option<Vec<u8>> {
    if !url.as_str().starts_with(ORIGIN) {
        return None;
    }
    let path = url.path();
    if path == "/resources/testharnessreport.js" {
        return Some(REPORT_JS.as_bytes().to_vec());
    }
    if path == "/resources/testdriver-vendor.js" {
        return Some(VENDOR_JS.as_bytes().to_vec());
    }
    // Fin d'une suite de gestes (voir `vendor.js`) : servi après qu'ils ont
    // été joués, ce script résout la promesse rendue au test.
    if let Some(rank) = path
        .strip_prefix("/resources/wpt-played/")
        .and_then(|name| name.strip_suffix(".js"))
        .and_then(|rank| rank.parse::<u32>().ok())
    {
        return Some(format!("window.__wptPlayed({rank});").into_bytes());
    }
    let rel = path.trim_start_matches('/');
    if rel
        .split('/')
        .any(|part| part == ".." || part.contains(':') || part.contains('\\'))
    {
        return None;
    }
    std::fs::read(suite.join(rel)).ok()
}

/// Type MIME d'après l'extension du chemin.
fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" | "htm" => "text/html",
        "js" => "text/javascript",
        "json" => "application/json",
        "css" => "text/css",
        "xhtml" | "xht" => "application/xhtml+xml",
        "svg" => "image/svg+xml",
        "xml" => "application/xml",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

// ---------------------------------------------------------------------------
// Processus père : toute la liste
// ---------------------------------------------------------------------------

/// Exécute tous les tests, plusieurs à la fois, chacun dans un processus fils.
fn run_all(suite: &Path, tests: &[String], mode: &str) -> Vec<(String, Outcome)> {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            eprintln!("exécutable introuvable : {e}");
            return Vec::new();
        }
    };
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Outcome)>> = Mutex::new(Vec::with_capacity(tests.len()));
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(test) = tests.get(i) else {
                        break;
                    };
                    let outcome = run_one(&exe, suite, test, mode);
                    if let Ok(mut all) = results.lock() {
                        all.push((i, outcome));
                    }
                }
            });
        }
    });
    let mut all = results.into_inner().unwrap_or_default();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter()
        .filter_map(|(i, outcome)| Some((tests.get(i)?.clone(), outcome)))
        .collect()
}

/// Lance le processus fils d'un test (`mode` : `--un` ou `--un-ref`) et
/// interprète sa sortie.
fn run_one(exe: &Path, suite: &Path, test: &str, mode: &str) -> Outcome {
    let child = Command::new(exe)
        .arg("--suite")
        .arg(suite)
        .arg(mode)
        .arg(test)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return Outcome::NoResult(format!("lancement impossible : {e}")),
    };
    // La sortie est lue à part : un tube plein bloquerait le fils.
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = out.read_to_end(&mut bytes);
            bytes
        })
    });
    let started = Instant::now();
    let mut killed = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() > KILL_AFTER => {
                let _ = child.kill();
                let _ = child.wait();
                killed = true;
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let bytes = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut subtests = Vec::new();
    let mut harness: Option<(u32, String)> = None;
    let mut note = String::new();
    for line in text.lines() {
        let mut parts = line.splitn(4, '\t');
        match parts.next() {
            Some("WPT-T") => {
                let status = parts.next().and_then(|s| s.parse::<u32>().ok());
                subtests.push(Subtest {
                    pass: status == Some(0),
                    name: parts.next().unwrap_or("").to_owned(),
                    message: parts.next().unwrap_or("").to_owned(),
                });
            }
            Some("WPT-H") => {
                let status = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                harness = Some((status, parts.next().unwrap_or("").to_owned()));
            }
            Some("WPT-X") => note = parts.next().unwrap_or("").to_owned(),
            _ => {}
        }
    }
    match harness {
        Some((0, _)) => Outcome::Done(subtests),
        Some((2, _)) => Outcome::HarnessError(subtests, "harness timeout exceeded".to_owned()),
        Some((_, message)) => Outcome::HarnessError(subtests, message),
        None if killed => Outcome::NoResult("endless loop (process killed)".to_owned()),
        None if !note.is_empty() => Outcome::NoResult(note),
        None => Outcome::NoResult(match status.and_then(|s| s.code()) {
            Some(code) => format!("plantage (code {code:#x})"),
            None => "plantage".to_owned(),
        }),
    }
}

// ---------------------------------------------------------------------------
// Rapport
// ---------------------------------------------------------------------------

/// Compteurs d'un dossier.
#[derive(Default)]
struct Tally {
    files: usize,
    files_ok: usize,
    subtests: usize,
    passed: usize,
}

impl Tally {
    fn add(&mut self, outcome: &Outcome) {
        self.files += 1;
        let (subtests, clean) = match outcome {
            Outcome::Done(s) => (s.as_slice(), true),
            Outcome::HarnessError(s, _) => (s.as_slice(), false),
            Outcome::NoResult(_) => (&[][..], false),
        };
        let passed = subtests.iter().filter(|s| s.pass).count();
        self.subtests += subtests.len();
        self.passed += passed;
        if clean && !subtests.is_empty() && passed == subtests.len() {
            self.files_ok += 1;
        }
    }
}

/// Pourcentage à une décimale, virgule française.
fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "—".to_owned();
    }
    // Arrondi au dixième en entiers : pas de flottant, pas de surprise.
    let tenths = (part * 1000 + whole / 2) / whole;
    format!("{}.{}%", tenths / 10, tenths % 10)
}

/// Rapport en Markdown. `publish` donne la forme stable, destinée à
/// `conformance/wpt.md` ; sinon les `shown` premiers échecs sont détaillés.
fn render(
    dirs: &[String],
    results: &[(String, Outcome)],
    publish: bool,
    shown: usize,
    reference: bool,
) -> String {
    if reference {
        return render_reference(dirs, results, publish, shown);
    }
    let mut total = Tally::default();
    let mut by_dir: BTreeMap<String, Tally> = BTreeMap::new();
    for (test, outcome) in results {
        total.add(outcome);
        let dir = test.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
        by_dir.entry(dir).or_default().add(outcome);
    }
    let mut out = String::new();
    let _ = writeln!(out, "# Web Platform Tests\n");
    let _ = writeln!(
        out,
        "Produced by `cargo run --release -p rutilium-wpt -- --publier {}`, on the\n\
         `web-platform-tests/wpt` suite placed in `vendor/wpt`. Only the `testharness.js` tests\n\
         meant for a window are run; a file is \"fully passing\" when the harness\n\
         completes and all its subtests pass.\n",
        dirs.join(" ")
    );
    let _ = writeln!(
        out,
        "**Subtests passed: {} / {} ({})** — fully passing files: {} / {} ({}).\n",
        total.passed,
        total.subtests,
        percent(total.passed, total.subtests),
        total.files_ok,
        total.files,
        percent(total.files_ok, total.files)
    );
    let _ = writeln!(
        out,
        "The subtest rate overestimates conformance: a file that crashes or that the harness\n\
         gives up on reports no subtest, so it makes none fail. The file rate is the more\n\
         honest of the two.\n"
    );
    let _ = writeln!(out, "| Directory | Files passing | Subtests passed |");
    let _ = writeln!(out, "|---|---:|---:|");
    for (dir, t) in &by_dir {
        let _ = writeln!(
            out,
            "| `{dir}` | {} / {} | {} / {} ({}) |",
            t.files_ok,
            t.files,
            t.passed,
            t.subtests,
            percent(t.passed, t.subtests)
        );
    }
    let _ = writeln!(out, "\n## Files not fully passing\n");
    let _ = writeln!(out, "| File | Subtests | Cause |");
    let _ = writeln!(out, "|---|---:|---|");
    let mut details = String::new();
    let mut detailed = 0usize;
    for (test, outcome) in results {
        let (subtests, cause): (&[Subtest], String) = match outcome {
            Outcome::Done(s) if !s.is_empty() && s.iter().all(|t| t.pass) => continue,
            Outcome::Done(s) if s.is_empty() => (s, "no subtest".to_owned()),
            Outcome::Done(s) => (s, String::new()),
            Outcome::HarnessError(s, m) => (s, format!("harness: {}", cell(m))),
            Outcome::NoResult(m) => (&[], cell(m)),
        };
        let passed = subtests.iter().filter(|s| s.pass).count();
        let _ = writeln!(
            out,
            "| `{test}` | {passed} / {} | {cause} |",
            subtests.len()
        );
        for t in subtests.iter().filter(|t| !t.pass) {
            if detailed >= shown {
                break;
            }
            detailed += 1;
            let _ = writeln!(details, "- `{test}` — {}: {}", t.name, t.message);
        }
    }
    if !publish && !details.is_empty() {
        let _ = writeln!(out, "\n## First failures\n\n{details}");
    }
    out
}

/// Rapport des tests de référence, en Markdown : un test par fichier.
fn render_reference(
    dirs: &[String],
    results: &[(String, Outcome)],
    publish: bool,
    shown: usize,
) -> String {
    /// Compteurs d'un dossier : fichiers, réussis, réussis sur une page unie,
    /// références absentes.
    #[derive(Default)]
    struct Count {
        files: usize,
        passed: usize,
        uniform: usize,
        missing: usize,
    }
    /// `Ok(page unie ?)` pour une réussite, `Err(cause)` sinon.
    fn status(outcome: &Outcome) -> Result<bool, String> {
        match outcome {
            Outcome::Done(s) | Outcome::HarnessError(s, _) => match s.first() {
                Some(t) if t.pass => Ok(t.message == reftest::UNIFORM),
                Some(t) => Err(t.message.clone()),
                None => Err("no result".to_owned()),
            },
            Outcome::NoResult(m) => Err(m.clone()),
        }
    }
    let mut total = Count::default();
    let mut by_dir: BTreeMap<String, Count> = BTreeMap::new();
    for (test, outcome) in results {
        let dir = test.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
        let entry = by_dir.entry(dir).or_default();
        let result = status(outcome);
        for count in [&mut total, entry] {
            count.files += 1;
            match &result {
                Ok(uniform) => {
                    count.passed += 1;
                    count.uniform += usize::from(*uniform);
                }
                Err(cause) => {
                    count.missing += usize::from(cause.ends_with(reftest::UNREADABLE));
                }
            }
        }
    }
    let mut out = String::new();
    let _ = writeln!(out, "# Web Platform Tests: reference tests\n");
    let _ = writeln!(
        out,
        "Produced by `cargo run --release -p rutilium-wpt -- --ref --publier {}`, on the\n\
         `web-platform-tests/wpt` suite placed in `vendor/wpt`. Each test is drawn in a\n\
         800 × 600 pixel window, then compared pixel by pixel with the page it designates\n\
         through `<link rel=\"match\">` (or `mismatch`: they must then differ).\n",
        dirs.join(" ")
    );
    let _ = writeln!(
        out,
        "**Tests passed: {} / {} ({})**, including {} on a single-color page.\n",
        total.passed,
        total.files,
        percent(total.passed, total.files),
        total.uniform
    );
    let _ = writeln!(
        out,
        "A pass says that the test and its reference are drawn the same way, not that the\n\
         drawing is right: two empty pages are identical. Passes \"on a single-color page\"\n\
         are counted separately for this reason; some are legitimate (the test expects a\n\
         blank page), others are not.\n"
    );
    if total.missing > 0 {
        let _ = writeln!(
            out,
            "{} tests fail without having been compared: their reference is not in the local\n\
             copy of the suite.\n",
            total.missing
        );
    }
    let _ = writeln!(out, "| Directory | Tests passed | of which single-color |");
    let _ = writeln!(out, "|---|---:|---:|");
    for (dir, count) in &by_dir {
        let _ = writeln!(
            out,
            "| `{dir}` | {} / {} ({}) | {} |",
            count.passed,
            count.files,
            percent(count.passed, count.files),
            count.uniform
        );
    }
    if !publish {
        let _ = writeln!(out, "\n## First failures\n");
        for (test, cause) in results
            .iter()
            .filter_map(|(test, outcome)| Some((test, status(outcome).err()?)))
            .take(shown)
        {
            let _ = writeln!(out, "- `{test}` — {}", cell(&cause));
        }
    }
    out
}

/// Journal : une ligne par sous-test (`PASS` ou `FAIL`, fichier, nom) et une
/// par fichier (`FILE-OK` ou `FILE-KO`), pour comparer deux exécutions.
fn journal_text(results: &[(String, Outcome)]) -> String {
    let mut out = String::new();
    for (test, outcome) in results {
        let (subtests, clean) = match outcome {
            Outcome::Done(s) => (s.as_slice(), true),
            Outcome::HarnessError(s, _) => (s.as_slice(), false),
            Outcome::NoResult(_) => (&[][..], false),
        };
        let all = clean && !subtests.is_empty() && subtests.iter().all(|t| t.pass);
        let _ = writeln!(out, "{}\t{test}", if all { "FILE-OK" } else { "FILE-KO" });
        for t in subtests {
            let _ = writeln!(
                out,
                "{}\t{test}\t{}",
                if t.pass { "PASS" } else { "FAIL" },
                t.name
            );
        }
    }
    out
}

/// Texte borné et sans barre verticale, pour une cellule de tableau.
fn cell(text: &str) -> String {
    let mut s: String = text.chars().take(120).collect();
    s = s.replace('|', "\\|");
    s
}
