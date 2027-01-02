//! Côté navigateur : la page d'un onglet, qu'elle vive dans ce processus
//! ([`PageHost::Local`]) ou dans un processus de rendu
//! ([`PageHost::Remote`]).
//!
//! Le processus de rendu n'est pas digne de confiance : ses messages sont
//! décodés avec méfiance, ses requêtes réseau sont filtrées (il ne lit un
//! fichier que s'il affiche lui-même un document `file:`), et sa disparition
//! n'emporte que son onglet.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use brookite::{Color, Viewport};
use rutilium_compositor::{ROOT_SCROLLER, ScrollTree};
use rutilium_content::{
    ContextInfo, FindStatus, FormPost, KeyInput, MouseInput, Navigation, Page, Sandbox,
};
use rutilium_ipc::{Bytes, ChannelError, Receiver, Sender};
use rutilium_paint::DisplayList;
use rutilium_paint::wire::ResourceStore;
use rutilium_text::TextContext;
use url::Url;

use super::protocol::{
    EditAction, FromRenderer, KeyMessage, MouseKind, NetworkReply, NetworkRequest, SelectGesture,
    SocketOrder, ToRenderer, pack_modifiers,
};
use crate::lang::tr;
use crate::late::LivePage;
use crate::loader::{self, LoadError};
use crate::network::CookieScope;

/// A document that a renderer process shows from now on, or its failure.
pub(crate) struct Commit {
    pub(crate) url: Url,
    pub(crate) error: Option<LoadError>,
}

/// Page hébergée par un processus de rendu.
pub(crate) struct RemotePage {
    process: rutilium_sandbox::Process,
    sender: Sender<ToRenderer>,
    receiver: Receiver<FromRenderer>,
    /// Connexions WebSocket ouvertes pour la page du processus.
    sockets: loader::PageSockets,
    store: ResourceStore,
    list: DisplayList,
    /// The picture as the process sent it, when it leaves the place of
    /// frames to other processes: `list` is then this picture with the
    /// pictures of those frames in their places. Empty otherwise.
    own: DisplayList,
    /// True when `list` must be put together again from `own`.
    stale: bool,
    /// The frame of another process that took the last click, if any: the
    /// keyboard goes to it.
    focus: Option<u32>,
    /// Défilement tenu par le compositeur, de ce côté-ci : la molette
    /// n'attend pas le processus de rendu.
    scroll: ScrollTree,
    content: (f32, f32),
    background: Color,
    url: Url,
    title: String,
    viewport: (f32, f32),
    /// Vrai si une image est arrivée depuis la dernière mise à jour.
    dirty: bool,
    navigations: Vec<Navigation>,
    commits: Vec<Commit>,
    /// Dernier point de survol transmis, et sa réponse.
    hover: Cell<Option<(f32, f32)>>,
    over_link: bool,
    /// Avancement de la recherche dans la page, tel que le processus de
    /// rendu l'a annoncé en dernier.
    found: FindStatus,
    /// True once the process answered the last search asked of it.
    find_answered: bool,
    /// For a page: the text searched for, empty without a search; it is
    /// also searched in the frames that other processes show.
    find_query: String,
    /// For a page: whose document holds the current occurrence, the
    /// page's (`None`) or that of one of its frames.
    find_owner: Option<u32>,
    /// For a page: the progress last worked out over all its documents.
    find_total: FindStatus,
    /// Vrai si une touche de copie vient de partir : seule une réponse
    /// attendue touche au presse-papiers.
    copy_expected: bool,
    /// Texte copié dans la page, en attente du presse-papiers.
    copied: Option<String>,
    /// Vrai si le navigateur attend la réponse à une demande de menu
    /// contextuel.
    context_expected: bool,
    /// For a page: the frame of another process whose document holds the
    /// text selection, if it is not the page's own.
    selecting: Option<u32>,
    /// The frame of another process that the pointer is on.
    pointed: Option<u32>,
    /// For a page: where the window of that frame is in the page's, as it
    /// was when the selection started.
    select_shift: (f32, f32),
    /// For a page: the frame of another process the last context menu
    /// was asked of, if it was not the page itself.
    context_frame: Option<u32>,
    /// Réponse à cette demande, en attente du navigateur.
    context: Option<ContextInfo>,
    /// Écouteurs de molette de la page, d'après sa dernière image : 0
    /// aucun, 1 des passifs seulement, 2 au moins un qui peut annuler.
    wheel_listeners: u8,
    crashed: bool,
    /// True once a picture of the last committed document has arrived.
    shown: bool,
    /// True once the last committed document is loaded: pictures of it can
    /// come before.
    loaded: bool,
    /// True once a picture of that document has arrived since it is loaded.
    complete: bool,
    /// Site auquel ce processus est voué, tenu par le navigateur seul.
    lock: Arc<Mutex<SiteLock>>,
    /// Wakes the browser when this process, or the process of one of its
    /// frames, has something to say.
    wake: Wake,
    /// True if this process shows the document of a frame of another
    /// process's page.
    embedded: bool,
    /// How many pages embed this one, one in the other: none for a page.
    depth: u8,
    /// Held by a page and by every frame under it that has a process:
    /// their number is what the page's processes are counted by.
    tree: Arc<()>,
    /// The place the process of a frame takes among those of all the
    /// pages of the browser; a page's own process takes none.
    _slot: Option<FrameSlot>,
    /// Network requests of the process that have no answer yet.
    fetching: Arc<AtomicUsize>,
    /// Network requests the process has made.
    fetched: usize,
    /// The frames of the page that another process shows, by the number
    /// the page gives them.
    frames: HashMap<u32, RemoteFrame>,
    /// For the process of a frame: the messages its page sent to the
    /// window that embeds it, to be carried by that window's process.
    outbox: Vec<WindowMessage>,
    /// For the process of a frame: the restrictions of its document, which
    /// the frames it holds inherit.
    sandbox: Sandbox,
}

/// What wakes the browser, shared by a page's process and those of its
/// frames.
type Wake = Arc<Mutex<Box<dyn Fn() + Send>>>;

/// A frame of a page, shown by a process of its own.
struct RemoteFrame {
    /// Address the page asked for.
    url: Url,
    /// Restrictions that the next document of the frame is loaded under.
    sandbox: Sandbox,
    page: Box<RemotePage>,
    /// Messages of the embedding page that wait for the frame's document:
    /// until it is committed, the browser does not know whose it is.
    waiting: Vec<WindowMessage>,
}

/// What the process of a frame is told of the pages around it.
struct Embedding {
    /// Name of the site of the page at the top (`sagenite::site_key`),
    /// under which the frame's cookies are kept apart.
    top: Option<String>,
    /// How many pages embed the frame, one in the other.
    depth: u8,
    /// The count of the processes of the page at the top.
    tree: Arc<()>,
    /// Restrictions that the frame is under.
    sandbox: Sandbox,
}

/// Processes of frames the browser runs at most, for all its pages
/// together: [`MAX_TREE_FRAMES`] bounds one page, this bounds what many
/// pages ask for at once. Past it a frame stays empty.
const MAX_FRAME_PROCESSES: usize = 64;

/// How many processes of frames the browser runs now.
static FRAME_PROCESSES: AtomicUsize = AtomicUsize::new(0);

/// One place among the processes of frames, given back when dropped.
struct FrameSlot;

impl FrameSlot {
    /// Takes a place, if fewer than `limit` are taken.
    fn take(limit: usize) -> Option<Self> {
        let mut taken = FRAME_PROCESSES.load(Ordering::Acquire);
        while taken < limit {
            match FRAME_PROCESSES.compare_exchange_weak(
                taken,
                taken + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(now) => taken = now,
            }
        }
        None
    }
}

impl Drop for FrameSlot {
    fn drop(&mut self) {
        FRAME_PROCESSES.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Frames in processes of their own, one in the other, at most: a frame
/// deeper than that stays empty.
const MAX_FRAME_DEPTH: u8 = 3;
/// Frames of one page, at all depths, that get a process of their own at
/// most.
const MAX_TREE_FRAMES: usize = 32;

/// A message between two windows of different processes (`postMessage`).
struct WindowMessage {
    text: String,
    target_origin: String,
    origin: String,
}

/// One document of a search that spans several processes: the page
/// (`None`) or one of its frames, what its process last said it found,
/// and whether it answered the search at all.
type FindPart = (Option<u32>, FindStatus, bool);

/// The document the current occurrence moves to when it leaves the
/// document `at` of `parts`: the next one that has occurrences, forward
/// or backward, around and around. `None` if no other has any.
fn find_turn(parts: &[FindPart], at: usize, forward: bool) -> Option<usize> {
    let count = parts.len();
    (1..count)
        .map(|step| {
            if forward {
                (at + step) % count
            } else {
                (at + count - step) % count
            }
        })
        .find(|&index| parts[index].1.count > 0)
}

/// Progress of a search over `parts`, of which `owner` holds the current
/// occurrence: the occurrences of all, and the rank of the current one
/// among them.
fn find_total(parts: &[FindPart], owner: Option<u32>) -> FindStatus {
    let mut total = FindStatus::default();
    for (part, status, _) in parts {
        if *part == owner && status.current > 0 {
            total.current = total.count.saturating_add(status.current);
        }
        total.count = total.count.saturating_add(status.count);
    }
    total
}

/// Occurrences of a search that one process may announce: what a page
/// finds at most (`rutilium_layout::MAX_MATCHES`).
const MAX_FOUND: usize = 10_000;
/// Frames of one page that get a process of their own at most.
const MAX_REMOTE_FRAMES: usize = 16;
/// Messages kept for a frame whose document is not committed yet.
const MAX_WAITING_MESSAGES: usize = 64;
/// Size of the window of a frame's document.
///
/// LIMIT: the size of the frame's box is not known to its process yet.
const FRAME_VIEWPORT: (f32, f32) = (300.0, 150.0);

/// True if a message whose sender says it has the origin `origin` may come
/// from a process locked to `lock`: the origin is one of the process's
/// site. A renderer process cannot speak for another site.
fn origin_of_site(lock: &Mutex<SiteLock>, origin: &str) -> bool {
    Url::parse(origin).is_ok_and(|url| locked(lock).allows(&url))
}

/// True if a message meant for a document of origin `target_origin` may be
/// handed to a process locked to `lock`: any document (`*`), or one of
/// that process's site. The page that receives it checks the exact origin.
fn target_of_site(lock: &Mutex<SiteLock>, target_origin: &str) -> bool {
    target_origin == "*" || origin_of_site(lock, target_origin)
}

/// Verrou de site d'un processus de rendu. Le navigateur le tient d'après ce
/// qu'il a lui-même demandé et reçu du réseau, jamais d'après ce que le
/// processus de rendu affirme : un processus pris ne peut pas s'attribuer le
/// site d'un autre.
#[derive(Debug, Default)]
struct SiteLock {
    /// Adresse du document que le processus affiche ; `None` tant qu'il
    /// n'en a chargé aucun.
    site: Option<Url>,
    /// Navigation que le navigateur vient de lui confier : la seule
    /// requête de document qu'il a le droit d'émettre.
    expected: Option<Url>,
    /// Adresse vers laquelle cette navigation a été redirigée, sur un
    /// autre site : elle doit être reprise par un autre processus.
    redirected: Option<Url>,
    /// True for the process of a frame embedded by a page of another site.
    embedded: bool,
    /// For such a frame: the name of the site of the page at the top
    /// (`sagenite::site_key`), under which its cookies are kept apart.
    top: Option<String>,
}

impl SiteLock {
    /// Which cookies the documents of this process take part in. A page
    /// has the user's. A frame of another site than its page does not:
    /// its cookies are kept apart, under the site of the page at the top,
    /// so that what it keeps while one site embeds it is not there when
    /// another does, and it cannot follow the user from one to the next;
    /// nor does it see the cookies its site has as a page. Without a top
    /// site, it has none at all. This is the one place that decides it.
    fn cookies(&self) -> CookieScope {
        match (&self.top, self.embedded) {
            (_, false) => CookieScope::User,
            (Some(top), true) => CookieScope::Partition(top.clone()),
            (None, true) => CookieScope::Nothing,
        }
    }

    /// Vrai si `url` est du site auquel le processus est voué.
    fn allows(&self, url: &Url) -> bool {
        self.site
            .as_ref()
            .is_some_and(|site| sagenite::same_site(site, url))
    }

    /// True if the process may make a request in the name of `document`: a
    /// document of its site, or `about:blank`, which stands for a document
    /// of opaque origin (a sandboxed frame). The latter is of another site
    /// than any server, and gives the request nothing.
    fn may_ask_for(&self, document: &Url) -> bool {
        document.as_str() == "about:blank" || self.allows(document)
    }
}

fn locked(lock: &Mutex<SiteLock>) -> std::sync::MutexGuard<'_, SiteLock> {
    // Un verrou empoisonné garde un état lisible : le site reste celui que
    // le navigateur y a inscrit.
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl std::fmt::Debug for RemotePage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemotePage")
            .field("url", &self.url.as_str())
            .field("crashed", &self.crashed)
            .finish_non_exhaustive()
    }
}

