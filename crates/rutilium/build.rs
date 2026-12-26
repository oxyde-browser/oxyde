//! Taille de la pile du fil principal.
//!
//! La mise en page, la peinture et la recherche de la boîte sous un point
//! descendent dans l'arbre par récursion, jusqu'à 512 niveaux
//! (`rutilium_layout::MAX_DEPTH`), à quelques kilo-octets de pile par niveau.
//! Sous Windows, le fil principal n'a qu'un mébioctet par défaut : une page
//! de 300 éléments imbriqués le faisait déborder. Le binaire est donc lié
//! avec une pile de 16 Mio, valable pour tous ses processus (navigateur,
//! rendu, réseau), qui sont le même exécutable.
//!
//! Ailleurs, la pile du fil principal suit la limite du système (8 Mio en
//! général) : rien à demander.
//!
//! # Icône de l'exécutable
//!
//! Sous Windows, l'icône d'un programme est une ressource liée dans le
//! binaire. `assets/icones/rutilium.ico` est donc converti en fichier `.res`
//! et passé à l'éditeur de liens. La conversion est écrite ici, en Rust :
//! elle évite de dépendre de `rc.exe` ou d'une crate qui compile du C. Le
//! groupe d'icônes porte le numéro [`ICON_GROUP`], que `app.rs` redemande
//! pour l'icône de la fenêtre et de la barre des tâches.

use std::path::{Path, PathBuf};

/// Numéro de la ressource « groupe d'icônes ». Le même que dans `app.rs`.
const ICON_GROUP: u16 = 1;
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// Français (France) : la langue des ressources n'a pas d'effet sur une icône.
const LANGUAGE: u16 = 0x040C;

fn main() {
    const STACK_BYTES: u32 = 16 * 1024 * 1024;
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" {
        if env == "msvc" {
            println!("cargo:rustc-link-arg-bins=/STACK:{STACK_BYTES}");
            link_icon();
        } else {
            println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK_BYTES}");
        }
    }
}

/// Écrit `rutilium.res` dans le dossier de sortie et le donne à `link.exe`,
/// qui accepte les fichiers `.res` parmi ses entrées.
fn link_icon() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let ico = manifest.join("../../assets/icones/rutilium.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    let bytes = std::fs::read(&ico).unwrap_or_else(|e| panic!("{} : {e}", ico.display()));
    let res =
        ico_to_res(&bytes).unwrap_or_else(|| panic!("{} : fichier .ico invalide", ico.display()));
    let out = Path::new(&std::env::var("OUT_DIR").unwrap_or_default()).join("rutilium.res");
    std::fs::write(&out, res).unwrap_or_else(|e| panic!("{} : {e}", out.display()));
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// Convertit un fichier `.ico` en fichier de ressources `.res` : une
/// ressource `RT_ICON` par image, numérotées à partir de 1, et un
/// `RT_GROUP_ICON` qui les énumère. `None` si le fichier est tronqué.
fn ico_to_res(ico: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    // ICONDIR : réservé (0), type (1 : icône), nombre d'images.
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = u16_at(4)?;

    // Tout fichier .res commence par une ressource vide.
    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, 0, &[]);

    // GRPICONDIR : le même en-tête, puis une entrée de 14 octets par image.
    let mut group = ico.get(..6)?.to_vec();
    for index in 0..count {
        // ICONDIRENTRY (16 octets) : 12 octets de description, puis la
        // taille et la position de l'image dans le fichier.
        let entry = 6 + 16 * usize::from(index);
        let size = usize::try_from(u32_at(entry + 8)?).ok()?;
        let offset = usize::try_from(u32_at(entry + 12)?).ok()?;
        let id = index + 1;
        push_resource(
            &mut res,
            RT_ICON,
            id,
            LANGUAGE,
            ico.get(offset..offset.checked_add(size)?)?,
        );
        // GRPICONDIRENTRY : la même description, et le numéro de la
        // ressource à la place de la position. Le nombre de plans vaut 1,
        // même quand le fichier .ico le laisse à zéro.
        group.extend_from_slice(ico.get(entry..entry + 4)?);
        group.extend_from_slice(&1u16.to_le_bytes());
        group.extend_from_slice(ico.get(entry + 6..entry + 12)?);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut res, RT_GROUP_ICON, ICON_GROUP, LANGUAGE, &group);
    Some(res)
}

/// Ajoute une ressource au format RESOURCEHEADER : type et nom donnés par
/// numéro, données complétées à un multiple de quatre octets.
fn push_resource(res: &mut Vec<u8>, kind: u16, name: u16, language: u16, data: &[u8]) {
    // Attributs que `rc.exe` donne : MOVEABLE | DISCARDABLE pour une image,
    // MOVEABLE | PURE | DISCARDABLE pour le groupe. Windows les ignore.
    let flags: u16 = match kind {
        0 => 0,
        RT_ICON => 0x1010,
        _ => 0x1030,
    };
    let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
    res.extend_from_slice(&size.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes()); // taille de cet en-tête
    for id in [kind, name] {
        res.extend_from_slice(&0xFFFFu16.to_le_bytes()); // « numéro, pas chaîne »
        res.extend_from_slice(&id.to_le_bytes());
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // version des données
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&language.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // caractéristiques
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
