//! Chargement des ressources d'une page : `file:`, `about:`, `data:` et `http(s):`.

use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine as _;
use rutilium_content::{Page, Progress as _, Url, decode_image};

use crate::downloads::Downloads;
use crate::lang::{Lang, tr};
use crate::network::{self, FailureClass, NetFailure};

/// Taille maximale d'une ressource locale chargée en mémoire (64 Mio).
const MAX_RESOURCE_BYTES: u64 = 64 * 1024 * 1024;

/// Moteurs de recherche proposés dans les paramètres. Le premier est celui
/// par défaut : sa version HTML fonctionne sans JavaScript.
pub(crate) const SEARCH_ENGINE_NAMES: [&str; 4] = ["DuckDuckGo", "Brave", "Mojeek", "Google"];

/// Adresse de recherche de chaque moteur de [`SEARCH_ENGINE_NAMES`] ; la
/// requête va dans le paramètre `q`.
const SEARCH_URLS: [&str; 4] = [
    "https://html.duckduckgo.com/html/",
    "https://search.brave.com/search",
    "https://www.mojeek.com/search",
    "https://www.google.com/search",
];

/// Nature d'une erreur de chargement ; détermine la page d'erreur affichée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    /// Le site n'a pas pu être joint.
    Network,
    /// Le certificat du site a été refusé.
    Certificate,
    /// Autre échec (fichier introuvable, adresse invalide…).
    Other,
    /// Le processus de rendu de l'onglet s'est arrêté.
    Crashed,
}
rutilium_ipc::ipc_enum!(ErrorKind {
    0 => Network,
    1 => Certificate,
    2 => Other,
    3 => Crashed,
});

/// Erreur de chargement, présentée à l'utilisateur dans une page d'erreur.
#[derive(Clone, Debug)]
pub(crate) struct LoadError {
    pub(crate) kind: ErrorKind,
    pub(crate) title: String,
    pub(crate) message: String,
    /// Code au format de Chromium, affiché au bas de la page.
    pub(crate) code: String,
    /// Détail technique, affiché sur demande.
    pub(crate) detail: String,
}
rutilium_ipc::ipc_struct!(LoadError {
    kind,
    title,
    message,
    code,
    detail
});

impl LoadError {
    pub(crate) fn other(title: &str, message: String, code: &str) -> Self {
        Self {
            kind: ErrorKind::Other,
            title: title.to_owned(),
            detail: message.clone(),
            message,
            code: code.to_owned(),
        }
    }

    /// Erreur affichée quand le processus de rendu d'un onglet a disparu.
    pub(crate) fn crashed(url: &Url) -> Self {
        Self {
            kind: ErrorKind::Crashed,
            title: tr("This tab crashed", "Cet onglet a planté").to_owned(),
            message: tr(
                "The process showing this page stopped. Your other tabs are not affected: reload the page to get it back.",
                "Le processus qui affichait cette page s'est arrêté. Les autres onglets ne sont pas touchés : rechargez la page pour la retrouver.",
            )
            .to_owned(),
            code: "ERR_RENDERER_CRASHED".to_owned(),
            detail: url.to_string(),
        }
    }
}

/// Résultat d'un chargement : la page, et l'erreur s'il a échoué (la page est
/// alors vide et porte l'adresse demandée, pour que « Réessayer » fonctionne).
#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) page: Page,
    pub(crate) error: Option<LoadError>,
}

fn looks_like_host(input: &str) -> bool {
    let host = input.split(['/', '?', '#']).next().unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    };
    host == "localhost"
        || host.parse::<std::net::IpAddr>().is_ok()
        || (host.contains('.')
            && !host.starts_with('.')
            && !host.ends_with('.')
            && host
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-')))
}

/// Interprète ce que l'utilisateur a saisi : chemin local, URL absolue, nom
/// d'hôte sans schéma (complété en `https://`), ou sinon recherche.
pub(crate) fn resolve_input(input: &str) -> Result<Url, LoadError> {
    resolve_input_with(input, 0)
}

/// Comme [`resolve_input`] ; une recherche va au moteur d'index `engine`
/// dans [`SEARCH_ENGINE_NAMES`] (le premier si l'index est hors bornes).
pub(crate) fn resolve_input_with(input: &str, engine: usize) -> Result<Url, LoadError> {
    let search = SEARCH_URLS.get(engine).copied().unwrap_or(SEARCH_URLS[0]);
    let input = input.trim();
    let invalid = |e: &dyn std::fmt::Display| {
        LoadError::other(
            tr("Invalid address", "Adresse invalide"),
            format!("{input} : {e}"),
            "ERR_INVALID_URL",
        )
    };
    let path = Path::new(input);
    if path.exists() {
        let absolute = path.canonicalize().map_err(|e| {
            LoadError::other(
                tr("File not found", "Fichier introuvable"),
                format!("{input} : {e}"),
                "ERR_FILE_NOT_FOUND",
            )
        })?;
        return Url::from_file_path(&absolute)
            .map_err(|()| invalid(&"the path cannot be turned into an address"));
    }
    if !input.contains(char::is_whitespace) && looks_like_host(input) {
        return Url::parse(&format!("https://{input}")).map_err(|e| invalid(&e));
    }
    if let Ok(url) = Url::parse(input)
        && matches!(url.scheme(), "http" | "https" | "file" | "about" | "data")
    {
        return Ok(url);
    }
    Url::parse_with_params(search, [("q", input)]).map_err(|e| invalid(&e))
}

fn read_file(url: &Url) -> Result<Vec<u8>, LoadError> {
    let path = url.to_file_path().map_err(|()| {
        LoadError::other(
            tr("Invalid path", "Chemin invalide"),
            url.to_string(),
            "ERR_INVALID_URL",
        )
    })?;
    let not_found = |e: std::io::Error| {
        LoadError::other(
            tr("File not found", "Fichier introuvable"),
            format!("{} : {e}", path.display()),
            "ERR_FILE_NOT_FOUND",
        )
    };
    let size = std::fs::metadata(&path).map_err(not_found)?.len();
    if size > MAX_RESOURCE_BYTES {
        return Err(LoadError::other(
            tr("File too large", "Fichier trop volumineux"),
            format!("{} ({size} bytes)", path.display()),
            "ERR_FILE_TOO_BIG",
        ));
    }
    std::fs::read(&path).map_err(not_found)
}

/// Décode une URL `data:` (RFC 2397) : `data:[type][;base64],données`.
fn read_data_url(url: &Url) -> Result<Vec<u8>, LoadError> {
    let invalid = || {
        LoadError::other(
            tr("Invalid address", "Adresse invalide"),
            "malformed data: URL".to_owned(),
            "ERR_INVALID_URL",
        )
    };
    // `Url::path` exclut la requête, qui fait pourtant partie des données.
    let rest = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let (meta, payload) = rest.split_once(',').ok_or_else(invalid)?;
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(payload).collect();
    if meta.trim_end().to_ascii_lowercase().ends_with(";base64") {
        // Blancs ignorés ; le remplissage « = » est facultatif dans les URL data:.
        let mut compact: Vec<u8> = bytes
            .into_iter()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        while compact.last() == Some(&b'=') {
            compact.pop();
        }
        base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(compact)
            .map_err(|_| invalid())
    } else {
        Ok(bytes)
    }
}

