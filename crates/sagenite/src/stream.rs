//! Réponses HTTP lues au fil de l'eau : le corps est remis morceau par
//! morceau, à mesure qu'il arrive, au lieu d'être attendu en entier. C'est ce
//! qu'il faut à `EventSource`, dont le serveur garde la réponse ouverte.
//!
//! LIMITES CONNUES : seuls les corps non compressés ou compressés en `gzip`,
//! `deflate` ou Brotli se lisent ainsi ; un flux n'a pas de délai une fois son
//! en-tête reçu (c'est voulu : il peut rester muet longtemps), mais il occupe
//! le fil qui l'a ouvert jusqu'à sa fin ou son abandon.

use std::io::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http_body_util::BodyExt;

use crate::{Client, HeadStep, HttpRequest, NetError, REQUEST_TIMEOUT};

/// Intervalle auquel un flux muet vérifie s'il a été abandonné.
const CANCEL_POLL: Duration = Duration::from_millis(250);

/// What happens to the body of an [`OpenResponse`] as it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// Morceau du corps, décompressé.
    Chunk(Vec<u8>),
    /// Le corps est fini. Aucun événement ne suit.
    End,
    /// La lecture a échoué. Aucun événement ne suit.
    Failed(String),
}

/// A response whose header has come and whose body is still to be read, with
/// [`Client::read`]. Dropped, it cuts the connection.
pub struct OpenResponse {
    /// Status code.
    pub status: u16,
    /// Headers, without `Set-Cookie`.
    pub headers: Vec<(String, String)>,
    body: hyper::body::Incoming,
    inflater: Inflater,
}

/// Décompression à mesure que les octets arrivent.
enum Inflater {
    Plain,
    Gzip(flate2::write::GzDecoder<Vec<u8>>),
    Deflate(flate2::write::ZlibDecoder<Vec<u8>>),
    Brotli(Box<brotli_decompressor::DecompressorWriter<Vec<u8>>>),
}

impl Inflater {
    fn new(encoding: Option<&str>) -> Option<Self> {
        match encoding.map(|e| e.trim().to_ascii_lowercase()).as_deref() {
            None | Some("" | "identity") => Some(Self::Plain),
            Some("gzip" | "x-gzip") => Some(Self::Gzip(flate2::write::GzDecoder::new(Vec::new()))),
            Some("deflate") => Some(Self::Deflate(flate2::write::ZlibDecoder::new(Vec::new()))),
            Some("br") => Some(Self::Brotli(Box::new(
                brotli_decompressor::DecompressorWriter::new(Vec::new(), 4096),
            ))),
            Some(_) => None,
        }
    }

    /// Octets décompressés que donne `chunk`.
    fn push(&mut self, chunk: &[u8]) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Plain => Ok(chunk.to_vec()),
            Self::Gzip(decoder) => {
                decoder.write_all(chunk)?;
                decoder.flush()?;
                Ok(std::mem::take(decoder.get_mut()))
            }
            Self::Deflate(decoder) => {
                decoder.write_all(chunk)?;
                decoder.flush()?;
                Ok(std::mem::take(decoder.get_mut()))
            }
            Self::Brotli(decoder) => {
                decoder.write_all(chunk)?;
                decoder.flush()?;
                Ok(std::mem::take(decoder.get_mut()))
            }
        }
    }
}

impl Client {
    /// Sends `request` and gives its response as soon as its header has
    /// come. A redirection is given as it is, whatever `request.single`
    /// says: it is up to the caller to follow it, as only the caller knows
    /// what the next address may be told.
    ///
    /// Blocks the calling thread until then.
    ///
    /// # Errors
    /// The request failed, or the body is in an unknown encoding.
    pub fn open(&self, request: &HttpRequest) -> Result<OpenResponse, NetError> {
        let request = HttpRequest {
            single: true,
            ..request.clone()
        };
        let step = self.runtime.block_on(async {
            tokio::time::timeout(REQUEST_TIMEOUT, self.send_head(&request))
                .await
                .map_err(|_| NetError::Timeout)?
        })?;
        match step {
            // A stream keeps its connection to the end, but not its turn: it
            // may last as long as the page.
            HeadStep::Final(head, body, _, _) => Ok(OpenResponse {
                inflater: Inflater::new(head.encoding.as_deref())
                    .ok_or_else(|| NetError::Encoding(head.encoding.unwrap_or_default()))?,
                status: head.status,
                headers: head.headers,
                body,
            }),
            HeadStep::Redirect(..) => Err(NetError::InvalidRequest(
                "a single step was asked for".to_owned(),
            )),
        }
    }

