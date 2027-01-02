//! A page whose scripts ran, and what it still waits for.
//!
//! Scripts add images, style sheets, fonts and frames long after the page
//! was loaded. The page does not stop while they arrive: its timers, the
//! answers to its requests and the clicks of the user go on, and each
//! resource takes its place when it comes ([`LivePage::bring`]).

use std::ops::{Deref, DerefMut};
use std::time::{Duration, Instant};

use rutilium_content::Page;
use url::Url;

use crate::downloads::Downloads;
use crate::loader::{self, Resource};
use crate::renderer::child::resource_of;
use crate::renderer::protocol::NetworkReply;

/// Rounds of one call to [`LivePage::bring`]: what has just arrived may name
/// more (a sheet its fonts, a frame its scripts). The rest waits for the
/// next call.
const MAX_ROUNDS: usize = 16;

/// A page, and its resources on their way.
#[derive(Debug)]
pub(crate) struct LivePage {
    page: Page,
    downloads: Downloads,
    /// Asked for and not given to the page yet.
    sheets: Vec<Url>,
    fonts: Vec<Url>,
    images: Vec<Url>,
    frames: Vec<Url>,
    scripts: Vec<Url>,
}

impl Deref for LivePage {
    type Target = Page;

    fn deref(&self) -> &Page {
        &self.page
    }
}

impl DerefMut for LivePage {
    fn deref_mut(&mut self) -> &mut Page {
        &mut self.page
    }
}

impl From<Page> for LivePage {
    fn from(page: Page) -> Self {
        let downloads = Downloads::new(page.url());
        Self::new(page, downloads, Vec::new())
    }
}

/// Asks for those of `pending` that are not in `asked` yet.
fn ask(downloads: &mut Downloads, asked: &mut Vec<Url>, pending: Vec<Url>, kind: Resource) {
    for url in pending {
        if !asked.contains(&url) {
            downloads.ask(std::slice::from_ref(&url), kind);
            asked.push(url);
        }
    }
}

impl LivePage {
    /// `page`, whose `images` are already asked for in `downloads`.
    pub(crate) fn new(page: Page, downloads: Downloads, images: Vec<Url>) -> Self {
        Self {
            page,
            downloads,
            sheets: Vec::new(),
            fonts: Vec::new(),
            images,
            frames: Vec::new(),
            scripts: Vec::new(),
        }
    }

    /// Asks for what the page needs and has not asked for yet, gives it what
    /// has arrived, and lets the window fire `load` once nothing holds it
    /// back. Does not wait. `true` if the page received something.
    pub(crate) fn bring(&mut self) -> bool {
        let mut any = false;
        for _ in 0..MAX_ROUNDS {
            self.ask();
            // The listeners of `load` may ask for more.
            if !self.give() && !self.page.finish_load() {
                break;
            }
            any = true;
        }
        any
    }

    /// True while something that the page asked for is on its way.
    pub(crate) fn waits(&self) -> bool {
        self.downloads.under_way()
    }

    /// Waits until something arrives, for `patience` at most; `false` if
    /// nothing did.
    pub(crate) fn wait(&mut self, patience: Duration) -> bool {
        self.downloads.wait_for(patience)
    }

    /// Waits for all that the page asks for, for half a minute at most.
    pub(crate) fn bring_all(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(30);
        let until = Instant::now() + PATIENCE;
        self.bring();
        while self.waits() && self.wait(until.saturating_duration_since(Instant::now())) {
            self.bring();
        }
    }

    /// Takes the browser's answer to the request `request`; gives it back if
    /// it is not for a resource of this page.
    pub(crate) fn receive(&mut self, request: u64, reply: NetworkReply) -> Option<NetworkReply> {
        if !self.downloads.expects(request) {
            return Some(reply);
        }
        self.downloads.receive_from(request, resource_of(Ok(reply)));
        None
    }

    fn ask(&mut self) {
        let Self {
            page, downloads, ..
        } = self;
        ask(
            downloads,
            &mut self.frames,
            page.pending_frames(),
            Resource::Frame,
        );
        ask(
            downloads,
            &mut self.scripts,
            page.pending_scripts(),
            Resource::Script,
        );
        let sheets = page.pending_stylesheets();
        ask(downloads, &mut self.sheets, sheets, Resource::Style);
        ask(
            downloads,
            &mut self.fonts,
            page.pending_fonts(),
            Resource::Font,
        );
        ask(
            downloads,
            &mut self.images,
            page.pending_images(),
            Resource::Image,
        );
    }

    /// Gives the page what has arrived; `true` if anything had.
    ///
    /// LIMIT: a frame without a declared encoding does not inherit the
    /// page's here, unlike a frame present in the page's own markup.
    fn give(&mut self) -> bool {
        let Self {
            page, downloads, ..
        } = self;
        let mut any = false;
        for (url, fetched) in downloads.arrived(&mut self.sheets, Resource::Style) {
            loader::place_stylesheet(page, &url, fetched);
            any = true;
        }
        for (url, fetched) in downloads.arrived(&mut self.fonts, Resource::Font) {
            // A font that cannot be had leaves its place to the system's.
            page.set_font(&url, fetched.ok().map(|(_, bytes)| bytes));
            any = true;
        }
        for (url, fetched) in downloads.arrived(&mut self.images, Resource::Image) {
            loader::place_image(page, &url, fetched);
            any = true;
        }
        let mut framed = false;
        for (url, fetched) in downloads.arrived(&mut self.frames, Resource::Frame) {
            loader::place_frame(page, &url, fetched, None);
            framed = true;
        }
        for (url, fetched) in downloads.arrived(&mut self.scripts, Resource::Script) {
            page.set_script(&url, fetched.ok().map(|(_, bytes)| loader::decode(&bytes)));
            framed = true;
        }
        if framed {
            // The scripts of a frame run before it gets its `load` event.
            page.load_ready_frames();
        }
        any || framed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc;

    #[test]
    fn a_page_lives_on_while_its_images_arrive() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let port = listener.local_addr().expect("address").port();
        // The images are held until the test says so.
        let (release, held) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let page = buffer[..read].starts_with(b"GET / ");
                let body = if page {
                    "<!doctype html><title>start</title><img src=a.png><script>\
                     const note = (what) => document.title += ' ' + what;\
                     addEventListener('load', () => note('load'));\
                     setTimeout(() => note('timer'), 0);\
                     const other = new Image; other.src = 'b.png';\
                     </script>"
                } else {
                    let _ = held.recv();
                    "no image"
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("url");
        let mut page = loader::load(url).page;
        page.bring();
        page.tick(Instant::now());
        assert!(page.waits());
        assert_eq!(page.title(), "start timer");
        release.send(()).expect("server");
        release.send(()).expect("server");
        page.bring_all();
        assert!(!page.waits());
        assert_eq!(page.title(), "start timer load");
    }

    #[test]
    fn a_background_is_chosen_for_the_width_of_the_window_from_the_start() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let port = listener.local_addr().expect("address").port();
        let (asked, requests) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                let body = if path == "/" {
                    "<!doctype html><style>body { background: url(wide.png) }\
                     @media (max-width: 600px) { body { background: url(narrow.png) } }\
                     </style>"
                } else {
                    "no image"
                };
                let _ = asked.send(path);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        loader::set_viewport_hint(1280.0, 800.0);
        let url = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("url");
        loader::load(url).page.bring_all();
        let paths: Vec<String> = requests.try_iter().collect();
        assert_eq!(paths, ["/", "/wide.png"]);
    }
}
