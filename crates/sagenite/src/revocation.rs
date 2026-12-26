//! Révocation des certificats de serveur, par listes de révocation (CRL).
//!
//! Après la poignée de main TLS, et avant d'envoyer quoi que ce soit, le
//! client télécharge la liste de révocation que le certificat du serveur
//! désigne (extension « points de distribution », RFC 5280 § 4.2.1.13) et
//! refuse la connexion si le certificat y figure. La signature de la liste
//! est vérifiée par rustls contre l'autorité émettrice.
//!
//! Le choix des listes plutôt que d'OCSP tient à la vie privée : demander
//! une liste ne dit pas à l'autorité quel site est visité. Les grandes
//! autorités gratuites ne répondent d'ailleurs plus en OCSP.
//!
//! LIMITES CONNUES :
//! - échec « doux », comme dans les autres navigateurs : si la liste ne peut
//!   pas être obtenue (délai, taille, panne) ou vérifiée, la connexion est
//!   acceptée ; un attaquant qui bloque le téléchargement masque donc la
//!   révocation ;
//! - seul le certificat du serveur est contrôlé, pas ses intermédiaires ;
//! - un certificat sans point de distribution en `http` n'est pas contrôlé,
//!   et l'agrafage OCSP n'est pas lu ;
//! - les listes sont gardées en mémoire pour une durée fixe, sans tenir
//!   compte de leur champ `nextUpdate`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::header;
use hyper::{Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, ServerName, UnixTime};
use rustls::{CertificateError, RootCertStore};
use tokio::net::TcpStream;
use url::Url;

/// Délai maximal pour télécharger une liste : au-delà, le statut est inconnu.
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Taille maximale d'une liste (8 Mio) ; celles des autorités qui découpent
/// leurs listes font quelques centaines de kilooctets.
const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;
/// Durée pendant laquelle une liste téléchargée ressert.
const LIST_LIFETIME: Duration = Duration::from_secs(60 * 60);
/// Durée pendant laquelle un téléchargement raté n'est pas retenté.
const FAILURE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Nombre maximal de listes gardées.
const MAX_LISTS: usize = 64;

/// Liste gardée en mémoire, ou trace d'un téléchargement raté.
struct Kept {
    /// Vérificateur armé de la liste ; `None` si elle n'a pas pu être
    /// obtenue ou lue.
    verifier: Option<Arc<WebPkiServerVerifier>>,
    since: Instant,
}

/// Contrôle de révocation partagé par toutes les connexions d'un client.
pub(crate) struct Revocation {
    roots: Arc<RootCertStore>,
    provider: Arc<CryptoProvider>,
    /// Listes déjà téléchargées, par adresse.
    lists: Mutex<HashMap<String, Kept>>,
}

impl Revocation {
    pub(crate) fn new(roots: Arc<RootCertStore>, provider: Arc<CryptoProvider>) -> Self {
        Self {
            roots,
            provider,
            lists: Mutex::new(HashMap::new()),
        }
    }