impl Drop for RemotePage {
    fn drop(&mut self) {
        // L'onglet disparaît : son processus aussi. S'il est déjà mort, il
        // n'y a rien à tuer.
        self.process.kill();
        self.process.wait();
    }
}

/// Vrai tant que les processus de rendu sont lancés dans le bac à sable.
static SANDBOX: AtomicBool = AtomicBool::new(true);

/// Renonce au bac à sable pour les processus de rendu lancés ensuite
/// (`--no-sandbox`) : pour le diagnostic seulement.
pub(crate) fn disable_sandbox() {
    SANDBOX.store(false, Ordering::Relaxed);
}

impl RemoteFrame {
    /// Hands the frame's process a message of the page that embeds it, if
    /// it is meant for a document of the site the process is locked to.
    fn deliver(&mut self, message: WindowMessage) {
        if !target_of_site(&self.page.lock, &message.target_origin) {
            return;
        }
        self.page.send(&ToRenderer::Message {
            window: 0,
            text: message.text,
            target_origin: message.target_origin,
            origin: message.origin,
        });
    }
}

/// Lance le processus de rendu : dans le bac à sable, sauf s'il a été
/// désactivé ou si le système le refuse — ce qui est alors signalé.
fn launch() -> std::io::Result<rutilium_sandbox::Spawned> {
    let executable = std::env::current_exe()?;
    let language = crate::lang::argument();
    let arguments = ["--type=renderer", language.as_str()];
    if SANDBOX.load(Ordering::Relaxed) {
        match rutilium_sandbox::spawn(&executable, &arguments, rutilium_sandbox::Policy::Locked) {
            Ok(spawned) => return Ok(spawned),
            Err(error) => {
                eprintln!("sandbox unavailable, renderer process launched without it: {error}");
            }
        }
    }
    rutilium_sandbox::spawn_unsandboxed(&executable, &arguments)
}

impl RemotePage {
    /// Lance un processus de rendu et lui fait charger `url`. `wake` est
    /// appelé, depuis un autre fil, chaque fois qu'il a quelque chose à dire.
    pub(crate) fn spawn(
        url: Url,
        post: Option<FormPost>,
        viewport: (f32, f32),
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let wake: Wake = Arc::new(Mutex::new(Box::new(wake)));
        Self::spawn_with(url, post, viewport, wake, None)
    }

    /// Launches the process of a page, or of the document of a frame
    /// (`embedding` says what is around it), and has it load `url`.
    fn spawn_with(
        url: Url,
        post: Option<FormPost>,
        viewport: (f32, f32),
        wake: Wake,
        embedding: Option<Embedding>,
    ) -> std::io::Result<Self> {
        let embedded = embedding.is_some();
        let slot = if embedded {
            let Some(slot) = FrameSlot::take(MAX_FRAME_PROCESSES) else {
                return Err(std::io::Error::other(
                    "too many frame processes are running",
                ));
            };
            Some(slot)
        } else {
            None
        };
        let (top, depth, tree, sandbox) = match embedding {
            Some(Embedding {
                top,
                depth,
                tree,
                sandbox,
            }) => (top, depth, tree, sandbox),
            None => (None, 0, Arc::new(()), Sandbox::default()),
        };
        let child = launch()?;
        let waker = Arc::clone(&wake);
        let mut page = Self {
            process: child.process,
            sender: Sender::new(child.stdin),
            receiver: Receiver::new(child.stdout, move || {
                (waker.lock().unwrap_or_else(PoisonError::into_inner))();
            }),
            sockets: loader::PageSockets::default(),
            store: ResourceStore::new(),
            list: DisplayList::default(),
            own: DisplayList::default(),
            stale: false,
            focus: None,
            scroll: ScrollTree::new(),
            content: (0.0, 0.0),
            background: Color::WHITE,
            url: url.clone(),
            title: String::new(),
            viewport,
            dirty: true,
            navigations: Vec::new(),
            commits: Vec::new(),
            hover: Cell::new(None),
            over_link: false,
            found: FindStatus::default(),
            find_answered: false,
            find_query: String::new(),
            find_owner: None,
            find_total: FindStatus::default(),
            copy_expected: false,
            copied: None,
            context_expected: false,
            selecting: None,
            pointed: None,
            select_shift: (0.0, 0.0),
            context_frame: None,
            context: None,
            wheel_listeners: 0,
            crashed: false,
            shown: false,
            loaded: false,
            complete: false,
            lock: Arc::default(),
            wake,
            embedded,
            depth,
            tree,
            _slot: slot,
            fetching: Arc::default(),
            fetched: 0,
            frames: HashMap::new(),
            outbox: Vec::new(),
            sandbox,
        };
        if embedded {
            {
                let mut lock = locked(&page.lock);
                lock.embedded = true;
                lock.top = top;
            }
            page.send(&ToRenderer::Embed {
                sandbox: sandbox.bits(),
            });
        }
        page.load(url, post);
        Ok(page)
    }

    fn send(&mut self, message: &ToRenderer) {
        if self.sender.send(message).is_err() {
            self.crashed = true;
        }
    }

    /// Asks the process to search `query` in its documents; empty: to
    /// drop the search. With `idle`, none of its occurrences is the
    /// current one.
    fn search(&mut self, query: &str, idle: bool) {
        self.found = FindStatus::default();
        self.find_answered = false;
        self.send(&ToRenderer::Find {
            query: query.to_owned(),
            idle,
        });
    }

    /// The documents a search spans, in the order its steps follow: the
    /// page's, then those of its frames that other processes show, by
    /// their numbers. Each with what its process last said it found.
    fn find_parts(&self) -> Vec<FindPart> {
        let mut parts = vec![(None, self.found, self.find_answered)];
        let mut frames: Vec<(&u32, &RemoteFrame)> = self.frames.iter().collect();
        frames.sort_by_key(|(number, _)| **number);
        parts.extend(
            frames
                .into_iter()
                .filter(|(_, frame)| !frame.page.crashed)
                .map(|(number, frame)| (Some(*number), frame.page.found, frame.page.find_answered)),
        );
        parts
    }

    /// The process that shows the document `part` of a page: the page's
    /// own (`None`), or that of one of its frames.
    fn find_part(&mut self, part: Option<u32>) -> Option<&mut Self> {
        match part {
            None => Some(self),
            Some(number) => self.frames.get_mut(&number).map(|frame| &mut *frame.page),
        }
    }

    /// Tells the process of `part` which of its occurrences is the
    /// current one: 0 none, 1 its first, 2 its last. What it will answer
    /// is written down at once, for a step that comes before the answer.
    fn find_hold(&mut self, part: Option<u32>, hold: u8) {
        let Some(page) = self.find_part(part) else {
            return;
        };
        page.found.current = match hold {
            1 => page.found.count.min(1),
            2 => page.found.count,
            _ => 0,
        };
        page.send(&ToRenderer::FindHold { hold });
        if let Some(frame) = part.filter(|_| hold != 0) {
            self.reveal_frame(frame);
        }
    }

