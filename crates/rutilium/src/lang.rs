//! Language of the texts built away from the window.
//!
//! The window is told its language on every frame (`ChromeState::lang`).
//! Error pages are another matter: their text is written wherever a load
//! fails, on loading threads and in renderer processes, far from the
//! settings. Those places read the language from here. The browser sets it
//! at startup and whenever the setting changes; a renderer process receives
//! it on its command line ([`ARGUMENT`]), so a renderer launched before a
//! change keeps the previous language until its tab is reloaded in a new
//! process.

use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) use rutilium_ui::Lang;

/// Prefix of the renderer argument that carries the language.
pub(crate) const ARGUMENT: &str = "--lang=";

/// True when the language is French; English otherwise.
static FRENCH: AtomicBool = AtomicBool::new(false);

/// Sets the language of the texts built from now on.
pub(crate) fn set(lang: Lang) {
    FRENCH.store(lang == Lang::Fr, Ordering::Relaxed);
}

/// The language set last; English until [`set`] is called.
pub(crate) fn current() -> Lang {
    if FRENCH.load(Ordering::Relaxed) {
        Lang::Fr
    } else {
        Lang::En
    }
}

/// The text for the current language.
pub(crate) fn tr(en: &'static str, fr: &'static str) -> &'static str {
    current().pick(en, fr)
}

/// The renderer argument for the current language.
pub(crate) fn argument() -> String {
    format!("{ARGUMENT}{}", current().code())
}