/// Traduit une erreur réseau en page d'erreur de la maquette.
fn network_error(url: &Url, error: &NetFailure) -> LoadError {
    let lang = crate::lang::current();
    let host = url.host_str().unwrap_or_else(|| tr("this site", "ce site"));
    let code = error.code.as_str();
    let detail = format!("{url} — {}", error.text);
    if error.certificate {
        let reason = match code {
            "NET::ERR_CERT_DATE_INVALID" => tr(
                "has expired or is not valid yet",
                "a expiré ou n'est pas encore valable",
            ),
            "NET::ERR_CERT_COMMON_NAME_INVALID" => tr(
                "was not issued for this site name",
                "n'est pas délivré pour ce nom de site",
            ),
            "NET::ERR_CERT_AUTHORITY_INVALID" => tr(
                "does not come from a trusted authority",
                "n'émane pas d'une autorité reconnue",
            ),
            "NET::ERR_CERT_REVOKED" => tr("has been revoked", "a été révoqué"),
            _ => tr("is not valid", "n'est pas valide"),
        };
        return LoadError {
            kind: ErrorKind::Certificate,
            title: tr(
                "This connection is not secure",
                "Cette connexion n'est pas sécurisée",
            )
            .to_owned(),
            message: match lang {
                Lang::En => format!(
                    "The certificate of {host} {reason}. Someone could intercept what you send \
                     to this site: passwords, messages, bank details."
                ),
                Lang::Fr => format!(
                    "Le certificat de {host} {reason}. Quelqu'un pourrait intercepter ce que vous \
                     envoyez à ce site : mots de passe, messages, coordonnées bancaires."
                ),
            },
            code: code.to_owned(),
            detail,
        };
    }
    let (kind, title, message) = match error.class {
        FailureClass::Unreachable => (
            ErrorKind::Network,
            if code == "ERR_INTERNET_DISCONNECTED" {
                tr("No internet connection", "Pas de connexion à Internet")
            } else {
                tr("This site can't be reached", "Ce site est inaccessible")
            },
            match lang {
                Lang::En => format!(
                    "Rutilium cannot reach {host}. Check the network cable or the Wi-Fi, then \
                     the proxy and the firewall."
                ),
                Lang::Fr => format!(
                    "Rutilium ne parvient pas à joindre {host}. Vérifiez le câble réseau ou le \
                     Wi-Fi, puis le proxy et le pare-feu."
                ),
            },
        ),
        FailureClass::Tls => (
            ErrorKind::Network,
            tr(
                "The secure connection failed",
                "La connexion sécurisée a échoué",
            ),
            match lang {
                Lang::En => {
                    format!("{host} could not set up an encrypted connection with Rutilium.")
                }
                Lang::Fr => {
                    format!("{host} n'a pas pu établir une connexion chiffrée avec Rutilium.")
                }
            },
        ),
        FailureClass::Redirects => (
            ErrorKind::Other,
            tr("Too many redirects", "Trop de redirections"),
            match lang {
                Lang::En => format!("{host} keeps redirecting you in a loop."),
                Lang::Fr => format!("{host} vous redirige en boucle."),
            },
        ),
        FailureClass::Other => (
            ErrorKind::Other,
            tr(
                "This page could not be loaded",
                "La page n'a pas pu être chargée",
            ),
            match lang {
                Lang::En => format!("Loading {host} failed."),
                Lang::Fr => format!("Le chargement de {host} a échoué."),
            },
        ),
    };
    LoadError {
        kind,
        title: title.to_owned(),
        message,
        code: code.to_owned(),
        detail,
    }
}

/// Nature d'une ressource demandée : elle décide des en-têtes de la requête
/// (`Accept`, `Sec-Fetch-Dest`, `Sec-Fetch-Mode`) et de ce qu'une réponse
/// HTTP en erreur devient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// Document d'un onglet.
    Document,
    /// Document d'un cadre.
    Frame,
    /// Script classique ou module.
    Script,
    /// Feuille de style.
    Style,
    /// Police.
    Font,
    /// Image.
    Image,
}

impl Resource {
    /// Code de la ressource sur le fil entre processus.
    pub(crate) fn code(self) -> u8 {
        match self {
            Self::Document => 0,
            Self::Frame => 1,
            Self::Script => 2,
            Self::Style => 3,
            Self::Font => 4,
            Self::Image => 5,
        }
    }

    /// Ressource de code `code` ; un code inconnu vaut un document.
    pub(crate) fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Frame,
            2 => Self::Script,
            3 => Self::Style,
            4 => Self::Font,
            5 => Self::Image,
            _ => Self::Document,
        }
    }

    /// Vrai si une réponse HTTP en erreur (code 400 ou plus) est un échec
    /// même avec un corps : ce corps est la page d'erreur du serveur, pas un
    /// script, une feuille de style ou une police. Un document ou un cadre
    /// affiche cette page ; une image servie avec un code d'erreur est
    /// affichée si son corps se décode, comme dans les autres navigateurs.
    fn strict(self) -> bool {
        matches!(self, Self::Script | Self::Style | Self::Font)
    }

    /// En-têtes que la norme Fetch attache à la demande de cette ressource :
    /// `Accept` selon la destination et, vers une adresse sûre (`https`),
    /// les métadonnées `Sec-Fetch-Dest` et `Sec-Fetch-Mode` ; une navigation
    /// ajoute `Upgrade-Insecure-Requests`. Le client réseau complète avec
    /// `Sec-Fetch-Site`, qu'il déduit du document demandeur.
    ///
    /// LIMITE : un module est demandé comme un script classique (mode
    /// `no-cors`), une police sans en-tête `Origin`.
    fn headers(self, url: &Url) -> Vec<(String, String)> {
        let (accept, dest, mode) = match self {
            Self::Document => (
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                "document",
                "navigate",
            ),
            Self::Frame => (
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                "iframe",
                "navigate",
            ),
            Self::Script => ("*/*", "script", "no-cors"),
            Self::Style => ("text/css,*/*;q=0.1", "style", "no-cors"),
            Self::Font => ("*/*", "font", "cors"),
            Self::Image => (
                "image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5",
                "image",
                "no-cors",
            ),
        };
        let mut headers = vec![("Accept".to_owned(), accept.to_owned())];
        if url.scheme() == "https" {
            headers.push(("Sec-Fetch-Dest".to_owned(), dest.to_owned()));
            headers.push(("Sec-Fetch-Mode".to_owned(), mode.to_owned()));
        }
        if mode == "navigate" {
            headers.push(("Upgrade-Insecure-Requests".to_owned(), "1".to_owned()));
        }
        headers
    }
}

fn fetch_http(
    url: &Url,
    initiator: Option<&Url>,
    kind: Resource,
) -> Result<(Url, Vec<u8>), LoadError> {
    let request = sagenite::HttpRequest {
        initiator: initiator.cloned(),
        headers: kind.headers(url),
        anonymous: network::is_without_cookies(),
        partition: network::cookie_partition(),
        ..sagenite::HttpRequest::get(url)
    };
    let response = network::send(&request).map_err(|e| network_error(url, &e))?;
    // Une page d'erreur s'affiche ; le corps d'une réponse en erreur n'est
    // en revanche ni un script ni une feuille de style.
    if response.status >= 400 && (kind.strict() || response.body.is_empty()) {
        return Err(LoadError::other(
            tr(
                "This page could not be loaded",
                "La page n'a pas pu être chargée",
            ),
            format!(
                "{url} — the server answered with status {}.",
                response.status
            ),
            "ERR_HTTP_RESPONSE_CODE_FAILURE",
        ));
    }
    // Les noms d'en-têtes sont en minuscules.
    let content_type = response
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone());
    let body = text_body(content_type.as_deref(), response.body);
    Ok((response.url, body))
}

