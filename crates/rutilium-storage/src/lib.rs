//! Profil de Rutilium sur disque : session, historique, favoris et réglages.
//!
//! Un [`Profile`] est un dossier ; chaque sorte de donnée y a son fichier
//! texte (voir le module `record` pour le format). Les modèles
//! ([`Session`], [`History`], [`Bookmarks`], [`Settings`]) vivent en mémoire
//! et ne touchent pas au disque : c'est le profil qui les lit et les écrit.
//!
//! Un fichier est remplacé d'un coup (écriture à côté, puis renommage) : une
//! coupure de courant laisse l'ancien ou le nouveau, jamais un mélange. Seul
//! l'historique est allongé sur place ; une dernière ligne tronquée y est
//! ignorée à la lecture.
//!
//! LIMITES : rien n'empêche deux navigateurs d'ouvrir le même profil, le
//! dernier qui écrit l'emporte ; les fichiers ne sont pas chiffrés.

mod bookmarks;
mod history;
mod import;
mod record;
mod session;
mod settings;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use bookmarks::{Bookmark, Bookmarks};
pub use history::{History, Visit};
pub use import::chromium_bookmarks;
pub use session::{Session, SessionTab};
pub use settings::Settings;

/// Taille maximale d'un fichier du profil accepté à la lecture, en octets.
const MAX_FILE: u64 = 32 * 1024 * 1024;

const SESSION_FILE: &str = "session";
const HISTORY_FILE: &str = "historique";
const BOOKMARKS_FILE: &str = "favoris";
const SETTINGS_FILE: &str = "reglages";

/// Témoin d'une reprise en cours de mise en place (voir [`Profile::adopt`]) :
/// écrit avant le premier fichier, retiré après le dernier.
const ADOPTION_MARKER: &str = "reprise-en-cours";

/// Étape d'une reprise, signalée à son observateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdoptStep<'a> {
    /// Le fichier vient d'être copié à côté de sa place.
    Copied(&'a str),
    /// Le fichier va être mis en place.
    Placing(&'a str),
}

/// Observateur d'une reprise : une erreur l'interrompt.
type Observer<'a> = dyn FnMut(AdoptStep<'_>) -> io::Result<()> + 'a;

/// Tous les fichiers d'un profil.
const FILES: [&str; 4] = [SESSION_FILE, HISTORY_FILE, BOOKMARKS_FILE, SETTINGS_FILE];

/// Dossier du profil par défaut d'un projet nommé `name` (`lower` là où
/// l'usage veut des minuscules), si le système en désigne un.
fn default_dir_of(name: &str, lower: &str) -> Option<PathBuf> {
    let var = |variable: &str| {
        std::env::var_os(variable)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        Some(var("LOCALAPPDATA")?.join(name).join("Profil"))
    } else if cfg!(target_os = "macos") {
        Some(
            var("HOME")?
                .join("Library/Application Support")
                .join(name)
                .join("Profil"),
        )
    } else {
        let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?;
        Some(data.join(lower).join("profil"))
    }
}

/// Dossier d'un profil.
#[derive(Clone, Debug)]
pub struct Profile {
    dir: PathBuf,
}

impl Profile {
    /// Ouvre le profil rangé dans `dir`, en créant le dossier au besoin.
    ///
    /// # Errors
    /// Le dossier n'a pas pu être créé.
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// Dossier du profil par défaut de l'utilisateur, si le système en
    /// désigne un : `%LOCALAPPDATA%\Rutilium\Profil` sous Windows,
    /// `~/Library/Application Support/Rutilium/Profil` sous macOS,
    /// `$XDG_DATA_HOME/rutilium/profil` (ou `~/.local/share/rutilium/profil`)
    /// ailleurs.
    #[must_use]
    pub fn default_dir() -> Option<PathBuf> {
        default_dir_of("Rutilium", "rutilium")
    }

