//! Resources of a document on their way.
//!
//! A page knows early of most of what it needs: its scripts as soon as its
//! markup is read, its images and its fonts as soon as it has its style
//! sheets. They are asked for at that moment ([`Downloads::ask`]) and
//! waited for when the page takes them ([`Downloads::take`]): on a real
//! network, one kind of resource after the other would cost as many round
//! trips with nothing else under way.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc;
use std::time::Duration;

use url::Url;

use crate::lang::tr;
use crate::loader::{LoadError, Resource, fetch_resource};
use crate::renderer::child;

/// Final address and bytes of a resource.
pub(crate) type Fetched = Result<(Url, Vec<u8>), LoadError>;

/// Resources of one document asked for at the same time.
const PARALLEL: usize = 32;

/// Downloads of one document. Those still under way when it is dropped
/// are lost.
#[derive(Debug)]
pub(crate) struct Downloads {
    initiator: Url,
    /// Asked for and not taken yet, by address and kind. An address asked
    /// for twice is there twice.
    asked: HashMap<(Url, u8), VecDeque<u64>>,
    /// Waiting for their turn.
    waiting: VecDeque<(u64, Url, Resource)>,
    /// Under way: our number, or that of the request to the browser when
    /// this process is a renderer.
    running: HashMap<u64, u64>,
    done: HashMap<u64, Fetched>,
    next: u64,
    sender: mpsc::Sender<(u64, Fetched)>,
    receiver: mpsc::Receiver<(u64, Fetched)>,
}

fn lost(url: &Url, detail: &str) -> Fetched {
    Err(LoadError::other(
        tr(
            "This page could not be loaded",
            "La page n'a pas pu être chargée",
        ),
        format!("{url} — {detail}"),
        "ERR_FAILED",
    ))
}

