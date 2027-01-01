//! Processus de rendu : il héberge une page — chargement, scripts, style,
//! mise en page, peinture — et n'a d'autre lien avec le monde que le canal
//! vers le processus navigateur. Il n'ouvre ni fichier ni connexion : tout
//! ce qu'il lui faut du réseau, il le demande au navigateur.

use std::collections::{HashMap, VecDeque};
use std::process::ExitCode;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use brookite::Viewport;
use rutilium_content::{KeyInput, Page};
use rutilium_ipc::{Bytes, ChannelError, Receiver, Sender, connect_to_parent};
use rutilium_paint::wire::ResourceSender;
use rutilium_text::TextContext;
use url::Url;

use super::protocol::{
    EditAction, Frame, FromRenderer, MouseKind, NetworkReply, NetworkRequest, SelectGesture,
    SocketOrder, ToRenderer, mouse_input,
};
use crate::lang::tr;
use crate::loader::{self, LoadError};

/// Lien du processus de rendu avec le navigateur.
pub(crate) struct Link {
    sender: Sender<FromRenderer>,
    state: Mutex<LinkState>,
}

struct LinkState {
    receiver: Receiver<ToRenderer>,
    /// Messages reçus pendant l'attente d'une réponse réseau.
    backlog: VecDeque<ToRenderer>,
    next_id: u64,
}

static LINK: OnceLock<Link> = OnceLock::new();

/// Lien avec le navigateur, si ce processus est un processus de rendu.
pub(crate) fn link() -> Option<&'static Link> {
    LINK.get()
}

/// Removes the changes of size from `messages`, and gives the last one. A
/// load asked in between comes with its own size, and is left alone with
/// what follows it.
fn last_size(messages: &mut VecDeque<ToRenderer>) -> Option<(f32, f32)> {
    let end = messages
        .iter()
        .position(|message| matches!(message, ToRenderer::Load { .. }))
        .unwrap_or(messages.len());
    let mut size = None;
    let mut index = 0;
    messages.retain(|message| {
        index += 1;
        match message {
            ToRenderer::Resize { width, height } if index <= end => {
                size = Some((*width, *height));
                false
            }
            _ => true,
        }
    });
    size
}