    /// Scrolls the page's window so that the place of the frame `frame`
    /// shows: the frame holds the current occurrence of a search, which
    /// its own process scrolls to within the frame.
    ///
    /// LIMIT: only the window scrolls, not a scroll zone of the page that
    /// holds the frame, and only where that moves the frame's place; a frame taller than the window is shown from its
    /// top, wherever the occurrence is in it.
    fn reveal_frame(&mut self, frame: u32) {
        let Some(place) =
            rutilium_paint::frame_box(&self.own, frame, &|zone| self.scroll.offset(zone))
        else {
            return;
        };
        let (width, height) = self.viewport;
        let (x, y) = self.scroll.offset(ROOT_SCROLLER);
        // A place that does not follow the window when it scrolls (a
        // fixed frame) is not brought closer by scrolling: the window
        // stays where it is. Asked of the picture itself: where the place
        // would be with the window one pixel further.
        let Some(nudged) = rutilium_paint::frame_box(&self.own, frame, &|zone| {
            let (left, top) = self.scroll.offset(zone);
            if zone == ROOT_SCROLLER {
                (left + 1.0, top + 1.0)
            } else {
                (left, top)
            }
        }) else {
            return;
        };
        let follows = |before: f32, after: f32| (before - after - 1.0).abs() < 0.01;
        let fits_x = !follows(place.x, nudged.x) || (place.x >= 0.0 && place.x + place.w <= width);
        let fits_y = !follows(place.y, nudged.y) || (place.y >= 0.0 && place.y + place.h <= height);
        if fits_x && fits_y {
            return;
        }
        let margin = 64.0f32.min(height / 4.0);
        let target_x = if fits_x {
            x
        } else {
            (x + place.x - margin).max(0.0)
        };
        let target_y = if fits_y {
            y
        } else if place.h + 2.0 * margin > height {
            (y + place.y - margin).max(0.0)
        } else {
            (y + place.y + place.h / 2.0 - height / 2.0).max(0.0)
        };
        self.scroll
            .scroll_within_limit(ROOT_SCROLLER, target_x, target_y);
        self.sync_scroll();
        self.dirty = true;
    }

    /// Starts the search of `query` in the page and in its frames of
    /// other processes; the current occurrence starts in the page.
    fn find(&mut self, query: &str) {
        query.clone_into(&mut self.find_query);
        self.find_owner = None;
        self.find_total = FindStatus::default();
        self.search(query, false);
        for frame in self.frames.values_mut() {
            frame.page.search(query, true);
        }
    }

    /// Steps to the next or the previous occurrence: within the document
    /// that holds the current one, then on to the next document that has
    /// occurrences, around and around.
    fn find_step(&mut self, forward: bool) {
        let parts = self.find_parts();
        let at = parts
            .iter()
            .position(|(part, ..)| *part == self.find_owner)
            .unwrap_or(0);
        let (owner, status, _) = parts[at];
        let at_end = if forward {
            status.current >= status.count
        } else {
            status.current <= 1
        };
        if let Some(next) = find_turn(&parts, at, forward).filter(|_| at_end) {
            let next = parts[next].0;
            self.find_hold(owner, 0);
            self.find_hold(next, if forward { 1 } else { 2 });
            self.find_owner = next;
        } else if let Some(page) = self.find_part(owner) {
            if status.count > 0 {
                page.found.current = if forward {
                    status.current % status.count + 1
                } else if status.current <= 1 {
                    status.count
                } else {
                    status.current - 1
                };
            }
            page.send(&ToRenderer::FindStep { forward });
            if let Some(frame) = owner {
                self.reveal_frame(frame);
            }
        }
    }

    /// Progress of the search over the page and its frames of other
    /// processes: the occurrences of all, and the rank of the current one
    /// among them.
    fn find_status(&self) -> FindStatus {
        find_total(&self.find_parts(), self.find_owner)
    }

    /// Keeps one current occurrence over the documents of the search,
    /// after what their processes said: a document that has none hands it
    /// to the next that has some, and a process that marks one without
    /// holding it is told so. Returns `true` if the progress changed.
    fn settle_find(&mut self) -> bool {
        if self.find_query.is_empty() {
            return false;
        }
        let parts = self.find_parts();
        // The frame that held the current occurrence is gone: the page
        // takes it back.
        let mut returned = false;
        let at = parts
            .iter()
            .position(|(part, ..)| *part == self.find_owner)
            .unwrap_or_else(|| {
                self.find_owner = None;
                returned = true;
                0
            });
        let (owner, status, answered) = parts[at];
        if status.count > 0 {
            if returned && status.current == 0 {
                self.find_hold(owner, 1);
            }
        } else if answered && let Some(next) = find_turn(&parts, at, true) {
            let next = parts[next].0;
            self.find_hold(owner, 0);
            self.find_hold(next, 1);
            self.find_owner = next;
        }
        for (part, status, _) in parts {
            if part != self.find_owner && status.current > 0 {
                self.find_hold(part, 0);
            }
        }
        let total = self.find_status();
        let changed = total != self.find_total;
        self.find_total = total;
        changed
    }

    /// Fait charger `url` par le processus de rendu ; la fin du chargement
    /// arrive par [`RemotePage::take_commits`].
    pub(crate) fn load(&mut self, url: Url, post: Option<FormPost>) {
        {
            let mut lock = locked(&self.lock);
            if url.scheme() == "data" {
                // Un document `data:` ne passe pas par le réseau : le
                // processus le décode lui-même, et le navigateur l'y voue
                // d'emblée.
                lock.site = Some(url.clone());
                lock.expected = None;
            } else {
                lock.expected = Some(url.clone());
            }
        }
        // La page quittée perd ses connexions.
        self.sockets.clear();
        // And the processes of its frames.
        self.frames.clear();
        self.focus = None;
        let message = ToRenderer::Load {
            url: url.to_string(),
            post,
            width: self.viewport.0,
            height: self.viewport.1,
        };
        self.send(&message);
    }

    /// Vrai si le processus de rendu tourne dans le bac à sable.
    pub(crate) fn is_sandboxed(&self) -> bool {
        self.process.is_sandboxed()
    }

    /// Vrai si ce processus peut charger `url` : il n'a encore rien
    /// chargé, ou `url` est du site auquel il est voué. Sinon la navigation
    /// revient à un autre processus.
    pub(crate) fn can_host(&self, url: &Url) -> bool {
        let lock = locked(&self.lock);
        lock.site.is_none() || lock.allows(url)
    }

    /// Vrai si le processus de rendu a disparu.
    pub(crate) fn is_crashed(&self) -> bool {
        self.crashed
    }

    /// Whether a picture of the last committed document has arrived. The
    /// commit and its picture can be read in one go, so that the order in
    /// which a caller looks at them says nothing.
    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    /// Whether the page, or a frame of it in another process, waits for
    /// an answer of the network.
    pub(crate) fn is_fetching(&self) -> bool {
        self.fetching.load(Ordering::Acquire) != 0
            || self.frames.values().any(|frame| frame.page.is_fetching())
    }

    /// Network requests the page and its frames in other processes have
    /// made: a count that moves shows a page that still loads.
    pub(crate) fn fetched(&self) -> usize {
        self.frames.values().fold(self.fetched, |sum, frame| {
            sum.saturating_add(frame.page.fetched())
        })
    }