    /// Gives the body of `response` to `on_event` as it comes: its pieces,
    /// then [`StreamEvent::End`] or [`StreamEvent::Failed`].
    ///
    /// Bloque le fil appelant jusqu'à la fin du corps, ou jusqu'à ce que
    /// `cancelled` passe à vrai (vérifié à chaque morceau et quatre fois par
    /// seconde sur un flux muet) ; dans ce dernier cas, plus aucun événement
    /// n'est remis.
    pub fn read(
        &self,
        response: OpenResponse,
        cancelled: &AtomicBool,
        on_event: &mut dyn FnMut(StreamEvent),
    ) {
        let OpenResponse {
            mut body,
            mut inflater,
            ..
        } = response;
        let outcome: Result<bool, NetError> = self.runtime.block_on(async {
            loop {
                if cancelled.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let frame = match tokio::time::timeout(CANCEL_POLL, body.frame()).await {
                    // Rien pour l'instant : le temps de vérifier l'abandon.
                    Err(_) => continue,
                    Ok(None) => return Ok(true),
                    Ok(Some(frame)) => frame?,
                };
                if let Some(chunk) = frame.data_ref() {
                    let bytes = inflater.push(chunk).map_err(|_| {
                        NetError::Encoding("unreadable compressed stream".to_owned())
                    })?;
                    if !bytes.is_empty() && !cancelled.load(Ordering::Relaxed) {
                        on_event(StreamEvent::Chunk(bytes));
                    }
                }
            }
        });
        match outcome {
            Ok(true) => on_event(StreamEvent::End),
            // Abandonné : plus personne n'écoute.
            Ok(false) => {}
            Err(error) => {
                if !cancelled.load(Ordering::Relaxed) {
                    on_event(StreamEvent::Failed(error.to_string()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Serveur d'essai : lit une requête, puis laisse `script` répondre.
    fn serve(script: impl FnOnce(&mut std::net::TcpStream, String) + Send + 'static) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").expect("écoute");
        let port = listener.local_addr().expect("adresse").port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("connexion");
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).expect("requête");
                request.push(byte[0]);
            }
            script(&mut stream, String::from_utf8_lossy(&request).into_owned());
        });
        Url::parse(&format!("http://127.0.0.1:{port}/flux")).expect("url")
    }

    #[test]
    fn chunks_arrive_before_the_body_ends() {
        let (proceed, wait) = mpsc::channel::<()>();
        let url = serve(move |stream, request| {
            assert!(
                request.contains("accept: text/event-stream\r\n"),
                "{request}"
            );
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                      Transfer-Encoding: chunked\r\n\r\n6\r\ndata: \r\n",
                )
                .expect("début");
            stream.flush().expect("envoi");
            // La suite n'est envoyée qu'une fois le premier morceau reçu.
            wait.recv().expect("signal");
            stream.write_all(b"3\r\nun\n\r\n0\r\n\r\n").expect("fin");
        });
        let client = Client::new().expect("client");
        let request = HttpRequest {
            headers: vec![("accept".to_owned(), "text/event-stream".to_owned())],
            ..HttpRequest::get(&url)
        };
        let mut events = Vec::new();
        let response = client.open(&request).expect("en-tête");
        assert_eq!(response.status, 200);
        assert!(
            response
                .headers
                .iter()
                .any(|(n, v)| n == "content-type" && v == "text/event-stream")
        );
        client.read(response, &AtomicBool::new(false), &mut |event| {
            if events.is_empty() {
                proceed.send(()).expect("signal");
            }
            events.push(event);
        });
        assert_eq!(
            events,
            [
                StreamEvent::Chunk(b"data: ".to_vec()),
                StreamEvent::Chunk(b"un\n".to_vec()),
                StreamEvent::End
            ]
        );
    }

    #[test]
    fn a_silent_stream_can_be_abandoned() {
        let url = serve(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .expect("en-tête");
            // Le serveur se tait, connexion ouverte.
            std::thread::sleep(Duration::from_secs(20));
        });
        let client = Client::new().expect("client");
        let started = std::time::Instant::now();
        let response = client.open(&HttpRequest::get(&url)).expect("en-tête");
        // L'en-tête reçu, la page s'en va.
        client.read(response, &AtomicBool::new(true), &mut |event| {
            panic!("{event:?}");
        });
        assert!(started.elapsed() < Duration::from_secs(10));
        // Personne n'écoute : un échec, pas un blocage.
        let closed = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("écoute");
            listener.local_addr().expect("adresse").port()
        };
        let gone = Url::parse(&format!("http://127.0.0.1:{closed}/")).expect("url");
        assert!(client.open(&HttpRequest::get(&gone)).is_err());
    }

    #[test]
    fn a_redirection_is_left_to_the_caller() {
        let url = serve(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n")
                .expect("header");
        });
        let client = Client::new().expect("client");
        let response = client.open(&HttpRequest::get(&url)).expect("header");
        assert_eq!(response.status, 302);
        assert!(
            response
                .headers
                .iter()
                .any(|(n, v)| n == "location" && v == "/next")
        );
    }
}