    /// Dossier qu'avait le profil par défaut quand le projet s'appelait
    /// Oxyde (`%LOCALAPPDATA%\Oxyde\Profil` sous Windows) : voir
    /// [`Profile::adopt`].
    #[must_use]
    pub fn legacy_default_dir() -> Option<PathBuf> {
        default_dir_of("Oxyde", "oxyde")
    }

    /// Reprend dans ce profil, s'il est encore vide, les fichiers du profil
    /// rangé dans `old` ; rend le nombre de fichiers repris.
    ///
    /// `old` n'est jamais modifié : ses fichiers sont lus, rien n'y est
    /// écrit ni supprimé. Rien n'est repris si ce profil a déjà l'un de ses
    /// fichiers, pour ne jamais écraser des données plus récentes, ni si
    /// `old` n'existe pas.
    ///
    /// La reprise se fait en deux temps. Les fichiers sont d'abord copiés à
    /// côté de leur place ; si une copie échoue, ou si `old` a changé
    /// pendant ce temps (un autre navigateur y écrit encore), les copies
    /// sont jetées et ce profil reste vide. Ils sont ensuite mis en place
    /// l'un après l'autre, entre l'écriture et le retrait d'un témoin : une
    /// mise en place interrompue se reconnaît au témoin, et l'appel suivant
    /// reprend tout depuis le début.
    ///
    /// # Errors
    /// La reprise n'a pas abouti. Ce profil ne doit pas servir tant qu'elle
    /// échoue : y écrire empêcherait de la retenter.
    pub fn adopt(&self, old: &Path) -> io::Result<usize> {
        self.adopt_observed(old, &mut |_| Ok(()))
    }

    /// [`Profile::adopt`], `observe` étant appelé à chaque étape : une
    /// erreur qu'il rend interrompt la reprise à cet endroit (pannes des
    /// tests).
    fn adopt_observed(&self, old: &Path, observe: &mut Observer<'_>) -> io::Result<usize> {
        let marker = self.dir.join(ADOPTION_MARKER);
        let interrupted = marker.exists();
        let in_use = FILES.iter().any(|name| self.dir.join(name).exists());
        if old == self.dir || (in_use && !interrupted) {
            return Ok(0);
        }
        let present: Vec<&str> = FILES
            .iter()
            .copied()
            .filter(|name| old.join(name).is_file())
            .collect();
        if present.is_empty() {
            return Ok(0);
        }
        if let Err(error) = self.stage(old, &present, observe) {
            for name in &present {
                let _ = fs::remove_file(self.staged(name));
            }
            return Err(error);
        }
        File::create(&marker)?.sync_all()?;
        for name in &present {
            observe(AdoptStep::Placing(name))?;
            fs::rename(self.staged(name), self.dir.join(name))?;
        }
        fs::remove_file(&marker)?;
        Ok(present.len())
    }

    /// Chemin de la copie de `name` en attente de mise en place. Ce n'est
    /// pas le nom temporaire des enregistrements ordinaires.
    fn staged(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.reprise"))
    }

    /// Copie les fichiers `names` de `old` à côté de leur place.
    ///
    /// La taille et la date de chaque source sont relevées avant la
    /// première copie et comparées après la dernière : si l'une a changé,
    /// les quatre fichiers ne sont pas du même instant et l'ensemble est
    /// refusé.
    fn stage(&self, old: &Path, names: &[&str], observe: &mut Observer<'_>) -> io::Result<()> {
        let stamp = |name: &str| -> io::Result<(u64, Option<SystemTime>)> {
            let metadata = fs::metadata(old.join(name))?;
            Ok((metadata.len(), metadata.modified().ok()))
        };
        let changed = || io::Error::other("l'ancien profil a changé pendant la copie");
        let before = names
            .iter()
            .map(|name| stamp(name))
            .collect::<io::Result<Vec<_>>>()?;
        for (name, (length, _)) in names.iter().zip(&before) {
            let mut source = File::open(old.join(name))?;
            // Ouvert en écriture : sous Windows, vider les tampons d'un
            // fichier ouvert en lecture seule est refusé.
            let mut copy = File::create(self.staged(name))?;
            let written = io::copy(&mut source, &mut copy)?;
            copy.sync_all()?;
            if written != *length {
                return Err(changed());
            }
            observe(AdoptStep::Copied(name))?;
        }
        for (name, was) in names.iter().zip(&before) {
            if stamp(name)? != *was {
                return Err(changed());
            }
        }
        Ok(())
    }