    /// Exit code of a process whose channel has just closed. The channel
    /// closes a little before the process ends, hence a short wait; it is
    /// bounded, since a hostile process may close it and live on.
    fn last_words(&mut self) -> Option<u32> {
        for _ in 0..10 {
            if let Some(code) = self.process.exit_code() {
                return Some(code);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    /// Whether the last committed document is loaded, its scripts run.
    pub(crate) fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Whether a picture of the last committed document has arrived since
    /// it is loaded: those that came before may lack what its scripts add.
    pub(crate) fn is_complete(&self) -> bool {
        self.complete
    }

    /// Documents that took the place of the last one since the last call.
    /// They may still be loading ([`RemotePage::is_loaded`]).
    pub(crate) fn take_commits(&mut self) -> Vec<Commit> {
        std::mem::take(&mut self.commits)
    }

    /// Exécute, sur un fil dédié, une requête réseau du processus de rendu,
    /// et lui renvoie la réponse.
    fn serve(&self, id: u64, request: NetworkRequest) {
        let sender = self.sender.clone();
        let lock = Arc::clone(&self.lock);
        let fetching = Arc::clone(&self.fetching);
        fetching.fetch_add(1, Ordering::AcqRel);
        let spawned = std::thread::Builder::new()
            .name("rutilium-reseau".to_owned())
            .spawn(move || {
                let reply = answer(request, &lock);
                // Le processus de rendu a pu disparaître entre-temps.
                let _ = sender.send(&ToRenderer::Network { id, reply });
                fetching.fetch_sub(1, Ordering::AcqRel);
            });
        if spawned.is_err() {
            self.fetching.fetch_sub(1, Ordering::AcqRel);
            let refused = LoadError::other(
                tr(
                    "This page could not be loaded",
                    "La page n'a pas pu être chargée",
                ),
                "no thread available for the request".to_owned(),
                "ERR_FAILED",
            );
            let _ = self.sender.send(&ToRenderer::Network {
                id,
                reply: NetworkReply::Resource(Err(refused)),
            });
        }
    }

    /// Exécute un ordre du processus de rendu pour une connexion WebSocket.
    fn socket_order(&mut self, order: SocketOrder) {
        use rutilium_content::{SocketCommand, SocketEvent};
        let command = match order {
            SocketOrder::Open {
                id,
                url,
                document,
                protocols,
            } => {
                // Un processus ne parle qu'au nom du site qu'il affiche.
                let parsed = (Url::parse(&url), Url::parse(&document));
                match parsed {
                    (Ok(url), Ok(document)) if locked(&self.lock).may_ask_for(&document) => {
                        SocketCommand::Open {
                            id,
                            url,
                            document,
                            protocols,
                        }
                    }
                    _ => {
                        let refused = SocketEvent::Close {
                            code: 1006,
                            reason: String::new(),
                            clean: false,
                        };
                        let _ = self.sender.send(&ToRenderer::Socket {
                            id,
                            news: refused.into(),
                        });
                        return;
                    }
                }
            }
            SocketOrder::Text { id, text } => SocketCommand::Text { id, text },
            SocketOrder::Binary { id, bytes } => SocketCommand::Binary { id, bytes: bytes.0 },
            SocketOrder::Close { id, code, reason } => SocketCommand::Close { id, code, reason },
            SocketOrder::Drop { id } => {
                self.sockets.forget(id);
                return;
            }
        };
        let sender = self.sender.clone();
        let cookies = locked(&self.lock).cookies();
        crate::network::with_cookie_scope(cookies, || {
            self.sockets.apply(command, move |id| {
                Box::new(move |event| {
                    // Le processus de rendu a pu disparaître entre-temps.
                    let _ = sender.send(&ToRenderer::Socket {
                        id,
                        news: event.into(),
                    });
                })
            });
        });
    }

    /// Traite les messages du processus de rendu. Renvoie `true` si
    /// l'onglet doit être redessiné.
    pub(crate) fn pump(&mut self) -> bool {
        let mut redraw = false;
        loop {
            let message = match self.receiver.try_recv() {
                Ok(Some(message)) => message,
                Ok(None) => break,
                Err(error) => {
                    if !self.crashed {
                        // Canal fermé ou message illisible : le processus
                        // est perdu, ou ne mérite plus d'être écouté.
                        if !matches!(error, ChannelError::Closed) {
                            eprintln!("renderer process discarded: {error}");
                            self.process.kill();
                        } else if let Some(code) = self.last_words() {
                            // A process the system refuses to start says
                            // nothing itself: its code is the only lead.
                            eprintln!("renderer process stopped, exit code {code} ({code:#010x})");
                        }
                        self.crashed = true;
                        redraw = true;
                    }
                    break;
                }
            };
            match message {
                FromRenderer::Network { id, request } => {
                    self.fetched = self.fetched.saturating_add(1);
                    self.serve(id, request);
                }
                FromRenderer::Socket(order) => self.socket_order(order),
                FromRenderer::Committed { url, error } => {
                    // Redirection vers un autre site : la navigation est
                    // reprise par un autre processus, et cet échec-ci n'est
                    // pas montré.
                    let redirected = locked(&self.lock).redirected.take();
                    if let Some(url) = redirected {
                        self.navigations.push(Navigation::Load {
                            url,
                            replace: true,
                            post: None,
                        });
                        continue;
                    }
                    if let Ok(url) = Url::parse(&url) {
                        // L'adresse affichée est celle que le navigateur
                        // connaît, pas celle que le processus annonce.
                        let url = self.trusted_url(url);
                        self.url = url.clone();
                        self.scroll = ScrollTree::new();
                        self.commits.push(Commit { url, error });
                        self.shown = false;
                        self.loaded = false;
                        self.complete = false;
                        redraw = true;
                    }
                }
                FromRenderer::Loaded => {
                    self.loaded = true;
                    // What is under the pointer can be asked again.
                    self.hover.set(None);
                    redraw = true;
                }
                FromRenderer::Frame(frame) => {
                    let frame = *frame;
                    match self.store.decode(frame.list) {
                        Ok(list) => {
                            if rutilium_paint::frame_places(&list).is_empty() {
                                self.list = list;
                                self.own = DisplayList::default();
                            } else {
                                // Put together below, once the frames
                                // have spoken.
                                self.own = list;
                                self.compose();
                            }
                            self.content = (frame.content[0], frame.content[1]);
                            self.scroll
                                .update(&self.list.scrollers, self.viewport, self.content);
                            for (id, x, y) in frame.scroll {
                                self.scroll.scroll_within_limit(id, x, y);
                            }
                            // Ces défilements viennent du processus de rendu :
                            // inutile de les lui renvoyer.
                            self.scroll.take_changed();
                            let [r, g, b, a] = frame.background;
                            self.background = Color { r, g, b, a };
                            if let Ok(url) = Url::parse(&frame.url) {
                                self.url = self.trusted_url(url);
                            }
                            self.title = frame.title;
                            self.wheel_listeners = frame.wheel;
                            self.dirty = true;
                            self.shown = true;
                            self.complete = self.loaded;
                            redraw = true;
                        }
                        Err(error) => {
                            eprintln!("renderer process discarded: unreadable image ({error})");
                            self.process.kill();
                            self.crashed = true;
                            return true;
                        }
                    }
                }
                FromRenderer::Navigate(navigation) => {
                    if self.may_navigate(&navigation) {
                        self.navigations.push(navigation);
                    }
                }
                FromRenderer::Clicked { url } => {
                    if let Ok(url) = Url::parse(&url) {
                        let navigation = Navigation::Load {
                            url,
                            replace: false,
                            post: None,
                        };
                        if self.may_navigate(&navigation) {
                            self.navigations.push(navigation);
                        }
                    }
                }
                FromRenderer::Found { count, current } => {
                    // What a process says of its search is bounded here:
                    // the counts of several processes are added up.
                    let count = usize::try_from(count).unwrap_or(usize::MAX).min(MAX_FOUND);
                    self.found = FindStatus {
                        count,
                        current: usize::try_from(current).unwrap_or(usize::MAX).min(count),
                    };
                    self.find_answered = true;
                    redraw = true;
                }
                FromRenderer::Copied { text } => {
                    // Un processus de rendu n'écrit pas dans le presse-papiers
                    // de lui-même : il faut que l'utilisateur vienne de copier.
                    if std::mem::take(&mut self.copy_expected) {
                        self.copied = Some(text);
                    }
                }
                FromRenderer::Context {
                    link,
                    selection,
                    editable,
                    prevented,
                } => {
                    if std::mem::take(&mut self.context_expected) {
                        // Le lien annoncé suit les mêmes règles qu'une
                        // navigation demandée par la page.
                        let link = link.and_then(|url| Url::parse(&url).ok()).filter(|url| {
                            self.may_navigate(&Navigation::Load {
                                url: url.clone(),
                                replace: false,
                                post: None,
                            })
                        });
                        self.context = Some(ContextInfo {
                            link,
                            selection,
                            editable,
                            prevented,
                        });
                        redraw = true;
                    }
                }
                FromRenderer::Hover { link } => {
                    if link != self.over_link {
                        self.over_link = link;
                        redraw = true;
                    }
                }
                FromRenderer::RemoteFrames { frames } => self.set_remote_frames(frames),
                // The keyboard goes back to the page.
                FromRenderer::Focused => self.focus = None,
                FromRenderer::Message {
                    window,
                    text,
                    target_origin,
                    origin,
                } => {
                    let message = WindowMessage {
                        text,
                        target_origin,
                        origin,
                    };
                    self.message_from_page(window, message);
                }
            }
        }
        self.pump_frames();
        redraw |= self.settle_find();
        if self.stale {
            self.compose();
            self.dirty = true;
            redraw = true;
        }
        redraw
    }

    /// Puts the pictures of the frames that other processes draw in the
    /// places this page's picture leaves for them, and tells each of
    /// those processes the size of its place.
    fn compose(&mut self) {
        self.stale = false;
        if self.own.items.is_empty() {
            return;
        }
        for (frame, width, height) in rutilium_paint::frame_places(&self.own) {
            if let Some(frame) = self.frames.get_mut(&frame) {
                frame.page.resize((width, height));
            }
        }
        let frames = &self.frames;
        self.list = rutilium_paint::fill_frames(&self.own, &|frame| {
            let page = &frames.get(&frame)?.page;
            // Until the frame's document has a picture, its place is empty.
            (page.shown && !page.crashed).then(|| rutilium_paint::FramePicture {
                background: page.background,
                list: &page.list,
                scroll: std::iter::once(ROOT_SCROLLER)
                    .chain(page.list.scrollers.iter().map(|zone| zone.id))
                    .map(|zone| (zone, page.scroll.offset(zone)))
                    .filter(|(_, offset)| *offset != (0.0, 0.0))
                    .collect(),
            })
        });
        self.scroll
            .update(&self.list.scrollers, self.viewport, self.content);
    }

    /// The frame of another process under the point (`x`, `y`) of this
    /// page's window, if it has a picture, with the point in the frame's
    /// own window. The browser decides it from the page's picture: the
    /// page's process is not asked.
    fn frame_under(&self, x: f32, y: f32) -> Option<(u32, f32, f32)> {
        if self.own.items.is_empty() || self.frames.is_empty() {
            return None;
        }
        let (frame, x, y) =
            rutilium_paint::frame_at(&self.own, x, y, &|zone| self.scroll.offset(zone))?;
        let page = &self.frames.get(&frame)?.page;
        (page.shown && !page.crashed).then_some((frame, x, y))
    }

    /// A text selection gesture at a point of this page's window. A
    /// selection that starts in a frame of another process is that
    /// frame's, and stays so while it is extended, even past the frame's
    /// edge; the document it leaves loses its own.
    fn select(&mut self, gesture: SelectGesture, x: f32, y: f32) {
        let message = |x: f32, y: f32| ToRenderer::Select {
            gesture: gesture.code(),
            x,
            y,
        };
        if gesture != SelectGesture::Extend {
            let under = self.frame_under(x, y);
            let target = under.map(|(frame, ..)| frame);
            if self.selecting != target {
                self.drop_selection();
            }
            self.selecting = target;
            // The keyboard follows the selection as it follows a click,
            // so that Ctrl C copies what was just selected: the frame's
            // place is the user's own pointer on what the frame shows.
            self.focus = target;
            self.select_shift = under.map_or((0.0, 0.0), |(_, inner_x, inner_y)| {
                (x - inner_x, y - inner_y)
            });
        }
        let (shift_x, shift_y) = self.select_shift;
        match self.selecting.and_then(|frame| self.frames.get_mut(&frame)) {
            // The frame's own page decides in turn: the gesture may be
            // for a frame that it holds.
            Some(frame) => frame.page.select(gesture, x - shift_x, y - shift_y),
            None => {
                // The frame is gone: the gesture is the page's again.
                self.selecting = None;
                self.select_shift = (0.0, 0.0);
                self.send(&message(x, y));
            }
        }
    }

    /// Clears the text selection of this page, in whichever of its
    /// documents it is: its own, or that of a frame of another process,
    /// however deep.
    fn drop_selection(&mut self) {
        match self.selecting.take() {
            Some(old) => {
                if let Some(frame) = self.frames.get_mut(&old) {
                    frame.page.drop_selection();
                }
            }
            // An empty selection, started nowhere, clears the old one.
            None => self.send(&ToRenderer::Select {
                gesture: SelectGesture::Start.code(),
                x: -1.0,
                y: -1.0,
            }),
        }
        self.select_shift = (0.0, 0.0);
    }

    /// No answer about a context menu is awaited any more, from this
    /// page's process or from those of its frames.
    fn forget_context(&mut self) {
        self.context = None;
        self.context_expected = false;
        self.context_frame = None;
        for frame in self.frames.values_mut() {
            frame.page.forget_context();
        }
    }

    /// The frames to go through, from this page down, to reach the
    /// document that `next` names at each level: the one the keyboard is
    /// in, or the one the last context menu was asked of.
    fn path_by(&self, next: fn(&Self) -> Option<u32>) -> Vec<u32> {
        let mut path = Vec::new();
        let mut page = self;
        while let Some(frame) = next(page)
            && let Some(held) = page.frames.get(&frame)
        {
            path.push(frame);
            page = &held.page;
        }
        path
    }

    /// The page at the end of `path`, a list of frames from this page
    /// down.
    fn page_by(&mut self, path: &[u32]) -> Option<&mut Self> {
        let mut page = self;
        for frame in path {
            page = &mut *page.frames.get_mut(frame)?.page;
        }
        Some(page)
    }

    /// A click at a point of this page's window: it goes to the frame of
    /// another process under the point, however deep, which then has the
    /// keyboard; to this page's process otherwise.
    fn click(&mut self, x: f32, y: f32) {
        match self.frame_under(x, y) {
            Some((frame, x, y)) => {
                self.focus = Some(frame);
                if let Some(frame) = self.frames.get_mut(&frame) {
                    frame.page.click(x, y);
                }
            }
            None => {
                self.focus = None;
                self.send(&ToRenderer::Click { x, y });
            }
        }
    }

    /// A mouse event at a point of this page's window, for the document
    /// under it: that of a frame of another process, however deep, at the
    /// point of its own window, or this page's.
    fn mouse(&mut self, kind: MouseKind, input: &MouseInput) {
        let under = match kind {
            MouseKind::Leave => None,
            _ => self.frame_under(input.x, input.y),
        };
        if matches!(kind, MouseKind::Move | MouseKind::Leave) {
            // LIMIT: what is around the frame stays under the pointer.
            let now = under.map(|(frame, ..)| frame);
            let left = std::mem::replace(&mut self.pointed, now).filter(|old| Some(*old) != now);
            if let Some(frame) = left.and_then(|frame| self.frames.get_mut(&frame)) {
                frame.page.mouse(MouseKind::Leave, input);
            }
        }
        if let Some((frame, x, y)) = under {
            if let Some(frame) = self.frames.get_mut(&frame) {
                frame.page.mouse(kind, &MouseInput { x, y, ..*input });
            }
            return;
        }
        // While the page loads, its process reads nothing: the positions
        // the pointer goes through would wait there by the thousand.
        if matches!(kind, MouseKind::Move | MouseKind::Leave) && !self.loaded {
            return;
        }
        self.send(&ToRenderer::Mouse {
            kind: kind.code(),
            x: input.x,
            y: input.y,
            button: input.button,
            detail: input.detail,
            modifiers: pack_modifiers(input),
        });
    }

    /// What the user copied in this page or in one of its frames since
    /// the last call. A process is believed only when the user has just
    /// copied in its document.
    fn take_copied(&mut self) -> Option<String> {
        self.copied.take().or_else(|| {
            self.frames
                .values_mut()
                .find_map(|frame| frame.page.take_copied())
        })
    }

    /// Asks what a context menu opened at a point of this page's window
    /// must offer: the frame of another process under the point answers
    /// for its own document, the page otherwise. An answer still awaited
    /// from another document is no longer.
    fn ask_context(&mut self, x: f32, y: f32) {
        self.forget_context();
        let under = self.frame_under(x, y);
        self.context_frame = under.map(|(frame, ..)| frame);
        if let Some((frame, x, y)) = under {
            // The frame's own page decides in turn.
            if let Some(frame) = self.frames.get_mut(&frame) {
                frame.page.ask_context(x, y);
            }
            return;
        }
        self.context_expected = true;
        self.send(&ToRenderer::Context { x, y });
    }

    /// The process the last context menu was asked of: its entries act
    /// on that document.
    fn context_page(&mut self) -> Option<&mut Self> {
        let path = self.path_by(|page| page.context_frame);
        self.page_by(&path)
    }

    /// The process that has the keyboard: a frame of another process
    /// that took it by a click, the page otherwise.
    fn keyboard_page(&mut self) -> Option<&mut Self> {
        let path = self.path_by(|page| page.focus);
        self.page_by(&path)
    }

    /// The wheel at a point of this page's window; `true` if what is
    /// shown changed. A frame of another process under the pointer
    /// scrolls first; the page scrolls when the frame cannot.
    fn wheel(&mut self, input: &MouseInput, dx: f32, dy: f32) -> bool {
        let (x, y) = (input.x, input.y);
        if let Some((frame, x, y)) = self.frame_under(x, y)
            && let Some(frame) = self.frames.get_mut(&frame)
        {
            let inner = MouseInput { x, y, ..*input };
            if frame.page.wheel(&inner, dx, dy) {
                self.compose();
                return true;
            }
            if frame.page.wheel_listeners >= 2 {
                // The frame's scripts decide.
                return false;
            }
        }
        let blocking = self.wheel_listeners >= 2;
        if self.wheel_listeners > 0 && self.loaded {
            self.send(&ToRenderer::Wheel {
                x,
                y,
                dx,
                dy,
                modifiers: pack_modifiers(input),
                scroll: blocking,
            });
        }
        if blocking {
            // La page décide : son défilement revient avec sa
            // prochaine image.
            return false;
        }
        let scrolled = self.scroll.wheel(x, y, dx, dy).is_some();
        self.sync_scroll();
        scrolled
    }

    /// Whether the point of this page's window is on a link, as last
    /// answered by the process that draws what is under it.
    fn over_link(&self, x: f32, y: f32) -> bool {
        if let Some((frame, x, y)) = self.frame_under(x, y)
            && let Some(frame) = self.frames.get(&frame)
        {
            return frame.page.over_link(x, y);
        }
        if self.hover.get() != Some((x, y)) && !self.crashed && self.loaded {
            self.hover.set(Some((x, y)));
            let _ = self.sender.send(&ToRenderer::Hover { x, y });
        }
        self.over_link
    }

    /// Tells the process the size of its window, when it changes.
    fn resize(&mut self, size: (f32, f32)) {
        const MAX_SIDE: f32 = 16_384.0;
        let usable = |side: f32| side.is_finite() && side >= 1.0;
        if !usable(size.0) || !usable(size.1) {
            return;
        }
        let size = (size.0.min(MAX_SIDE), size.1.min(MAX_SIDE));
        if size == self.viewport {
            return;
        }
        self.viewport = size;
        self.scroll
            .update(&self.list.scrollers, self.viewport, self.content);
        self.send(&ToRenderer::Resize {
            width: size.0,
            height: size.1,
        });
    }

    /// What a frame of this page, under the restrictions `sandbox`, is told
    /// of the pages around it. Its
    /// cookies are kept under the site of the page at the top, whatever
    /// frames are in between: a frame in between does not name it.
    fn embedding(&self, sandbox: Sandbox) -> Embedding {
        let lock = locked(&self.lock);
        Embedding {
            top: if self.embedded {
                lock.top.clone()
            } else {
                lock.site.as_ref().map(sagenite::site_key)
            },
            depth: self.depth.saturating_add(1),
            tree: Arc::clone(&self.tree),
            sandbox,
        }
    }

    /// The page says which of its frames belong to another process: each
    /// gets a process of its own, locked to its site by what the network
    /// answers; those the page no longer has lose theirs.
    ///
    /// The document of a frame has frames of its own: they get processes
    /// too, down to [`MAX_FRAME_DEPTH`], and [`MAX_TREE_FRAMES`] for the
    /// whole page. Past either bound a frame stays empty.
    ///
    /// A frame has at least the restrictions of the document that holds
    /// it, whatever its process says. Those of a frame that is already
    /// there count for its next document, as the standard has it.
    fn set_remote_frames(&mut self, frames: Vec<(u32, String, u8)>) {
        if self.depth >= MAX_FRAME_DEPTH {
            return;
        }
        let wanted: HashMap<u32, (Url, Sandbox)> = frames
            .into_iter()
            .filter_map(|(frame, url, sandbox)| {
                let sandbox = Sandbox::from_bits(sandbox).and(self.sandbox);
                Some((frame, (Url::parse(&url).ok()?, sandbox)))
            })
            .filter(|(frame, (url, _))| {
                // A process asks for a process only for another site than
                // its own: its own documents are its to load.
                *frame != 0
                    && matches!(url.scheme(), "http" | "https")
                    && !locked(&self.lock).allows(url)
            })
            .take(MAX_REMOTE_FRAMES)
            .collect();
        self.frames
            .retain(|frame, held| wanted.get(frame).is_some_and(|(url, _)| *url == held.url));
        for (frame, (url, sandbox)) in wanted {
            if let Some(held) = self.frames.get_mut(&frame) {
                held.sandbox = sandbox;
                continue;
            }
            // The page and the frames that have a process each hold the
            // count once.
            if Arc::strong_count(&self.tree) > MAX_TREE_FRAMES {
                break;
            }
            match Self::spawn_with(
                url.clone(),
                None,
                FRAME_VIEWPORT,
                Arc::clone(&self.wake),
                Some(self.embedding(sandbox)),
            ) {
                Ok(page) => {
                    self.frames.insert(
                        frame,
                        RemoteFrame {
                            url,
                            sandbox,
                            page: Box::new(page),
                            waiting: Vec::new(),
                        },
                    );
                }
                Err(error) => eprintln!("renderer process unavailable for a frame: {error}"),
            }
        }
        self.stale = true;
    }

    /// A message of this process's page for the window `window` of another
    /// process. It is carried only if the origin the page gives for itself
    /// is of the site this process is locked to, or opaque (`null`), as is
    /// that of a sandboxed document: it speaks for no site.
    fn message_from_page(&mut self, window: u32, message: WindowMessage) {
        if message.origin != "null" && !origin_of_site(&self.lock, &message.origin) {
            return;
        }
        if self.embedded {
            // For the document of a frame, the window 0 is the one that
            // embeds it; that window's process takes the message from
            // here. The other windows are its own frames.
            if window == 0 {
                if self.outbox.len() < MAX_WAITING_MESSAGES {
                    self.outbox.push(message);
                }
                return;
            }
        }
        // A frame that is no longer remote, or never was, gets nothing.
        let Some(frame) = self.frames.get_mut(&window) else {
            return;
        };
        if locked(&frame.page.lock).site.is_none() {
            if frame.waiting.len() < MAX_WAITING_MESSAGES {
                frame.waiting.push(message);
            }
            return;
        }
        frame.deliver(message);
    }

    /// Lets the processes of the frames speak: their messages for the page
    /// are carried to it, and a frame that navigates stays a frame.
    fn pump_frames(&mut self) {
        let mut for_page = Vec::new();
        let mut stale = false;
        let Embedding {
            top, depth, tree, ..
        } = self.embedding(self.sandbox);
        for (number, frame) in &mut self.frames {
            frame.page.pump();
            // A new picture of the frame, or a new document that has none
            // yet: the page's picture is put together again.
            stale |= std::mem::take(&mut frame.page.dirty);
            if !frame.page.take_commits().is_empty() {
                stale = true;
                // A new document knows nothing of the search under way.
                if !self.find_query.is_empty() {
                    frame.page.search(&self.find_query, true);
                }
            }
            stale |= frame.page.crashed && frame.page.shown;
            if frame.page.crashed {
                frame.page.shown = false;
            }
            if locked(&frame.page.lock).site.is_some() {
                for message in std::mem::take(&mut frame.waiting) {
                    frame.deliver(message);
                }
            }
            for message in std::mem::take(&mut frame.page.outbox) {
                for_page.push((*number, message));
            }
            // The document of a frame goes elsewhere: in the same process
            // for its own site, in a new one otherwise.
            for navigation in std::mem::take(&mut frame.page.navigations) {
                let Navigation::Load { url, post, .. } = navigation else {
                    continue;
                };
                if !matches!(url.scheme(), "http" | "https") {
                    continue;
                }
                if frame.page.can_host(&url) && !frame.page.is_crashed() {
                    if frame.page.sandbox != frame.sandbox {
                        frame.page.sandbox = frame.sandbox;
                        frame.page.send(&ToRenderer::Embed {
                            sandbox: frame.sandbox.bits(),
                        });
                    }
                    frame.page.load(url, post);
                } else if let Ok(page) = Self::spawn_with(
                    url,
                    post,
                    FRAME_VIEWPORT,
                    Arc::clone(&self.wake),
                    Some(Embedding {
                        top: top.clone(),
                        depth,
                        tree: Arc::clone(&tree),
                        sandbox: frame.sandbox,
                    }),
                ) {
                    *frame.page = page;
                    frame.waiting.clear();
                    stale = true;
                }
            }
        }
        self.stale |= stale;
        // A frame that is gone, or whose process stopped, does not keep
        // the keyboard: it goes back to the page.
        if let Some(frame) = self.focus
            && self
                .frames
                .get(&frame)
                .is_none_or(|frame| frame.page.crashed)
        {
            self.focus = None;
        }
        for (number, message) in for_page {
            // The frame's process was already checked for the origin it
            // gives; the message must also be meant for this page's site.
            if !target_of_site(&self.lock, &message.target_origin) {
                continue;
            }
            self.send(&ToRenderer::Message {
                window: number,
                text: message.text,
                target_origin: message.target_origin,
                origin: message.origin,
            });
        }
    }

    /// Adresse à afficher pour ce processus : `claimed` si elle est du site
    /// auquel il est voué, sinon celle que le navigateur connaît déjà.
    fn trusted_url(&self, claimed: Url) -> Url {
        if locked(&self.lock).allows(&claimed) {
            claimed
        } else {
            self.url.clone()
        }
    }

    /// Vrai si le navigateur accepte cette navigation demandée par la page.
    fn may_navigate(&self, navigation: &Navigation) -> bool {
        let lock = locked(&self.lock);
        match navigation {
            // Une page du web n'ouvre pas un fichier local.
            Navigation::Load { url, .. } => {
                url.scheme() != "file"
                    || lock
                        .site
                        .as_ref()
                        .is_some_and(|site| site.scheme() == "file")
            }
            // Un changement d'adresse sans chargement reste sur le site.
            Navigation::SameDocument { url, .. } => lock.allows(url),
            Navigation::Reload | Navigation::Traverse(_) => true,
        }
    }

    /// Transmet au processus de rendu les zones que le compositeur vient de
    /// faire défiler.
    fn sync_scroll(&mut self) {
        for id in self.scroll.take_changed() {
            let (x, y) = self.scroll.offset(id);
            self.send(&ToRenderer::Scroll { id, x, y });
        }
    }
}

/// Répond à une requête réseau d'un processus de rendu, dans les limites de
/// son verrou de site :
///
/// - une requête de document n'est servie que si c'est la navigation que le
///   navigateur lui a confiée ; sa réponse fixe le site du processus, et une
///   redirection vers un autre site lui est refusée ;
/// - une ressource, une requête de script ou un accès aux cookies ne sont
///   servis qu'au nom d'un document de son site — c'est ce nom qui décide
///   des cookies joints ;
/// - un fichier local n'est lu que pour un document local.
fn answer(request: NetworkRequest, lock: &Mutex<SiteLock>) -> NetworkReply {
    // Everything this thread asks of the network from here on, and the
    // cookies it reads and writes, are those the process has a right to.
    crate::network::set_cookie_scope(locked(lock).cookies());
    let invalid = |url: &str| {
        NetworkReply::Resource(Err(LoadError::other(
            tr("Invalid address", "Adresse invalide"),
            url.to_owned(),
            "ERR_INVALID_URL",
        )))
    };
    let refused = |url: &Url, why: &str| {
        NetworkReply::Resource(Err(LoadError::other(
            tr("Access denied", "Accès refusé"),
            format!("{url} — {why}"),
            "ERR_ACCESS_DENIED",
        )))
    };
    // Réponse à une requête de document : elle fixe le site du processus.
    let commit = |target: &Url, result: Result<(Url, Vec<u8>), LoadError>| match result {
        Ok((final_url, bytes)) => {
            let mut lock = locked(lock);
            if lock.site.is_some() && !lock.allows(&final_url) {
                // Le processus a déjà affiché un autre site : ce document
                // ira dans un processus à lui.
                lock.redirected = Some(final_url);
                drop(lock);
                return refused(target, "redirect to another site.");
            }
            lock.site = Some(final_url.clone());
            NetworkReply::Resource(Ok((final_url.to_string(), Bytes(bytes))))
        }
        Err(error) => {
            // Même en échec, le processus est voué au site demandé : la
            // page d'erreur porte son adresse.
            let mut lock = locked(lock);
            if lock.site.is_none() {
                lock.site = Some(target.clone());
            }
            NetworkReply::Resource(Err(error))
        }
    };
    // Vrai si `target` est la navigation confiée au processus ; elle ne
    // sert qu'une fois.
    let expected = |target: &Url| {
        let mut lock = locked(lock);
        if lock.expected.as_ref() == Some(target) {
            lock.expected = None;
            true
        } else {
            false
        }
    };
    match request {
        NetworkRequest::Get {
            url,
            initiator: None,
            ..
        } => {
            let Ok(target) = Url::parse(&url) else {
                return invalid(&url);
            };
            if !expected(&target) {
                return refused(&target, "the browser did not ask for this navigation.");
            }
            commit(&target, loader::fetch_from(&target, None))
        }
        NetworkRequest::Get {
            url,
            initiator: Some(initiator),
            kind,
        } => {
            let (Ok(target), Ok(initiator)) = (Url::parse(&url), Url::parse(&initiator)) else {
                return invalid(&url);
            };
            {
                let lock = locked(lock);
                if !lock.allows(&initiator) {
                    return refused(
                        &target,
                        "the resource was requested on behalf of another site.",
                    );
                }
                // Un fichier local n'est lu que pour un document local.
                if target.scheme() == "file" && initiator.scheme() != "file" {
                    return refused(&target, "a web page cannot read a local file.");
                }
            }
            NetworkReply::Resource(
                loader::fetch_resource(
                    &target,
                    Some(&initiator),
                    loader::Resource::from_code(kind),
                )
                .map(|(final_url, bytes)| (final_url.to_string(), Bytes(bytes))),
            )
        }
        NetworkRequest::Post { url, form } => {
            let Ok(target) = Url::parse(&url) else {
                return invalid(&url);
            };
            if !matches!(target.scheme(), "http" | "https") {
                return refused(&target, "a form can only be sent to the web.");
            }
            if !expected(&target) {
                return refused(&target, "the browser did not ask for this navigation.");
            }
            commit(&target, loader::post_http(&target, &form))
        }
        NetworkRequest::Script(request) => {
            if !locked(lock).may_ask_for(&request.initiator) {
                return NetworkReply::Script(Err(
                    "the request was sent on behalf of another site".to_owned()
                ));
            }
            NetworkReply::Script(loader::fetch_for_script(&request))
        }
        NetworkRequest::Cookies { document } => NetworkReply::Cookies(
            Url::parse(&document)
                .ok()
                .filter(|document| locked(lock).allows(document))
                .and_then(|document| loader::read_cookies(&document))
                .unwrap_or_default(),
        ),
        NetworkRequest::SetCookie { document, text } => {
            let allowed = |document: &Url| locked(lock).allows(document);
            if let Ok(document) = Url::parse(&document)
                && allowed(&document)
            {
                loader::write_cookie(&document, &text);
            }
            NetworkReply::Done
        }
    }
}

/// Vrai si `url` se charge dans un processus de rendu : les pages du web et
/// les fichiers. Les pages internes (`about:`) restent dans le navigateur.
pub(crate) fn is_remote(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "file" | "data") || url.as_str() == "about:crash"
}

/// A page of this process looks that often whether what it waits for has
/// arrived.
const LOOK_EVERY: Duration = Duration::from_millis(16);

/// Page d'un onglet.
#[derive(Debug)]
pub(crate) enum PageHost {
    /// Dans ce processus : pages internes, mode mono-processus, tests.
    Local(Box<LivePage>),
    /// Dans un processus de rendu.
    Remote(Box<RemotePage>),
}

impl From<Page> for PageHost {
    fn from(page: Page) -> Self {
        Self::Local(Box::new(page.into()))
    }
}

impl From<LivePage> for PageHost {
    fn from(page: LivePage) -> Self {
        Self::Local(Box::new(page))
    }
}

impl PageHost {
    pub(crate) fn url(&self) -> &Url {
        match self {
            Self::Local(page) => page.url(),
            Self::Remote(page) => &page.url,
        }
    }

    pub(crate) fn title(&self) -> String {
        match self {
            Self::Local(page) => page.title(),
            Self::Remote(page) => page.title.clone(),
        }
    }

    pub(crate) fn display_list(&self) -> &DisplayList {
        match self {
            Self::Local(page) => page.display_list(),
            Self::Remote(page) => &page.list,
        }
    }

    pub(crate) fn scroll_offset(&self) -> (f32, f32) {
        self.scroll_of(ROOT_SCROLLER)
    }

    pub(crate) fn scroll_of(&self, id: u32) -> (f32, f32) {
        match self {
            Self::Local(page) => page.scroll_of(id),
            Self::Remote(page) => page.scroll.offset(id),
        }
    }

    /// Met la page à jour pour une zone d'affichage `viewport` ; renvoie
    /// `true` si sa liste d'affichage a changé.
    pub(crate) fn update(&mut self, text: &mut TextContext, viewport: Viewport) -> bool {
        match self {
            Self::Local(page) => page.update(text, viewport),
            Self::Remote(page) => {
                let size = (viewport.width, viewport.height);
                page.resize(size);
                std::mem::take(&mut page.dirty)
            }
        }
    }

    /// Fait avancer la page jusqu'à `now` ; renvoie `true` si elle doit être
    /// redessinée.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        match self {
            Self::Local(page) => {
                let redraw = page.tick(now);
                loader::report_console(page);
                page.bring() || redraw
            }
            Self::Remote(page) => page.pump(),
        }
    }

