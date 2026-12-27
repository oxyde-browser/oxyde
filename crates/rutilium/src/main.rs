//! Rutilium, navigateur web écrit en Rust.
//!
//! ```text
//! rutilium [ADRESSE] [--split ADRESSE] [--pin ADRESSE]...
//!         ouvre la fenêtre du navigateur ; --split ouvre un second volet,
//!         --pin ouvre un onglet épinglé (répétable)
//! rutilium --screenshot SORTIE.png [--size LxH] [--page-only] [ADRESSE] [--split …] [--pin …]
//!         rend la fenêtre (ou la page seule) dans un fichier
//! rutilium --dump-dom ADRESSE
//!         affiche l'arbre DOM (format html5lib)
//! rutilium --diagnostic DOSSIER [--screenshot SORTIE.png --page-only] ADRESSE
//!         charge la page et range dans DOSSIER de quoi comprendre un
//!         défaut : requêtes et réponses reçues, console, erreurs de script
//!         même rattrapées, arbre DOM final
//! rutilium --replay DOSSIER …
//!         replays offline a page recorded by --diagnostic: every request
//!         is answered from DOSSIER instead of the network
//! rutilium --profile DOSSIER …
//!         range la session, l'historique et les favoris dans DOSSIER plutôt
//!         que dans le profil de l'utilisateur
//! rutilium --no-profile …
//!         ne lit ni n'écrit aucun profil
//! rutilium --private …
//!         navigation privée : ni session, ni historique ; seuls les favoris
//!         ajoutés rejoignent le profil
//! rutilium --screen history|bookmarks|settings|palette …
//!         ouvre l'historique, les favoris, les paramètres ou la palette
//! rutilium --find TEXTE …
//!         ouvre la barre de recherche dans la page sur TEXTE
//! rutilium --find-step N …
//!         with --screenshot --page-only --multi-process and --find: steps N
//!         times to the next occurrence (to the previous one if N is
//!         negative) before the capture, and prints the progress and where
//!         the window is scrolled
//! rutilium --settle-time SECONDES …
//!         with --screenshot --page-only, --dump-dom or --diagnostic: virtual
//!         time granted to the page's timers before the rendering (default 2)
//! rutilium --single-process …
//!         garde toutes les pages dans le processus du navigateur
//! rutilium --no-sandbox …
//!         lance les processus de rendu hors du bac à sable (diagnostic)
//! rutilium --cross-site-frames …
//!         also loads the frames of another site than their page, inside
//!         the page's process (off by default: gives up site isolation for
//!         those frames; for measurements only)
//! rutilium --screenshot SORTIE.png --page-only --multi-process ADRESSE
//!         rend la page dans un processus de rendu, comme le fait la fenêtre
//! rutilium --input GESTURE …
//!         with --screenshot --page-only --multi-process: once the page is
//!         stable, acts on it as a user would, then renders it; GESTURE is
//!         click:X,Y, move:X,Y, wheel:X,Y,DY or key:KEY, at a point of the page's
//!         window; select:X,Y,X2,Y2 drags a text selection, word:X,Y selects
//!         a word, context:X,Y asks the context menu, edit:copy and
//!         edit:select-all are its entries, paste:TEXT pastes; what the
//!         context menu would offer and what was copied are printed; may be
//!         given several times, played in order
//! ```
//!
//! `rutilium --type=renderer` et `rutilium --type=network` sont réservés au
//! navigateur : c'est ainsi qu'il lance les processus de rendu de ses
//! onglets et son processus réseau.

mod a11y;
mod app;
mod browser;
mod diagnostic;
mod frame;
mod lang;
mod loader;
mod network;
mod renderer;
mod replay;

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use brookite::Viewport;
use rutilium_content::Url;
use rutilium_gpu::{Gpu, GpuScene, Transform, append_scrolled};
use rutilium_storage::Profile;
use rutilium_text::TextContext;
use rutilium_ui::{LibrarySection, theme};

use crate::browser::Browser;
use crate::renderer::host::{PageHost, RemotePage};
use crate::renderer::protocol::{EditAction, MouseKind, SelectGesture};