/// Demande la page `url` par `POST`, avec le corps d'un formulaire.
pub(crate) fn post_http(
    url: &Url,
    form: &rutilium_content::FormPost,
) -> Result<(Url, Vec<u8>), LoadError> {
    // Un processus de rendu n'ouvre pas de connexion : il demande au navigateur.
    if let Some(link) = crate::renderer::child::link() {
        return link.post_form(url, form);
    }
    let response = network::send(&sagenite::HttpRequest {
        method: "POST".to_owned(),
        url: url.clone(),
        headers: {
            let mut headers = Resource::Document.headers(url);
            headers.push(("Content-Type".to_owned(), form.content_type.clone()));
            headers
        },
        body: form.body.clone(),
        initiator: None,
        anonymous: crate::network::is_without_cookies(),
        partition: crate::network::cookie_partition(),
    })
    .map_err(|e| network_error(url, &e))?;
    // Les noms d'en-têtes sont en minuscules.
    let content_type = response
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone());
    let body = text_body(content_type.as_deref(), response.body);
    Ok((response.url, body))
}

/// Runs a script's request and waits for the answer, for what a page needs
/// on the spot (`importScripts`). A renderer process opens no connection: it
/// asks the browser through its link, which applies the site lock and uses
/// the browser's cookie jar. Elsewhere the request is sent from here.
pub(crate) fn fetch_for_script_blocking(
    request: &rutilium_content::FetchRequest,
) -> Result<rutilium_content::FetchResponse, String> {
    match crate::renderer::child::link() {
        Some(link) => link.script(request),
        None => fetch_for_script(request),
    }
}

/// Exécute une requête `fetch` émise par un script, précédée de sa
/// pré-vérification CORS si la page la demande. L'échec est décrit par un
/// message destiné au script (`TypeError`).
pub(crate) fn fetch_for_script(
    request: &rutilium_content::FetchRequest,
) -> Result<rutilium_content::FetchResponse, String> {
    // A script element whose `src` is a `data:` address: nothing to fetch,
    // the address is the answer.
    if request.url.scheme() == "data" {
        return read_data_url(&request.url)
            .map(|body| rutilium_content::FetchResponse {
                url: request.url.clone(),
                status: 200,
                headers: Vec::new(),
                body,
            })
            .map_err(|error| error.detail);
    }
    // La page ne demande que du http(s) ; on le revérifie avant d'ouvrir une connexion.
    if !matches!(request.url.scheme(), "http" | "https") {
        return Err(format!("protocol '{}' refused", request.url.scheme()));
    }
    let send = |method: &str, headers: Vec<(String, String)>, body: Vec<u8>| {
        network::send(&sagenite::HttpRequest {
            method: method.to_owned(),
            url: request.url.clone(),
            headers,
            body,
            initiator: Some(request.initiator.clone()),
            anonymous: crate::network::is_without_cookies(),
            partition: crate::network::cookie_partition(),
        })
        .map(|response| rutilium_content::FetchResponse {
            url: response.url,
            status: response.status,
            headers: response.headers,
            body: response.body,
        })
        .map_err(|e| e.text)
    };
    if request.needs_preflight {
        let answer = send("OPTIONS", request.preflight_headers(), Vec::new())?;
        rutilium_content::preflight_allows(request, &answer)?;
    }
    let mut headers = request.headers.clone();
    let named = |wanted: &str| {
        request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
    };
    // Sans `Accept` choisi par le script, la norme Fetch envoie « */* ».
    if !named("accept") {
        headers.push(("Accept".to_owned(), "*/*".to_owned()));
    }
    if request.url.scheme() == "https" {
        headers.push(("Sec-Fetch-Dest".to_owned(), "empty".to_owned()));
        headers.push(("Sec-Fetch-Mode".to_owned(), "cors".to_owned()));
    }
    if let Some(origin) = &request.origin {
        headers.push(("Origin".to_owned(), origin.clone()));
    }
    send(&request.method, headers, request.body.clone())
}

/// Loads the frames a script created, or pointed elsewhere, after the page
/// was loaded: their documents, then the scripts of those documents, which
/// run before the frame gets its `load` event. Returns `true` if a frame
/// was asked for.
///
/// LIMIT: a frame without a declared encoding does not inherit the page's
/// here, unlike a frame present in the page's own markup.
fn load_late_frames(page: &mut Page, downloads: &mut Downloads) -> bool {
    let frames = page.pending_frames();
    if frames.is_empty() {
        return false;
    }
    for (frame_url, fetched) in frames.iter().zip(downloads.take(&frames, Resource::Frame)) {
        // A frame that cannot be fetched stays empty.
        let xml = xml_type_of(frame_url);
        let html = fetched.ok().map(|(_, bytes)| {
            if xml.is_some() {
                rutilium_content::encoding::sniff_xml(&bytes).decode(&bytes)
            } else {
                rutilium_content::encoding::sniff_document_in(&bytes, None).decode(&bytes)
            }
        });
        page.set_frame_typed(frame_url, html.as_deref(), xml);
    }
    let scripts = page.pending_scripts();
    for (script_url, fetched) in scripts
        .iter()
        .zip(downloads.take(&scripts, Resource::Script))
    {
        let source = fetched.ok().map(|(_, bytes)| decode(&bytes));
        page.set_script(script_url, source);
    }
    page.load_ready_frames();
    true
}

/// Loads the style sheets that `page` awaits, then what they import
/// (`@import`), until nothing is awaited. Returns `true` if there were any.
/// A sheet that cannot be had is ignored: the page shows without it.
fn load_stylesheets(page: &mut Page, downloads: &mut Downloads) -> bool {
    let mut any = false;
    loop {
        let sheets = page.pending_stylesheets();
        if sheets.is_empty() {
            return any;
        }
        any = true;
        for (sheet_url, fetched) in sheets.iter().zip(downloads.take(&sheets, Resource::Style)) {
            match fetched {
                Ok((_, bytes)) => page.set_stylesheet(sheet_url, &decode(&bytes)),
                Err(_) => page.fail_stylesheet(sheet_url),
            };
        }
    }
}

/// Charge les feuilles de style, les polices et les images apparues dans `page` après
/// son chargement (ajoutées par ses scripts). Renvoie `true` s'il y en avait.
///
/// LIMITE : la page attend pendant que ses ressources arrivent.
pub(crate) fn load_late_resources(page: &mut Page) -> bool {
    let document = page.url().clone();
    let mut downloads = Downloads::new(&document);
    let framed = load_late_frames(page, &mut downloads);
    let styled = load_stylesheets(page, &mut downloads);
    // Asked after the style sheets are in: a sheet that has just arrived
    // may declare fonts or name background images, and nothing else would
    // bring the page back here to ask for them.
    let fonts = page.pending_fonts();
    let images = page.pending_images();
    if !styled && fonts.is_empty() && images.is_empty() {
        return framed;
    }
    downloads.ask(&fonts, Resource::Font);
    downloads.ask(&images, Resource::Image);
    for (font_url, fetched) in fonts.iter().zip(downloads.take(&fonts, Resource::Font)) {
        // A font that cannot be had leaves its place to the system's.
        page.set_font(font_url, fetched.ok().map(|(_, bytes)| bytes));
    }
    for (image_url, fetched) in images.iter().zip(downloads.take(&images, Resource::Image)) {
        let image = fetched.ok().and_then(|(_, bytes)| decode_image(&bytes));
        page.set_image(image_url, image);
    }
    true
}