    /// Contrôle le certificat de serveur en tête de `chain`, présenté pour
    /// `name`.
    ///
    /// # Errors
    /// `InvalidCertificate(Revoked)` si le certificat figure dans la liste
    /// de son autorité. Un statut inconnu n'est pas une erreur.
    pub(crate) async fn check(
        &self,
        name: &ServerName<'_>,
        chain: &[CertificateDer<'_>],
    ) -> Result<(), rustls::Error> {
        let Some((end_entity, intermediates)) = chain.split_first() else {
            return Ok(());
        };
        for address in distribution_points(end_entity) {
            let Ok(url) = Url::parse(&address) else {
                continue;
            };
            if url.scheme() != "http" {
                continue;
            }
            // La première liste obtenue fait foi : les points de
            // distribution d'un certificat sont des copies l'un de l'autre.
            if let Some(verifier) = self.list(&url).await {
                return verdict(&verifier, name, end_entity, intermediates);
            }
        }
        Ok(())
    }

    /// Vérificateur armé de la liste publiée à `url`, téléchargée au besoin.
    async fn list(&self, url: &Url) -> Option<Arc<WebPkiServerVerifier>> {
        let key = url.as_str().to_owned();
        if let Ok(lists) = self.lists.lock()
            && let Some(kept) = lists.get(&key)
        {
            let lifetime = if kept.verifier.is_some() {
                LIST_LIFETIME
            } else {
                FAILURE_LIFETIME
            };
            if kept.since.elapsed() < lifetime {
                return kept.verifier.clone();
            }
        }
        let verifier = match tokio::time::timeout(FETCH_TIMEOUT, fetch(url)).await {
            Ok(Some(der)) => self.arm(der),
            Ok(None) | Err(_) => None,
        };
        if let Ok(mut lists) = self.lists.lock() {
            if lists.len() >= MAX_LISTS {
                lists.clear();
            }
            lists.insert(
                key,
                Kept {
                    verifier: verifier.clone(),
                    since: Instant::now(),
                },
            );
        }
        verifier
    }

    /// Vérificateur de certificats qui consulte la liste `der` ; `None` si
    /// elle est illisible.
    fn arm(&self, der: Vec<u8>) -> Option<Arc<WebPkiServerVerifier>> {
        WebPkiServerVerifier::builder_with_provider(self.roots.clone(), self.provider.clone())
            .with_crls([CertificateRevocationListDer::from(der)])
            .only_check_end_entity_revocation()
            // Une liste qui ne couvre pas le certificat ne prouve rien.
            .allow_unknown_revocation_status()
            .build()
            .ok()
    }
}

/// Revalide la chaîne avec la liste de `verifier` ; seule une révocation
/// avérée est une erreur. Toute autre erreur (liste mal signée, par exemple)
/// laisse le statut inconnu : la poignée de main a déjà validé la chaîne.
fn verdict(
    verifier: &WebPkiServerVerifier,
    name: &ServerName<'_>,
    end_entity: &CertificateDer<'_>,
    intermediates: &[CertificateDer<'_>],
) -> Result<(), rustls::Error> {
    match verifier.verify_server_cert(end_entity, intermediates, name, &[], UnixTime::now()) {
        Err(error @ rustls::Error::InvalidCertificate(CertificateError::Revoked)) => Err(error),
        _ => Ok(()),
    }
}

/// Télécharge la liste publiée à `url` (en `http`, sans cookie ni
/// redirection) ; `None` si elle n'est pas obtenue ou dépasse la taille
/// permise.
async fn fetch(url: &Url) -> Option<Vec<u8>> {
    let host = url.host_str()?;
    let port = url.port_or_known_default()?;
    let connect_host = host.trim_start_matches('[').trim_end_matches(']');
    let tcp = TcpStream::connect((connect_host, port)).await.ok()?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
        .await
        .ok()?;
    tokio::spawn(connection);
    let authority = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let path = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    };
    let request = Request::builder()
        .uri(path)
        .header(header::HOST, authority)
        .header(header::USER_AGENT, crate::USER_AGENT)
        .body(Full::new(Bytes::new()))
        .ok()?;
    let response = sender.send_request(request).await.ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut stream = response.into_body();
    let mut body = Vec::new();
    while let Some(frame) = stream.frame().await {
        if let Some(chunk) = frame.ok()?.data_ref() {
            if body.len().saturating_add(chunk.len()) > MAX_LIST_BYTES {
                return None;
            }
            body.extend_from_slice(chunk);
        }
    }
    Some(body)
}

/// Découpe un élément DER en tête de `input` : son étiquette, son contenu
/// et ce qui le suit.
fn element(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let (digits, rest) = rest.split_at(count);
        let length = digits
            .iter()
            .fold(0usize, |total, &digit| (total << 8) | usize::from(digit));
        (length, rest)
    };
    if rest.len() < length {
        return None;
    }
    let (content, rest) = rest.split_at(length);
    Some((tag, content, rest))
}

/// Éléments DER qui se suivent dans `input` ; s'arrête au premier illisible.
fn elements(mut input: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let (tag, content, rest) = element(input)?;
        input = rest;
        Some((tag, content))
    })
}

const SEQUENCE: u8 = 0x30;
const OCTET_STRING: u8 = 0x04;
const OBJECT_IDENTIFIER: u8 = 0x06;
/// Champ `extensions` d'un certificat : `[3] EXPLICIT`.
const EXTENSIONS: u8 = 0xa3;
/// Champs `distributionPoint` puis `fullName` : `[0]` construits.
const CONTEXT_0: u8 = 0xa0;
/// Nom général de forme adresse : `[6] IA5String`.
const URI: u8 = 0x86;
/// Identifiant de l'extension `cRLDistributionPoints` (2.5.29.31).
const CRL_DISTRIBUTION_POINTS: &[u8] = &[0x55, 0x1d, 0x1f];