struct Args {
    target: Option<String>,
    split: Option<String>,
    pinned: Vec<String>,
    screenshot: Option<PathBuf>,
    page_only: bool,
    dump_dom: bool,
    /// Dossier du diagnostic, s'il est demandé.
    diagnostic: Option<PathBuf>,
    /// Affiche le rapport de couverture du DOM et quitte.
    dom_coverage: bool,
    /// Garde toutes les pages dans le processus du navigateur.
    single_process: bool,
    /// Capture : rend la page dans un processus de rendu.
    multi_process: bool,
    size: (u32, u32),
    /// Dossier du profil, s'il est imposé.
    profile: Option<PathBuf>,
    /// Aucun profil : rien n'est lu ni conservé.
    no_profile: bool,
    /// Rubrique de la bibliothèque à ouvrir au lancement.
    screen: Option<LibrarySection>,
    /// Ouvrir l'écran Paramètres au lancement.
    settings: bool,
    /// Ouvrir la palette de commandes au lancement.
    palette: bool,
    /// Fenêtre de navigation privée.
    private: bool,
    /// Texte à chercher dans la page au lancement.
    find: Option<String>,
    /// Steps to play after the search, for a capture: forward if positive.
    find_steps: i32,
    /// Afficher le premier lancement.
    welcome: bool,
    /// Gestures to play on the page before a capture.
    inputs: Vec<Gesture>,
}

/// What a user does to a page, for `--input`.
#[derive(Clone, Debug, PartialEq)]
enum Gesture {
    /// A click at a point of the page's window: the button pressed and
    /// released there, then the click.
    Click(f32, f32),
    /// The pointer moved to a point of the page's window.
    Move(f32, f32),
    /// The wheel turned down by so many pixels at a point.
    Wheel(f32, f32, f32),
    /// A key pressed and released.
    Key(String),
    /// A text selection dragged from a point to another.
    Select(f32, f32, f32, f32),
    /// A double click: the word at a point is selected.
    Word(f32, f32),
    /// The context menu asked at a point.
    Context(f32, f32),
    /// An entry of the context menu: copy, or select all.
    Edit(EditAction),
    /// A text pasted where the keyboard is.
    Paste(String),
}

impl Gesture {
    /// Reads `click:X,Y`, `move:X,Y`, `wheel:X,Y,DY` or `key:KEY`.
    fn parse(text: &str) -> Option<Self> {
        let (kind, value) = text.split_once(':')?;
        let numbers = || -> Option<Vec<f32>> {
            value
                .split(',')
                .map(|part| part.trim().parse::<f32>().ok().filter(|n| n.is_finite()))
                .collect()
        };
        match kind {
            "click" => match numbers()?.as_slice() {
                [x, y] => Some(Self::Click(*x, *y)),
                _ => None,
            },
            "move" => match numbers()?.as_slice() {
                [x, y] => Some(Self::Move(*x, *y)),
                _ => None,
            },
            "wheel" => match numbers()?.as_slice() {
                [x, y, dy] => Some(Self::Wheel(*x, *y, *dy)),
                _ => None,
            },
            "key" if !value.is_empty() => Some(Self::Key(value.to_owned())),
            "select" => match numbers()?.as_slice() {
                [x, y, to_x, to_y] => Some(Self::Select(*x, *y, *to_x, *to_y)),
                _ => None,
            },
            "word" => match numbers()?.as_slice() {
                [x, y] => Some(Self::Word(*x, *y)),
                _ => None,
            },
            "context" => match numbers()?.as_slice() {
                [x, y] => Some(Self::Context(*x, *y)),
                _ => None,
            },
            "edit" => match value {
                "copy" => Some(Self::Edit(EditAction::Copy)),
                "select-all" => Some(Self::Edit(EditAction::SelectAll)),
                _ => None,
            },
            "paste" if !value.is_empty() => Some(Self::Paste(value.to_owned())),
            _ => None,
        }
    }

