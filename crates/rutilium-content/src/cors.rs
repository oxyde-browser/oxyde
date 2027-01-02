//! Règles du standard Fetch appliquées aux requêtes des scripts : en-têtes
//! interdits, requêtes « simples » et pré-vérification CORS
//! (<https://fetch.spec.whatwg.org/>).
//!
//! The embedder sends the requests, one step at a time: [`follow`] tells which
//! ones, preflights and redirections included, and what comes back is refused
//! at the first step that does not allow it.
//!
//! KNOWN LIMITS: preflights are not cached (`Access-Control-Max-Age`);
//! referrer policies, `cache`, `integrity` and `keepalive` have no effect.

use url::{Origin, Url};

use crate::{FetchRequest, FetchResponse};

/// Redirections followed at most, as the Fetch standard says.
const MAX_REDIRECTS: usize = 20;

/// What an answer from another origin is good for (`mode` of a request).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchMode {
    /// It can be read, if its server allows it.
    Cors,
    /// It can be used and not read: a script element, `mode: "no-cors"`.
    NoCors,
    /// Nothing: it is refused.
    SameOrigin,
}

impl FetchMode {
    /// Its name in the standard, and in the header `Sec-Fetch-Mode`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Cors => "cors",
            Self::NoCors => "no-cors",
            Self::SameOrigin => "same-origin",
        }
    }
}

/// Whether cookies go with a request, and are kept from its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credentials {
    /// Never.
    Omit,
    /// As long as the request stays in the origin of the document.
    SameOrigin,
    /// Always; another origin must then accept it by name.
    Include,
}

/// What becomes of a redirection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedirectMode {
    /// It is followed.
    Follow,
    /// The request fails.
    Error,
    /// The script is told that there is one, and no more.
    Manual,
}

/// What a script may know of an answer (`type` of a response).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseKind {
    /// Everything: it comes from the origin of the document.
    Basic,
    /// What another origin allows.
    Cors,
    /// Nothing: another origin did not have to allow anything.
    Opaque,
    /// That it is a redirection.
    OpaqueRedirect,
}

rutilium_ipc::ipc_enum!(FetchMode { 0 => Cors, 1 => NoCors, 2 => SameOrigin });
rutilium_ipc::ipc_enum!(Credentials { 0 => Omit, 1 => SameOrigin, 2 => Include });
rutilium_ipc::ipc_enum!(RedirectMode { 0 => Follow, 1 => Error, 2 => Manual });
rutilium_ipc::ipc_enum!(ResponseKind { 0 => Basic, 1 => Cors, 2 => Opaque, 3 => OpaqueRedirect });

/// En-têtes qu'un script ne peut jamais poser (Fetch §2.2.2).
const FORBIDDEN: &[&str] = &[
    "accept-charset",
    "accept-encoding",
    "access-control-request-headers",
    "access-control-request-method",
    "connection",
    "content-length",
    "cookie",
    "cookie2",
    "date",
    "dnt",
    "expect",
    "host",
    "keep-alive",
    "origin",
    "referer",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "user-agent",
    "via",
];

/// Vrai si un script n'a pas le droit de poser l'en-tête `name`.
pub(crate) fn is_forbidden_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    FORBIDDEN.contains(&name.as_str()) || name.starts_with("proxy-") || name.starts_with("sec-")
}

/// Vrai si `name` est un nom d'en-tête valide (un « token » HTTP).
pub(crate) fn is_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Vrai si `value` peut être la valeur d'un en-tête.
pub(crate) fn is_header_value(value: &str) -> bool {
    !value.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n'))
}

/// Vrai si `name` est une méthode HTTP valide et permise aux scripts.
pub(crate) fn is_allowed_method(name: &str) -> bool {
    is_header_name(name)
        && !["CONNECT", "TRACE", "TRACK"]
            .iter()
            .any(|forbidden| name.eq_ignore_ascii_case(forbidden))
}

/// Met en majuscules les méthodes usuelles (`post` → `POST`).
pub(crate) fn normalize_method(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    if ["DELETE", "GET", "HEAD", "OPTIONS", "POST", "PUT"].contains(&upper.as_str()) {
        upper
    } else {
        name.to_owned()
    }
}