/// Journal des étapes d'un chargement, écrit sur la sortie d'erreur quand la
/// variable d'environnement `RUTILIUM_JOURNAL` est définie : il dit où passe
/// le temps d'une page lente (réseau, scripts, minuteurs, ressources).
pub(crate) fn journal(step: &str, since: Instant) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::diagnostic::note(&format!("{step} : {:.0?}", since.elapsed()));
    if *ENABLED.get_or_init(|| std::env::var_os("RUTILIUM_JOURNAL").is_some()) {
        eprintln!("[journal] {step} : {:.0?}", since.elapsed());
    }
}

/// Laisse `page` finir de se construire, pour un rendu hors écran (pas de
/// boucle d'événements) : ses requêtes (`fetch`, scripts insérés) partent en
/// arrière-plan, comme dans la fenêtre, et ses minuteurs tournent pendant
/// qu'elles arrivent, en avançant un temps virtuel de deux secondes au plus.
///
/// Une requête à laquelle le serveur ne répond pas ne retient donc pas la
/// page : passé le délai, elle est abandonnée et la page est rendue telle
/// quelle.
pub(crate) fn settle_fetches(page: &mut Page) {
    /// Borne le nombre de vagues : une page qui relance sans fin est abandonnée.
    const MAX_ROUNDS: u32 = 400;
    /// Temps virtuel écoulé entre deux vagues, et attente réelle d'une
    /// réponse quand il en reste à venir.
    const STEP: Duration = Duration::from_millis(50);
    /// Durée réelle au-delà de laquelle la page est rendue telle quelle.
    const DEADLINE: Duration = Duration::from_secs(20);
    /// Attente réelle, sans aucune réponse, après laquelle les requêtes
    /// encore en cours sont tenues pour perdues.
    const STALLED: Duration = Duration::from_secs(5);
    /// Vagues sans activité après lesquelles la page est tenue pour stable.
    const QUIET_ROUNDS: u32 = 4;
    /// Durée d'une étape à partir de laquelle le journal la signale.
    const SLOW: Duration = Duration::from_millis(300);
    let (sender, receiver) = std::sync::mpsc::channel();
    let start = Instant::now();
    let mut last_answer = start;
    let mut outstanding = 0usize;
    // Virtual time granted to the page's timers (`--settle-time`).
    let virtual_budget =
        Duration::from_millis(SETTLE_MILLIS.load(std::sync::atomic::Ordering::Relaxed));
    let mut virtual_time = Duration::ZERO;
    let mut quiet = 0;
    for _ in 0..MAX_ROUNDS {
        let requests = page.take_fetches();
        let mut active = !requests.is_empty();
        for request in requests {
            let sender = sender.clone();
            let id = request.id;
            let spawned = std::thread::Builder::new()
                .name("rutilium-fetch".to_owned())
                .spawn(move || {
                    // Le destinataire peut avoir rendu la page entre-temps.
                    let _ = sender.send((id, fetch_for_script(&request)));
                });
            match spawned {
                Ok(_) => outstanding += 1,
                Err(error) => {
                    page.complete_fetch(id, Err(error.to_string()));
                }
            }
        }
        // Les réponses arrivées ; s'il en reste à venir, une courte attente.
        let mut first = true;
        loop {
            let answer = if first && outstanding > 0 {
                receiver.recv_timeout(STEP).ok()
            } else {
                receiver.try_recv().ok()
            };
            first = false;
            let Some((id, answer)) = answer else {
                break;
            };
            outstanding = outstanding.saturating_sub(1);
            last_answer = Instant::now();
            active = true;
            page.complete_fetch(id, answer);
            if last_answer.elapsed() > SLOW {
                journal("answer delivered to the scripts (slow)", last_answer);
            }
        }
        // Les minuteurs suivent le temps virtuel tant qu'il devance l'horloge ;
        // au-delà de son terme, ils tournent encore mais ne retiennent plus
        // la page (un minuteur périodique ne s'arrête jamais).
        let counted = virtual_time < virtual_budget;
        if counted {
            virtual_time += STEP;
        }
        let before = Instant::now();
        let ticked = page.tick(start + virtual_time.max(start.elapsed()));
        if before.elapsed() > SLOW {
            journal("minuteurs (lents)", before);
        }
        active |= ticked && counted;
        let before = Instant::now();
        active |= load_late_resources(page);
        if before.elapsed() > SLOW {
            journal("resources added by the scripts (slow)", before);
        }
        quiet = if active { 0 } else { quiet + 1 };
        let waiting = outstanding > 0 && last_answer.elapsed() < STALLED;
        // A page is not settled before the virtual time is spent: a timer
        // set for one second ahead must still fire, even though nothing
        // happens in the meantime. Virtual rounds cost no real waiting.
        if (quiet >= QUIET_ROUNDS && !waiting && !counted) || start.elapsed() > DEADLINE {
            break;
        }
    }
    journal("page settling", start);
    report_console(page);
}

/// Lets the page of `loaded` settle for an off-screen rendering, like
/// [`settle_fetches`], and follows the navigations its scripts ask for
/// meanwhile (`location.href = …`, a form submitted by a script, a reload):
/// what is rendered is the page the user would end up on. Verification
/// pages that submit a form to reach the real page rely on this.
///
/// LIMIT: history traversals are ignored, and a chain of navigations is cut
/// after a few hops.
pub(crate) fn settle(loaded: &mut Loaded) {
    /// Navigations followed before the page is rendered as it is.
    const MAX_HOPS: usize = 5;
    for _ in 0..MAX_HOPS {
        settle_fetches(&mut loaded.page);
        // The last request wins, as it would in a window.
        let next = take_navigations(&mut loaded.page)
            .into_iter()
            .filter_map(|navigation| match navigation {
                rutilium_content::Navigation::Load { url, post, .. } => Some((url, post)),
                rutilium_content::Navigation::Reload => Some((loaded.page.url().clone(), None)),
                _ => None,
            })
            .next_back();
        let Some((url, post)) = next else {
            return;
        };
        journal(&format!("navigation vers {url}"), Instant::now());
        *loaded = load_with(url, post);
    }
    settle_fetches(&mut loaded.page);
}

/// Whether the document at `document` may send its tab to `target`: a
/// document from the network does not open a local file, by a script
/// (`location`), a form or a link. The browser holds the same rule for its
/// renderer processes.
pub(crate) fn may_navigate(document: &Url, target: &Url) -> bool {
    target.scheme() != "file" || document.scheme() == "file"
}

/// The navigations that the scripts of `page` asked for, without those it
/// may not ask for ([`may_navigate`]).
pub(crate) fn take_navigations(page: &mut Page) -> Vec<rutilium_content::Navigation> {
    let document = page.url().clone();
    page.take_navigations()
        .into_iter()
        .filter(|navigation| match navigation {
            rutilium_content::Navigation::Load { url, .. } => may_navigate(&document, url),
            _ => true,
        })
        .collect()
}

/// Récupère la ressource `url` ; renvoie son adresse finale (après
/// redirections) et ses octets.
pub(crate) fn fetch(url: &Url) -> Result<(Url, Vec<u8>), LoadError> {
    fetch_from(url, None)
}