    /// Plays the gesture on `page`.
    fn play(&self, page: &mut PageHost) {
        match self {
            Self::Click(x, y) => {
                let input = rutilium_content::MouseInput {
                    x: *x,
                    y: *y,
                    detail: 1,
                    ..Default::default()
                };
                page.mouse(MouseKind::Down, &input);
                page.mouse(MouseKind::Up, &input);
                page.click(*x, *y);
            }
            Self::Move(x, y) => {
                let input = rutilium_content::MouseInput {
                    x: *x,
                    y: *y,
                    ..Default::default()
                };
                page.mouse(MouseKind::Move, &input);
            }
            Self::Wheel(x, y, dy) => {
                let input = rutilium_content::MouseInput {
                    x: *x,
                    y: *y,
                    ..Default::default()
                };
                page.wheel(&input, 0.0, *dy);
            }
            Self::Select(x, y, to_x, to_y) => {
                page.select(SelectGesture::Start, *x, *y);
                page.select(SelectGesture::Extend, *to_x, *to_y);
            }
            Self::Word(x, y) => {
                page.select(SelectGesture::Word, *x, *y);
            }
            Self::Context(x, y) => {
                page.context_at(*x, *y);
            }
            Self::Edit(action) => {
                page.edit(*action);
            }
            Self::Paste(text) => {
                page.paste(text);
            }
            Self::Key(key) => {
                // `Ctrl+c`: the key with the control key held.
                let (ctrl, key) = match key.strip_prefix("Ctrl+") {
                    Some(key) if !key.is_empty() => (true, key),
                    _ => (false, key.as_str()),
                };
                for down in [true, false] {
                    page.key_event(
                        down,
                        &rutilium_content::KeyInput {
                            key,
                            code: key,
                            ctrl,
                            shift: false,
                            alt: false,
                            meta: false,
                            repeat: false,
                        },
                    );
                }
            }
        }
    }
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        target: None,
        split: None,
        pinned: Vec::new(),
        screenshot: None,
        page_only: false,
        dump_dom: false,
        diagnostic: None,
        dom_coverage: false,
        single_process: false,
        multi_process: false,
        size: (1440, 900),
        profile: None,
        no_profile: false,
        screen: None,
        settings: false,
        palette: false,
        private: false,
        find: None,
        find_steps: 0,
        welcome: false,
        inputs: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--screenshot" => {
                let path = it.next().context("--screenshot expects a file path")?;
                args.screenshot = Some(PathBuf::from(path));
            }
            "--split" => args.split = Some(it.next().context("--split expects an address")?),
            "--pin" => args
                .pinned
                .push(it.next().context("--pin expects an address")?),
            "--profile" => {
                let dir = it.next().context("--profile expects a folder")?;
                args.profile = Some(PathBuf::from(dir));
            }
            "--no-profile" => args.no_profile = true,
            "--private" => args.private = true,
            "--find" => args.find = Some(it.next().context("--find expects a text")?),
            "--find-step" => {
                args.find_steps = it
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|steps: &i32| steps.unsigned_abs() <= 64)
                    .context("--find-step expects a number of steps, 64 at most")?;
            }
            "--screen" => match it.next().as_deref() {
                Some("history" | "historique") => args.screen = Some(LibrarySection::History),
                Some("bookmarks" | "favoris") => args.screen = Some(LibrarySection::Bookmarks),
                Some("settings" | "parametres") => args.settings = true,
                Some("palette") => args.palette = true,
                Some("welcome" | "accueil") => args.welcome = true,
                _ => bail!(
                    "--screen expects 'history', 'bookmarks', 'settings', 'palette' or 'welcome'"
                ),
            },
            "--page-only" => args.page_only = true,
            "--dump-dom" => args.dump_dom = true,
            "--replay" => {
                let dir = it.next().context("--replay expects a folder")?;
                crate::replay::enable(Path::new(&dir))
                    .with_context(|| format!("enregistrement {dir} illisible"))?;
            }
            "--diagnostic" => {
                let dir = it.next().context("--diagnostic expects a folder")?;
                args.diagnostic = Some(PathBuf::from(dir));
            }
            "--dom-coverage" => args.dom_coverage = true,
            "--single-process" => args.single_process = true,
            "--multi-process" => args.multi_process = true,
            "--no-sandbox" => renderer::host::disable_sandbox(),
            "--cross-site-frames" => renderer::allow_cross_site_frames(),
            "--input" => {
                let value = it.next().context("--input expects a gesture")?;
                let gesture = Gesture::parse(&value).context(
                    "--input expects click:X,Y, move:X,Y, wheel:X,Y,DY, key:KEY, \
                         select:X,Y,X2,Y2, word:X,Y, context:X,Y, edit:copy, edit:select-all \
                         or paste:TEXT",
                )?;
                if args.inputs.len() >= 64 {
                    bail!("--input: at most 64 gestures");
                }
                args.inputs.push(gesture);
            }
            "--settle-time" => {
                let value = it.next().context("--settle-time expects SECONDS")?;
                let seconds: u64 = value.parse().context("--settle-time: invalid SECONDS")?;
                if !(1..=120).contains(&seconds) {
                    bail!("--settle-time expects between 1 and 120 seconds");
                }
                loader::set_settle_time(std::time::Duration::from_secs(seconds));
            }
            "--size" => {
                let value = it.next().context("--size attend LARGEURxHAUTEUR")?;
                let (w, h) = value
                    .split_once('x')
                    .context("--size attend LARGEURxHAUTEUR")?;
                args.size = (
                    w.parse().context("invalid width")?,
                    h.parse().context("invalid height")?,
                );
            }
            other if other.starts_with("--") => bail!("unknown option: {other}"),
            _ => args.target = Some(arg),
        }
    }
    Ok(args)
}

