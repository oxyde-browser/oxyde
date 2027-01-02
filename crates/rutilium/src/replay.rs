//! Offline replay of a page recorded by `--diagnostic` (`--replay DIR`).
//!
//! Every HTTP request is answered from the recording instead of the network:
//! `reseau.log` says which requests were made and how the server answered,
//! `recu/` holds the bodies that were kept. A request the recording does not
//! know fails, and says so on standard error, so a replay never touches the
//! network. This is what lets a defect seen on a real site be studied, and
//! reduced to a test, on a machine that cannot reach that site.
//!
//! A recording comes from another machine and is not trusted: a line of the
//! log may only name files of the recording itself (see [`plain_name`]), and
//! sockets (`WebSocket`, `EventSource`) are refused while a replay is active
//! (see [`refuses_socket`]), so a recorded page cannot read a local file nor
//! send anything out.
//!
//! All network access of the browser goes through `network::send` and
//! `network::open_socket`, which both run in the browser process, also with
//! `--multi-process`: enabling the replay there covers every renderer.
//!
//! LIMIT: bodies that were not kept (images, fonts, anything over the size
//! cap) come back empty. A recording made before response headers were kept
//! (no `entetes/` folder) is replayed with the `content-type` alone, plus
//! `access-control-allow-origin: *` so that the page's cross-origin
//! `fetch()` calls are not all refused; CORS is then more lenient than it
//! was on the real site.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use sagenite::HttpRequest;

use crate::network::{NetFailure, NetResponse};

/// One recorded answer.
struct Entry {
    final_url: String,
    status: u16,
    content_type: String,
    /// Path of the kept body under the recording, if any.
    body: Option<PathBuf>,
    /// Path of the recorded response headers.
    headers: PathBuf,
}

struct Recording {
    /// Answers by method and requested URL, in recorded order.
    answers: HashMap<(String, String), Vec<Entry>>,
    /// How many times each request has been replayed so far.
    served: Mutex<HashMap<(String, String), usize>>,
}

static RECORDING: OnceLock<Recording> = OnceLock::new();

/// Whether `name` is a plain file name, as `--diagnostic` writes them:
/// ASCII letters, digits, `.`, `-` and `_` only, and not made of dots alone.
/// Anything else (a path separator, `..`, a drive letter) is refused, so a
/// log line cannot point outside the recording.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && name.bytes().any(|b| b != b'.')
}

/// Whether a replay is active and therefore refuses to open the socket
/// (`WebSocket` or `EventSource`) to `url`; says so on standard error.
pub(crate) fn refuses_socket(url: &url::Url) -> bool {
    if RECORDING.get().is_none() {
        return false;
    }
    eprintln!("[replay] socket refused: {url}");
    true
}

/// Parses one line of `reseau.log`:
/// `NNNN METHOD URL[ -> FINAL] : STATUS [TYPE] N octets[ (recu/NAME)]`.
/// Failed requests (`ÉCHEC`) are skipped: they fail again on replay. So is
/// a line whose number or body name is not a plain file name.
fn parse_line(dir: &Path, line: &str) -> Option<((String, String), Entry)> {
    let mut parts = line.splitn(3, ' ');
    let number = parts.next()?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let method = parts.next()?.to_owned();
    let rest = parts.next()?;
    // The status follows the last " : " that is itself followed by " [".
    let split = rest
        .rmatch_indices(" : ")
        .map(|(index, _)| index)
        .find(|index| {
            rest[index + 3..]
                .split_once(' ')
                .is_some_and(|(status, after)| {
                    status.parse::<u16>().is_ok() && after.starts_with('[')
                })
        })?;
    let (urls, answer) = (&rest[..split], &rest[split + 3..]);
    let (url, final_url) = match urls.split_once(" -> ") {
        Some((url, final_url)) => (url, final_url),
        None => (urls, urls),
    };
    let (status, after) = answer.split_once(' ')?;
    let status = status.parse().ok()?;
    let content_type = after.strip_prefix('[')?.split_once(']')?.0.to_owned();
    let body = match after
        .rsplit_once(" (recu/")
        .and_then(|(_, name)| name.strip_suffix(')'))
    {
        Some(name) if plain_name(name) => Some(dir.join("recu").join(name)),
        Some(name) => {
            eprintln!("[replay] line {number} skipped, unsafe body name: {name}");
            return None;
        }
        None => None,
    };
    Some((
        (method, url.to_owned()),
        Entry {
            final_url: final_url.to_owned(),
            status,
            content_type,
            body,
            headers: dir.join("entetes").join(format!("{number}.txt")),
        },
    ))
}