/// Adresses des listes de révocation désignées par le certificat `der`,
/// dans l'ordre où il les donne. Vide s'il n'en désigne pas ou s'il est
/// illisible.
fn distribution_points(der: &[u8]) -> Vec<String> {
    let mut addresses = Vec::new();
    let Some((SEQUENCE, certificate, _)) = element(der) else {
        return addresses;
    };
    let Some((SEQUENCE, to_be_signed, _)) = element(certificate) else {
        return addresses;
    };
    let extensions = elements(to_be_signed)
        .find(|&(tag, _)| tag == EXTENSIONS)
        .and_then(|(_, wrapped)| element(wrapped))
        .map_or(&[][..], |(_, list, _)| list);
    for (_, extension) in elements(extensions) {
        let mut fields = elements(extension);
        if fields.next() != Some((OBJECT_IDENTIFIER, CRL_DISTRIBUTION_POINTS)) {
            continue;
        }
        // La valeur est le dernier champ, après un éventuel drapeau « critique ».
        let Some((OCTET_STRING, value)) = fields.last() else {
            continue;
        };
        let Some((SEQUENCE, points, _)) = element(value) else {
            continue;
        };
        for (_, point) in elements(points) {
            let names = elements(point)
                .filter(|&(tag, _)| tag == CONTEXT_0)
                .flat_map(|(_, name)| elements(name))
                .filter(|&(tag, _)| tag == CONTEXT_0)
                .flat_map(|(_, full_name)| elements(full_name));
            for (tag, name) in names {
                if tag == URI
                    && let Ok(address) = std::str::from_utf8(name)
                {
                    addresses.push(address.to_owned());
                }
            }
        }
    }
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // Jeu d'essai produit avec OpenSSL : une racine, deux certificats pour
    // `essai.oxyde.test` valables cent ans, dont l'un est révoqué, et la
    // liste de révocation de la racine.
    const ROOT: &[u8] = include_bytes!("../data/revocation/racine.der");
    const VALID: &[u8] = include_bytes!("../data/revocation/valide.der");
    const REVOKED: &[u8] = include_bytes!("../data/revocation/revoque.der");
    const LIST: &[u8] = include_bytes!("../data/revocation/racine.crl");

    fn revocation() -> Revocation {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(ROOT))
            .expect("racine d'essai");
        Revocation::new(Arc::new(roots), Arc::new(rustls_rustcrypto::provider()))
    }

    fn name() -> ServerName<'static> {
        ServerName::try_from("essai.oxyde.test").expect("nom d'essai")
    }

    #[test]
    fn distribution_points_are_read() {
        assert_eq!(
            distribution_points(VALID),
            ["http://lcr.oxyde.test/racine.crl"]
        );
        // La racine n'en désigne pas ; des octets quelconques non plus.
        assert!(distribution_points(ROOT).is_empty());
        assert!(distribution_points(b"\x30\x82\xff\xff").is_empty());
        assert!(distribution_points(&[]).is_empty());
    }

    #[test]
    fn revoked_certificate_is_refused() {
        let verifier = revocation().arm(LIST.to_vec()).expect("liste lisible");
        let refused = verdict(&verifier, &name(), &CertificateDer::from(REVOKED), &[]);
        assert_eq!(
            refused,
            Err(rustls::Error::InvalidCertificate(CertificateError::Revoked))
        );
        assert_eq!(
            verdict(&verifier, &name(), &CertificateDer::from(VALID), &[]),
            Ok(())
        );
    }

    #[test]
    fn unreadable_list_leaves_status_unknown() {
        assert!(revocation().arm(b"pas une liste".to_vec()).is_none());
    }

    /// Sert `body` aux `count` premières connexions et rend le port.
    fn serve(count: usize, status: &'static str, body: &'static [u8]) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("écoute locale");
        let port = listener.local_addr().expect("adresse locale").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(count) {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        port
    }

    #[test]
    fn list_is_fetched_once_then_kept() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("boucle d'exécution");
        // Une seule connexion est servie : la seconde demande vient du cache.
        let port = serve(1, "200 OK", LIST);
        let url = Url::parse(&format!("http://127.0.0.1:{port}/racine.crl")).expect("adresse");
        let revocation = revocation();
        runtime.block_on(async {
            for _ in 0..2 {
                let verifier = revocation.list(&url).await.expect("liste obtenue");
                assert!(verdict(&verifier, &name(), &CertificateDer::from(REVOKED), &[]).is_err());
            }
        });
    }

    #[test]
    fn missing_list_leaves_status_unknown() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("boucle d'exécution");
        let port = serve(1, "404 Not Found", b"");
        let url = Url::parse(&format!("http://127.0.0.1:{port}/racine.crl")).expect("adresse");
        let revocation = revocation();
        assert!(runtime.block_on(revocation.list(&url)).is_none());
        // Le certificat désigne un hôte qui n'existe pas : statut inconnu,
        // donc accepté.
        let chain = [CertificateDer::from(REVOKED)];
        assert_eq!(runtime.block_on(revocation.check(&name(), &chain)), Ok(()));
    }
}