/// Navigateur dans l'état demandé par la ligne de commande. `deferred` :
/// les pages du web ne sont pas chargées ici ; leurs onglets attendent que
/// la boucle d'événements les confie à des processus de rendu.
fn open_browser(args: &Args, deferred: bool) -> Browser {
    let open = |input: &str| {
        if deferred {
            loader::placeholder(input)
        } else {
            loader::load_input(input)
        }
    };
    let target = args.target.as_deref().unwrap_or("about:newtab");
    let mut browser = Browser::new(open(target));
    for address in &args.pinned {
        browser.open_pinned(open(address));
    }
    if let Some(second) = &args.split {
        browser.open_in_split(open(second));
    }
    browser
}

fn write_png(output: &Path, (width, height): (u32, u32), pixels: &[u8]) -> Result<()> {
    let file = std::fs::File::create(output)
        .with_context(|| format!("cannot create {}", output.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

/// Rend hors écran la fenêtre du navigateur (ou la page seule) et l'écrit en PNG.
fn screenshot(args: &Args, output: &Path) -> Result<()> {
    let (width, height) = args.size;
    #[expect(
        clippy::cast_precision_loss,
        reason = "tailles d'écran petites devant 2^24"
    )]
    let (w, h) = (width as f32, height as f32);
    let mut text = TextContext::new();
    let mut scene = GpuScene::new();
    // Les scripts de la page voient la taille de la fenêtre dès le chargement.
    loader::set_viewport_hint(w, h);
    let clear = if args.page_only && args.multi_process {
        network::use_process();
        let input = args.target.as_deref().unwrap_or("about:newtab");
        let url = loader::resolve_input(input)
            .map_err(|error| anyhow::anyhow!("{} : {}", error.title, error.detail))?;
        let page = remote_page(
            url,
            &mut text,
            (w, h),
            args.find.as_deref(),
            args.find_steps,
            &args.inputs,
        )?;
        let mut page = page;
        if let Some(info) = page.take_context() {
            eprintln!(
                "context: link {:?}, selection {}, editable {}, prevented {}",
                info.link.as_ref().map(url::Url::as_str),
                info.selection,
                info.editable,
                info.prevented
            );
        }
        if let Some(text) = page.take_copied() {
            eprintln!("copied: {text:?}");
        }
        if args.find_steps != 0 {
            let found = page.find_status();
            let (scroll_x, scroll_y) = page.scroll_offset();
            eprintln!(
                "find: {} of {}, window scrolled to {scroll_x:.0},{scroll_y:.0}",
                found.current, found.count
            );
        }
        let (scroll_x, scroll_y) = page.scroll_offset();
        append_scrolled(
            &mut scene,
            page.display_list(),
            Transform::translate((-f64::from(scroll_x), -f64::from(scroll_y))),
            &|id| page.scroll_of(id),
        );
        page.background()
    } else if args.page_only {
        let loaded = loader::load_input(args.target.as_deref().unwrap_or("about:newtab"));
        // Sans l'interface, l'écran d'erreur n'est pas dessiné : l'échec est dit ici.
        if let Some(error) = &loaded.error {
            eprintln!(
                "load failed: {} — {} ({})",
                error.title, error.detail, error.code
            );
            diagnostic::note(&format!(
                "load failed: {} — {} ({})",
                error.title, error.detail, error.code
            ));
        }
        let mut loaded = loaded;
        loader::settle(&mut loaded);
        let mut page = loaded.page;
        diagnostic::write_dom(&page.document().dump());
        let before = std::time::Instant::now();
        page.update(
            &mut text,
            Viewport {
                width: w,
                height: h,
            },
        );
        loader::journal("style et mise en page", before);
        if let Some(query) = &args.find {
            page.find(query);
        }
        // Une capture montre la page telle que ses scripts l'ont fait défiler.
        let (scroll_x, scroll_y) = page.scroll_offset();
        append_scrolled(
            &mut scene,
            page.display_list(),
            Transform::translate((-f64::from(scroll_x), -f64::from(scroll_y))),
            &|id| page.scroll_of(id),
        );
        page.background()
    } else {
        // The language of the profile, before the page loads: a failed load
        // writes its error page in it.
        if let Some(dir) = &args.profile
            && let Ok(profile) = Profile::open(dir)
        {
            lang::set(Browser::language_of(&profile.load_settings()));
        }
        let mut browser = open_browser(args, false);
        // Avec `--profile`, la capture montre l'historique et les favoris du
        // profil ; elle n'y écrit rien.
        if let Some(dir) = &args.profile
            && let Ok(profile) = Profile::open(dir)
        {
            browser.history = profile.load_history();
            browser.bookmarks = profile.load_bookmarks();
            browser.settings = profile.load_settings();
        }
        if args.private {
            browser.set_private();
        }
        if args.welcome {
            browser.start_onboarding(import_sources());
        }
        if let Some(section) = args.screen {
            browser.open_screen(section);
        }
        if args.settings {
            browser.open_settings();
        }
        if args.palette {
            browser.open_palette();
        }
        if let Some(text) = &args.find {
            browser.find_text(text);
        }
        frame::compose(&mut browser, &mut text, &mut scene, w, h, 1.0);
        // L'interface est dessinée avant la mise en page des pages : une
        // seconde passe montre le compte des occurrences cherchées.
        if args.find.is_some() {
            frame::compose(&mut browser, &mut text, &mut scene, w, h, 1.0);
        }
        theme::WINDOW
    };
    let pixels = Gpu::new().render_to_rgba(&scene, width, height, clear)?;
    write_png(output, args.size, &pixels)
}

/// Fait charger `url` par un processus de rendu et attend que la page soit
/// stable : chargée, puis sans nouvelle image pendant un court instant.
fn remote_page(
    url: Url,
    text: &mut TextContext,
    viewport: (f32, f32),
    mut find: Option<&str>,
    mut find_steps: i32,
    inputs: &[Gesture],
) -> Result<PageHost> {
    /// Time the page is given after a gesture before the next one, or
    /// before it is rendered: a gesture need not change what is shown.
    const AFTER_GESTURE: Duration = Duration::from_millis(700);
    let mut inputs = inputs.iter();
    let mut resume: Option<Instant> = None;
    /// Durée sans nouvelle image après laquelle la page est tenue pour stable.
    const QUIET: Duration = Duration::from_millis(300);
    /// Attente maximale.
    const LIMIT: Duration = Duration::from_secs(60);
    /// Time a committed page is given, once it asks the network for
    /// nothing more, before it may be taken for settled, so that its
    /// timers set up to two seconds ahead fire: what `loader::settle`
    /// grants in virtual time, in real time here. Counted from the last
    /// request and not from the commit: a slow page is still at work on
    /// its answers two seconds after its document came.
    const SETTLE: Duration = Duration::from_secs(2);
    /// Time after which a committed page that never falls quiet is taken
    /// as it is: one that animates, holds a frame that does, or asks the
    /// network without end, would never be rendered.
    const RESTLESS: Duration = Duration::from_secs(15);
    /// Script navigations followed before the page is rendered as it is.
    const MAX_HOPS: usize = 5;
    let (wake, woken) = std::sync::mpsc::channel::<()>();
    let spawn = |url: Url, post: Option<rutilium_content::FormPost>| -> Result<PageHost> {
        let wake = wake.clone();
        let remote = RemotePage::spawn(url, post, viewport, move || {
            // Le récepteur disparaît avec la capture : rien à réveiller alors.
            let _ = wake.send(());
        })
        .context("cannot launch the renderer process")?;
        if !remote.is_sandboxed() {
            eprintln!("renderer process outside the sandbox");
        }
        Ok(PageHost::Remote(Box::new(remote)))
    };
    let mut page = spawn(url, None)?;
    let mut hops = 0;
    let mut committed_at = None;
    let size = Viewport {
        width: viewport.0,
        height: viewport.1,
    };
    let started = Instant::now();
    let mut committed = false;
    let mut painted = false;
    let mut fetched_at = Instant::now();
    let mut fetched = 0;
    loop {
        let timed_out = woken.recv_timeout(QUIET).is_err();
        page.tick(Instant::now());
        painted |= page.update(text, size);
        if let Some(remote) = page.remote_mut() {
            if remote.is_crashed() {
                bail!("the renderer process stopped");
            }
            let count = remote.fetched();
            if remote.is_fetching() || count != fetched {
                fetched = count;
                fetched_at = Instant::now();
            }
            for commit in remote.take_commits() {
                if let Some(error) = commit.error {
                    bail!("{} : {}", error.title, error.detail);
                }
                committed = true;
                // The picture of this document may have come with its
                // commit, before this loop looked at either.
                painted = remote.is_shown();
                if committed_at.is_none() {
                    committed_at = Some(Instant::now());
                    // The wait counts from the commit at the earliest.
                    fetched_at = Instant::now();
                }
            }
        }
        // A navigation asked by a script (`location.href = …`, a form it
        // submits) is followed, as `loader::settle` does: the last one wins.
        let next = page
            .take_navigations()
            .into_iter()
            .filter_map(|navigation| match navigation {
                rutilium_content::Navigation::Load { url, post, .. } => Some((url, post)),
                _ => None,
            })
            .next_back();
        if let Some((url, post)) = next
            && hops < MAX_HOPS
        {
            hops += 1;
            page = spawn(url, post)?;
            committed = false;
            painted = false;
            committed_at = None;
            continue;
        }
        let restless = committed_at.is_some_and(|at: Instant| at.elapsed() >= RESTLESS);
        let settled = committed_at.is_some() && fetched_at.elapsed() >= SETTLE;
        let rested = resume.is_none_or(|at| Instant::now() >= at);
        let quiet = (timed_out && settled) || restless;
        if committed && painted && quiet && rested {
            // The gestures asked for are played one by one on the stable
            // page; a navigation they start is followed above.
            if let Some(gesture) = inputs.next() {
                gesture.play(&mut page);
                resume = Some(Instant::now() + AFTER_GESTURE);
                continue;
            }
            // La page est stable : la recherche demandée part maintenant, et
            // la capture attend l'image qui porte son surlignage.
            if let Some(query) = find.take() {
                page.find(query);
                painted = false;
                continue;
            }
            // Then the steps asked for, one by one.
            if find_steps != 0 {
                page.find_step(find_steps > 0);
                find_steps -= find_steps.signum();
                resume = Some(Instant::now() + AFTER_GESTURE);
                continue;
            }
            return Ok(page);
        }
        if started.elapsed() > LIMIT {
            bail!(
                "the renderer process displayed nothing in {} s",
                LIMIT.as_secs()
            );
        }
    }
}

/// Taille maximale d'un fichier de favoris à importer.
const MAX_IMPORT: u64 = 32 * 1024 * 1024;

/// Navigateurs installés dont les favoris peuvent être importés : nom,
/// fichier de favoris du profil par défaut.
fn import_sources() -> Vec<(String, PathBuf)> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        ("Chrome", "Google/Chrome/User Data/Default/Bookmarks"),
        ("Edge", "Microsoft/Edge/User Data/Default/Bookmarks"),
    ]
    .into_iter()
    .map(|(name, path)| (name.to_owned(), local.join(path)))
    .filter(|(_, file)| file.is_file())
    .collect()
}