impl Downloads {
    /// Downloads on behalf of the document `initiator`.
    pub(crate) fn new(initiator: &Url) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            initiator: initiator.clone(),
            asked: HashMap::new(),
            waiting: VecDeque::new(),
            running: HashMap::new(),
            done: HashMap::new(),
            next: 0,
            sender,
            receiver,
        }
    }

    /// Asks for `urls` without waiting, apart from those already asked for
    /// and not taken. `kind`: see [`fetch_resource`].
    pub(crate) fn ask(&mut self, urls: &[Url], kind: Resource) {
        let mut wanted: HashMap<&Url, usize> = HashMap::new();
        for url in urls {
            let wanted = wanted.entry(url).or_default();
            *wanted += 1;
            let asked = self.asked.entry((url.clone(), kind.code())).or_default();
            if asked.len() < *wanted {
                self.next += 1;
                asked.push_back(self.next);
                self.waiting.push_back((self.next, url.clone(), kind));
            }
        }
        self.start();
    }

    /// Waits for `urls`, asked for now if they were not before; the results
    /// are in the order of `urls`.
    pub(crate) fn take(&mut self, urls: &[Url], kind: Resource) -> Vec<Fetched> {
        self.ask(urls, kind);
        urls.iter()
            .map(|url| {
                let asked = self.asked.get_mut(&(url.clone(), kind.code()));
                let Some(number) = asked.and_then(VecDeque::pop_front) else {
                    return lost(url, "the resource was not asked for.");
                };
                loop {
                    if let Some(fetched) = self.done.remove(&number) {
                        return fetched;
                    }
                    if let Err(detail) = self.receive(true) {
                        return lost(url, &detail);
                    }
                    self.start();
                }
            })
            .collect()
    }

    /// Takes what has arrived among `urls`, without waiting, and removes it
    /// from `urls`.
    pub(crate) fn arrived(&mut self, urls: &mut Vec<Url>, kind: Resource) -> Vec<(Url, Fetched)> {
        while matches!(self.receive(false), Ok(true)) {
            self.start();
        }
        let mut arrived = Vec::new();
        urls.retain(|url| {
            let Some(asked) = self.asked.get_mut(&(url.clone(), kind.code())) else {
                return true;
            };
            let Some(fetched) = asked.front().and_then(|number| self.done.remove(number)) else {
                return true;
            };
            asked.pop_front();
            arrived.push((url.clone(), fetched));
            false
        });
        arrived
    }

    /// Waits until something arrives; `false` if `urls`, asked for before,
    /// are all there.
    pub(crate) fn wait(&mut self, urls: &[Url], kind: Resource) -> bool {
        let there = urls.iter().all(|url| {
            self.asked
                .get(&(url.clone(), kind.code()))
                .is_none_or(|asked| asked.iter().all(|number| self.done.contains_key(number)))
        });
        if there || self.receive(true).is_err() {
            return false;
        }
        self.start();
        true
    }

    /// True if something is under way, or waits for its turn.
    pub(crate) fn under_way(&self) -> bool {
        !self.running.is_empty() || !self.waiting.is_empty()
    }

    /// Waits until something arrives, for `patience` at most. A renderer
    /// does not wait here: its main loop hears of every answer.
    pub(crate) fn wait_for(&mut self, patience: Duration) -> bool {
        let Ok((number, fetched)) = self.receiver.recv_timeout(patience) else {
            return false;
        };
        self.running.remove(&number);
        self.done.insert(number, fetched);
        self.start();
        true
    }

    /// True if `request` is one of our requests to the browser.
    pub(crate) fn expects(&self, request: u64) -> bool {
        self.running.contains_key(&request)
    }

    /// Takes the browser's answer to the request `request`.
    pub(crate) fn receive_from(&mut self, request: u64, fetched: Fetched) {
        if let Some(number) = self.running.remove(&request) {
            self.done.insert(number, fetched);
        }
        self.start();
    }

    /// Starts what may be, up to [`PARALLEL`].
    fn start(&mut self) {
        while self.running.len() < PARALLEL
            && let Some((number, url, kind)) = self.waiting.pop_front()
        {
            // These addresses do not leave the process.
            if matches!(url.scheme(), "data" | "about") {
                let fetched = fetch_resource(&url, Some(&self.initiator), kind);
                self.done.insert(number, fetched);
                continue;
            }
            // A renderer has a single thread: the browser serves its
            // requests side by side.
            if let Some(link) = child::link() {
                match link.ask(&url, &self.initiator, kind) {
                    Ok(request) => {
                        self.running.insert(request, number);
                    }
                    Err(error) => {
                        self.done.insert(number, lost(&url, &error.to_string()));
                    }
                }
                continue;
            }
            let sender = self.sender.clone();
            let initiator = self.initiator.clone();
            let address = url.clone();
            let spawned = std::thread::Builder::new()
                .name("rutilium-fetch".to_owned())
                .spawn(move || {
                    let fetched =
                        std::panic::catch_unwind(|| fetch_resource(&url, Some(&initiator), kind))
                            .unwrap_or_else(|_| lost(&url, "the load was interrupted."));
                    // The document may not be waiting any more.
                    let _ = sender.send((number, fetched));
                });
            match spawned {
                Ok(_) => {
                    self.running.insert(number, number);
                }
                Err(error) => {
                    self.done.insert(number, lost(&address, &error.to_string()));
                }
            }
        }
    }

    /// Receives one of the downloads under way; `false` if none has arrived
    /// and `wait` is not set.
    fn receive(&mut self, wait: bool) -> Result<bool, String> {
        if self.running.is_empty() {
            return Err("the load was interrupted.".to_owned());
        }
        let received = match child::link() {
            Some(link) => link
                .resource_among(&self.running, wait)
                .map_err(|error| error.to_string())?,
            None if wait => Some(self.receiver.recv().map_err(|error| error.to_string())?),
            None => self.receiver.try_recv().ok(),
        };
        let Some((request, fetched)) = received else {
            return Ok(false);
        };
        if let Some(number) = self.running.remove(&request) {
            self.done.insert(number, fetched);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Barrier};

    #[test]
    fn what_is_asked_early_is_under_way_together() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let port = listener.local_addr().expect("address").port();
        // No answer leaves before the three requests are in.
        let together = Arc::new(Barrier::new(3));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let together = Arc::clone(&together);
                std::thread::spawn(move || {
                    let mut buffer = [0u8; 4096];
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
                    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    together.wait();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{path}",
                        path.len()
                    );
                });
            }
        });
        let url = |path: &str| Url::parse(&format!("http://127.0.0.1:{port}{path}")).expect("url");
        let data = Url::parse("data:text/plain,here").expect("url");
        let mut downloads = Downloads::new(&url("/"));
        downloads.ask(&[url("/a.js"), url("/b.js")], Resource::Script);
        // Asked for again: nothing more leaves.
        downloads.ask(&[url("/b.js")], Resource::Script);
        let body = |fetched: Fetched| match fetched {
            Ok((_, bytes)) => String::from_utf8(bytes).expect("text"),
            Err(_) => panic!("resource not received"),
        };
        let images: Vec<String> = downloads
            .take(&[data, url("/c.png")], Resource::Image)
            .into_iter()
            .map(body)
            .collect();
        assert_eq!(images, ["here", "/c.png"]);
        let scripts: Vec<String> = downloads
            .take(&[url("/b.js"), url("/a.js")], Resource::Script)
            .into_iter()
            .map(body)
            .collect();
        assert_eq!(scripts, ["/b.js", "/a.js"]);
        assert!(downloads.running.is_empty() && downloads.waiting.is_empty());
        // Nothing has arrived: the barrier still waits for two more.
        let mut late = vec![url("/d.png"), url("/e.png"), url("/f.png")];
        downloads.ask(&late[..1], Resource::Image);
        assert!(downloads.arrived(&mut late, Resource::Image).is_empty());
        downloads.ask(&late, Resource::Image);
        while downloads.wait(&late, Resource::Image) {}
        assert_eq!(downloads.arrived(&mut late, Resource::Image).len(), 3);
        assert!(late.is_empty());
    }
}
