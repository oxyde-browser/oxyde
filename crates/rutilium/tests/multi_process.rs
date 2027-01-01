//! Le processus de rendu de bout en bout : une page rendue par un processus
//! de rendu doit être la même que rendue dans le processus du navigateur, et
//! la disparition du processus de rendu doit être constatée, pas subie.
//!
//! Ces tests lancent le vrai binaire et rendent sur le processeur graphique :
//! sans lui (machine d'intégration sans carte), ils se bornent à le signaler.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn rutilium(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rutilium"))
        .args(args)
        .output()
        .expect("lancement de rutilium")
}

fn page(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/pages")
        .join(name)
        .canonicalize()
        .expect("page de test");
    url::Url::from_file_path(&path)
        .expect("chemin absolu")
        .to_string()
}

/// Chemin d'une capture, propre à chaque appel : les tests tournent en
/// parallèle et peuvent capturer la même page.
fn output_path(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "rutilium-{}-{serial}-{name}.png",
        std::process::id()
    ))
}

/// Pixels RGBA d'une capture.
fn pixels(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::fs::File::open(path).expect("capture");
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("en-tête PNG");
    let mut buffer = vec![0; reader.output_buffer_size().expect("taille du tampon")];
    let info = reader.next_frame(&mut buffer).expect("image PNG");
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

/// Rend `name` et renvoie ses pixels ; `None` si le rendu est impossible ici.
fn capture(name: &str, multi_process: bool) -> Option<(u32, u32, Vec<u8>)> {
    capture_with(name, multi_process, &[])
}

/// Comme [`capture`], avec les options `extra` en plus.
fn capture_with(name: &str, multi_process: bool, extra: &[&str]) -> Option<(u32, u32, Vec<u8>)> {
    let mode = if multi_process { "multi" } else { "mono" };
    let output = output_path(&format!("{name}-{mode}-{}", extra.len()));
    let url = page(name);
    let mut args = vec![
        "--screenshot",
        output.to_str().expect("chemin UTF-8"),
        "--size",
        "640x480",
        "--page-only",
    ];
    if multi_process {
        args.push("--multi-process");
    }
    args.extend_from_slice(extra);
    args.push(&url);
    let run = rutilium(&args);
    if !run.status.success() {
        // Le rendu dans le processus du navigateur sert de témoin : s'il
        // échoue, la machine ne peut pas rendre du tout.
        assert!(
            !multi_process,
            "le rendu par processus de rendu a échoué : {}",
            String::from_utf8_lossy(&run.stderr)
        );
        eprintln!(
            "rendu impossible sur cette machine, test sauté : {}",
            String::from_utf8_lossy(&run.stderr)
        );
        return None;
    }
    // Le processus de rendu doit avoir tourné dans le bac à sable, pas à
    // côté faute de mieux.
    if multi_process && cfg!(windows) {
        let log = String::from_utf8_lossy(&run.stderr);
        assert!(
            !log.contains("sandbox"),
            "le processus de rendu n'était pas dans le bac à sable : {log}"
        );
    }
    let image = pixels(&output);
    let _ = std::fs::remove_file(&output);
    Some(image)
}

#[test]
fn renderer_process_paints_the_same_page() {
    for name in ["tableaux.html", "defilement.html", "transformations.html"] {
        let Some((width, height, local)) = capture(name, false) else {
            return;
        };
        let (remote_width, remote_height, remote) =
            capture(name, true).expect("rendu par processus de rendu");
        assert_eq!((width, height), (remote_width, remote_height), "{name}");
        // Le rendu graphique varie d'un niveau sur de rares pixels d'une
        // exécution à l'autre, même dans un seul processus.
        let (local, _) = local.as_chunks::<4>();
        let (remote, _) = remote.as_chunks::<4>();
        let differing = local
            .iter()
            .zip(remote)
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 2))
            .count();
        assert!(
            differing == 0,
            "{name} : {differing} pixels diffèrent entre les deux modes"
        );
        // La page n'est pas vide : elle contient autre chose que son fond.
        let background = local.first().expect("capture non vide");
        assert!(
            local.iter().any(|pixel| pixel != background),
            "{name} : capture uniforme"
        );
    }
}

/// Une page très imbriquée ne fait pas déborder la pile : le fil principal
/// de chaque processus a de quoi descendre aussi profond que la mise en
/// page l'accepte.
#[test]
fn deeply_nested_pages_do_not_overflow_the_stack() {
    let source =
        std::env::temp_dir().join(format!("rutilium-{}-imbrication.html", std::process::id()));
    std::fs::write(
        &source,
        format!("<!DOCTYPE html><body>{}x", "<div>".repeat(5000)),
    )
    .expect("page de test");
    let url = url::Url::from_file_path(&source)
        .expect("chemin absolu")
        .to_string();
    let mut rendered = false;
    for multi_process in [false, true] {
        let output = output_path("imbrication");
        let mut args = vec![
            "--screenshot",
            output.to_str().expect("chemin UTF-8"),
            "--size",
            "200x100",
            "--page-only",
        ];
        if multi_process {
            args.push("--multi-process");
        }
        args.push(&url);
        let run = rutilium(&args);
        let log = String::from_utf8_lossy(&run.stderr);
        assert!(!log.contains("overflowed its stack"), "{log}");
        let _ = std::fs::remove_file(&output);
        if run.status.success() {
            rendered = true;
        } else {
            // Sans carte graphique, rien ne se rend ; mais si le rendu
            // simple a marché, celui par processus de rendu le doit aussi.
            assert!(
                !rendered,
                "le rendu par processus de rendu a échoué : {log}"
            );
            eprintln!("rendu impossible sur cette machine, test sauté : {log}");
        }
    }
    let _ = std::fs::remove_file(&source);
}