/// Comme [`fetch`], pour une ressource demandée par le document
/// `initiator` (feuille de style, image, script) : les cookies d'un autre
/// site ne l'accompagnent pas.
pub(crate) fn fetch_from(url: &Url, initiator: Option<&Url>) -> Result<(Url, Vec<u8>), LoadError> {
    fetch_resource(url, initiator, Resource::Document)
}

/// Comme [`fetch_from`], pour une ressource de nature `kind` : elle fixe
/// les en-têtes de la requête et le sort d'une réponse HTTP en erreur (voir
/// [`Resource`]).
pub(crate) fn fetch_resource(
    url: &Url,
    initiator: Option<&Url>,
    kind: Resource,
) -> Result<(Url, Vec<u8>), LoadError> {
    // Un processus de rendu n'ouvre ni fichier ni connexion : il demande au
    // navigateur. Les adresses `data:` et `about:` ne sortent pas du processus.
    if let Some(link) = crate::renderer::child::link()
        && !matches!(url.scheme(), "data" | "about")
    {
        return link.get(url, initiator, kind);
    }
    match url.scheme() {
        // A local file is only read for a local document, or for no
        // document at all (an address typed by the user). The browser
        // holds the same rule for its renderer processes; this one covers
        // the pages it loads itself (`--single-process`, captures).
        "file" if initiator.is_some_and(|document| document.scheme() != "file") => {
            Err(LoadError::other(
                tr("Access denied", "Accès refusé"),
                format!("{url} — a web page cannot read a local file."),
                "ERR_ACCESS_DENIED",
            ))
        }
        "file" => read_file(url).map(|bytes| (url.clone(), bytes)),
        // Les pages internes (nouvel onglet) sont dessinées par l'interface.
        "about" => Ok((url.clone(), Vec::new())),
        "data" => read_data_url(url).map(|bytes| (url.clone(), bytes)),
        "http" | "https" => fetch_http(url, initiator, kind),
        other => Err(LoadError::other(
            tr("Unsupported protocol", "Protocole non pris en charge"),
            match crate::lang::current() {
                Lang::En => format!("Loading “{other}:” addresses is not available ({url})."),
                Lang::Fr => format!("Le chargement en « {other}: » n'est pas disponible ({url})."),
            },
            "ERR_UNKNOWN_URL_SCHEME",
        )),
    }
}

/// Événement d'une connexion WebSocket, tel que la page l'attend.
pub(crate) fn socket_event(event: sagenite::SocketEvent) -> rutilium_content::SocketEvent {
    match event {
        sagenite::SocketEvent::Open { protocol } => {
            rutilium_content::SocketEvent::Open { protocol }
        }
        sagenite::SocketEvent::Text(text) => rutilium_content::SocketEvent::Text(text),
        sagenite::SocketEvent::Binary(bytes) => rutilium_content::SocketEvent::Binary(bytes),
        sagenite::SocketEvent::Close {
            code,
            reason,
            clean,
        } => rutilium_content::SocketEvent::Close {
            code,
            reason,
            clean,
        },
    }
}

/// Connexions WebSocket ouvertes pour des pages, par identifiant de page.
/// Les lâcher les coupe.
#[derive(Debug, Default)]
pub(crate) struct PageSockets {
    open: std::collections::HashMap<u64, crate::network::Socket>,
}

impl PageSockets {
    /// Exécute l'ordre `command` d'une page. Pour une ouverture, `listen`
    /// fabrique le destinataire des nouvelles de la connexion, appelé
    /// depuis un autre fil.
    pub(crate) fn apply(
        &mut self,
        command: rutilium_content::SocketCommand,
        listen: impl FnOnce(u64) -> Box<dyn FnMut(rutilium_content::SocketEvent) + Send>,
    ) {
        use rutilium_content::SocketCommand;
        match command {
            SocketCommand::Open {
                id,
                url,
                document,
                protocols,
            } => {
                let mut listener = listen(id);
                let socket =
                    crate::network::open_socket(&url, &document, &protocols, move |event| {
                        listener(socket_event(event));
                    });
                self.open.insert(id, socket);
            }
            SocketCommand::Text { id, text } => {
                if let Some(socket) = self.open.get(&id) {
                    socket.send_text(text);
                }
            }
            SocketCommand::Binary { id, bytes } => {
                if let Some(socket) = self.open.get(&id) {
                    socket.send_binary(bytes);
                }
            }
            SocketCommand::Close { id, code, reason } => {
                if let Some(socket) = self.open.get(&id) {
                    socket.close(code, reason);
                }
            }
        }
    }

    /// Oublie la connexion `id` : finie, ou plus personne ne l'écoute.
    pub(crate) fn forget(&mut self, id: u64) {
        self.open.remove(&id);
    }

    /// Coupe toutes les connexions (la page est quittée).
    pub(crate) fn clear(&mut self) {
        self.open.clear();
    }
}

/// Type MIME d'un document XML d'après l'extension de son adresse
/// (`.xhtml`, `.xht`, `.svg`, `.xml`) ; `None` pour le reste, lu en HTML.
///
/// LIMITE CONNUE : l'en-tête `Content-Type` de la réponse n'arrive pas
/// jusqu'ici ; un document XML servi sous une autre extension est lu en
/// HTML.
fn xml_type_of(url: &Url) -> Option<&'static str> {
    let path = url.path().to_ascii_lowercase();
    match path.rsplit('.').next()? {
        "xhtml" | "xht" => Some("application/xhtml+xml"),
        "svg" => Some("image/svg+xml"),
        "xml" => Some("application/xml"),
        _ => None,
    }
}

/// Décode les octets d'une ressource texte (feuille de style, script) :
/// d'après sa marque d'ordre d'octets, sinon en UTF-8 si elle en est, sinon
/// en `windows-1252`. Un encodage annoncé par l'en-tête HTTP a déjà été
/// appliqué (voir [`text_body`]).
pub(crate) fn decode(bytes: &[u8]) -> String {
    rutilium_content::encoding::decode_text(bytes)
}

/// Décode les octets d'un document HTML : comme [`decode`], en tenant compte
/// de son `<meta charset>`.
#[cfg(test)]
pub(crate) fn decode_document(bytes: &[u8]) -> String {
    rutilium_content::encoding::decode_document(bytes)
}

/// Corps d'une réponse, pour ceux qui le liront comme du texte : si
/// l'en-tête `Content-Type` annonce un encodage autre qu'UTF-8 pour une
/// ressource textuelle, le corps est transcodé en UTF-8 et marqué comme tel
/// (marque d'ordre d'octets), l'en-tête l'emportant sur ce que le document
/// déclare lui-même. Les autres corps sont rendus tels quels.
fn text_body(content_type: Option<&str>, body: Vec<u8>) -> Vec<u8> {
    use rutilium_content::encoding;
    let Some(content_type) = content_type else {
        return body;
    };
    let lower = content_type.to_ascii_lowercase();
    let textual = lower.starts_with("text/")
        || ["html", "xml", "javascript", "ecmascript", "json"]
            .iter()
            .any(|kind| lower.contains(kind));
    let Some(declared) = encoding::from_content_type(content_type).filter(|_| textual) else {
        return body;
    };
    // Une marque d'ordre d'octets l'emporte sur l'en-tête.
    if declared == encoding::UTF_8 || encoding::from_bom(&body).is_some() {
        return body;
    }
    let mut out = vec![0xEF, 0xBB, 0xBF];
    out.extend_from_slice(declared.decode(&body).as_bytes());
    out
}