    /// Dossier du profil.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Texte du fichier `name` ; vide s'il manque, s'il est démesuré ou
    /// illisible. Les octets qui ne sont pas de l'UTF-8 sont remplacés.
    fn read(&self, name: &str) -> String {
        let path = self.dir.join(name);
        match fs::metadata(&path) {
            Ok(metadata) if metadata.len() <= MAX_FILE => fs::read(&path)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Remplace le fichier `name` d'un coup.
    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let path = self.dir.join(name);
        let temporary = self.dir.join(format!("{name}.tmp"));
        let mut file = File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &path)
    }

    /// Session du dernier lancement ; vide s'il n'y en a pas.
    #[must_use]
    pub fn load_session(&self) -> Session {
        Session::decode(&self.read(SESSION_FILE))
    }

    /// Enregistre la session.
    ///
    /// # Errors
    /// Le fichier n'a pas pu être écrit.
    pub fn save_session(&self, session: &Session) -> io::Result<()> {
        self.write(SESSION_FILE, &session.encode())
    }

    /// Historique de navigation ; vide s'il n'y en a pas.
    #[must_use]
    pub fn load_history(&self) -> History {
        History::decode(&self.read(HISTORY_FILE))
    }

    /// Écrit les changements de l'historique : les nouvelles lignes à la
    /// suite du fichier, ou le fichier entier s'il doit être récrit.
    ///
    /// # Errors
    /// Le fichier n'a pas pu être écrit ; les changements sont alors perdus
    /// pour le disque, pas pour la mémoire.
    pub fn save_history(&self, history: &mut History) -> io::Result<()> {
        match history.take_changes() {
            history::Changes::None => Ok(()),
            history::Changes::Rewrite(text) => self.write(HISTORY_FILE, &text),
            history::Changes::Append(lines) => {
                let path = self.dir.join(HISTORY_FILE);
                let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
                if file.metadata()?.len() == 0 {
                    file.write_all(History::header().as_bytes())?;
                }
                file.write_all(lines.as_bytes())
            }
        }
    }

    /// Favoris ; vides s'il n'y en a pas.
    #[must_use]
    pub fn load_bookmarks(&self) -> Bookmarks {
        Bookmarks::decode(&self.read(BOOKMARKS_FILE))
    }

    /// Enregistre les favoris s'ils ont changé.
    ///
    /// # Errors
    /// Le fichier n'a pas pu être écrit.
    pub fn save_bookmarks(&self, bookmarks: &mut Bookmarks) -> io::Result<()> {
        if bookmarks.is_dirty() {
            self.write(BOOKMARKS_FILE, &bookmarks.encode())?;
            bookmarks.mark_saved();
        }
        Ok(())
    }

    /// Ajoute aux favoris du disque ceux de `bookmarks` qui n'y sont pas,
    /// sans rien en retirer : pour une fenêtre qui n'est pas seule à écrire
    /// ce profil (navigation privée).
    ///
    /// # Errors
    /// Le fichier n'a pas pu être écrit.
    pub fn merge_bookmarks(&self, bookmarks: &mut Bookmarks) -> io::Result<()> {
        if !bookmarks.is_dirty() {
            return Ok(());
        }
        let mut stored = self.load_bookmarks();
        for item in bookmarks.items() {
            stored.add(&item.url, &item.title, item.added);
        }
        self.save_bookmarks(&mut stored)?;
        bookmarks.mark_saved();
        Ok(())
    }

    /// Réglages ; vides s'il n'y en a pas.
    #[must_use]
    pub fn load_settings(&self) -> Settings {
        Settings::decode(&self.read(SETTINGS_FILE))
    }