    pub(crate) fn next_wake(&mut self) -> Option<Instant> {
        match self {
            // Nothing wakes the window when a resource of the page arrives.
            Self::Local(page) => {
                let looked = page.waits().then(|| Instant::now() + LOOK_EVERY);
                page.next_wake().into_iter().chain(looked).min()
            }
            // Le processus de rendu tient ses propres minuteurs et réveille
            // le navigateur quand il a une image.
            Self::Remote(_) => None,
        }
    }

    /// Molette de (`dx`, `dy`) au point (`input.x`, `input.y`) de la zone
    /// d'affichage : les scripts reçoivent `wheel`, puis la zone sous le
    /// pointeur défile s'ils ne l'ont pas annulé. Renvoie `true` si
    /// l'affichage a changé.
    ///
    /// Un processus de rendu sans écouteur qui puisse annuler ne fait pas
    /// attendre la molette : le navigateur défile tout de suite.
    pub(crate) fn wheel(&mut self, input: &MouseInput, dx: f32, dy: f32) -> bool {
        let (x, y) = (input.x, input.y);
        match self {
            Self::Local(page) => {
                let prevented = page.wheel_event(input, dx, dy);
                loader::report_console(page);
                prevented || page.wheel(x, y, dx, dy)
            }
            Self::Remote(page) => page.wheel(input, dx, dy),
        }
    }