/// Vrai si l'en-tête figure sur la liste sûre de CORS : il ne déclenche pas
/// de pré-vérification (Fetch §2.2.2, « CORS-safelisted request-header »).
pub(crate) fn is_safelisted(name: &str, value: &str) -> bool {
    if value.len() > 128 {
        return false;
    }
    match name.to_ascii_lowercase().as_str() {
        "accept" | "accept-language" | "content-language" => true,
        "content-type" => {
            let essence = value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            matches!(
                essence.as_str(),
                "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain"
            )
        }
        _ => false,
    }
}

/// Noms, en minuscules et triés, des en-têtes de `headers` hors liste sûre.
fn unsafe_header_names(headers: &[(String, String)]) -> Vec<String> {
    let mut names: Vec<String> = headers
        .iter()
        .filter(|(name, value)| !is_safelisted(name, value))
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Vrai si une requête vers une autre origine doit être précédée d'une
/// pré-vérification : méthode ou en-têtes hors des requêtes « simples ».
fn needs_preflight(method: &str, headers: &[(String, String)]) -> bool {
    !matches!(method, "GET" | "HEAD" | "POST") || !unsafe_header_names(headers).is_empty()
}

/// Value of the header `name` in `headers`; if it is there several times, all
/// of them, separated by commas.
fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    let values: Vec<&str> = headers
        .iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

/// Valeurs, séparées par des virgules et en minuscules, de l'en-tête `name`.
fn listed(headers: &[(String, String)], name: &str) -> Vec<String> {
    header(headers, name)
        .unwrap_or_default()
        .split(',')
        .map(|item| item.trim().to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Checks that `headers`, those of an answer, let a script of `origin` read it
/// (Fetch, "CORS check"). `include`: the cookies took part in the request; the
/// server must then name the origin and say that it knows.
///
/// # Errors
/// What is missing, for the script.
pub fn origin_allowed(
    headers: &[(String, String)],
    origin: &str,
    include: bool,
) -> Result<(), String> {
    let refused = |what: &str| Err(format!("blocked by the same-origin policy ({what})"));
    match header(headers, "access-control-allow-origin").as_deref() {
        None => refused("no Access-Control-Allow-Origin header allows it"),
        Some("*") if !include => Ok(()),
        Some("*") => refused("'*' does not allow a request with credentials"),
        Some(allowed) if allowed != origin => {
            refused("the Access-Control-Allow-Origin header is for another origin")
        }
        Some(_) if !include => Ok(()),
        Some(_) => match header(headers, "access-control-allow-credentials").as_deref() {
            Some("true") => Ok(()),
            _ => refused("credentials are not allowed"),
        },
    }
}

/// What a script sees of `headers`, those of an answer from another origin
/// that it may read: the usual ones, and those that the server exposes.
pub(crate) fn exposed_headers(
    headers: Vec<(String, String)>,
    include: bool,
) -> Vec<(String, String)> {
    const ALWAYS: [&str; 7] = [
        "cache-control",
        "content-language",
        "content-length",
        "content-type",
        "expires",
        "last-modified",
        "pragma",
    ];
    let exposed = listed(&headers, "access-control-expose-headers");
    let all = !include && exposed.iter().any(|name| name == "*");
    headers
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_ascii_lowercase();
            all || ALWAYS.contains(&name.as_str()) || exposed.contains(&name)
        })
        .collect()
}

/// A request to send just as it is: its redirection, if the answer is one, is
/// not to be followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// HTTP method.
    pub method: String,
    /// Address, in `http` or `https`.
    pub url: Url,
    /// Headers.
    pub headers: Vec<(String, String)>,
    /// Body.
    pub body: Vec<u8>,
    /// False: no cookie goes with it, and none is kept from its answer.
    pub with_cookies: bool,
}

/// En-têtes de la requête de pré-vérification (`OPTIONS`) à envoyer avant
/// une requête `method` munie de `headers`, au nom de `origin`.
fn preflight_headers(
    method: &str,
    headers: &[(String, String)],
    origin: &str,
) -> Vec<(String, String)> {
    let mut out = vec![(
        "Access-Control-Request-Method".to_owned(),
        method.to_owned(),
    )];
    let names = unsafe_header_names(headers);
    if !names.is_empty() {
        out.push(("Access-Control-Request-Headers".to_owned(), names.join(",")));
    }
    out.push(("Origin".to_owned(), origin.to_owned()));
    out
}