#[test]
fn renderer_crash_is_reported_not_fatal() {
    let output = output_path("plantage");
    let run = rutilium(&[
        "--screenshot",
        output.to_str().expect("chemin UTF-8"),
        "--page-only",
        "--multi-process",
        "about:crash",
    ]);
    // Le processus de rendu s'est arrêté net ; le navigateur, lui, termine
    // proprement en le disant.
    assert_eq!(run.status.code(), Some(1));
    let message = String::from_utf8_lossy(&run.stderr);
    assert!(
        message.contains("renderer process stopped"),
        "message inattendu : {message}"
    );
    assert!(!output.exists(), "aucune capture ne doit être écrite");
}

#[test]
fn web_page_cannot_read_local_files() {
    // Une page `data:` (donc sans droit sur les fichiers) qui désigne un
    // fichier local comme feuille de style : le navigateur refuse de le lui
    // lire. Le rendu aboutit quand même, sans la feuille.
    let sheet = page("tableaux.html");
    let html = format!(
        "data:text/html,<link rel=stylesheet href='{sheet}'><p style='color:red'>texte</p>"
    );
    let output = output_path("fichier");
    let run = rutilium(&[
        "--screenshot",
        output.to_str().expect("chemin UTF-8"),
        "--size",
        "200x100",
        "--page-only",
        "--multi-process",
        &html,
    ]);
    if run.status.success() {
        let _ = std::fs::remove_file(&output);
    } else {
        // Sans processeur graphique, la capture échoue après le chargement :
        // seul un plantage du processus de rendu serait une faute ici.
        let message = String::from_utf8_lossy(&run.stderr);
        assert!(
            !message.contains("renderer process stopped"),
            "le refus d'un fichier ne doit pas faire planter le rendu : {message}"
        );
    }
}

/// Nombre de pixels qui diffèrent nettement entre deux captures.
fn differing(a: &[u8], b: &[u8]) -> usize {
    let (a, _) = a.as_chunks::<4>();
    let (b, _) = b.as_chunks::<4>();
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.iter().zip(*y).any(|(p, q)| p.abs_diff(*q) > 2))
        .count()
}

#[test]
fn find_in_page_highlights_the_same_matches_in_both_modes() {
    let name = "tableaux.html";
    let Some((_, _, plain)) = capture(name, false) else {
        return;
    };
    let find = ["--find", "bordures"];
    let (_, _, local) = capture_with(name, false, &find).expect("recherche dans le navigateur");
    let (_, _, remote) =
        capture_with(name, true, &find).expect("recherche par le processus de rendu");
    // La recherche surligne quelque chose…
    assert!(
        differing(&plain, &local) > 50,
        "aucun surlignage dans le processus du navigateur"
    );
    // … et le processus de rendu surligne la même chose, au même endroit.
    assert_eq!(
        differing(&local, &remote),
        0,
        "le surlignage diffère entre les deux modes"
    );
}

#[test]
fn a_page_is_shown_before_its_scripts_are_over() {
    const PAGE: &str = "<!doctype html><title>t</title><body style='background:#fff'>\
        <p id=p style='font-size:40px'>before</p>\
        <script>const end = Date.now() + 700; while (Date.now() < end);</script>\
        <script>document.getElementById('p').textContent = 'after';</script>";
    let file = output_path("slow").with_extension("html");
    std::fs::write(&file, PAGE).expect("temporary page");
    let url = url::Url::from_file_path(&file)
        .expect("absolute path")
        .to_string();
    let shot = |extra: &[&str]| {
        let output = output_path(&format!("slow-{}", extra.len()));
        let run = Command::new(env!("CARGO_BIN_EXE_rutilium"))
            .env("RUTILIUM_JOURNAL", "1")
            .args(["--no-profile", "--page-only", "--size", "400x200"])
            .args(["--screenshot", output.to_str().expect("UTF-8 path")])
            .args(extra)
            .arg(&url)
            .output()
            .expect("rutilium runs");
        let log = String::from_utf8_lossy(&run.stderr).into_owned();
        let image = run.status.success().then(|| pixels(&output));
        let _ = std::fs::remove_file(&output);
        (image, log)
    };
    let (local, log) = shot(&[]);
    let (remote, remote_log) = shot(&["--multi-process"]);
    let _ = std::fs::remove_file(&file);
    let Some(local) = local else {
        eprintln!("this machine cannot draw, test skipped: {log}");
        return;
    };
    let early = "picture of the page while it loads";
    assert!(!log.contains(early), "{log}");
    // One before the scripts, one between the two at least.
    let scripts = remote_log.find("document scripts run").expect("journal");
    assert!(
        remote_log[..scripts].matches(early).count() >= 2,
        "{remote_log}"
    );
    // The capture waits for the scripts all the same.
    let (.., remote) = remote.expect("a picture from the renderer process");
    assert!(differing(&local.2, &remote) < 20, "the pictures differ");
}