    /// Événement de souris au point (`input.x`, `input.y`) de la page.
    /// Renvoie `true` si la page doit être redessinée ; pour un processus
    /// de rendu, la nouvelle image arrive plus tard.
    pub(crate) fn mouse(&mut self, kind: MouseKind, input: &MouseInput) -> bool {
        match self {
            Self::Local(page) => {
                let redraw = kind.apply(page, input);
                loader::report_console(page);
                redraw
            }
            Self::Remote(page) => {
                page.mouse(kind, input);
                false
            }
        }
    }

    /// Clic au point (`x`, `y`) de la page. Renvoie le lien à suivre s'il
    /// est connu sur le champ ; un processus de rendu le fait savoir plus
    /// tard, par [`PageHost::take_navigations`].
    pub(crate) fn click(&mut self, x: f32, y: f32) -> Option<Url> {
        match self {
            Self::Local(page) => {
                let link = page.click(x, y);
                loader::report_console(page);
                // A page of the web does not open a local file by a link.
                link.filter(|target| loader::may_navigate(page.url(), target))
            }
            Self::Remote(page) => {
                page.click(x, y);
                None
            }
        }
    }

    /// Vrai si le point (`x`, `y`) de la page est sur un lien. Pour un
    /// processus de rendu, la réponse est celle du dernier point connu.
    pub(crate) fn over_link(&self, x: f32, y: f32) -> bool {
        match self {
            Self::Local(page) => page.link_at(x, y).is_some(),
            Self::Remote(page) => page.over_link(x, y),
        }
    }