/// Vérifie que `response`, la réponse du serveur à la pré-vérification,
/// autorise la requête (Fetch §4.8, « CORS-preflight fetch »).
fn preflight_allows(
    (method, headers): (&str, &[(String, String)]),
    origin: &str,
    include: bool,
    response: &FetchResponse,
) -> Result<(), String> {
    origin_allowed(&response.headers, origin, include)?;
    if !(200..300).contains(&response.status) {
        return Err("the server did not answer favourably".to_owned());
    }
    // With credentials, `*` is a name like any other.
    let covers = |allowed: &str| allowed == "*" && !include;
    let methods = header(&response.headers, "access-control-allow-methods").unwrap_or_default();
    let method_allowed = matches!(method, "GET" | "HEAD" | "POST")
        || methods
            .split(',')
            .map(str::trim)
            .any(|allowed| covers(allowed) || allowed == method);
    if !method_allowed {
        return Err("the method is not allowed".to_owned());
    }
    let allowed = listed(&response.headers, "access-control-allow-headers");
    let wildcard = allowed.iter().any(|name| covers(name));
    for name in unsafe_header_names(headers) {
        // `Authorization` doit être nommé : le joker ne le couvre pas.
        if !(allowed.contains(&name) || (wildcard && name != "authorization")) {
            return Err(format!("header '{name}' is not allowed"));
        }
    }
    Ok(())
}

/// Sends `request` through `send`, step by step, and gives the answer that the
/// page gets (Fetch, "main fetch" and "HTTP-redirect fetch"). Each step is
/// checked: once a request has gone through another origin, all those that it
/// reaches must allow it, that of the document too.
///
/// # Errors
/// A message for the script: a failure of `send`, or a refusal.
pub fn follow(
    request: &FetchRequest,
    mut send: impl FnMut(Step) -> Result<FetchResponse, String>,
) -> Result<FetchResponse, String> {
    let document = request.initiator.origin();
    let include = request.credentials == Credentials::Include;
    let mut origin = document.ascii_serialization();
    let (mut method, mut url) = (request.method.clone(), request.url.clone());
    let (mut headers, mut body) = (request.headers.clone(), request.body.clone());
    let mut crossed = false;
    for _ in 0..=MAX_REDIRECTS {
        crossed |= !is_own(&document, &url);
        if crossed && request.mode == FetchMode::SameOrigin {
            return Err(refusal(&url, "another origin is not allowed"));
        }
        if crossed && request.mode == FetchMode::NoCors && request.redirect != RedirectMode::Follow
        {
            return Err(refusal(&url, "redirections must be followed in this mode"));
        }
        let asks = crossed && request.mode == FetchMode::Cors;
        if asks && needs_preflight(&method, &headers) {
            let answer = send(Step {
                method: "OPTIONS".to_owned(),
                url: url.clone(),
                headers: preflight_headers(&method, &headers, &origin),
                body: Vec::new(),
                with_cookies: false,
            })?;
            preflight_allows((&method, &headers), &origin, include, &answer)
                .map_err(|what| refusal(&url, &format!("refused by the CORS preflight: {what}")))?;
        }
        let mut sent = headers.clone();
        // `Origin` accompagne toute requête vers une autre origine, et toute
        // requête qui n'est ni `GET` ni `HEAD`.
        if asks || !matches!(method.as_str(), "GET" | "HEAD") {
            sent.push(("Origin".to_owned(), origin.clone()));
        }
        let response = send(Step {
            method: method.clone(),
            url: url.clone(),
            headers: sent,
            body: body.clone(),
            with_cookies: match request.credentials {
                Credentials::Omit => false,
                Credentials::SameOrigin => !crossed,
                Credentials::Include => true,
            },
        })?;
        // An embedder may have followed a redirection all the same (a page
        // played again from a recording).
        crossed |= !is_own(&document, &response.url);
        if crossed && request.mode == FetchMode::SameOrigin {
            return Err(refusal(&response.url, "another origin is not allowed"));
        }
        let asks = crossed && request.mode == FetchMode::Cors;
        if asks {
            origin_allowed(&response.headers, &origin, include)
                .map_err(|what| refusal(&response.url, &what))?;
        }
        let location = header(&response.headers, "location")
            .filter(|_| matches!(response.status, 301 | 302 | 303 | 307 | 308));
        let Some(location) = location else {
            let kind = match request.mode {
                _ if !crossed => ResponseKind::Basic,
                FetchMode::NoCors => ResponseKind::Opaque,
                FetchMode::Cors | FetchMode::SameOrigin => ResponseKind::Cors,
            };
            return Ok(FetchResponse { kind, ..response });
        };
        match request.redirect {
            RedirectMode::Follow => {}
            RedirectMode::Error => return Err(refusal(&url, "it is a redirection")),
            RedirectMode::Manual => {
                return Ok(FetchResponse {
                    url: request.url.clone(),
                    status: 0,
                    headers: Vec::new(),
                    body: Vec::new(),
                    kind: ResponseKind::OpaqueRedirect,
                });
            }
        }
        let mut next = url
            .join(&location)
            .map_err(|error| refusal(&url, &format!("invalid redirection ({error})")))?;
        if !matches!(next.scheme(), "http" | "https") {
            return Err(refusal(&url, "it redirects to another protocol"));
        }
        // Jamais de rétrogradation de https vers http.
        if url.scheme() == "https" && next.scheme() != "https" {
            return Err(refusal(&url, "insecure redirection"));
        }
        if next.fragment().is_none() {
            next.set_fragment(url.fragment());
        }
        let named = !next.username().is_empty() || next.password().is_some();
        if named && (asks || request.mode == FetchMode::Cors && !is_own(&document, &next)) {
            return Err(refusal(&url, "it redirects to an address with credentials"));
        }
        if next.origin() != url.origin() {
            // From one origin to another, neither being that of the document:
            // no one knows any more on whose behalf it comes.
            if !is_own(&document, &url) {
                "null".clone_into(&mut origin);
            }
            // Un jeton d'accès ne suit pas vers une autre origine.
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        }
        let to_get = match response.status {
            301 | 302 => method == "POST",
            303 => !matches!(method.as_str(), "GET" | "HEAD"),
            _ => false,
        };
        if to_get {
            "GET".clone_into(&mut method);
            body.clear();
            headers.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("content-"));
        }
        url = next;
    }
    Err(refusal(&request.url, "too many redirections"))
}