    /// Enregistre les réglages s'ils ont changé.
    ///
    /// # Errors
    /// Le fichier n'a pas pu être écrit.
    pub fn save_settings(&self, settings: &mut Settings) -> io::Result<()> {
        if settings.is_dirty() {
            self.write(SETTINGS_FILE, &settings.encode())?;
            settings.mark_saved();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dossier temporaire propre à un test, supprimé à la fin.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("rutilium-storage-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_profile_is_empty() -> io::Result<()> {
        let scratch = Scratch::new("vide");
        let profile = Profile::open(scratch.0.join("a/b"))?;
        assert_eq!(profile.load_session(), Session::default());
        assert!(profile.load_history().visits().is_empty());
        assert!(profile.load_bookmarks().items().is_empty());
        assert_eq!(profile.load_settings().get("x"), None);
        Ok(())
    }

    #[test]
    fn everything_survives_a_reopen() -> io::Result<()> {
        let scratch = Scratch::new("retour");
        let profile = Profile::open(&scratch.0)?;
        let session = Session {
            tabs: vec![SessionTab {
                url: "https://a.example/".to_owned(),
                title: "A".to_owned(),
                pinned: true,
                space: 1,
            }],
            ..Session::default()
        };
        profile.save_session(&session)?;

        let mut history = profile.load_history();
        history.record("https://a.example/", "A", 1);
        profile.save_history(&mut history)?;
        // Deuxième écriture : ajoutée à la suite, sans second en-tête.
        history.record("https://b.example/", "", 2);
        history.set_title("https://b.example/", "B");
        profile.save_history(&mut history)?;

        let mut bookmarks = profile.load_bookmarks();
        bookmarks.add("https://a.example/", "A", 3);
        profile.save_bookmarks(&mut bookmarks)?;
        let mut settings = profile.load_settings();
        settings.set_flag("essai", true);
        profile.save_settings(&mut settings)?;

        let reopened = Profile::open(&scratch.0)?;
        assert_eq!(reopened.load_session(), session);
        assert_eq!(reopened.load_history().visits(), history.visits());
        assert_eq!(reopened.load_history().visits().len(), 2);
        assert_eq!(reopened.load_bookmarks().items(), bookmarks.items());
        assert!(reopened.load_settings().flag("essai", false));
        // Aucun fichier temporaire ne reste.
        let leftovers = fs::read_dir(&scratch.0)?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        Ok(())
    }

    /// Profil tel que l'écrivait le navigateur avant son renommage.
    fn write_legacy_profile(dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::write(
            dir.join(SESSION_FILE),
            "oxyde session 1\ntab\thttps://a.example/\tA\t1\t0\n",
        )?;
        fs::write(
            dir.join(HISTORY_FILE),
            "oxyde historique 1\nv\t7\thttps://a.example/\tA\n",
        )?;
        fs::write(
            dir.join(BOOKMARKS_FILE),
            "oxyde favoris 1\n3\thttps://a.example/\tA\n",
        )
    }

    #[test]
    fn a_profile_from_before_the_renaming_is_adopted() -> io::Result<()> {
        let scratch = Scratch::new("reprise");
        let old = scratch.0.join("Oxyde/Profil");
        write_legacy_profile(&old)?;
        let before = fs::read(old.join(HISTORY_FILE))?;

        let profile = Profile::open(scratch.0.join("Rutilium/Profil"))?;
        // Trois fichiers sur quatre existaient : les réglages manquaient.
        assert_eq!(profile.adopt(&old)?, 3);
        assert_eq!(profile.load_session().tabs.len(), 1);
        assert_eq!(profile.load_history().visits().len(), 1);
        assert_eq!(profile.load_bookmarks().items().len(), 1);
        // L'ancien dossier est intact.
        assert_eq!(fs::read(old.join(HISTORY_FILE))?, before);
        assert!(old.join(SESSION_FILE).is_file() && old.join(BOOKMARKS_FILE).is_file());

        // L'historique repris s'allonge sur place et se relit ; un fichier
        // récrit porte le nouveau nom.
        let mut history = profile.load_history();
        history.record("https://b.example/", "B", 9);
        profile.save_history(&mut history)?;
        assert_eq!(profile.load_history().visits().len(), 2);
        let mut bookmarks = profile.load_bookmarks();
        bookmarks.add("https://b.example/", "B", 4);
        profile.save_bookmarks(&mut bookmarks)?;
        let text = fs::read_to_string(profile.dir().join(BOOKMARKS_FILE))?;
        assert!(text.starts_with("rutilium favoris 1\n"));
        assert_eq!(profile.load_bookmarks().items().len(), 2);
        Ok(())
    }

    #[test]
    fn adopting_never_overwrites_a_profile_in_use() -> io::Result<()> {
        let scratch = Scratch::new("reprise-refusee");
        let old = scratch.0.join("ancien");
        write_legacy_profile(&old)?;
        let profile = Profile::open(scratch.0.join("nouveau"))?;
        let mut settings = profile.load_settings();
        settings.set_flag("essai", true);
        profile.save_settings(&mut settings)?;

        assert_eq!(profile.adopt(&old)?, 0);
        assert!(profile.load_history().visits().is_empty());
        assert!(profile.load_settings().flag("essai", false));
        // Sans ancien profil, ou avec le même dossier, rien ne se passe.
        let empty = Profile::open(scratch.0.join("vide"))?;
        assert_eq!(empty.adopt(&scratch.0.join("absent"))?, 0);
        assert_eq!(empty.adopt(empty.dir())?, 0);
        Ok(())
    }

    /// Nom, octets et date d'une entrée de dossier.
    type Entry = (String, Vec<u8>, Option<SystemTime>);

    /// Octets et date de chaque entrée de `dir`, pour constater que rien
    /// n'y a été écrit, ajouté ni retiré.
    fn snapshot(dir: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            entries.push((
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path())?,
                entry.metadata()?.modified().ok(),
            ));
        }
        entries.sort();
        Ok(entries)
    }