    /// Transmet une touche ; renvoie (action par défaut annulée, page à
    /// redessiner).
    pub(crate) fn key_event(&mut self, down: bool, input: &KeyInput<'_>) -> (bool, bool) {
        match self {
            Self::Local(page) => {
                let outcome = page.key_event(down, input);
                loader::report_console(page);
                outcome
            }
            Self::Remote(page) => {
                // The keyboard follows the last click: to the frame of
                // another process that took it, while it is there.
                let Some(page) = page.keyboard_page() else {
                    return (false, false);
                };
                if down
                    && input.ctrl
                    && (input.key.eq_ignore_ascii_case("c") || input.key.eq_ignore_ascii_case("x"))
                {
                    page.copy_expected = true;
                }
                page.send(&ToRenderer::Key(KeyMessage {
                    down,
                    key: input.key.to_owned(),
                    code: input.code.to_owned(),
                    ctrl: input.ctrl,
                    shift: input.shift,
                    alt: input.alt,
                    meta: input.meta,
                    repeat: input.repeat,
                }));
                (false, false)
            }
        }
    }

    /// Geste de sélection de texte au point (`x`, `y`) de la page. Renvoie
    /// `true` si l'affichage a changé ; pour un processus de rendu, la
    /// nouvelle image arrive plus tard.
    pub(crate) fn select(&mut self, gesture: SelectGesture, x: f32, y: f32) -> bool {
        match self {
            Self::Local(page) => gesture.apply(page, x, y),
            Self::Remote(page) => {
                page.select(gesture, x, y);
                false
            }
        }
    }

    /// Ce qu'un menu contextuel ouvert au point (`x`, `y`) de la page doit
    /// proposer. `None` pour un processus de rendu : la réponse arrive
    /// plus tard, par [`PageHost::take_context`].
    pub(crate) fn context_at(&mut self, x: f32, y: f32) -> Option<ContextInfo> {
        match self {
            Self::Local(page) => {
                // Les scripts voient `contextmenu` d'abord et peuvent
                // refuser le menu.
                let prevented = page.context_menu_event(x, y);
                loader::report_console(page);
                Some(ContextInfo {
                    prevented,
                    ..page.context_at(x, y)
                })
            }
            Self::Remote(page) => {
                page.ask_context(x, y);
                None
            }
        }
    }

    /// Réponse d'un processus de rendu à [`PageHost::context_at`].
    pub(crate) fn take_context(&mut self) -> Option<ContextInfo> {
        match self {
            Self::Local(_) => None,
            Self::Remote(page) => page.context_page()?.context.take(),
        }
    }

    /// Action d'édition choisie dans un menu. Renvoie `true` si la page
    /// doit être redessinée ; pour un processus de rendu, la nouvelle
    /// image arrive plus tard.
    pub(crate) fn edit(&mut self, action: EditAction) -> bool {
        match self {
            Self::Local(page) => action.apply(page),
            Self::Remote(page) => {
                // The entry of a context menu acts on the document the
                // menu was opened on.
                let Some(page) = page.context_page() else {
                    return false;
                };
                if action == EditAction::Copy {
                    page.copy_expected = true;
                }
                page.send(&ToRenderer::Edit {
                    action: action.code(),
                });
                false
            }
        }
    }

    /// Colle `text` (Ctrl V) dans le champ de la page qui a le focus.
    /// Renvoie `true` si la page doit être redessinée ; pour un processus
    /// de rendu, la nouvelle image arrive plus tard.
    pub(crate) fn paste(&mut self, text: &str) -> bool {
        match self {
            Self::Local(page) => {
                let redraw = page.paste(text);
                loader::report_console(page);
                redraw
            }
            Self::Remote(page) => {
                // What is pasted goes where the keyboard is.
                if let Some(page) = page.keyboard_page() {
                    page.send(&ToRenderer::Paste {
                        text: text.to_owned(),
                    });
                }
                false
            }
        }
    }

    /// Texte que l'utilisateur a copié dans la page (Ctrl C) depuis le
    /// dernier appel, à placer dans le presse-papiers.
    pub(crate) fn take_copied(&mut self) -> Option<String> {
        match self {
            Self::Local(page) => page.take_copied(),
            Self::Remote(page) => page.take_copied(),
        }
    }

    /// Cherche `query` dans le texte de la page et surligne ses
    /// occurrences ; vide : efface la recherche. Pour une page distante,
    /// l'avancement arrive plus tard (voir [`PageHost::find_status`]).
    pub(crate) fn find(&mut self, query: &str) {
        match self {
            Self::Local(page) => {
                page.find(query);
            }
            Self::Remote(page) => page.find(query),
        }
    }

    /// Passe à l'occurrence suivante ou précédente de la recherche.
    pub(crate) fn find_step(&mut self, forward: bool) {
        match self {
            Self::Local(page) => {
                page.find_step(forward);
            }
            Self::Remote(page) => page.find_step(forward),
        }
    }

    /// Avancement de la recherche dans la page.
    pub(crate) fn find_status(&self) -> FindStatus {
        match self {
            Self::Local(page) => page.find_status(),
            Self::Remote(page) => page.find_status(),
        }
    }

    pub(crate) fn traverse(&mut self, url: &Url, delta: i32) {
        match self {
            Self::Local(page) => {
                page.traverse(url, delta);
            }
            Self::Remote(page) => {
                page.url = url.clone();
                page.send(&ToRenderer::Traverse {
                    url: url.to_string(),
                    delta,
                });
            }
        }
    }

    pub(crate) fn take_fetches(&mut self) -> Vec<rutilium_content::FetchRequest> {
        match self {
            Self::Local(page) => page.take_fetches(),
            // Un processus de rendu adresse ses requêtes par son canal.
            Self::Remote(_) => Vec::new(),
        }
    }

    pub(crate) fn complete_fetch(
        &mut self,
        id: u64,
        result: Result<rutilium_content::FetchResponse, String>,
    ) -> bool {
        match self {
            Self::Local(page) => {
                let redraw = page.complete_fetch(id, result);
                loader::report_console(page);
                redraw
            }
            Self::Remote(_) => false,
        }
    }

    /// Ordres WebSocket d'une page servie sur place.
    pub(crate) fn take_socket_commands(&mut self) -> Vec<rutilium_content::SocketCommand> {
        match self {
            Self::Local(page) => page.take_socket_commands(),
            // Un processus de rendu adresse ses ordres par son canal.
            Self::Remote(_) => Vec::new(),
        }
    }

    /// Remet une nouvelle de la connexion WebSocket `id` à une page servie
    /// sur place. `None` si la page ne connaît pas (ou plus) cette
    /// connexion ; sinon, s'il faut la redessiner.
    pub(crate) fn socket_event(
        &mut self,
        id: u64,
        event: rutilium_content::SocketEvent,
    ) -> Option<bool> {
        match self {
            Self::Local(page) => {
                if !page.has_socket(id) {
                    return None;
                }
                let redraw = page.socket_event(id, event);
                loader::report_console(page);
                Some(redraw)
            }
            Self::Remote(_) => None,
        }
    }

    pub(crate) fn take_navigations(&mut self) -> Vec<Navigation> {
        match self {
            Self::Local(page) => loader::take_navigations(page),
            Self::Remote(page) => std::mem::take(&mut page.navigations),
        }
    }