/// Turns replay on, from the recording in `dir`.
pub(crate) fn enable(dir: &Path) -> std::io::Result<()> {
    let log = std::fs::read_to_string(dir.join("reseau.log"))?;
    let mut answers: HashMap<(String, String), Vec<Entry>> = HashMap::new();
    for line in log.lines() {
        if let Some((key, entry)) = parse_line(dir, line) {
            answers.entry(key).or_default().push(entry);
        }
    }
    // A second call keeps the first recording.
    let _ = RECORDING.set(Recording {
        answers,
        served: Mutex::new(HashMap::new()),
    });
    Ok(())
}

/// The recorded answer to `request`, or `None` when replay is off.
pub(crate) fn answer(request: &HttpRequest) -> Option<Result<NetResponse, NetFailure>> {
    let recording = RECORDING.get()?;
    let key = (request.method.clone(), request.url.to_string());
    let Some(entries) = recording.answers.get(&key) else {
        eprintln!("[replay] not recorded: {} {}", request.method, request.url);
        return Some(Err(NetFailure::other("request absent from the recording")));
    };
    // A request made several times gets its successive answers; the last
    // one is repeated after that.
    let turn = {
        let mut served = recording
            .served
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let count = served.entry(key).or_insert(0);
        let turn = (*count).min(entries.len() - 1);
        *count += 1;
        turn
    };
    let entry = entries.get(turn)?;
    let body = entry
        .body
        .as_ref()
        .and_then(|path| std::fs::read(path).ok())
        .unwrap_or_default();
    let url = match url::Url::parse(&entry.final_url) {
        Ok(url) => url,
        Err(_) => request.url.clone(),
    };
    let headers = match std::fs::read_to_string(&entry.headers) {
        Ok(text) => text
            .lines()
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect(),
        // Older recording: see the module's LIMIT.
        Err(_) => {
            let origin = request
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("origin"))
                .map_or("*", |(_, value)| value);
            let mut headers = vec![
                ("access-control-allow-origin".to_owned(), origin.to_owned()),
                (
                    "access-control-allow-credentials".to_owned(),
                    "true".to_owned(),
                ),
            ];
            if !entry.content_type.is_empty() {
                headers.push(("content-type".to_owned(), entry.content_type.clone()));
            }
            headers
        }
    };
    Some(Ok(NetResponse {
        url,
        status: entry.status,
        headers,
        body,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_line_cannot_name_a_file_outside_the_recording() {
        let dir = Path::new("/enregistrement");
        for name in [
            "../../secret.txt",
            "..",
            "a/b.html",
            "a\\b.html",
            "C:secret.txt",
            "/etc/passwd",
            "",
        ] {
            let line =
                format!("0001 GET https://exemple.test/ : 200 [text/html] 5 octets (recu/{name})");
            assert!(parse_line(dir, &line).is_none(), "{name}");
        }
        // The number names the headers file: digits only.
        for number in ["../0001", "..", "1/2", "x"] {
            let line = format!("{number} GET https://exemple.test/ : 200 [text/html] 5 octets");
            assert!(parse_line(dir, &line).is_none(), "{number}");
        }
        assert!(plain_name("0001-www.exemple.test_a.html"));
    }

    #[test]
    fn a_log_line_gives_the_request_and_its_answer() {
        let dir = Path::new("/enregistrement");
        let ((method, url), entry) = parse_line(
            dir,
            "0001 GET https://exemple.test/ -> https://www.exemple.test/a : 200 [text/html; charset=utf-8] 12 octets (recu/0001-www.exemple.test_a.html)",
        )
        .expect("line");
        assert_eq!(
            (method.as_str(), url.as_str()),
            ("GET", "https://exemple.test/")
        );
        assert_eq!(entry.final_url, "https://www.exemple.test/a");
        assert_eq!(entry.status, 200);
        assert_eq!(entry.content_type, "text/html; charset=utf-8");
        assert_eq!(
            entry.body.as_deref(),
            Some(dir.join("recu/0001-www.exemple.test_a.html").as_path())
        );
        // A body that was not kept, and a URL that itself contains " : ".
        let (_, image) = parse_line(
            dir,
            "0002 POST https://exemple.test/x?q=a : b : 404 [image/png] 9 octets",
        )
        .expect("line");
        assert_eq!((image.status, image.body), (404, None));
        assert_eq!(image.headers, dir.join("entetes/0002.txt"));
        assert_eq!(image.final_url, "https://exemple.test/x?q=a : b");
        // A failed request is not replayed.
        assert!(
            parse_line(
                dir,
                "0003 GET https://exemple.test/y : ÉCHEC ERR_FAILED — coupure"
            )
            .is_none()
        );
    }
}