    /// Noms des entrées de `dir`, triés.
    fn names(dir: &Path) -> io::Result<Vec<String>> {
        Ok(snapshot(dir)?.into_iter().map(|entry| entry.0).collect())
    }

    #[test]
    fn a_failed_adoption_writes_nothing_anywhere() -> io::Result<()> {
        let scratch = Scratch::new("reprise-echec");
        let old = scratch.0.join("ancien");
        write_legacy_profile(&old)?;
        let before = snapshot(&old)?;
        let profile = Profile::open(scratch.0.join("nouveau"))?;

        // La copie du deuxième fichier échoue.
        let failed = profile.adopt_observed(&old, &mut |step| match step {
            AdoptStep::Copied(HISTORY_FILE) => Err(io::Error::other("panne")),
            _ => Ok(()),
        });
        assert!(failed.is_err());
        // L'ancien dossier est identique, octets et dates ; le nouveau est
        // vide, sans copie en attente ni témoin.
        assert_eq!(snapshot(&old)?, before);
        assert!(names(profile.dir())?.is_empty());
        // La reprise suivante aboutit.
        assert_eq!(profile.adopt(&old)?, 3);
        assert_eq!(snapshot(&old)?, before);
        Ok(())
    }

    #[test]
    fn an_interrupted_adoption_starts_over() -> io::Result<()> {
        let scratch = Scratch::new("reprise-coupee");
        let old = scratch.0.join("ancien");
        write_legacy_profile(&old)?;
        let before = snapshot(&old)?;
        let profile = Profile::open(scratch.0.join("nouveau"))?;

        // Arrêt entre deux mises en place : la session est en place, pas
        // l'historique ni les favoris.
        let stopped = profile.adopt_observed(&old, &mut |step| match step {
            AdoptStep::Placing(HISTORY_FILE) => Err(io::Error::other("arrêt")),
            _ => Ok(()),
        });
        assert!(stopped.is_err());
        assert!(profile.dir().join(SESSION_FILE).is_file());
        assert!(!profile.dir().join(HISTORY_FILE).exists());
        assert!(profile.dir().join(ADOPTION_MARKER).is_file());

        // Au lancement suivant, le profil partiel n'est pas pris pour un
        // profil complet : tout est repris.
        let relaunched = Profile::open(profile.dir())?;
        assert_eq!(relaunched.adopt(&old)?, 3);
        assert_eq!(relaunched.load_session().tabs.len(), 1);
        assert_eq!(relaunched.load_history().visits().len(), 1);
        assert_eq!(relaunched.load_bookmarks().items().len(), 1);
        assert_eq!(
            names(relaunched.dir())?,
            [BOOKMARKS_FILE, HISTORY_FILE, SESSION_FILE]
        );
        assert_eq!(snapshot(&old)?, before);
        // Une fois la reprise finie, elle n'a plus lieu.
        assert_eq!(relaunched.adopt(&old)?, 0);
        Ok(())
    }