    /// Couleur de fond du canevas.
    pub(crate) fn background(&self) -> Color {
        match self {
            Self::Local(page) => page.background(),
            Self::Remote(page) => page.background,
        }
    }

    /// Page hébergée par un processus de rendu, si c'est le cas.
    pub(crate) fn remote_mut(&mut self) -> Option<&mut RemotePage> {
        match self {
            Self::Local(_) => None,
            Self::Remote(page) => Some(page),
        }
    }
}

#[cfg(test)]
mod slot_tests {
    use super::FrameSlot;

    /// The only test that takes places: the count is the browser's.
    #[test]
    fn a_place_is_refused_past_the_limit_and_given_back_when_dropped() {
        let first = FrameSlot::take(2).expect("a first place");
        let second = FrameSlot::take(2).expect("a second place");
        assert!(FrameSlot::take(2).is_none(), "no third place of two");
        drop(first);
        let third = FrameSlot::take(2).expect("the place given back");
        assert!(FrameSlot::take(2).is_none());
        drop((second, third));
        assert!(FrameSlot::take(1).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock_on(site: Option<&str>, expected: Option<&str>) -> Mutex<SiteLock> {
        let parse = |text: &str| Url::parse(text).expect("url");
        Mutex::new(SiteLock {
            site: site.map(parse),
            expected: expected.map(parse),
            redirected: None,
            embedded: false,
            top: None,
        })
    }

    fn refusal(reply: &NetworkReply) -> Option<&str> {
        match reply {
            NetworkReply::Resource(Err(error)) => Some(error.code.as_str()),
            _ => None,
        }
    }

    #[test]
    fn only_local_documents_may_read_files() {
        // A small file of our own: the test executable is too large to be
        // read as a resource in a debug build.
        let path = std::env::temp_dir().join(format!("rutilium-host-{}.txt", std::process::id()));
        std::fs::write(&path, "local").expect("temporary file");
        let file = Url::from_file_path(&path)
            .expect("chemin absolu")
            .to_string();
        let get = |initiator: &str| NetworkRequest::Get {
            url: file.clone(),
            initiator: Some(initiator.to_owned()),
            kind: 0,
        };
        // Une page du web : refus, sans toucher au disque.
        let web = lock_on(Some("https://exemple.test/"), None);
        let reply = answer(get("https://exemple.test/page"), &web);
        assert_eq!(refusal(&reply), Some("ERR_ACCESS_DENIED"));
        // Un document local : lecture accordée.
        let local = lock_on(Some("file:///C:/page.html"), None);
        match answer(get("file:///C:/page.html"), &local) {
            NetworkReply::Resource(Ok((url, Bytes(bytes)))) => {
                assert_eq!(url, file);
                assert!(!bytes.is_empty());
            }
            other => panic!("réponse inattendue : {other:?}"),
        }
        // Un `POST` ne vise que le web, et une adresse illisible est refusée.
        let post = NetworkRequest::Post {
            url: file.clone(),
            form: FormPost {
                content_type: "text/plain".to_owned(),
                body: Vec::new(),
            },
        };
        assert!(refusal(&answer(post, &local)).is_some());
        let garbage = NetworkRequest::Get {
            url: "pas une adresse".to_owned(),
            initiator: None,
            kind: 0,
        };
        assert_eq!(refusal(&answer(garbage, &local)), Some("ERR_INVALID_URL"));
    }

    #[test]
    fn a_process_only_speaks_for_its_site_and_only_hears_what_is_meant_for_it() {
        let lock = lock_on(Some("https://www.exemple.test/page"), None);
        // The origin a page gives for its message must be of its site.
        assert!(origin_of_site(&lock, "https://www.exemple.test"));
        assert!(origin_of_site(&lock, "https://consent.exemple.test"));
        assert!(!origin_of_site(&lock, "https://autre.test"));
        assert!(!origin_of_site(&lock, "null"));
        assert!(!origin_of_site(&lock, "*"));
        assert!(!origin_of_site(&lock, ""));
        // A message goes to a process only if it is meant for its site.
        assert!(target_of_site(&lock, "*"));
        assert!(target_of_site(&lock, "https://www.exemple.test"));
        assert!(!target_of_site(&lock, "https://autre.test"));
        // The process of a frame of another site whose top page is not
        // known has no cookies: its scripts read none and write none.
        let frame = lock_on(Some("https://www.exemple.test/page"), None);
        locked(&frame).embedded = true;
        let read = answer(
            NetworkRequest::Cookies {
                document: "https://www.exemple.test/page".to_owned(),
            },
            &frame,
        );
        assert!(matches!(read, NetworkReply::Cookies(text) if text.is_empty()));
        assert_eq!(locked(&frame).cookies(), CookieScope::Nothing);
        // With a top page, its cookies are those kept apart for the
        // frames of that page's site; a page has the user's.
        locked(&frame).top = Some("top.test".to_owned());
        assert_eq!(
            locked(&frame).cookies(),
            CookieScope::Partition("top.test".to_owned())
        );
        assert_eq!(locked(&lock).cookies(), CookieScope::User);
        // A process that has not committed a document is nobody's yet.
        let empty = lock_on(None, Some("https://www.exemple.test/page"));
        assert!(!origin_of_site(&empty, "https://www.exemple.test"));
        assert!(!target_of_site(&empty, "https://www.exemple.test"));
    }

    #[test]
    fn a_renderer_only_acts_for_its_own_site() {
        let site = lock_on(Some("https://exemple.test/"), None);
        // Ressource demandée au nom d'un autre site : c'est ce nom qui
        // choisirait les cookies joints.
        let reply = answer(
            NetworkRequest::Get {
                url: "https://banque.test/compte".to_owned(),
                initiator: Some("https://banque.test/".to_owned()),
                kind: 0,
            },
            &site,
        );
        assert_eq!(refusal(&reply), Some("ERR_ACCESS_DENIED"));
        // Cookies d'un autre site : rien.
        let reply = answer(
            NetworkRequest::Cookies {
                document: "https://banque.test/".to_owned(),
            },
            &site,
        );
        assert!(matches!(reply, NetworkReply::Cookies(text) if text.is_empty()));
        // Requête de script au nom d'un autre site : refusée avant tout envoi.
        let url = Url::parse("https://banque.test/api").expect("url");
        let reply = answer(
            NetworkRequest::Script(Box::new(rutilium_content::FetchRequest {
                id: 1,
                url: url.clone(),
                method: "GET".to_owned(),
                headers: Vec::new(),
                body: Vec::new(),
                initiator: url,
                mode: rutilium_content::FetchMode::Cors,
                credentials: rutilium_content::Credentials::SameOrigin,
                redirect: rutilium_content::RedirectMode::Follow,
            })),
            &site,
        );
        assert!(matches!(reply, NetworkReply::Script(Err(_))));
        // Un processus qui n'a encore rien chargé n'agit pour personne.
        let fresh = lock_on(None, None);
        let reply = answer(
            NetworkRequest::Get {
                url: "https://exemple.test/a.css".to_owned(),
                initiator: Some("https://exemple.test/".to_owned()),
                kind: 0,
            },
            &fresh,
        );
        assert_eq!(refusal(&reply), Some("ERR_ACCESS_DENIED"));
    }

    #[test]
    fn document_requests_follow_the_navigation_the_browser_asked_for() {
        let page = "data:text/html,<p>bonjour";
        let navigation = || NetworkRequest::Get {
            url: page.to_owned(),
            initiator: None,
            kind: 0,
        };
        // Sans navigation confiée : refus.
        let idle = lock_on(None, None);
        assert_eq!(
            refusal(&answer(navigation(), &idle)),
            Some("ERR_ACCESS_DENIED")
        );
        assert!(locked(&idle).site.is_none());
        // Navigation confiée : servie une fois, et elle fixe le site.
        let fresh = lock_on(None, Some(page));
        assert!(matches!(
            answer(navigation(), &fresh),
            NetworkReply::Resource(Ok(_))
        ));
        assert_eq!(locked(&fresh).site.as_ref().map(Url::as_str), Some(page));
        assert_eq!(
            refusal(&answer(navigation(), &fresh)),
            Some("ERR_ACCESS_DENIED")
        );
        // Un processus voué à un site ne reçoit pas le document d'un autre :
        // la navigation est mise de côté pour un autre processus.
        let busy = lock_on(Some("file:///C:/page.html"), Some(page));
        assert_eq!(
            refusal(&answer(navigation(), &busy)),
            Some("ERR_ACCESS_DENIED")
        );
        let lock = locked(&busy);
        assert_eq!(lock.redirected.as_ref().map(Url::as_str), Some(page));
        assert_eq!(
            lock.site.as_ref().map(Url::as_str),
            Some("file:///C:/page.html")
        );
    }

    #[test]
    fn web_pages_go_to_a_renderer_process() {
        let remote = |text: &str| is_remote(&Url::parse(text).expect("url"));
        assert!(remote("https://exemple.test/"));
        assert!(remote("file:///C:/page.html"));
        assert!(remote("about:crash"));
        assert!(!remote("about:newtab"));
    }

    #[test]
    fn a_search_steps_from_one_document_to_the_next_that_has_occurrences() {
        let part = |part, count, current| (part, FindStatus { count, current }, true);
        // The page with two occurrences, a frame with none, a frame with
        // three, of which the second is the current one.
        let parts = [part(None, 2, 0), part(Some(1), 0, 0), part(Some(4), 3, 2)];
        assert_eq!(
            find_total(&parts, Some(4)),
            FindStatus {
                count: 5,
                current: 4
            }
        );
        // The document that does not hold the current occurrence may say
        // it does: its word is not taken.
        let lying = [part(None, 2, 2), part(Some(4), 3, 0)];
        assert_eq!(find_total(&lying, Some(4)).current, 0);
        // Forward from the page: the frame without occurrences is passed.
        assert_eq!(find_turn(&parts, 0, true), Some(2));
        assert_eq!(find_turn(&parts, 2, true), Some(0));
        assert_eq!(find_turn(&parts, 0, false), Some(2));
        assert_eq!(find_turn(&parts, 1, false), Some(0));
        // Alone to have occurrences, a document keeps the current one.
        let alone = [part(None, 0, 0), part(Some(1), 3, 1)];
        assert_eq!(find_turn(&alone, 1, true), None);
        assert_eq!(find_turn(&alone, 0, true), Some(1));
        // Counts that would overflow add up to the largest number.
        let huge = [part(None, usize::MAX, 0), part(Some(1), 3, 1)];
        assert_eq!(find_total(&huge, Some(1)).count, usize::MAX);
    }
}