/// Charge la page `url`, ses feuilles de style et ses images.
/// Profondeur maximale d'un graphe de modules suivi au chargement.
const MAX_MODULE_ROUNDS: usize = 64;

pub(crate) fn load(url: Url) -> Loaded {
    load_with(url, None)
}

/// Taille de la zone où les pages s'affichent, telle que la dernière image
/// l'a établie : les scripts d'une page qui se charge la voient avant sa
/// première mise en page.
/// Virtual time, in milliseconds, an off-screen rendering grants to the
/// timers of a page before it is taken for settled.
static SETTLE_MILLIS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2_000);

/// Sets the virtual time an off-screen rendering grants to the timers of a
/// page (`--settle-time`). Two seconds by default: enough for a page that
/// starts late, short enough for a page that animates without end. A page
/// that waits longer before it acts (a sign-in attempt that must time out
/// before a redirect) needs more.
pub(crate) fn set_settle_time(time: Duration) {
    SETTLE_MILLIS.store(
        u64::try_from(time.as_millis()).unwrap_or(u64::MAX),
        std::sync::atomic::Ordering::Relaxed,
    );
}

static VIEWPORT_HINT: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

/// True once this process was told that its pages are the documents of a
/// frame embedded by a page of another process.
static EMBEDDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The restrictions of the frame this process was told of
/// ([`rutilium_content::Sandbox::bits`]).
static SANDBOX: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The pages loaded from now on are embedded by a window of another
/// process, in a frame under the restrictions `sandbox`: their `parent`
/// and `top` are that window.
pub(crate) fn set_embedded(sandbox: rutilium_content::Sandbox) {
    SANDBOX.store(sandbox.bits(), std::sync::atomic::Ordering::Relaxed);
    EMBEDDED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Note la taille de la zone où les pages s'affichent.
pub(crate) fn set_viewport_hint(width: f32, height: f32) {
    if width > 0.0 && height > 0.0 {
        // Un verrou empoisonné ne protège qu'une taille : on la remplace.
        *VIEWPORT_HINT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((width, height));
    }
}

/// Taille notée par [`set_viewport_hint`] ; nulle si elle n'est pas connue.
pub(crate) fn viewport_size() -> (f32, f32) {
    viewport_hint().map_or((0.0, 0.0), |v| (v.width, v.height))
}

/// Onglet qui attend son chargement : une page vide à l'adresse demandée.
/// Les pages internes sont chargées sur le champ.
pub(crate) fn placeholder(input: &str) -> Loaded {
    match resolve_input(input) {
        Ok(url) if crate::renderer::host::is_remote(&url) => Loaded {
            page: Page::from_html(url, ""),
            error: None,
        },
        Ok(url) => load(url),
        Err(error) => Loaded {
            page: blank_page(),
            error: Some(error),
        },
    }
}

/// The size noted by [`set_viewport_hint`]. In a renderer process, a change
/// of size received and not handled yet counts.
pub(crate) fn viewport_hint() -> Option<brookite::Viewport> {
    let received = crate::renderer::child::link().and_then(|link| link.take_size());
    if let Some((width, height)) = received {
        set_viewport_hint(width, height);
    }
    let (width, height) = (*VIEWPORT_HINT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner))?;
    Some(brookite::Viewport { width, height })
}

/// Comme [`load`] ; `post` : la page est demandée par `POST` avec ce corps
/// (soumission d'un formulaire).
pub(crate) fn load_with(url: Url, post: Option<rutilium_content::FormPost>) -> Loaded {
    load_showing(url, post, &mut ())
}

/// Like [`load_with`]; `progress` may show the page from the moment its
/// style sheets are there, before its images and while its scripts run.
///
/// LIMIT: with `--single-process` nothing asks for it, and the window only
/// shows a page once it is loaded.
pub(crate) fn load_showing(
    url: Url,
    post: Option<rutilium_content::FormPost>,
    progress: &mut dyn rutilium_content::Progress,
) -> Loaded {
    // Adresse de diagnostic. Dans un processus de rendu, elle le fait
    // planter pour de bon ; chargée dans le navigateur lui-même, elle montre
    // seulement l'écran correspondant.
    if url.as_str() == "about:crash" {
        return Loaded {
            error: Some(LoadError::crashed(&url)),
            page: Page::from_html(url, ""),
        };
    }
    let started = Instant::now();
    let first = match &post {
        Some(form) if matches!(url.scheme(), "http" | "https") => post_http(&url, form),
        _ => fetch(&url),
    };
    let (url, html, encoding) = match first {
        Ok((final_url, bytes)) => {
            let encoding = if xml_type_of(&final_url).is_some() {
                rutilium_content::encoding::sniff_xml(&bytes)
            } else {
                rutilium_content::encoding::sniff_document(&bytes)
            };
            (final_url, encoding.decode(&bytes), encoding)
        }
        Err(error) => {
            return Loaded {
                page: Page::from_html(url, ""),
                error: Some(error),
            };
        }
    };
    journal("document received", started);
    let xml = xml_type_of(&url);
    let mut page = Page::from_source(url, &html, xml);
    if EMBEDDED.load(std::sync::atomic::Ordering::Relaxed) {
        page.set_embedded();
        page.set_sandbox(rutilium_content::Sandbox::from_bits(
            SANDBOX.load(std::sync::atomic::Ordering::Relaxed),
        ));
    }
    // A worker's `importScripts` reads a computed address on the spot.
    page.set_blocking_fetcher(std::sync::Arc::new(fetch_for_script_blocking));
    let document = page.url().clone();
    if let Some(cookies) = read_cookies(&document) {
        page.set_cookies(&cookies);
    }
    // Everything is asked for as soon as it is known, and waited for in the
    // order in which the page can use it.
    let mut downloads = Downloads::new(&document);
    downloads.ask(&page.pending_stylesheets(), Resource::Style);
    downloads.ask(&page.pending_scripts(), Resource::Script);
    load_stylesheets(&mut page, &mut downloads);
    let fonts = page.pending_fonts();
    downloads.ask(&fonts, Resource::Font);
    show_if_due(&mut page, progress);
    let images = page.pending_images();
    downloads.ask(&images, Resource::Image);
    let frames = page.pending_frames();
    downloads.ask(&frames, Resource::Frame);
    for (font_url, fetched) in fonts.iter().zip(downloads.take(&fonts, Resource::Font)) {
        // Une police indisponible laisse place aux polices du système.
        page.set_font(font_url, fetched.ok().map(|(_, bytes)| bytes));
    }
    show_if_due(&mut page, progress);
    // The scripts do not wait for the images, only the `load` of the window
    // does.
    let mut arriving = Arriving {
        downloads,
        images,
        progress,
    };
    arriving.wait(&mut page, &frames, Resource::Frame);
    for (frame_url, fetched) in frames
        .iter()
        .zip(arriving.downloads.take(&frames, Resource::Frame))
    {
        // Un cadre indisponible reste vide. Sans encodage déclaré, un cadre
        // de même origine hérite de celui de la page.
        let parent = (frame_url.origin() == document.origin()).then_some(encoding);
        let xml = xml_type_of(frame_url);
        let html = fetched.ok().map(|(_, bytes)| {
            if xml.is_some() {
                rutilium_content::encoding::sniff_xml(&bytes).decode(&bytes)
            } else {
                rutilium_content::encoding::sniff_document_in(&bytes, parent).decode(&bytes)
            }
        });
        page.set_frame_typed(frame_url, html.as_deref(), xml);
    }
    let scripts = page.pending_scripts();
    arriving.downloads.ask(&scripts, Resource::Script);
    arriving.wait(&mut page, &scripts, Resource::Script);
    for (script_url, fetched) in scripts
        .iter()
        .zip(arriving.downloads.take(&scripts, Resource::Script))
    {
        // Un script indisponible est sauté ; les suivants s'exécutent quand même.
        let source = fetched.ok().map(|(_, bytes)| decode(&bytes));
        page.set_script(script_url, source);
    }
    // Modules importés : un module reçu peut en importer d'autres.
    for _ in 0..MAX_MODULE_ROUNDS {
        let pending = page.pending_modules();
        if pending.is_empty() {
            break;
        }
        arriving.downloads.ask(&pending, Resource::Script);
        arriving.wait(&mut page, &pending, Resource::Script);
        for (module_url, fetched) in pending
            .iter()
            .zip(arriving.downloads.take(&pending, Resource::Script))
        {
            let source = fetched.ok().map(|(_, bytes)| decode(&bytes));
            page.set_module(module_url, source);
        }
    }
    if let Some(viewport) = viewport_hint() {
        page.set_viewport(viewport);
    }
    journal("document resources received", started);
    arriving.place(&mut page);
    show_if_due(&mut page, arriving.progress);
    let before = Instant::now();
    page.run_scripts_showing(&mut arriving);
    // A page without scripts did not ask for them.
    arriving.bring_images(&mut page);
    journal("document scripts run", before);
    report_console(&mut page);
    Loaded { page, error: None }
}