    #[test]
    fn an_old_profile_still_being_written_is_not_adopted() -> io::Result<()> {
        let scratch = Scratch::new("reprise-concurrente");
        let old = scratch.0.join("ancien");
        write_legacy_profile(&old)?;
        let profile = Profile::open(scratch.0.join("nouveau"))?;

        // Un ancien navigateur allonge l'historique pendant la copie des
        // favoris : la session copiée n'est plus du même instant.
        let racing = profile.adopt_observed(&old, &mut |step| {
            if step == AdoptStep::Copied(SESSION_FILE) {
                let mut history = OpenOptions::new()
                    .append(true)
                    .open(old.join(HISTORY_FILE))?;
                history.write_all(b"v\t8\thttps://b.example/\tB\n")?;
            }
            Ok(())
        });
        assert!(racing.is_err());
        assert!(names(profile.dir())?.is_empty());
        // L'ancien navigateur fermé, la reprise prend l'état final.
        assert_eq!(profile.adopt(&old)?, 3);
        assert_eq!(profile.load_history().visits().len(), 2);
        Ok(())
    }

    #[test]
    fn merging_bookmarks_never_drops_any() -> io::Result<()> {
        let scratch = Scratch::new("fusion");
        let profile = Profile::open(&scratch.0)?;
        // Deux fenêtres partent du même fichier.
        let mut main = profile.load_bookmarks();
        main.add("https://a.example/", "A", 1);
        profile.save_bookmarks(&mut main)?;
        let mut private = profile.load_bookmarks();
        // La fenêtre principale ajoute un favori, la fenêtre privée un autre.
        main.add("https://b.example/", "B", 2);
        profile.save_bookmarks(&mut main)?;
        private.add("https://c.example/", "C", 3);
        profile.merge_bookmarks(&mut private)?;
        assert!(!private.is_dirty());
        let urls: Vec<String> = profile
            .load_bookmarks()
            .items()
            .iter()
            .map(|b| b.url.clone())
            .collect();
        assert_eq!(
            urls,
            [
                "https://a.example/",
                "https://b.example/",
                "https://c.example/"
            ]
        );
        Ok(())
    }

    #[test]
    fn a_truncated_history_line_is_ignored() -> io::Result<()> {
        let scratch = Scratch::new("coupure");
        let profile = Profile::open(&scratch.0)?;
        let mut history = History::default();
        history.record("https://a.example/", "A", 1);
        history.record("https://b.example/", "B", 2);
        profile.save_history(&mut history)?;
        // Coupure au milieu de la dernière ligne.
        let path = scratch.0.join(HISTORY_FILE);
        let text = fs::read_to_string(&path)?;
        let cut = text.len() - "https://b.example/\tB\n".len();
        fs::write(&path, text.get(..cut).unwrap_or(""))?;
        let reread = profile.load_history();
        assert_eq!(
            reread.visits().iter().map(|v| v.time).collect::<Vec<_>>(),
            [1]
        );
        Ok(())
    }
}