/// Favoris (adresse, titre) du fichier `file` de Chrome ou d'Edge ; aucun
/// s'il est illisible ou démesuré.
pub(crate) fn import_bookmarks(file: &Path) -> Vec<(String, String)> {
    let small = std::fs::metadata(file).is_ok_and(|metadata| metadata.len() <= MAX_IMPORT);
    if !small {
        return Vec::new();
    }
    std::fs::read_to_string(file)
        .map(|json| rutilium_storage::chromium_bookmarks(&json))
        .unwrap_or_default()
}

/// Profil de la fenêtre : celui de `--profile`, sinon celui de
/// l'utilisateur ; aucun avec `--no-profile` ou si son dossier ne peut pas
/// être créé.
///
/// Le profil de l'utilisateur reprend, à sa première ouverture, celui que
/// le navigateur tenait sous son ancien nom (voir [`Profile::adopt`]). Si la
/// reprise échoue, la fenêtre s'ouvre sans profil, comme avec
/// `--no-profile` : rien ne s'écrit ni dans l'ancien dossier, qui doit
/// rester tel quel, ni dans le nouveau, ce qui empêcherait de la retenter
/// au lancement suivant.
fn open_profile(args: &Args) -> Option<Profile> {
    if args.no_profile {
        return None;
    }
    let dir = args.profile.clone().or_else(Profile::default_dir)?;
    let profile = match Profile::open(&dir) {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("profil indisponible ({}) : {error}", dir.display());
            return None;
        }
    };
    if args.profile.is_none()
        && let Some(old) = Profile::legacy_default_dir()
        && let Err(error) = profile.adopt(&old)
    {
        eprintln!(
            "cannot take over the old profile ({}): {error}; window opened without a profile",
            old.display()
        );
        return None;
    }
    Some(profile)
}