/// Images of a page on their way while its scripts are fetched and run.
struct Arriving<'a> {
    downloads: Downloads,
    /// Images asked for and not placed yet.
    images: Vec<Url>,
    progress: &'a mut dyn rutilium_content::Progress,
}

/// Gives `page` the image at `url`; one that cannot be had or read leaves
/// its place to its alternative text.
fn place_image(page: &mut Page, url: &Url, fetched: Result<(Url, Vec<u8>), LoadError>) {
    let image = fetched.ok().and_then(|(_, bytes)| decode_image(&bytes));
    page.set_image(url, image);
}

impl Arriving<'_> {
    /// Places the images that have arrived.
    fn place(&mut self, page: &mut Page) {
        if self.images.is_empty() {
            return;
        }
        for (url, fetched) in self.downloads.arrived(&mut self.images, Resource::Image) {
            place_image(page, &url, fetched);
        }
    }

    /// Waits for `urls`, asked for before; meanwhile, the page shows with what it has.
    fn wait(&mut self, page: &mut Page, urls: &[Url], kind: Resource) {
        while self.downloads.wait(urls, kind) {
            if self.progress.is_due() {
                self.show(page);
            }
        }
    }
}

impl rutilium_content::Progress for Arriving<'_> {
    fn is_due(&mut self) -> bool {
        self.progress.is_due()
    }

    fn show(&mut self, page: &mut Page) {
        self.place(page);
        self.progress.show(page);
    }

    fn holds_load(&self) -> bool {
        !self.images.is_empty()
    }

    fn bring_images(&mut self, page: &mut Page) {
        // One slow image does not hide the others.
        let waited = self.images.clone();
        self.wait(page, &waited, Resource::Image);
        self.place(page);
        self.images.clear();
    }
}

fn show_if_due(page: &mut Page, progress: &mut dyn rutilium_content::Progress) {
    if progress.is_due() {
        progress.show(page);
    }
}

/// Soumet au pot du client HTTP les cookies écrits par les scripts de la
/// page, puis rend à la page la vue à jour de `document.cookie`.
fn sync_cookies(page: &mut Page) {
    let writes = page.take_cookie_writes();
    let document = page.url().clone();
    if !matches!(document.scheme(), "http" | "https") {
        return;
    }
    // Dans un processus de rendu, chaque lecture est un aller-retour avec le
    // navigateur : la vue de `document.cookie` n'est rafraîchie qu'après une
    // écriture.
    //
    // LIMITE : un cookie posé entre-temps par une réponse HTTP n'y apparaît
    // qu'au chargement suivant ou après la prochaine écriture.
    if writes.is_empty() && crate::renderer::child::link().is_some() {
        return;
    }
    for text in &writes {
        write_cookie(&document, text);
    }
    if let Some(cookies) = read_cookies(&document) {
        page.set_cookies(&cookies);
    }
}

/// Valeur de `document.cookie` pour `document`.
pub(crate) fn read_cookies(document: &Url) -> Option<String> {
    if let Some(link) = crate::renderer::child::link() {
        return link.cookies(document);
    }
    network::cookies(document)
}

/// Soumet au pot de cookies un cookie écrit par un script de `document`.
pub(crate) fn write_cookie(document: &Url, text: &str) {
    if let Some(link) = crate::renderer::child::link() {
        link.set_cookie(document, text);
    } else {
        network::set_cookie(document, text);
    }
}

/// Écrit sur la sortie d'erreur les messages de console de la page.
///
/// C'est aussi le point où les cookies de la page et ceux du client HTTP
/// sont accordés : il est appelé après chaque tâche de script.
///
/// LIMITE : en attendant les outils de développement (jalon 9), la console
/// des pages n'est visible que depuis le terminal qui a lancé Rutilium.
pub(crate) fn report_console(page: &mut Page) {
    sync_cookies(page);
    for message in page.take_console() {
        crate::diagnostic::console(message.level, &message.text);
        eprintln!("[console.{}] {}", message.level, message.text);
    }
}

/// Charge ce que l'utilisateur a saisi (voir [`resolve_input`]).
pub(crate) fn load_input(input: &str) -> Loaded {
    match resolve_input(input) {
        Ok(url) => load(url),
        Err(error) => Loaded {
            page: blank_page(),
            error: Some(error),
        },
    }
}

/// Adresse de la page « Nouvel onglet ».
pub(crate) fn new_tab_url() -> Url {
    Url::parse("about:newtab").expect("URL constante valide")
}

