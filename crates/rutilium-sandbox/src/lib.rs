//! Bac à sable des processus de rendu (pendant de `//sandbox`).
//!
//! Un processus de rendu traite du contenu venu du web : il faut supposer
//! qu'il peut être pris. Le bac à sable borne alors ce que l'attaquant y
//! gagne. Sous Windows, [`spawn`] lance le processus avec :
//!
//! - un **jeton restreint** : privilèges retirés, accès limité aux objets
//!   ouverts à tous, aux utilisateurs ou à la session, donc ni les
//!   fichiers du profil de l'utilisateur, ni son registre ;
//! - its own **access list**: the process, open to the user and to the
//!   system, is closed to the other locked processes, which cannot read its
//!   memory ;
//! - un **niveau d'intégrité bas** : aucune écriture vers ce que
//!   l'utilisateur peut modifier ;
//! - un **objet de travail** : il meurt avec le navigateur, ne lance aucun
//!   processus, n'a accès ni au presse-papiers ni aux réglages du système ;
//! - seulement les **poignées** qu'on lui destine (ses tubes).
//!
//! Le processus appelle ensuite [`harden`] sur lui-même, avant tout contenu.
//! Until then, the main thread of a [`Policy::Locked`] process can read what
//! the user can: the system libraries would not all initialize otherwise.
//!
//! Un processus qui doit parler au réseau reçoit un bac à sable moins
//! serré : voir [`Policy`].
//!
//! LIMITES CONNUES : ce n'est pas un `AppContainer` — le processus peut
//! encore lire ce qui est lisible par tous (fichiers du système, dossiers
//! partagés) et ouvrir des connexions réseau ; a [`Policy::Networked`]
//! process can open the other processes of the sandbox, and read the registry
//! of the user ; le verrouillage de `win32k`
//! n'est pas appliqué. Hors de Windows, le processus est lancé sans bac à
//! sable, et [`Process::is_sandboxed`] le dit.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
mod windows;

/// Rigueur du bac à sable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Pour un processus qui n'a besoin que de ses tubes (rendu) : jeton
    /// restreint par identifiants, intégrité basse, objet de travail. Il ne
    /// lit ni n'écrit les fichiers de l'utilisateur.
    Locked,
    /// Pour un processus qui parle au réseau : privilèges retirés, intégrité
    /// basse, objet de travail, mais pas de restriction par identifiants —
    /// la résolution de noms et les connexions la refusent. Il ne peut rien
    /// écrire, mais peut encore lire ce que l'utilisateur peut lire.
    Networked,
}

/// Processus enfant, dans le bac à sable ou non.
#[derive(Debug)]
pub struct Process {
    inner: Inner,
}

#[derive(Debug)]
enum Inner {
    Plain(Child),
    #[cfg(windows)]
    Restricted(windows::Restricted),
}

impl Process {
    /// Vrai si le processus tourne dans le bac à sable.
    #[must_use]
    pub fn is_sandboxed(&self) -> bool {
        match &self.inner {
            Inner::Plain(_) => false,
            #[cfg(windows)]
            Inner::Restricted(_) => true,
        }
    }

    /// Arrête le processus. Sans effet s'il est déjà terminé.
    pub fn kill(&mut self) {
        match &mut self.inner {
            Inner::Plain(child) => {
                // Un échec signifie qu'il est déjà terminé.
                let _ = child.kill();
            }
            #[cfg(windows)]
            Inner::Restricted(child) => child.kill(),
        }
    }

    /// Exit code of the process, `None` while it runs or when the system
    /// gives none. Under Windows, a code in `0xC…` is the reason the system
    /// had to stop the process, or to refuse to start it.
    pub fn exit_code(&mut self) -> Option<u32> {
        match &mut self.inner {
            Inner::Plain(child) => {
                let status = child.try_wait().ok().flatten()?;
                status.code().map(i32::cast_unsigned)
            }
            #[cfg(windows)]
            Inner::Restricted(child) => child.exit_code(),
        }
    }

    /// Attend la fin du processus.
    pub fn wait(&mut self) {
        match &mut self.inner {
            Inner::Plain(child) => {
                let _ = child.wait();
            }
            #[cfg(windows)]
            Inner::Restricted(child) => child.wait(),
        }
    }
}

