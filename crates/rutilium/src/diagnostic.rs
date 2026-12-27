//! Diagnostic d'une page (`--diagnostic DOSSIER`) : tout ce qu'il faut pour
//! comprendre, après coup, pourquoi une page ne s'affiche pas.
//!
//! Le dossier reçoit :
//!
//! - `reseau.log` : une ligne par requête (méthode, adresse, code de la
//!   réponse ou erreur, type, taille) ;
//! - `recu/` : le corps des réponses textuelles (HTML, feuilles de style,
//!   scripts, JSON), numérotées dans l'ordre d'arrivée ;
//! - `entetes/` : response headers of each request, without `set-cookie` ;
//! - `console.log` : la console de la page, avec les exceptions que la page
//!   a reçues et les erreurs levées par le moteur même rattrapées ;
//! - `dom-final.txt` : l'arbre DOM une fois la page stabilisée.
//!
//! Les en-têtes des requêtes ne sont pas écrits, ni `set-cookie` dans ceux
//! des réponses (ils portent les cookies) ; le diagnostic se lance avec
//! `--no-profile`.

use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use sagenite::HttpRequest;

use crate::network::{NetFailure, NetResponse};

/// Taille au-delà de laquelle un corps n'est pas gardé.
const MAX_BODY: usize = 64 * 1024 * 1024;

struct Sink {
    dir: PathBuf,
    network: Mutex<File>,
    console: Mutex<File>,
    next: AtomicU32,
}

static SINK: OnceLock<Sink> = OnceLock::new();

/// Active le diagnostic : crée `dir` et ses journaux.
pub(crate) fn enable(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir.join("recu"))?;
    fs::create_dir_all(dir.join("entetes"))?;
    let open = |name: &str| {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(dir.join(name))
            .map(Mutex::new)
    };
    let sink = Sink {
        dir: dir.to_path_buf(),
        network: open("reseau.log")?,
        console: open("console.log")?,
        next: AtomicU32::new(0),
    };
    // Un second appel garde le premier dossier.
    let _ = SINK.set(sink);
    rutilium_content::set_diagnostics(true);
    Ok(())
}

/// Vrai si le diagnostic est actif.
pub(crate) fn enabled() -> bool {
    SINK.get().is_some()
}

fn append(file: &Mutex<File>, line: &str) {
    let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
    // Un journal de diagnostic qui ne s'écrit pas ne doit pas arrêter la page.
    let _ = writeln!(file, "{line}");
}

/// Extension du fichier gardé pour un corps de type `content_type`, ou
/// `None` si ce type n'est pas gardé (images, polices, vidéos).
fn extension(content_type: &str, url: &str) -> Option<&'static str> {
    let kind = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let path = url.split(['?', '#']).next().unwrap_or_default();
    if kind.contains("html") {
        Some("html")
    } else if kind.contains("css") || path.ends_with(".css") {
        Some("css")
    } else if kind.contains("javascript") || kind.contains("ecmascript") || path.ends_with(".js") {
        Some("js")
    } else if kind.contains("json") {
        Some("json")
    } else if kind.contains("xml") || kind.starts_with("text/") {
        Some("txt")
    } else {
        None
    }
}

/// Nom de fichier tiré de `url` : son hôte et la fin de son chemin, réduits
/// aux caractères sûrs.
fn file_stem(url: &str) -> String {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = without_scheme.split(['?', '#']).next().unwrap_or_default();
    let cleaned: String = path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let count = cleaned.chars().count();
    if count > 80 {
        // Le début (l'hôte) et la fin (le nom du fichier) disent l'essentiel.
        let head: String = cleaned.chars().take(30).collect();
        let tail: String = cleaned.chars().skip(count - 48).collect();
        format!("{head}__{tail}")
    } else {
        cleaned
    }
}

/// Note la requête `request` et ce qu'elle a donné.
pub(crate) fn record(request: &HttpRequest, result: &Result<NetResponse, NetFailure>) {
    let Some(sink) = SINK.get() else {
        return;
    };
    let number = sink.next.fetch_add(1, Ordering::Relaxed) + 1;
    let line = match result {
        Ok(response) => {
            let content_type = response
                .headers
                .iter()
                .find(|(name, _)| name == "content-type")
                .map_or("", |(_, value)| value.as_str());
            let kept = extension(content_type, response.url.as_str())
                .filter(|_| !response.body.is_empty() && response.body.len() <= MAX_BODY)
                .and_then(|ext| {
                    let name = format!("{number:04}-{}.{ext}", file_stem(response.url.as_str()));
                    fs::write(sink.dir.join("recu").join(&name), &response.body)
                        .ok()
                        .map(|()| name)
                });
            // Response headers, for a faithful replay; `set-cookie` is left
            // out so that no session ends up in a recording.
            let headers: String = response
                .headers
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case("set-cookie"))
                .map(|(name, value)| format!("{name}: {value}\n"))
                .collect();
            let _ = fs::write(
                sink.dir.join("entetes").join(format!("{number:04}.txt")),
                headers,
            );
            let redirected = if response.url == request.url {
                String::new()
            } else {
                format!(" -> {}", response.url)
            };
            format!(
                "{number:04} {} {}{redirected} : {} [{content_type}] {} octets{}",
                request.method,
                request.url,
                response.status,
                response.body.len(),
                kept.map_or_else(String::new, |name| format!(" (recu/{name})")),
            )
        }
        Err(failure) => format!(
            "{number:04} {} {}: FAILED {} — {}",
            request.method, request.url, failure.code, failure.text
        ),
    };
    append(&sink.network, &line);
}

/// Note une ligne de la console de la page.
pub(crate) fn console(level: &str, text: &str) {
    if let Some(sink) = SINK.get() {
        append(&sink.console, &format!("[{level}] {text}"));
    }
}

/// Note une étape du chargement (échec de la page, durée d'une étape).
pub(crate) fn note(text: &str) {
    if let Some(sink) = SINK.get() {
        append(&sink.console, &format!("[rutilium] {text}"));
    }
}

/// Écrit l'arbre DOM final.
pub(crate) fn write_dom(dump: &str) {
    if let Some(sink) = SINK.get() {
        let _ = fs::write(sink.dir.join("dom-final.txt"), dump);
    }
}