fn main() -> Result<ExitCode> {
    // Processus de rendu ou processus réseau : lancé par le navigateur, il
    // ne lit rien d'autre de sa ligne de commande.
    rutilium_content::set_frame_filter(renderer::frame_allowed);
    match std::env::args().nth(1).as_deref() {
        Some("--type=renderer") => {
            if std::env::args().any(|arg| arg == "--cross-site-frames") {
                renderer::allow_cross_site_frames();
            }
            // The browser hands over the language of the error pages.
            if let Some(code) = std::env::args()
                .nth(2)
                .as_deref()
                .and_then(|argument| argument.strip_prefix(lang::ARGUMENT))
            {
                lang::set(lang::Lang::from_code(code));
            }
            return Ok(renderer::child::run());
        }
        Some("--type=network") => return Ok(network::run()),
        _ => {}
    }
    run().map(|()| ExitCode::SUCCESS)
}

fn run() -> Result<()> {
    let args = parse_args()?;
    if args.dom_coverage {
        #[expect(clippy::print_stdout, reason = "sortie demandée par --dom-coverage")]
        {
            print!("{}", rutilium_content::dom_coverage_report());
        }
        return Ok(());
    }
    if let Some(dir) = &args.diagnostic {
        diagnostic::enable(dir)
            .with_context(|| format!("diagnostic folder {} cannot be used", dir.display()))?;
        // Sans capture, le diagnostic charge la page lui-même.
        if args.screenshot.is_none() && !args.dump_dom {
            let mut loaded = loader::load_input(args.target.as_deref().unwrap_or("about:newtab"));
            if let Some(error) = &loaded.error {
                diagnostic::note(&format!(
                    "load failed: {} — {} ({})",
                    error.title, error.detail, error.code
                ));
            }
            loader::settle(&mut loaded);
            diagnostic::write_dom(&loaded.page.document().dump());
            return Ok(());
        }
    }
    if args.dump_dom {
        let mut loaded = loader::load_input(args.target.as_deref().unwrap_or("about:newtab"));
        loader::settle(&mut loaded);
        diagnostic::write_dom(&loaded.page.document().dump());
        #[expect(clippy::print_stdout, reason = "sortie demandée par --dump-dom")]
        {
            print!("{}", loaded.page.document().dump());
        }
        return Ok(());
    }
    if let Some(output) = &args.screenshot {
        return screenshot(&args, output);
    }
    let multi_process = !args.single_process;
    if multi_process {
        network::use_process();
    }
    let profile = open_profile(&args);
    let settings = profile
        .as_ref()
        .map(Profile::load_settings)
        .unwrap_or_default();
    // Before the first page loads: a failed load writes its error page in
    // this language.
    lang::set(Browser::language_of(&settings));
    let session = profile
        .as_ref()
        .filter(|_| !args.private && settings.flag(browser::KEY_RESTORE, true))
        .map(Profile::load_session);
    let restored = session.as_ref().and_then(Browser::from_session);
    let mut browser = match restored {
        // Une session attend : elle revient, et les adresses de la ligne de
        // commande s'y ajoutent.
        Some(mut browser) => {
            let open = |input: &str| {
                if multi_process {
                    loader::placeholder(input)
                } else {
                    loader::load_input(input)
                }
            };
            for address in &args.pinned {
                browser.open_pinned(open(address));
            }
            if let Some(target) = &args.target {
                browser.open_active(open(target));
            }
            if let Some(second) = &args.split {
                browser.open_in_split(open(second));
            }
            browser
        }
        None => {
            let mut browser = open_browser(&args, multi_process);
            // Une session sans onglet ouvert garde ses onglets fermés :
            // sans cela ils seraient effacés au premier enregistrement.
            if let Some(session) = &session {
                browser.restore_closed(session);
            }
            browser
        }
    };
    if let Some(profile) = &profile {
        // Une fenêtre privée ne lit pas l'historique : elle n'y écrira pas.
        if !args.private {
            browser.history = profile.load_history();
        }
        browser.bookmarks = profile.load_bookmarks();
    }
    // Premier lancement sur ce profil : l'accueil, une seule fois.
    let welcome = args.welcome
        || (profile.is_some() && !args.private && !settings.flag(browser::KEY_WELCOME, false));
    browser.settings = settings;
    if args.private {
        browser.set_private();
    }
    if welcome {
        browser.start_onboarding(import_sources());
    }
    if let Some(section) = args.screen {
        browser.open_screen(section);
    }
    if args.settings {
        browser.open_settings();
    }
    if args.palette {
        browser.open_palette();
    }
    if let Some(text) = &args.find {
        browser.find_text(text);
    }
    app::run(browser, multi_process, profile)
}

