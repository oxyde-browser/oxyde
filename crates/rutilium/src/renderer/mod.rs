//! Processus de rendu : une page par processus, à l'écart du navigateur.
//!
//! - [`protocol`] : les messages échangés ;
//! - [`child`] : le processus de rendu lui-même (`rutilium --type=renderer`) ;
//! - [`host`] : côté navigateur, la page d'un onglet et son processus.
//!
//! Le processus de rendu est lancé dans le bac à sable d'`rutilium_sandbox`
//! (`--no-sandbox` y renonce, pour le diagnostic).
//!
//! Un processus de rendu est voué à un site : une navigation vers un autre
//! site passe par un processus neuf, et le navigateur ne sert à un
//! processus que les cookies et les ressources de son site.
//!
//! Frames follow the same rule: a frame of the page's site is loaded in
//! the page's process, where the script engine keeps the origins apart; a
//! frame of another site gets a process of its own, locked to its site
//! like any other, whose page is told that it is embedded. The two pages
//! only exchange messages (`postMessage`), which the browser carries after
//! checking that each process speaks for its own site and that the
//! message is meant for the site of the process that receives it.
//! `--cross-site-frames` loads those frames in the page's process
//! instead, to measure what real sites need: the process then asks for
//! resources on behalf of other sites, without their cookies.
//!
//! The picture of such a frame is put in its page's by the browser: the
//! page's picture only keeps the place, and the size, of the frame.
//!
//! The browser also decides, from the page's picture, which frame is
//! under the pointer, and sends that frame's process the click, the wheel
//! and then the keyboard: the page's process is not asked.
//!
//! LIMITES CONNUES : a frame of another site takes no text selection,
//! context menu or find in page yet, the frames of its own document stay empty, and it has no
//! cookies at all until they can be kept apart for each embedding site ; deux onglets du
//! même site ont chacun leur processus ; la
//! lecture de l'arbre d'accessibilité d'une page distante n'est pas faite.

use std::sync::atomic::{AtomicBool, Ordering};

use url::Url;

pub(crate) mod child;
pub(crate) mod host;
pub(crate) mod protocol;

/// True once `--cross-site-frames` was given.
static CROSS_SITE_FRAMES: AtomicBool = AtomicBool::new(false);

/// Also loads the frames of another site than their page
/// (`--cross-site-frames`), in the process of the page. Off by default:
/// between such a frame and its page, only the script engine stands.
pub(crate) fn allow_cross_site_frames() {
    CROSS_SITE_FRAMES.store(true, Ordering::Relaxed);
}

/// True if frames of another site than their page are loaded.
pub(crate) fn cross_site_frames() -> bool {
    CROSS_SITE_FRAMES.load(Ordering::Relaxed)
}

/// Which frames of another origin a page may load: those of its site, the
/// unit a renderer process is locked to.
pub(crate) fn frame_allowed(frame: &Url, page: &Url) -> bool {
    sagenite::same_site(frame, page) || cross_site_frames()
}