impl Link {
    fn state(&self) -> std::sync::MutexGuard<'_, LinkState> {
        // Le processus de rendu n'a qu'un fil : le verrou n'est jamais
        // disputé, et un empoisonnement ne laisse rien d'incohérent.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, message: &FromRenderer) -> Result<(), ChannelError> {
        self.sender.send(message)
    }

    /// Émet une requête réseau sans attendre sa réponse ; renvoie son
    /// identifiant.
    fn post(&self, request: NetworkRequest) -> Result<u64, ChannelError> {
        let id = {
            let mut state = self.state();
            state.next_id = state.next_id.wrapping_add(1);
            state.next_id
        };
        self.send(&FromRenderer::Network { id, request })?;
        Ok(id)
    }

    /// Émet une requête réseau et attend sa réponse. Les autres messages
    /// reçus entre-temps sont mis de côté pour la boucle principale.
    fn call(&self, request: NetworkRequest) -> Result<NetworkReply, ChannelError> {
        let id = self.post(request)?;
        let mut state = self.state();
        loop {
            match state.receiver.recv()? {
                ToRenderer::Network {
                    id: answered,
                    reply,
                } if answered == id => return Ok(reply),
                other => state.backlog.push_back(other),
            }
        }
    }

    /// Prochain message du navigateur ; `timeout` : durée d'attente
    /// maximale, sans limite si `None`. `Ok(None)` si rien n'est arrivé.
    fn next_message(&self, timeout: Option<Duration>) -> Result<Option<ToRenderer>, ChannelError> {
        let mut state = self.state();
        if let Some(message) = state.backlog.pop_front() {
            return Ok(Some(message));
        }
        match timeout {
            Some(timeout) => state.receiver.recv_timeout(timeout),
            None => state.receiver.recv().map(Some),
        }
    }

    /// Takes the sizes of the window received and not handled yet, and
    /// gives the last one. A load takes seconds without handling any
    /// message: its pictures and its scripts must not wait for its end to
    /// know how wide the window is.
    pub(crate) fn take_size(&self) -> Option<(f32, f32)> {
        let mut state = self.state();
        // A closed channel is noticed by the next message awaited.
        while let Ok(Some(message)) = state.receiver.recv_timeout(Duration::ZERO) {
            state.backlog.push_back(message);
        }
        last_size(&mut state.backlog)
    }

    /// Récupère une ressource par l'entremise du navigateur.
    pub(crate) fn get(
        &self,
        url: &Url,
        initiator: Option<&Url>,
        kind: crate::loader::Resource,
    ) -> Result<(Url, Vec<u8>), LoadError> {
        self.resource(
            url,
            NetworkRequest::Get {
                url: url.to_string(),
                initiator: initiator.map(Url::to_string),
                kind: kind.code(),
            },
        )
    }

    /// Récupère plusieurs ressources à la fois par l'entremise du
    /// navigateur ; les résultats sont rendus dans l'ordre de `urls`.
    pub(crate) fn get_many(
        &self,
        urls: &[Url],
        initiator: &Url,
        kind: crate::loader::Resource,
    ) -> Vec<Result<(Url, Vec<u8>), LoadError>> {
        let broken = |url: &Url, detail: &dyn std::fmt::Display| {
            LoadError::other(
                tr(
                    "This page could not be loaded",
                    "La page n'a pas pu être chargée",
                ),
                format!("{url} — {detail}"),
                "ERR_FAILED",
            )
        };
        // Toutes les demandes partent, puis les réponses sont attendues.
        let posted: Vec<Result<u64, ChannelError>> = urls
            .iter()
            .map(|url| {
                self.post(NetworkRequest::Get {
                    url: url.to_string(),
                    initiator: Some(initiator.to_string()),
                    kind: kind.code(),
                })
            })
            .collect();
        let mut replies: std::collections::HashMap<u64, NetworkReply> =
            std::collections::HashMap::new();
        let mut waiting = posted.iter().filter(|id| id.is_ok()).count();
        let mut failure = None;
        {
            let mut state = self.state();
            while waiting > 0 {
                match state.receiver.recv() {
                    Ok(ToRenderer::Network { id, reply })
                        if posted.iter().any(|sent| sent.as_ref().ok() == Some(&id)) =>
                    {
                        replies.insert(id, reply);
                        waiting -= 1;
                    }
                    Ok(other) => state.backlog.push_back(other),
                    Err(error) => {
                        failure = Some(error.to_string());
                        break;
                    }
                }
            }
        }
        urls.iter()
            .zip(posted)
            .map(|(url, sent)| {
                let id = sent.map_err(|error| broken(url, &error))?;
                match replies.remove(&id) {
                    Some(NetworkReply::Resource(Ok((final_url, Bytes(bytes))))) => {
                        let final_url = Url::parse(&final_url)
                            .map_err(|e| broken(url, &format!("invalid final address: {e}")))?;
                        Ok((final_url, bytes))
                    }
                    Some(NetworkReply::Resource(Err(error))) => Err(error),
                    Some(_) => Err(broken(url, &"unexpected answer from the browser")),
                    None => Err(broken(
                        url,
                        &failure.as_deref().unwrap_or("the browser did not answer"),
                    )),
                }
            })
            .collect()
    }

    /// Demande une page par `POST` par l'entremise du navigateur.
    pub(crate) fn post_form(
        &self,
        url: &Url,
        form: &rutilium_content::FormPost,
    ) -> Result<(Url, Vec<u8>), LoadError> {
        self.resource(
            url,
            NetworkRequest::Post {
                url: url.to_string(),
                form: form.clone(),
            },
        )
    }

    fn resource(&self, url: &Url, request: NetworkRequest) -> Result<(Url, Vec<u8>), LoadError> {
        let broken = |detail: String| {
            LoadError::other(
                tr(
                    "This page could not be loaded",
                    "La page n'a pas pu être chargée",
                ),
                detail,
                "ERR_FAILED",
            )
        };
        match self.call(request) {
            Ok(NetworkReply::Resource(Ok((final_url, Bytes(bytes))))) => {
                let final_url = Url::parse(&final_url)
                    .map_err(|e| broken(format!("{url} — invalid final address: {e}")))?;
                Ok((final_url, bytes))
            }
            Ok(NetworkReply::Resource(Err(error))) => Err(error),
            Ok(_) => Err(broken(format!(
                "{url} — unexpected answer from the browser"
            ))),
            Err(error) => Err(broken(format!("{url} — {error}"))),
        }
    }

    /// Sends a script's request through the browser and waits for the
    /// answer. The browser checks it against the site lock like any `fetch`.
    pub(crate) fn script(
        &self,
        request: &rutilium_content::FetchRequest,
    ) -> Result<rutilium_content::FetchResponse, String> {
        match self.call(NetworkRequest::Script(Box::new(request.clone()))) {
            Ok(NetworkReply::Script(answer)) => answer,
            Ok(_) => Err("unexpected answer from the browser".to_owned()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Valeur de `document.cookie` pour `document`.
    pub(crate) fn cookies(&self, document: &Url) -> Option<String> {
        match self.call(NetworkRequest::Cookies {
            document: document.to_string(),
        }) {
            Ok(NetworkReply::Cookies(text)) => Some(text),
            _ => None,
        }
    }

    /// Soumet un cookie écrit par un script de `document`.
    pub(crate) fn set_cookie(&self, document: &Url, text: &str) {
        let _ = self.call(NetworkRequest::SetCookie {
            document: document.to_string(),
            text: text.to_owned(),
        });
    }
}

/// État du processus de rendu.
struct Renderer {
    link: &'static Link,
    text: TextContext,
    page: Option<Page>,
    viewport: Viewport,
    resources: ResourceSender,
    /// Décalages de défilement connus du navigateur.
    known_scroll: HashMap<u32, (f32, f32)>,
    /// Avancement de la recherche connu du navigateur.
    sent_found: rutilium_content::FindStatus,
    /// Focused element of the document, as last told to the browser.
    sent_focus: Option<usize>,
    /// Requêtes `fetch` des scripts en cours : identifiant réseau → requête.
    fetches: HashMap<u64, u64>,
    /// Vrai si une image doit partir même sans changement de la page.
    force_frame: bool,
    /// Dernier titre et dernière adresse envoyés.
    sent_meta: (String, String),
    /// Écouteurs de molette annoncés au navigateur en dernier.
    sent_wheel: u8,
    /// Remote frames of the page as last told to the browser, and the
    /// version of the document they were read from.
    sent_frames: Vec<(u32, String, u8)>,
    frames_version: Option<u64>,
}

impl Renderer {
    /// Learns the last size of the window, even if its message waits.
    fn refresh_viewport(&mut self) {
        if let Some(viewport) = loader::viewport_hint() {
            self.viewport = viewport;
        }
    }

    fn handle(&mut self, message: ToRenderer) -> Result<(), ChannelError> {
        match message {
            ToRenderer::Load {
                url,
                post,
                width,
                height,
            } => {
                self.viewport = Viewport { width, height };
                loader::set_viewport_hint(width, height);
                let Ok(url) = Url::parse(&url) else {
                    return Ok(());
                };
                // Adresse de diagnostic : fait planter le processus, pour
                // vérifier que le navigateur y survit.
                if url.as_str() == "about:crash" {
                    std::process::abort();
                }
                let mut pictures = EarlyPictures {
                    renderer: self,
                    committed: false,
                    next: Instant::now(),
                    failure: None,
                };
                let loaded = loader::load_showing(url, post, &mut pictures);
                let committed = pictures.committed;
                if let Some(failure) = pictures.failure {
                    return Err(failure);
                }
                if !committed {
                    self.commit(&loaded.page, loaded.error)?;
                }
                self.page = Some(loaded.page);
                self.force_frame = true;
                self.link.send(&FromRenderer::Loaded)?;
            }
            ToRenderer::Embed { sandbox } => {
                loader::set_embedded(rutilium_content::Sandbox::from_bits(sandbox));
            }
            ToRenderer::Message {
                window,
                text,
                target_origin,
                origin,
            } => {
                if let Some(page) = self.page.as_mut() {
                    let source = match window {
                        0 => rutilium_content::RemoteWindow::Parent,
                        frame => rutilium_content::RemoteWindow::Frame(frame),
                    };
                    page.deliver_remote_message(source, &text, &target_origin, &origin);
                    loader::report_console(page);
                }
            }
            ToRenderer::Resize { width, height } => {
                self.viewport = Viewport { width, height };
                loader::set_viewport_hint(width, height);
            }
            ToRenderer::Click { x, y } => {
                if let Some(page) = self.page.as_mut() {
                    let link = page.click(x, y);
                    loader::report_console(page);
                    if let Some(url) = link {
                        self.link.send(&FromRenderer::Clicked {
                            url: url.to_string(),
                        })?;
                    }
                }
            }
            ToRenderer::Hover { x, y } => {
                let link = self
                    .page
                    .as_ref()
                    .is_some_and(|page| page.link_at(x, y).is_some());
                self.link.send(&FromRenderer::Hover { link })?;
            }
            ToRenderer::Key(key) => {
                if let Some(page) = self.page.as_mut() {
                    let (_prevented, redraw) = page.key_event(
                        key.down,
                        &KeyInput {
                            key: &key.key,
                            code: &key.code,
                            ctrl: key.ctrl,
                            shift: key.shift,
                            alt: key.alt,
                            meta: key.meta,
                            repeat: key.repeat,
                        },
                    );
                    loader::report_console(page);
                    // Ctrl A change le surlignage sans nouvelle mise en page.
                    self.force_frame |= redraw;
                    if let Some(text) = page.take_copied() {
                        self.link.send(&FromRenderer::Copied { text })?;
                    }
                }
            }
            ToRenderer::Context { x, y } => {
                // Les scripts voient `contextmenu` d'abord et peuvent
                // refuser le menu.
                let (info, prevented) = match self.page.as_mut() {
                    Some(page) => {
                        let prevented = page.context_menu_event(x, y);
                        loader::report_console(page);
                        (page.context_at(x, y), prevented)
                    }
                    None => (rutilium_content::ContextInfo::default(), false),
                };
                self.link.send(&FromRenderer::Context {
                    link: info.link.map(|url| url.to_string()),
                    selection: info.selection,
                    editable: info.editable,
                    prevented,
                })?;
            }
            ToRenderer::Mouse {
                kind,
                x,
                y,
                button,
                detail,
                modifiers,
            } => {
                if let (Some(page), Some(kind)) = (self.page.as_mut(), MouseKind::from_code(kind)) {
                    kind.apply(page, &mouse_input(x, y, button, detail, modifiers));
                    loader::report_console(page);
                }
            }
            ToRenderer::Wheel {
                x,
                y,
                dx,
                dy,
                modifiers,
                scroll,
            } => {
                if let Some(page) = self.page.as_mut() {
                    let prevented = page.wheel_event(&mouse_input(x, y, 0, 0, modifiers), dx, dy);
                    loader::report_console(page);
                    // Le navigateur attendait la page : elle défile ici,
                    // et le décalage lui revient avec la prochaine image.
                    if scroll && !prevented {
                        page.wheel(x, y, dx, dy);
                    }
                }
            }
            ToRenderer::Edit { action } => {
                if let (Some(page), Some(action)) =
                    (self.page.as_mut(), EditAction::from_code(action))
                {
                    self.force_frame |= action.apply(page);
                    if let Some(text) = page.take_copied() {
                        self.link.send(&FromRenderer::Copied { text })?;
                    }
                }
            }
            ToRenderer::Paste { text } => {
                if let Some(page) = self.page.as_mut() {
                    page.paste(&text);
                    loader::report_console(page);
                }
            }
            ToRenderer::Select { gesture, x, y } => {
                if let (Some(page), Some(gesture)) =
                    (self.page.as_mut(), SelectGesture::from_code(gesture))
                    && gesture.apply(page, x, y)
                {
                    self.force_frame = true;
                }
            }
            ToRenderer::Scroll { id, x, y } => {
                if let Some(page) = self.page.as_mut() {
                    page.set_scroll(id, x, y);
                    // Le navigateur connaît ce décalage : inutile de le lui
                    // renvoyer, même si la page l'a borné autrement.
                    let actual = page.scroll_of(id);
                    self.known_scroll.insert(id, actual);
                }
            }
            ToRenderer::Find { query, idle } => {
                // The browser waits for an answer to every search, even
                // one that finds what the last one found.
                self.sent_found = rutilium_content::FindStatus {
                    count: usize::MAX,
                    current: usize::MAX,
                };
                if let Some(page) = self.page.as_mut() {
                    if idle {
                        page.find_idle(&query);
                    } else {
                        page.find(&query);
                    }
                    // Le surlignage change sans nouvelle mise en page.
                    self.force_frame = true;
                }
            }
            ToRenderer::FindHold { hold } => {
                if let Some(page) = self.page.as_mut() {
                    page.find_hold(match hold {
                        1 => rutilium_content::FindHold::First,
                        2 => rutilium_content::FindHold::Last,
                        _ => rutilium_content::FindHold::Nothing,
                    });
                    self.force_frame = true;
                }
            }
            ToRenderer::FindStep { forward } => {
                if let Some(page) = self.page.as_mut() {
                    page.find_step(forward);
                    self.force_frame = true;
                }
            }
            ToRenderer::Traverse { url, delta } => {
                if let (Some(page), Ok(url)) = (self.page.as_mut(), Url::parse(&url)) {
                    page.traverse(&url, delta);
                    loader::report_console(page);
                }
            }
            ToRenderer::Socket { id, news } => {
                if let Some(page) = self.page.as_mut() {
                    if page.has_socket(id) {
                        page.socket_event(id, news.into());
                        loader::report_console(page);
                    } else {
                        // Page quittée entre-temps : le navigateur peut
                        // couper la connexion.
                        self.link
                            .send(&FromRenderer::Socket(SocketOrder::Drop { id }))?;
                    }
                }
            }
            ToRenderer::Network { id, reply } => {
                // Réponse à une requête `fetch` d'un script.
                if let (Some(fetch), Some(page)) = (self.fetches.remove(&id), self.page.as_mut()) {
                    let result = match reply {
                        NetworkReply::Script(result) => result,
                        _ => Err("unexpected answer from the browser".to_owned()),
                    };
                    page.complete_fetch(fetch, result);
                    loader::report_console(page);
                }
            }
        }
        Ok(())
    }

    /// `page` takes the place of the last document, in the browser too.
    fn commit(&mut self, page: &Page, error: Option<LoadError>) -> Result<(), ChannelError> {
        self.link.send(&FromRenderer::Committed {
            url: page.url().to_string(),
            error,
        })?;
        self.page = None;
        self.known_scroll.clear();
        self.sent_found = rutilium_content::FindStatus::default();
        self.sent_focus = None;
        self.fetches.clear();
        // The frames of the page that is left are no longer.
        self.frames_version = None;
        if !self.sent_frames.is_empty() {
            self.sent_frames.clear();
            self.link
                .send(&FromRenderer::RemoteFrames { frames: Vec::new() })?;
        }
        Ok(())
    }

    /// Sends the picture of `page`. `loading`: its scripts are not over.
    fn send_picture(
        &mut self,
        page: &mut Page,
        scroll: Vec<(u32, f32, f32)>,
        loading: bool,
    ) -> Result<(), ChannelError> {
        let (url, title) = (page.url().to_string(), page.title());
        // A page that loads does not answer yet: the browser scrolls it
        // without waiting for what its wheel listeners say.
        let wheel = page.wheel_listeners().min(if loading { 1 } else { 2 });
        self.sent_meta = (url.clone(), title.clone());
        self.sent_wheel = wheel;
        let background = page.background();
        let (content_w, content_h) = page.content_size();
        let frame = Frame {
            list: self.resources.encode(page.display_list()),
            content: [content_w, content_h],
            background: [background.r, background.g, background.b, background.a],
            scroll,
            url,
            title,
            wheel,
        };
        self.link.send(&FromRenderer::Frame(Box::new(frame)))
    }

    /// Fait avancer la page jusqu'à maintenant et envoie au navigateur ce
    /// qui a changé.
    fn advance(&mut self) -> Result<(), ChannelError> {
        let Some(mut page) = self.page.take() else {
            return Ok(());
        };
        let sent = self.advance_page(&mut page);
        self.page = Some(page);
        sent
    }

    fn advance_page(&mut self, page: &mut Page) -> Result<(), ChannelError> {
        page.tick(Instant::now());
        loader::report_console(page);
        // Feuilles de style et images que les scripts viennent d'ajouter.
        loader::load_late_resources(page);
        for request in page.take_fetches() {
            let fetch = request.id;
            let id = self.link.post(NetworkRequest::Script(Box::new(request)))?;
            self.fetches.insert(id, fetch);
        }
        for command in page.take_socket_commands() {
            self.link.send(&FromRenderer::Socket(command.into()))?;
        }
        for navigation in page.take_navigations() {
            self.link.send(&FromRenderer::Navigate(navigation))?;
        }
        // The frames that another process must show, when the document
        // has changed, then what the page says to windows of other
        // processes.
        let version = page.document().version();
        if self.frames_version != Some(version) {
            self.frames_version = Some(version);
            let frames: Vec<(u32, String, u8)> = page
                .remote_frames()
                .into_iter()
                .map(|(frame, url, sandbox)| (frame, url.to_string(), sandbox.bits()))
                .collect();
            if frames != self.sent_frames {
                self.sent_frames.clone_from(&frames);
                self.link.send(&FromRenderer::RemoteFrames { frames })?;
            }
        }
        for message in page.take_remote_messages() {
            let window = match message.window {
                rutilium_content::RemoteWindow::Parent => 0,
                rutilium_content::RemoteWindow::Frame(frame) => frame,
            };
            self.link.send(&FromRenderer::Message {
                window,
                text: message.text,
                target_origin: message.target_origin,
                origin: message.origin,
            })?;
        }
        self.refresh_viewport();
        let repainted = page.update(&mut self.text, self.viewport);
        // L'avancement de la recherche, quand il a changé (nouvelle
        // recherche, occurrence suivante, page remise en page).
        let found = page.find_status();
        // A field that a script or a click of the page focuses takes the
        // keyboard back from a frame of another process.
        let focus = page.document().focus().map(|node| node.index());
        if focus != self.sent_focus {
            self.sent_focus = focus;
            if focus.is_some() {
                self.link.send(&FromRenderer::Focused)?;
            }
        }
        if found != self.sent_found {
            self.sent_found = found;
            self.link.send(&FromRenderer::Found {
                count: u32::try_from(found.count).unwrap_or(u32::MAX),
                current: u32::try_from(found.current).unwrap_or(u32::MAX),
            })?;
        }
        // Zones que les scripts ont fait défiler à l'insu du navigateur.
        let mut scroll = Vec::new();
        let current: HashMap<u32, (f32, f32)> = page
            .scroll_offsets()
            .into_iter()
            .map(|(id, x, y)| (id, (x, y)))
            .collect();
        for (id, offset) in &current {
            if self.known_scroll.get(id) != Some(offset) {
                scroll.push((*id, offset.0, offset.1));
            }
        }
        for id in self.known_scroll.keys() {
            if !current.contains_key(id) {
                scroll.push((*id, 0.0, 0.0));
            }
        }
        let meta = (page.url().to_string(), page.title());
        let wheel = page.wheel_listeners();
        if !repainted
            && !self.force_frame
            && scroll.is_empty()
            && meta == self.sent_meta
            && wheel == self.sent_wheel
        {
            return Ok(());
        }
        self.known_scroll = current;
        self.force_frame = false;
        self.send_picture(page, scroll, false)
    }

    fn run(&mut self) -> Result<(), ChannelError> {
        loop {
            // Attente : jusqu'au prochain minuteur de la page, ou sans
            // limite si rien n'est prévu.
            let timeout = self
                .page
                .as_mut()
                .and_then(Page::next_wake)
                .map(|due| due.saturating_duration_since(Instant::now()));
            if let Some(message) = self.link.next_message(timeout)? {
                self.handle(message)?;
                // Les messages déjà arrivés sont traités avant de peindre.
                while let Some(message) = self.link.next_message(Some(Duration::ZERO))? {
                    self.handle(message)?;
                }
            }
            self.advance()?;
        }
    }
}

/// Sends the browser pictures of a page that is still loading: the first
/// one as soon as it has something to read, the others from time to time
/// while the scripts run.
struct EarlyPictures<'a> {
    renderer: &'a mut Renderer,
    /// True once the browser knows of the new document.
    committed: bool,
    /// When the next picture is due.
    next: Instant,
    /// The browser can no longer be spoken to.
    failure: Option<ChannelError>,
}

/// Shortest time between two pictures of a page that loads.
const PICTURE_PAUSE: Duration = Duration::from_millis(250);

/// A picture waits at least that many times what the last one took, so
/// that they slow the load down by a tenth at most.
const PICTURE_SHARE: u32 = 10;

impl EarlyPictures<'_> {
    fn send(&mut self, page: &mut Page) -> Result<(), ChannelError> {
        self.renderer.refresh_viewport();
        // A window just opened says its size with its first frame: a page
        // laid out without it would be a column of zero width.
        if self.renderer.viewport.width <= 0.0 || self.renderer.viewport.height <= 0.0 {
            return Ok(());
        }
        page.update(&mut self.renderer.text, self.renderer.viewport);
        // The page that is left stays until this one has something to say.
        if !self.committed {
            if !page.display_list().has_content() {
                return Ok(());
            }
            self.renderer.commit(page, None)?;
            self.committed = true;
        }
        self.renderer.send_picture(page, Vec::new(), true)
    }
}