#[cfg(test)]
mod gesture_tests {
    use super::Gesture;

    #[test]
    fn a_gesture_is_read_from_its_text() {
        assert_eq!(
            Gesture::parse("click:45,55"),
            Some(Gesture::Click(45.0, 55.0))
        );
        assert_eq!(
            Gesture::parse("move:45,55"),
            Some(Gesture::Move(45.0, 55.0))
        );
        assert_eq!(
            Gesture::parse("wheel:100, 100, -380"),
            Some(Gesture::Wheel(100.0, 100.0, -380.0))
        );
        assert_eq!(
            Gesture::parse("key:Enter"),
            Some(Gesture::Key("Enter".to_owned()))
        );
        assert_eq!(
            Gesture::parse("select:5,10,100,30"),
            Some(Gesture::Select(5.0, 10.0, 100.0, 30.0))
        );
        assert_eq!(Gesture::parse("word:5,10"), Some(Gesture::Word(5.0, 10.0)));
        assert_eq!(
            Gesture::parse("context:5,10"),
            Some(Gesture::Context(5.0, 10.0))
        );
        assert_eq!(
            Gesture::parse("edit:copy"),
            Some(Gesture::Edit(crate::renderer::protocol::EditAction::Copy))
        );
        assert_eq!(
            Gesture::parse("edit:select-all"),
            Some(Gesture::Edit(
                crate::renderer::protocol::EditAction::SelectAll
            ))
        );
        assert_eq!(
            Gesture::parse("paste:a:b"),
            Some(Gesture::Paste("a:b".to_owned()))
        );
        for wrong in ["select:1,2,3", "word:1", "context:", "edit:cut", "paste:"] {
            assert_eq!(Gesture::parse(wrong), None, "{wrong}");
        }
        for wrong in [
            "click:1",
            "click:1,2,3",
            "move:1",
            "click:a,b",
            "wheel:1,2",
            "key:",
            "tap:1,2",
            "click",
            "click:NaN,1",
            "wheel:1,2,inf",
        ] {
            assert_eq!(Gesture::parse(wrong), None, "{wrong}");
        }
    }
}