/// Processus enfant et ses tubes.
pub struct Spawned {
    /// Le processus.
    pub process: Process,
    /// Vers son entrée standard.
    pub stdin: Box<dyn Write + Send>,
    /// Depuis sa sortie standard.
    pub stdout: Box<dyn Read + Send>,
}

impl std::fmt::Debug for Spawned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spawned")
            .field("process", &self.process)
            .finish_non_exhaustive()
    }
}

/// Lance `executable` sans bac à sable, relié par son entrée et sa sortie
/// standard.
///
/// # Errors
///
/// L'erreur de lancement du processus.
pub fn spawn_unsandboxed(executable: &Path, arguments: &[&str]) -> io::Result<Spawned> {
    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("pipe of the child process unavailable"));
    };
    Ok(Spawned {
        process: Process {
            inner: Inner::Plain(child),
        },
        stdin: Box::new(stdin),
        stdout: Box::new(stdout),
    })
}

/// Lance `executable` dans le bac à sable, relié par son entrée et sa sortie
/// standard. Hors de Windows, le lance sans bac à sable.
///
/// # Errors
///
/// L'erreur du système si le bac à sable ou le processus n'a pas pu être
/// créé ; rien n'est alors lancé.
pub fn spawn(executable: &Path, arguments: &[&str], policy: Policy) -> io::Result<Spawned> {
    #[cfg(windows)]
    {
        let (child, stdin, stdout) = windows::spawn(executable, arguments, policy)?;
        Ok(Spawned {
            process: Process {
                inner: Inner::Restricted(child),
            },
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = policy;
        spawn_unsandboxed(executable, arguments)
    }
}

/// Durcit le processus courant ; à appeler par un processus de rendu avant
/// de traiter le moindre contenu. Renvoie le nom des protections que le
/// système a refusées (aucune hors de Windows, où il n'y en a pas encore).
#[must_use]
pub fn harden() -> Vec<&'static str> {
    #[cfg(windows)]
    {
        windows::harden()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // The test binary is its own child: started with `--sonde`, it runs one
    // of the probes before `main` (see `windows::tests`) and reports on its
    // output what the sandbox lets it do.

    fn secret() -> PathBuf {
        std::env::temp_dir().join("rutilium-bac-a-sable-secret.txt")
    }

    fn intruder() -> PathBuf {
        std::env::temp_dir().join("rutilium-bac-a-sable-intrus.txt")
    }

    /// Sonde : tente ce qu'un processus de rendu pris voudrait faire.
    #[expect(clippy::print_stdout, reason = "la sonde rapporte sur sa sortie")]
    pub(crate) fn probe() {
        let reads = || std::fs::read_to_string(secret()).is_ok_and(|text| text == "confidentiel");
        let registry = windows::tests::user_key_opens;
        println!("SONDE vivante");
        println!("SONDE lecture-avant {}", reads());
        println!("SONDE registre-avant {}", registry());
        // What the starting token allows ends here, as for a renderer.
        println!("SONDE durcissement {:?}", harden());
        println!("SONDE lecture {}", reads());
        println!("SONDE registre {}", registry());
        let written = std::fs::write(intruder(), "intrus").is_ok();
        println!("SONDE ecriture {written}");
        let launched = std::env::current_exe()
            .and_then(|exe| Command::new(exe).arg("--list").output())
            .is_ok();
        println!("SONDE lancement {launched}");
    }

    /// Lance la sonde `probe` et rend ses constats : (nom, valeur).
    fn run_probe(policy: Option<Policy>) -> Vec<(String, String)> {
        let sandboxed = policy.is_some();
        let exe = std::env::current_exe().expect("binaire de test");
        let arguments = ["--sonde", "confinement"];
        let mut spawned = match policy {
            Some(policy) => spawn(&exe, &arguments, policy),
            None => spawn_unsandboxed(&exe, &arguments),
        }
        .expect("lancement de la sonde");
        assert_eq!(spawned.process.is_sandboxed(), sandboxed);
        drop(spawned.stdin);
        let mut output = String::new();
        spawned
            .stdout
            .read_to_string(&mut output)
            .expect("sortie de la sonde");
        spawned.process.wait();
        output
            .lines()
            .filter_map(|line| line.strip_prefix("SONDE "))
            .filter_map(|line| line.split_once(' '))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    fn finding<'a>(findings: &'a [(String, String)], name: &str) -> &'a str {
        findings
            .iter()
            .find(|(known, _)| known == name)
            .map_or("absent", |(_, value)| value.as_str())
    }

    #[test]
    fn sandboxed_child_is_confined() {
        std::fs::write(secret(), "confidentiel").expect("fichier témoin");
        let _ = std::fs::remove_file(intruder());
        windows::tests::create_user_key();

        // Control: a token restricted to `RESTRICTED` reads that key.
        windows::tests::RESTRICTED_CODE.set(true);
        let wider = run_probe(Some(Policy::Locked));
        windows::tests::RESTRICTED_CODE.set(false);
        assert_eq!(finding(&wider, "registre"), "true");

        let inside = run_probe(Some(Policy::Locked));
        windows::tests::remove_user_key();
        let wrote = intruder().exists();
        let _ = std::fs::remove_file(intruder());
        // La sonde a bien tourné, par ses tubes, dans le bac à sable.
        assert!(
            inside
                .iter()
                .any(|(name, _)| name == "vivante" || name == "lecture"),
            "la sonde n'a rien rapporté : {inside:?}"
        );
        // Control: the main thread did start with the access of the user,
        // which `harden` then took away.
        assert_eq!(finding(&inside, "lecture-avant"), "true");
        assert_eq!(finding(&inside, "registre-avant"), "true");
        assert_eq!(
            finding(&inside, "registre"),
            "false",
            "registry of the user read"
        );
        assert_eq!(
            finding(&inside, "lecture"),
            "false",
            "fichier de l'utilisateur lu"
        );
        assert_eq!(
            finding(&inside, "ecriture"),
            "false",
            "fichier écrit dans le profil"
        );
        assert!(!wrote, "le fichier de l'intrus existe");
        assert_eq!(finding(&inside, "lancement"), "false", "processus lancé");
        assert_eq!(
            finding(&inside, "durcissement"),
            "[]",
            "protections refusées"
        );

        // Témoin : hors bac à sable, tout cela aboutit — les refus viennent
        // donc bien du bac à sable.
        let outside = run_probe(None);
        let _ = std::fs::remove_file(intruder());
        assert_eq!(finding(&outside, "lecture"), "true");
        assert_eq!(finding(&outside, "ecriture"), "true");

        // Bac à sable d'un processus réseau : il ne peut toujours rien
        // écrire ni lancer, mais la lecture ne lui est pas retirée.
        let networked = run_probe(Some(Policy::Networked));
        let wrote = intruder().exists();
        let _ = std::fs::remove_file(intruder());
        let _ = std::fs::remove_file(secret());
        assert_eq!(finding(&networked, "ecriture"), "false");
        assert!(!wrote);
        assert_eq!(finding(&networked, "lancement"), "false");
        assert_eq!(finding(&networked, "durcissement"), "[]");
    }

    #[test]
    fn killing_a_sandboxed_child_closes_its_pipes() {
        let exe = std::env::current_exe().expect("binaire de test");
        let arguments = ["--sonde", "attente"];
        let mut spawned = spawn(&exe, &arguments, Policy::Locked).expect("lancement");
        // L'entrée reste ouverte : la sonde attend. On la tue.
        spawned.process.kill();
        spawned.process.wait();
        let mut rest = Vec::new();
        // La lecture se termine : le tube est fermé, le processus est mort.
        let _ = spawned.stdout.read_to_end(&mut rest);
    }

    #[test]
    fn command_line_quoting_survives_spaces_and_quotes() {
        // Le binaire de test reçoit ses arguments intacts : un filtre qui
        // contient des espaces et des guillemets ne correspond à aucun test.
        let exe = std::env::current_exe().expect("binaire de test");
        let mut spawned =
            spawn(&exe, &["--list", r#"a b\\ "c" \"#], Policy::Locked).expect("lancement");
        drop(spawned.stdin);
        let mut output = String::new();
        spawned
            .stdout
            .read_to_string(&mut output)
            .expect("sortie de l'enfant");
        spawned.process.wait();
        assert!(output.contains("0 tests"), "sortie inattendue : {output}");
    }
}