/// True if `url` is in the origin of `document`. Nothing is in an opaque one.
fn is_own(document: &Origin, url: &Url) -> bool {
    document.is_tuple() && *document == url.origin()
}

/// Message for a request to `url` that is not let through.
fn refusal(url: &Url, what: &str) -> String {
    format!(
        "request to {}: {what}",
        url.host_str().unwrap_or("the remote host")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://page.test";

    fn pairs(headers: &[(&str, &str)]) -> Vec<(String, String)> {
        headers
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn request(method: &str, url: &str, headers: &[(&str, &str)]) -> FetchRequest {
        FetchRequest {
            id: 1,
            initiator: Url::parse(PAGE).expect("url"),
            url: Url::parse(url).expect("url"),
            method: method.to_owned(),
            headers: pairs(headers),
            body: Vec::new(),
            mode: FetchMode::Cors,
            credentials: Credentials::SameOrigin,
            redirect: RedirectMode::Follow,
        }
    }

    /// Follows `request` among `answers`: status and headers, in turn. Gives
    /// what comes of it, and each step: method, address, `Origin`, cookies.
    fn play(
        request: &FetchRequest,
        answers: &[(u16, &[(&str, &str)])],
    ) -> (Result<FetchResponse, String>, Vec<String>) {
        let (mut steps, mut answers) = (Vec::new(), answers.iter());
        let result = follow(request, |step| {
            steps.push(format!(
                "{} {} {} {}",
                step.method,
                step.url,
                header(&step.headers, "origin").unwrap_or_else(|| "-".to_owned()),
                if step.with_cookies { "cookies" } else { "-" }
            ));
            let (status, headers) = answers.next().expect("no more answers");
            Ok(FetchResponse {
                url: step.url,
                status: *status,
                headers: pairs(headers),
                body: b"secret".to_vec(),
                kind: ResponseKind::Basic,
            })
        });
        assert!(answers.next().is_none(), "an answer is left");
        (result, steps)
    }

    const ANY: (&str, &str) = ("access-control-allow-origin", "*");
    const OURS: (&str, &str) = ("access-control-allow-origin", PAGE);
    const NULL: (&str, &str) = ("access-control-allow-origin", "null");
    const COOKIES: (&str, &str) = ("access-control-allow-credentials", "true");

    #[test]
    fn simple_requests_skip_the_preflight() {
        assert!(!needs_preflight("GET", &[]));
        let form = pairs(&[("Content-Type", "application/x-www-form-urlencoded")]);
        assert!(!needs_preflight("POST", &form));
        let json = pairs(&[("Content-Type", "application/json")]);
        assert!(needs_preflight("POST", &json));
        assert!(needs_preflight("PUT", &[]));
        assert!(needs_preflight("GET", &pairs(&[("X-Jeton", "1")])));
    }

    #[test]
    fn forbidden_headers_and_methods() {
        for name in ["Cookie", "host", "Sec-Fetch-Mode", "Proxy-Authorization"] {
            assert!(is_forbidden_header(name), "{name}");
        }
        assert!(!is_forbidden_header("X-Jeton"));
        assert!(is_allowed_method("PATCH"));
        assert!(!is_allowed_method("trace"));
        assert!(!is_allowed_method("GE T"));
        assert_eq!(normalize_method("post"), "POST");
        assert_eq!(normalize_method("patch"), "patch");
    }

    #[test]
    fn preflight_checks_origin_method_and_headers() {
        let wanted = pairs(&[("X-Jeton", "1"), ("Authorization", "a")]);
        assert_eq!(
            preflight_headers("PUT", &wanted, PAGE),
            pairs(&[
                ("Access-Control-Request-Method", "PUT"),
                ("Access-Control-Request-Headers", "authorization,x-jeton"),
                ("Origin", PAGE),
            ])
        );
        let allows = |method: &str, wanted: &[(String, String)], include, status, got| {
            let response = FetchResponse {
                url: Url::parse("https://api.test/v1").expect("url"),
                status,
                headers: pairs(got),
                body: Vec::new(),
                kind: ResponseKind::Basic,
            };
            preflight_allows((method, wanted), PAGE, include, &response).is_ok()
        };
        let named = [
            OURS,
            COOKIES,
            ("access-control-allow-methods", "GET, PUT"),
            ("access-control-allow-headers", "X-Jeton, Authorization"),
        ];
        assert!(allows("PUT", &wanted, false, 204, &named));
        assert!(allows("PUT", &wanted, true, 204, &named));
        assert!(!allows("PUT", &wanted, false, 403, &named));
        assert!(!allows("PATCH", &wanted, false, 204, &named));
        // Le joker ne couvre pas `Authorization`, and nothing with cookies.
        let star = [
            OURS,
            COOKIES,
            ("access-control-allow-methods", "*"),
            ("access-control-allow-headers", "*"),
        ];
        assert!(!allows("PUT", &wanted, false, 200, &star));
        assert!(allows("DELETE", &wanted[..1], false, 200, &star));
        assert!(!allows("DELETE", &[], true, 200, &star));
        assert!(!allows("GET", &wanted[..1], true, 200, &star));
        let other = [("access-control-allow-origin", "https://ailleurs.test")];
        assert!(!allows("GET", &[], false, 200, &other));
    }

    #[test]
    fn another_origin_must_allow_the_reading() {
        let asked = request("GET", "https://api.test/", &[]);
        let (result, steps) = play(&asked, &[(200, &[ANY])]);
        assert_eq!(result.map(|r| r.kind), Ok(ResponseKind::Cors));
        assert_eq!(steps, ["GET https://api.test/ https://page.test -"]);
        for refused in [&[][..], &[NULL], &[OURS, OURS]] {
            assert!(play(&asked, &[(200, refused)]).0.is_err(), "{refused:?}");
        }
        // With cookies, by name only, and knowingly.
        let asked = FetchRequest {
            credentials: Credentials::Include,
            ..asked
        };
        for refused in [&[ANY][..], &[ANY, COOKIES], &[OURS]] {
            assert!(play(&asked, &[(200, refused)]).0.is_err(), "{refused:?}");
        }
        let (result, steps) = play(&asked, &[(200, &[OURS, COOKIES])]);
        assert!(result.is_ok());
        assert_eq!(steps, ["GET https://api.test/ https://page.test cookies"]);
    }

    #[test]
    fn a_way_through_another_origin_is_not_forgotten() {
        let home = ("location", "https://page.test/private");
        let asked = request("GET", "https://api.test/go", &[]);
        // Back to ours: without permission, nothing is read.
        let (result, steps) = play(&asked, &[(302, &[ANY, home]), (200, &[])]);
        assert!(result.is_err());
        assert_eq!(
            steps,
            [
                "GET https://api.test/go https://page.test -",
                "GET https://page.test/private null -",
            ]
        );
        let (result, _) = play(&asked, &[(302, &[ANY, home]), (200, &[OURS])]);
        assert!(result.is_err());
        let (result, _) = play(&asked, &[(302, &[ANY, home]), (200, &[NULL])]);
        assert_eq!(result.map(|r| r.kind), Ok(ResponseKind::Cors));
        // The redirection itself must be allowed.
        assert!(play(&asked, &[(302, &[home])]).0.is_err());
        // From ours to another one: it knows who asks.
        let away = ("location", "https://api.test/v1");
        let (result, steps) = play(
            &request("GET", "https://page.test/go", &[]),
            &[(302, &[away]), (200, &[OURS])],
        );
        assert!(result.is_ok());
        assert_eq!(
            steps,
            [
                "GET https://page.test/go - cookies",
                "GET https://api.test/v1 https://page.test -",
            ]
        );
    }

    #[test]
    fn a_redirection_to_another_origin_has_its_own_preflight() {
        let asked = request(
            "POST",
            "https://page.test/go",
            &[("X-Jeton", "1"), ("Authorization", "a")],
        );
        let away = ("location", "https://api.test/v1");
        let allow = ("access-control-allow-headers", "x-jeton");
        let (result, steps) = play(
            &asked,
            &[(307, &[away]), (204, &[OURS, allow]), (200, &[OURS])],
        );
        assert!(result.is_ok());
        assert_eq!(
            steps,
            [
                "POST https://page.test/go https://page.test cookies",
                "OPTIONS https://api.test/v1 https://page.test -",
                "POST https://api.test/v1 https://page.test -",
            ]
        );
        let (result, steps) = play(&asked, &[(307, &[away]), (204, &[OURS])]);
        assert!(result.is_err());
        assert_eq!(steps.len(), 2, "the request itself is not sent");
    }

    #[test]
    fn modes_say_what_becomes_of_another_origin_and_of_a_redirection() {
        let asked = request("GET", "https://api.test/", &[]);
        let mode = |mode| FetchRequest {
            mode,
            ..asked.clone()
        };
        let (result, steps) = play(&mode(FetchMode::NoCors), &[(200, &[])]);
        assert_eq!(result.map(|r| r.kind), Ok(ResponseKind::Opaque));
        assert_eq!(steps, ["GET https://api.test/ - -"]);
        let (result, steps) = play(&mode(FetchMode::SameOrigin), &[]);
        assert!(result.is_err() && steps.is_empty());

        let away = ("location", "/elsewhere");
        let redirect = |redirect| FetchRequest {
            redirect,
            ..request("GET", "https://page.test/go", &[])
        };
        let (result, _) = play(&redirect(RedirectMode::Manual), &[(302, &[away])]);
        let answer = result.expect("answer");
        assert_eq!(
            (answer.kind, answer.status, answer.body.len()),
            (ResponseKind::OpaqueRedirect, 0, 0)
        );
        assert!(
            play(&redirect(RedirectMode::Error), &[(302, &[away])])
                .0
                .is_err()
        );
        // Neither out of the web, nor in a loop.
        for bad in [
            "file:///etc/passwd",
            "data:,x",
            "http://page.test/",
            "https://",
        ] {
            let (result, _) = play(
                &redirect(RedirectMode::Follow),
                &[(302, &[("location", bad)])],
            );
            assert!(result.is_err(), "{bad}");
        }
        let again = [away];
        let endless = [(302, &again[..]); MAX_REDIRECTS + 1];
        assert!(play(&redirect(RedirectMode::Follow), &endless).0.is_err());
    }

    #[test]
    fn another_origin_shows_the_headers_it_exposes() {
        let seen = |exposed: &str, include| {
            let headers = pairs(&[
                ("content-type", "text/plain"),
                ("x-a", "1"),
                ("x-b", "2"),
                ("Access-Control-Expose-Headers", exposed),
            ]);
            let names: Vec<String> = exposed_headers(headers, include)
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            names.join(" ")
        };
        assert_eq!(seen("", false), "content-type");
        assert_eq!(seen("X-B", false), "content-type x-b");
        assert_eq!(
            seen("*", false),
            "content-type x-a x-b Access-Control-Expose-Headers"
        );
        assert_eq!(seen("*", true), "content-type");
    }
}