/// Page vide à l'adresse du nouvel onglet.
pub(crate) fn blank_page() -> Page {
    Page::from_html(new_tab_url(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_of_the_web_does_not_send_its_tab_to_a_local_file() {
        let navigate = |address: &str| {
            let mut page = Page::from_html(
                Url::parse(address).expect("url"),
                "<script>location = 'file:///C:/secret.html'</script>",
            );
            page.run_scripts();
            take_navigations(&mut page).len()
        };
        assert_eq!(navigate("https://exemple.test/page.html"), 0);
        assert_eq!(navigate("file:///C:/page.html"), 1);
        let web = Url::parse("https://exemple.test/").expect("url");
        let other = Url::parse("https://autre.test/").expect("url");
        assert!(may_navigate(&web, &other));
    }

    #[test]
    fn a_document_of_the_web_reads_no_local_file() {
        let path = std::env::temp_dir().join(format!("rutilium-local-{}.txt", std::process::id()));
        std::fs::write(&path, "local").expect("temporary file");
        let file = Url::from_file_path(&path).expect("absolute path");
        let web = Url::parse("https://exemple.test/page.html").expect("url");
        // Whatever the resource is: an image, a style sheet, a frame.
        for kind in [Resource::Image, Resource::Style, Resource::Frame] {
            let refused = fetch_resource(&file, Some(&web), kind).expect_err("refused");
            assert_eq!(refused.code, "ERR_ACCESS_DENIED");
        }
        let many = Downloads::new(&web).take(std::slice::from_ref(&file), Resource::Image);
        assert!(matches!(many.as_slice(), [Err(error)] if error.code == "ERR_ACCESS_DENIED"));
        // A local document reads it, and so does an address with no
        // document behind it.
        let local = Url::parse("file:///C:/page.html").expect("url");
        assert!(fetch_resource(&file, Some(&local), Resource::Image).is_ok());
        assert!(fetch(&file).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_script_added_with_a_data_address_runs() {
        // What a loader does when the server inlines a bundle in the page:
        // it adds a script element whose address is the bundle itself.
        use base64::Engine as _;
        let encode = |source: &str| base64::engine::general_purpose::STANDARD.encode(source);
        let bundle = encode("document.title += ' bundle';");
        let page = encode(&format!(
            "<title>start</title><script>\
             var s = document.createElement('script');\
             s.src = 'data:application/x-javascript; charset=utf-8;base64,{bundle}';\
             s.onload = function () {{ document.title += ' load'; }};\
             s.onerror = function () {{ document.title += ' error'; }};\
             document.head.appendChild(s);\
             var bad = document.createElement('script');\
             bad.src = 'data:text/javascript;base64,@@@';\
             bad.onerror = function () {{ document.title += ' refused'; }};\
             document.head.appendChild(bad);</script>"
        ));
        let mut loaded = load_input(&format!("data:text/html;base64,{page}"));
        settle(&mut loaded);
        let title = loaded.page.title();
        assert!(title.starts_with("start"), "{title}");
        assert!(title.contains(" bundle load"), "{title}");
        assert!(title.contains(" refused"), "{title}");
        assert!(!title.contains(" error"), "{title}");
    }

    #[test]
    fn the_settle_time_decides_how_far_ahead_a_timer_may_be() {
        let page = "data:text/html,<title>waiting</title><script>\
                    setTimeout(function () { document.title = 'fired'; }, 4000);</script>";
        // Beyond the default two seconds: the page is rendered as it is.
        let mut loaded = load_input(page);
        settle(&mut loaded);
        assert_eq!(loaded.page.title(), "waiting");
        // Only this test changes the setting; a longer one cannot fail the
        // tests that run meanwhile.
        set_settle_time(Duration::from_secs(5));
        let mut loaded = load_input(page);
        settle(&mut loaded);
        set_settle_time(Duration::from_secs(2));
        assert_eq!(loaded.page.title(), "fired");
    }

    #[test]
    fn a_distant_timer_fires_before_an_offscreen_rendering() {
        // Nothing happens for a second and a half: the page must not be
        // taken for settled before the timer is due.
        let mut loaded = load_input(
            "data:text/html,<title>waiting</title><script>\
             setTimeout(function () { document.title = 'fired'; }, 1500);</script>",
        );
        settle(&mut loaded);
        assert_eq!(loaded.page.title(), "fired");
    }

    #[test]
    fn an_offscreen_rendering_follows_a_script_navigation() {
        let mut loaded = load_input(
            "data:text/html,<title>first</title><script>\
             location.href = 'data:text/html,<title>second</title>';</script>",
        );
        settle(&mut loaded);
        assert_eq!(loaded.page.title(), "second");
    }

    #[test]
    fn a_frame_created_by_a_script_is_loaded() {
        // Two local files: only a same-origin frame is loaded, and a `data:`
        // frame would be treated as an empty one.
        let dir = std::env::temp_dir().join(format!("rutilium-late-frame-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temporary folder");
        std::fs::write(
            dir.join("frame.html"),
            "<!DOCTYPE html><p>inside</p><script>parent.document.title += ' script';</script>",
        )
        .expect("frame file");
        std::fs::write(
            dir.join("page.html"),
            "<!DOCTYPE html><title>start</title><body><script>\
             var f = document.createElement('iframe');\
             f.src = 'frame.html';\
             f.onload = function () {\
               document.title += ' load ' + f.contentDocument.querySelector('p').textContent;\
             };\
             document.body.appendChild(f);\
             </script>",
        )
        .expect("page file");
        let address = Url::from_file_path(dir.join("page.html")).expect("file address");
        let mut loaded = load(address);
        settle_fetches(&mut loaded.page);
        let title = loaded.page.title();
        let _ = std::fs::remove_dir_all(&dir);
        // The frame's own script ran, then the frame's `load` event fired.
        assert_eq!(title, "start script load inside");
    }

    #[test]
    fn input_resolution() {
        let resolved = |s: &str| resolve_input(s).map(String::from).unwrap_or_default();
        assert_eq!(resolved("exemple.fr/a?b=1"), "https://exemple.fr/a?b=1");
        assert_eq!(resolved("localhost:8080"), "https://localhost:8080/");
        assert_eq!(resolved("http://exemple.fr"), "http://exemple.fr/");
        assert_eq!(resolved("about:newtab"), "about:newtab");
        assert_eq!(
            resolved("moteur de rendu"),
            "https://html.duckduckgo.com/html/?q=moteur+de+rendu"
        );
        assert_eq!(resolved("rust"), "https://html.duckduckgo.com/html/?q=rust");
        assert_eq!(
            resolved("c++ & rust?"),
            "https://html.duckduckgo.com/html/?q=c%2B%2B+%26+rust%3F"
        );
    }

    #[test]
    fn data_urls() {
        let bytes = |s: &str| read_data_url(&Url::parse(s).expect("url")).ok();
        assert_eq!(
            bytes("data:,bonjour%20monde"),
            Some(b"bonjour monde".to_vec())
        );
        assert_eq!(
            bytes("data:text/plain;base64,T3h5ZGU="),
            Some(b"Oxyde".to_vec())
        );
        assert_eq!(
            bytes("data:text/plain;base64,T3h5ZGU"),
            Some(b"Oxyde".to_vec())
        );
        assert_eq!(bytes("data:text/html,<p>a?b#c"), Some(b"<p>a?b".to_vec()));
        assert_eq!(bytes("data:;base64,@@@"), None);
        assert_eq!(bytes("data:sans-virgule"), None);
    }

    #[test]
    fn failed_load_keeps_the_requested_address() {
        let url = Url::parse("file:///Z:/rutilium/absent-0123456789.html").expect("url");
        let loaded = load(url.clone());
        let error = loaded.error.expect("erreur attendue");
        assert_eq!(error.kind, ErrorKind::Other);
        assert_eq!(error.code, "ERR_FILE_NOT_FOUND");
        assert_eq!(loaded.page.url(), &url);
    }

    #[test]
    fn declared_charsets_are_transcoded() {
        // L'en-tête l'emporte sur le document : le corps devient de l'UTF-8.
        let body = text_body(
            Some("text/html; charset=ISO-8859-1"),
            b"<meta charset=koi8-r>\xE9t\xE9".to_vec(),
        );
        assert_eq!(decode_document(&body), "<meta charset=koi8-r>été");
        // Sans en-tête, le document dit son encodage ; à défaut, UTF-8 s'il
        // en est, sinon windows-1252.
        let raw = text_body(Some("text/html"), b"<meta charset=koi8-r>\xF0".to_vec());
        assert_eq!(decode_document(&raw), "<meta charset=koi8-r>П");
        assert_eq!(decode(b"caf\xE9"), "café");
        assert_eq!(decode("café".as_bytes()), "café");
        // Une image n'est jamais transcodée.
        let image = text_body(Some("image/png; charset=latin1"), vec![0xE9]);
        assert_eq!(image, vec![0xE9]);
    }
}