impl rutilium_content::Progress for EarlyPictures<'_> {
    fn is_due(&mut self) -> bool {
        self.failure.is_none() && Instant::now() >= self.next
    }

    fn show(&mut self, page: &mut Page) {
        let start = Instant::now();
        if let Err(failure) = self.send(page) {
            self.failure = Some(failure);
        }
        self.next = Instant::now() + PICTURE_PAUSE.max(start.elapsed() * PICTURE_SHARE);
        loader::journal("picture of the page while it loads", start);
    }
}

/// Point d'entrée du processus de rendu (`rutilium --type=renderer`). Il se
/// termine quand le navigateur ferme le canal.
pub(crate) fn run() -> ExitCode {
    // Avant tout contenu : le processus renonce à ce dont il n'a pas besoin.
    let refused = rutilium_sandbox::harden();
    if !refused.is_empty() {
        eprintln!(
            "renderer process: protections refused by the system: {}",
            refused.join(", ")
        );
    }
    let (sender, receiver) = connect_to_parent::<FromRenderer, ToRenderer>();
    let link = LINK.get_or_init(|| Link {
        sender,
        state: Mutex::new(LinkState {
            receiver,
            backlog: VecDeque::new(),
            next_id: 0,
        }),
    });
    let mut renderer = Renderer {
        link,
        text: TextContext::new(),
        page: None,
        viewport: Viewport {
            width: 0.0,
            height: 0.0,
        },
        resources: ResourceSender::new(),
        known_scroll: HashMap::new(),
        sent_found: rutilium_content::FindStatus::default(),
        sent_focus: None,
        fetches: HashMap::new(),
        force_frame: false,
        sent_meta: (String::new(), String::new()),
        sent_wheel: 0,
        sent_frames: Vec::new(),
        frames_version: None,
    };
    match renderer.run() {
        // Le navigateur a fermé le canal : fin normale.
        Ok(()) | Err(ChannelError::Closed) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("renderer process: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resize(width: f32) -> ToRenderer {
        ToRenderer::Resize {
            width,
            height: 10.0,
        }
    }

    #[test]
    fn the_last_size_is_read_ahead_of_the_other_messages() {
        let hover = || ToRenderer::Hover { x: 1.0, y: 1.0 };
        let load = ToRenderer::Load {
            url: String::new(),
            post: None,
            width: 7.0,
            height: 7.0,
        };
        let mut messages = VecDeque::from([resize(1.0), hover(), resize(2.0), load, resize(3.0)]);
        assert_eq!(last_size(&mut messages), Some((2.0, 10.0)));
        // What follows the load is for the page it brings.
        assert!(matches!(
            messages.make_contiguous(),
            [
                ToRenderer::Hover { .. },
                ToRenderer::Load { .. },
                ToRenderer::Resize { .. }
            ]
        ));
        assert_eq!(last_size(&mut messages), None);
        assert_eq!(messages.len(), 3);
    }
}
