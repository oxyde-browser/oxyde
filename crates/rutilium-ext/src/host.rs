//! Exécution d'une extension WebAssembly sur wasmi (issue #80).
//!
//! Une [`Extension`] est une instance d'un module : son magasin wasmi, sa
//! table de handles et ses limites. L'hôte lui prête le document le temps
//! d'un appel ([`Extension::call`]) ; les fonctions hôtes du module
//! `rutilium_dom` traduisent handles et chaînes, puis appellent le DOM core.
//!
//! # Interface vue par l'extension
//!
//! Le module importe ses fonctions depuis `rutilium_dom` et exporte sa mémoire
//! sous le nom `memory`. Les chaînes sont de l'UTF-8 dans cette mémoire,
//! passées par (adresse, longueur). Un handle est un `i64` positif ; une
//! fonction qui rend un handle rend un nombre négatif en cas d'erreur,
//! l'opposé du code ([`ErrorCode`]). Les autres rendent `0` ou le code.
//!
//! | Import | Signature | Rôle |
//! |---|---|---|
//! | `document` | `() -> i64` | handle du document |
//! | `create_element` | `(i32, i32) -> i64` | élément HTML du nom donné |
//! | `append_child` | `(i64, i64) -> i32` | insère le second sous le premier |
//! | `set_attribute` | `(i64, i32, i32, i32, i32) -> i32` | pose un attribut |
//! | `remove` | `(i64) -> i32` | retire le nœud de son parent |
//! | `release` | `(i64) -> i32` | rend un handle |
//!
//! LIMITES CONNUES : une poignée de fonctions hôtes seulement, de quoi
//! prouver le chemin ; pas d'API par lots
//! (issue #75) ; pas de Component Model (voir
//! `docs/architecture/extensions-wasmi.md`).

use rutilium_dom::{Document, Namespace, NodeId};
use wasmi::{Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

use crate::{ErrorCode, Handle, HandleTable};

/// Limites imposées à une instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Carburant accordé à chaque appel ([`Extension::call`]).
    pub fuel_per_call: u64,
    /// Taille maximale de la mémoire linéaire, en octets.
    pub memory_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            fuel_per_call: 50_000_000,
            memory_bytes: 16 << 20,
        }
    }
}

/// Ce que le manifeste d'une extension lui accorde, fixé à
/// l'instanciation : une capacité absente, ce sont des imports absents, et
/// un module qui les demande ne se charge pas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// Lire le document : `document`.
    pub dom_read: bool,
    /// Modifier le document : `create_element`, `append_child`,
    /// `set_attribute`, `remove`.
    pub dom_write: bool,
}

impl Capabilities {
    /// Lecture et écriture du document.
    pub const DOM: Self = Self {
        dom_read: true,
        dom_write: true,
    };
}

/// Ce que l'extension a le droit de faire sur le document prêté pour un
/// appel : l'hôte le décide d'après l'origine de ce document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// Rien : toute fonction du DOM rend [`ErrorCode::NotAllowed`].
    #[default]
    None,
    /// Lire seulement.
    Read,
    /// Lire et modifier.
    ReadWrite,
}

/// Échec du chargement ou d'un appel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionError {
    /// Le module est invalide, ou importe ce que l'hôte ne fournit pas.
    Load(String),
    /// L'export demandé n'existe pas ou n'a pas la signature `() -> ()`.
    NoSuchExport(String),
    /// L'appel a épuisé son carburant.
    OutOfFuel,
    /// L'appel s'est arrêté sur une erreur d'exécution (trap).
    Trap(String),
    /// L'extension n'a aucun droit sur ce document : l'appel n'a pas eu lieu.
    NotAllowed,
}

impl std::fmt::Display for ExtensionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(message) => write!(f, "module refusé : {message}"),
            Self::NoSuchExport(name) => write!(f, "export introuvable : {name}"),
            Self::OutOfFuel => f.write_str("carburant épuisé"),
            Self::Trap(message) => write!(f, "arrêt de l'extension : {message}"),
            Self::NotAllowed => f.write_str("aucun droit sur ce document"),
        }
    }
}

impl std::error::Error for ExtensionError {}

/// Ce que les fonctions hôtes voient de l'instance.
struct HostState {
    /// Le document prêté pendant un appel ; un document vide entre deux.
    doc: Document,
    handles: HandleTable,
    limits: StoreLimits,
    /// Droit sur le document prêté ; `None` entre deux appels.
    access: Access,
}

impl HostState {
    /// Refuse si le droit sur le document prêté est inférieur à `needed`.
    fn allow(&self, needed: Access) -> Result<(), ErrorCode> {
        if self.access >= needed {
            Ok(())
        } else {
            Err(ErrorCode::NotAllowed)
        }
    }
}

/// Une instance d'extension.
pub struct Extension {
    store: Store<HostState>,
    instance: wasmi::Instance,
    limits: Limits,
    /// Nom sous lequel l'extension retient ses nœuds dans le document
    /// (voir `Document::hold_nodes`).
    holder: u64,
}

/// Prochain nom de détenteur : un par extension chargée.
static NEXT_HOLDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl std::fmt::Debug for Extension {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extension")
            .field("limits", &self.limits)
            .field("handles", &self.store.data().handles.len())
            .finish_non_exhaustive()
    }
}

/// Rend un handle, ou l'opposé du code d'erreur.
fn handle_result(result: Result<Handle, ErrorCode>) -> i64 {
    match result {
        // Un handle tient sur 63 bits : la table retire un emplacement
        // avant que sa génération n'atteigne le bit de signe.
        Ok(handle) => {
            i64::try_from(handle.to_bits()).unwrap_or(-i64::from(ErrorCode::BadHandle.to_u32()))
        }
        Err(code) => -i64::from(code.to_u32()),
    }
}

/// Rend `0`, ou le code d'erreur.
fn status(result: Result<(), ErrorCode>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(code) => i32::try_from(code.to_u32()).unwrap_or(i32::MAX),
    }
}

fn handle_of(bits: i64) -> Result<Handle, ErrorCode> {
    u64::try_from(bits)
        .map(Handle::from_bits)
        .map_err(|_| ErrorCode::BadHandle)
}

/// La mémoire de l'extension et l'état de l'hôte, ensemble.
fn memory_and_state<'a>(
    caller: &'a mut Caller<'_, HostState>,
) -> Result<(&'a mut [u8], &'a mut HostState), ErrorCode> {
    let memory = caller
        .get_export("memory")
        .and_then(wasmi::Extern::into_memory)
        .ok_or(ErrorCode::BadMemory)?;
    Ok(memory.data_and_store_mut(caller))
}

/// La chaîne UTF-8 de `len` octets à l'adresse `ptr` de `memory`.
fn text(memory: &[u8], ptr: i32, len: i32) -> Result<&str, ErrorCode> {
    let start = usize::try_from(ptr).map_err(|_| ErrorCode::BadMemory)?;
    let len = usize::try_from(len).map_err(|_| ErrorCode::BadMemory)?;
    let end = start.checked_add(len).ok_or(ErrorCode::BadMemory)?;
    let bytes = memory.get(start..end).ok_or(ErrorCode::BadMemory)?;
    std::str::from_utf8(bytes).map_err(|_| ErrorCode::BadString)
}

fn link(
    linker: &mut Linker<HostState>,
    capabilities: Capabilities,
) -> Result<(), wasmi::errors::LinkerError> {
    if capabilities.dom_read {
        link_read(linker)?;
    }
    if capabilities.dom_write {
        link_write(linker)?;
    }
    if capabilities.dom_read || capabilities.dom_write {
        // Rendre un handle n'est ni lire ni écrire le document.
        linker.func_wrap(
            "rutilium_dom",
            "release",
            |mut caller: Caller<'_, HostState>, handle: i64| -> i32 {
                status((|| {
                    Ok(caller.data_mut().handles.release(handle_of(handle)?)?)
                })())
            },
        )?;
    }
    Ok(())
}

fn link_read(linker: &mut Linker<HostState>) -> Result<(), wasmi::errors::LinkerError> {
    linker.func_wrap(
        "rutilium_dom",
        "document",
        |mut caller: Caller<'_, HostState>| -> i64 {
            let state = caller.data_mut();
            handle_result((|| {
                state.allow(Access::Read)?;
                let root = state.doc.root();
                Ok(state.handles.insert(root)?)
            })())
        },
    )?;
    Ok(())
}

fn link_write(linker: &mut Linker<HostState>) -> Result<(), wasmi::errors::LinkerError> {
    linker.func_wrap(
        "rutilium_dom",
        "create_element",
        |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i64 {
            handle_result((|| {
                let (memory, state) = memory_and_state(&mut caller)?;
                state.allow(Access::ReadWrite)?;
                let name = text(memory, ptr, len)?;
                let node = state
                    .doc
                    .create_element_checked(name, Namespace::Html)
                    .map_err(|error| ErrorCode::from(&error))?;
                Ok(state.handles.insert(node)?)
            })())
        },
    )?;
    linker.func_wrap(
        "rutilium_dom",
        "append_child",
        |mut caller: Caller<'_, HostState>, parent: i64, child: i64| -> i32 {
            status((|| {
                let state = caller.data_mut();
                state.allow(Access::ReadWrite)?;
                let parent = state.handles.get(handle_of(parent)?)?;
                let child = state.handles.get(handle_of(child)?)?;
                state
                    .doc
                    .pre_insert(child, parent, None)
                    .map(|_| ())
                    .map_err(|error| ErrorCode::from(&error))
            })())
        },
    )?;
    linker.func_wrap(
        "rutilium_dom",
        "set_attribute",
        |mut caller: Caller<'_, HostState>,
         element: i64,
         name_ptr: i32,
         name_len: i32,
         value_ptr: i32,
         value_len: i32|
         -> i32 {
            status((|| {
                let (memory, state) = memory_and_state(&mut caller)?;
                state.allow(Access::ReadWrite)?;
                let element = state.handles.get(handle_of(element)?)?;
                let name = text(memory, name_ptr, name_len)?;
                let value = text(memory, value_ptr, value_len)?;
                state
                    .doc
                    .set_attribute(element, name, value)
                    .map_err(|error| ErrorCode::from(&error))
            })())
        },
    )?;
    linker.func_wrap(
        "rutilium_dom",
        "remove",
        |mut caller: Caller<'_, HostState>, node: i64| -> i32 {
            status((|| {
                let state = caller.data_mut();
                state.allow(Access::ReadWrite)?;
                let node = state.handles.get(handle_of(node)?)?;
                state.doc.remove(node);
                Ok(())
            })())
        },
    )?;
    Ok(())
}

impl Extension {
    /// Charge le module `wasm` (binaire WebAssembly), lui lie les fonctions
    /// hôtes et l'instancie. La fonction `start` du module, s'il en a une,
    /// s'exécute ici, sous le budget d'un appel et sans document.
    ///
    /// # Errors
    ///
    /// [`ExtensionError::Load`] pour un module invalide ou un import
    /// inconnu ; [`ExtensionError::OutOfFuel`] ou [`ExtensionError::Trap`]
    /// si sa fonction `start` s'arrête.
    pub fn load(
        wasm: &[u8],
        limits: Limits,
        capabilities: Capabilities,
    ) -> Result<Self, ExtensionError> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module =
            Module::new(&engine, wasm).map_err(|error| ExtensionError::Load(error.to_string()))?;
        let state = HostState {
            doc: Document::new(),
            handles: HandleTable::new(),
            access: Access::None,
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory_bytes)
                .memories(1)
                .instances(1)
                .build(),
        };
        let mut store = Store::new(&engine, state);
        store.limiter(|state| &mut state.limits);
        store
            .set_fuel(limits.fuel_per_call)
            .map_err(|error| ExtensionError::Load(error.to_string()))?;
        let mut linker = Linker::new(&engine);
        link(&mut linker, capabilities).map_err(|error| ExtensionError::Load(error.to_string()))?;
        let instance =
            linker
                .instantiate_and_start(&mut store, &module)
                .map_err(|error| match stop(&error) {
                    ExtensionError::Trap(message) => ExtensionError::Load(message),
                    other => other,
                })?;
        Ok(Self {
            store,
            instance,
            limits,
            holder: NEXT_HOLDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        })
    }

    /// Appelle l'export `name`, de signature `() -> ()`, avec `doc` prêté à
    /// l'extension pour la durée de l'appel et un carburant neuf. Les
    /// handles donnés pendant un appel restent valables aux suivants, tant
    /// que [`Extension::navigated`] n'est pas appelé.
    ///
    /// # Errors
    ///
    /// [`ExtensionError::NoSuchExport`], [`ExtensionError::OutOfFuel`] ou
    /// [`ExtensionError::Trap`]. Ce que l'extension a modifié avant de
    /// s'arrêter reste dans le document.
    pub fn call(
        &mut self,
        doc: &mut Document,
        access: Access,
        name: &str,
    ) -> Result<(), ExtensionError> {
        let function = self
            .instance
            .get_typed_func::<(), ()>(&self.store, name)
            .map_err(|_| ExtensionError::NoSuchExport(name.to_owned()))?;
        self.store
            .set_fuel(self.limits.fuel_per_call)
            .map_err(|error| ExtensionError::Trap(error.to_string()))?;
        let outcome = self.lend(doc, access, |store| function.call(store, ()));
        outcome.map_err(|error| stop(&error))
    }

    /// Comme [`Extension::call`], pour un export de signature `(i64) -> ()`
    /// qui reçoit un handle neuf de `node` : c'est ainsi que l'hôte désigne
    /// un nœud à l'extension. Le handle appartient à l'extension, qui le
    /// rend par `release` quand elle n'en a plus besoin.
    ///
    /// # Errors
    ///
    /// Celles de [`Extension::call`], et [`ExtensionError::Trap`] si la
    /// table de handles de l'extension est pleine.
    pub fn call_on(
        &mut self,
        doc: &mut Document,
        access: Access,
        name: &str,
        node: NodeId,
    ) -> Result<(), ExtensionError> {
        if access == Access::None {
            // Désigner un nœud, c'est déjà le donner à lire.
            return Err(ExtensionError::NotAllowed);
        }
        let function = self
            .instance
            .get_typed_func::<i64, ()>(&self.store, name)
            .map_err(|_| ExtensionError::NoSuchExport(name.to_owned()))?;
        let handle = self
            .store
            .data_mut()
            .handles
            .insert(node)
            .map_err(|_| ExtensionError::Trap("table de handles pleine".to_owned()))?;
        let bits = i64::try_from(handle.to_bits())
            .map_err(|_| ExtensionError::Trap("handle hors bornes".to_owned()))?;
        self.store
            .set_fuel(self.limits.fuel_per_call)
            .map_err(|error| ExtensionError::Trap(error.to_string()))?;
        let outcome = self.lend(doc, access, |store| function.call(store, bits));
        outcome.map_err(|error| stop(&error))
    }

    /// Prête `doc` à l'instance, avec le droit `access`, le temps de `run`.
    fn lend<T>(
        &mut self,
        doc: &mut Document,
        access: Access,
        run: impl FnOnce(&mut Store<HostState>) -> T,
    ) -> T {
        std::mem::swap(&mut self.store.data_mut().doc, doc);
        self.store.data_mut().access = access;
        let outcome = run(&mut self.store);
        self.store.data_mut().access = Access::None;
        std::mem::swap(&mut self.store.data_mut().doc, doc);
        // Les nœuds dont l'extension garde un handle ne doivent pas être
        // libérés entre deux appels, même détachés.
        doc.hold_nodes(self.holder, self.store.data().handles.nodes());
        outcome
    }

    /// L'extension est déchargée : `doc` n'a plus à retenir ses nœuds.
    pub fn unload(self, doc: &mut Document) {
        doc.hold_nodes(self.holder, Vec::new());
    }

    /// Carburant qu'il restait à la fin du dernier appel.
    #[must_use]
    pub fn fuel_left(&self) -> u64 {
        self.store.get_fuel().unwrap_or(0)
    }

    /// Nombre de handles que l'extension tient.
    #[must_use]
    pub fn handles(&self) -> usize {
        self.store.data().handles.len()
    }

    /// La page a navigué : tous les handles de l'extension sont refusés
    /// désormais.
    pub fn navigated(&mut self) {
        self.store.data_mut().handles.clear();
    }
}

/// Traduit l'arrêt d'un appel.
fn stop(error: &wasmi::Error) -> ExtensionError {
    if error.as_trap_code() == Some(wasmi::TrapCode::OutOfFuel) {
        ExtensionError::OutOfFuel
    } else {
        ExtensionError::Trap(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Module d'essai : `run` crée `<section class="ext">` sous le document ;
    /// `spin` boucle sans fin ; `bad` tente des appels invalides et garde
    /// leurs codes dans des globales lues par `check`.
    const MODULE: &str = r#"
        (module
          (import "rutilium_dom" "document" (func $document (result i64)))
          (import "rutilium_dom" "create_element" (func $create (param i32 i32) (result i64)))
          (import "rutilium_dom" "append_child" (func $append (param i64 i64) (result i32)))
          (import "rutilium_dom" "set_attribute"
            (func $set (param i64 i32 i32 i32 i32) (result i32)))
          (import "rutilium_dom" "release" (func $release (param i64) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "section")
          (data (i32.const 16) "class")
          (data (i32.const 32) "ext")
          (data (i32.const 48) "pas un nom")
          (data (i32.const 64) "\ff\fe")
          (global $kept (mut i64) (i64.const 0))
          (func (export "run")
            (local $doc i64) (local $el i64)
            (local.set $doc (call $document))
            (local.set $el (call $create (i32.const 0) (i32.const 7)))
            (if (i64.lt_s (local.get $el) (i64.const 0)) (then unreachable))
            (if (call $set (local.get $el) (i32.const 16) (i32.const 5) (i32.const 32) (i32.const 3))
              (then unreachable))
            (if (call $append (local.get $doc) (local.get $el)) (then unreachable))
            (global.set $kept (local.get $el))
            (if (call $release (local.get $doc)) (then unreachable)))
          (func (export "again")
            ;; Le handle gardé de l'appel précédent sert encore.
            (if (call $set (global.get $kept) (i32.const 16) (i32.const 5) (i32.const 0) (i32.const 7))
              (then unreachable)))
          (func (export "stale")
            ;; Après une navigation, le handle gardé est refusé : code 100.
            (if (i32.ne
                  (call $set (global.get $kept) (i32.const 16) (i32.const 5) (i32.const 0) (i32.const 7))
                  (i32.const 100))
              (then unreachable)))
          (func (export "bad")
            ;; Nom invalide : InvalidCharacterError, code 8.
            (if (i64.ne (call $create (i32.const 48) (i32.const 10)) (i64.const -8)) (then unreachable))
            ;; Octets qui ne sont pas de l'UTF-8 : code 103.
            (if (i64.ne (call $create (i32.const 64) (i32.const 2)) (i64.const -103)) (then unreachable))
            ;; Adresse hors de la mémoire : code 102.
            (if (i64.ne (call $create (i32.const 65530) (i32.const 100)) (i64.const -102))
              (then unreachable))
            ;; Handles inventés ou négatifs : code 100.
            (if (i32.ne (call $append (i64.const 12345) (i64.const -1)) (i32.const 100))
              (then unreachable))
            ;; Le document sous lui-même : HierarchyRequestError, code 1.
            (if (i32.ne (call $append (call $document) (call $document)) (i32.const 1))
              (then unreachable)))
          (func (export "spin") (loop $again (br $again)))
          (func (export "grow") (result i32) (memory.grow (i32.const 1000)))
          (func (export "trap") unreachable))
    "#;

    fn extension(limits: Limits) -> Extension {
        let wasm = wat::parse_str(MODULE).expect("module d'essai");
        Extension::load(&wasm, limits, Capabilities::DOM).expect("chargement")
    }

    #[test]
    fn an_extension_changes_the_document_through_the_core() {
        let mut ext = extension(Limits::default());
        let mut doc = Document::new();
        doc.record_mutations(true);
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "run"), Ok(()));
        let root = doc.root();
        let section = doc.find_html_element(root, "section").expect("section");
        assert_eq!(doc.get_attribute(section, "class"), Some("ext"));
        // Le chemin de mutation est celui du core : il a tout consigné.
        assert!(!doc.take_mutations().is_empty());
        // Le handle du document a été rendu, celui de l'élément est gardé.
        assert_eq!(ext.handles(), 1);
        assert!(ext.fuel_left() < Limits::default().fuel_per_call);
        // Le handle gardé sert à l'appel suivant.
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "again"), Ok(()));
        assert_eq!(doc.get_attribute(section, "class"), Some("section"));
        // Plus après une navigation.
        ext.navigated();
        assert_eq!(ext.handles(), 0);
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "stale"), Ok(()));
        assert_eq!(doc.get_attribute(section, "class"), Some("section"));
    }

    #[test]
    fn errors_reach_the_extension_as_codes() {
        let mut ext = extension(Limits::default());
        let mut doc = Document::new();
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "bad"), Ok(()));
        // Rien n'a été ajouté au document.
        assert!(doc.find_html_element(doc.root(), "section").is_none());
    }

    #[test]
    fn a_call_stops_when_its_fuel_runs_out() {
        let limits = Limits {
            fuel_per_call: 100_000,
            ..Limits::default()
        };
        let mut ext = extension(limits);
        let mut doc = Document::new();
        assert_eq!(
            ext.call(&mut doc, Access::ReadWrite, "spin"),
            Err(ExtensionError::OutOfFuel)
        );
        // Le document est revenu à la page, et l'appel suivant repart
        // avec un carburant neuf.
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "run"), Ok(()));
        assert!(doc.find_html_element(doc.root(), "section").is_some());
    }

    #[test]
    fn traps_missing_exports_and_bad_modules_are_errors() {
        let mut ext = extension(Limits::default());
        let mut doc = Document::new();
        assert!(matches!(
            ext.call(&mut doc, Access::ReadWrite, "trap"),
            Err(ExtensionError::Trap(_))
        ));
        assert_eq!(
            ext.call(&mut doc, Access::ReadWrite, "absent"),
            Err(ExtensionError::NoSuchExport("absent".to_owned()))
        );
        // `grow` existe mais n'a pas la signature attendue.
        assert!(matches!(
            ext.call(&mut doc, Access::ReadWrite, "grow"),
            Err(ExtensionError::NoSuchExport(_))
        ));
        assert!(matches!(
            Extension::load(b"pas du wasm", Limits::default(), Capabilities::DOM),
            Err(ExtensionError::Load(_))
        ));
        let unknown = wat::parse_str(r#"(module (import "ailleurs" "f" (func)))"#).expect("module");
        assert!(matches!(
            Extension::load(&unknown, Limits::default(), Capabilities::DOM),
            Err(ExtensionError::Load(_))
        ));
    }

    /// Module qui importe tout et note dans des exports ce que chaque
    /// fonction lui répond.
    const PROBE: &str = r#"
        (module
          (import "rutilium_dom" "document" (func $document (result i64)))
          (import "rutilium_dom" "create_element" (func $create (param i32 i32) (result i64)))
          (import "rutilium_dom" "append_child" (func $append (param i64 i64) (result i32)))
          (import "rutilium_dom" "set_attribute"
            (func $set (param i64 i32 i32 i32 i32) (result i32)))
          (import "rutilium_dom" "remove" (func $remove (param i64) (result i32)))
          (import "rutilium_dom" "release" (func $release (param i64) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "div")
          ;; Tout est refusé : le document ne se lit même pas.
          (func (export "nothing")
            (if (i64.ne (call $document) (i64.const -104)) (then unreachable))
            (if (i64.ne (call $create (i32.const 0) (i32.const 3)) (i64.const -104))
              (then unreachable)))
          ;; Lecture seule : le document se lit, aucune écriture ne passe.
          (func (export "read_only") (param $given i64) (local $doc i64)
            (local.set $doc (call $document))
            (if (i64.lt_s (local.get $doc) (i64.const 0)) (then unreachable))
            (if (i64.ne (call $create (i32.const 0) (i32.const 3)) (i64.const -104))
              (then unreachable))
            (if (i32.ne (call $append (local.get $doc) (local.get $given)) (i32.const 104))
              (then unreachable))
            (if (i32.ne
                  (call $set (local.get $given) (i32.const 0) (i32.const 3) (i32.const 0) (i32.const 3))
                  (i32.const 104))
              (then unreachable))
            (if (i32.ne (call $remove (local.get $given)) (i32.const 104)) (then unreachable))
            ;; Rendre un handle reste permis.
            (if (call $release (local.get $doc)) (then unreachable))
            (if (call $release (local.get $given)) (then unreachable))))
    "#;

    #[test]
    fn a_missing_capability_is_a_missing_import() {
        let probe = wat::parse_str(PROBE).expect("module");
        // Le module demande l'écriture : sans elle, il ne se charge pas.
        for capabilities in [
            Capabilities::default(),
            Capabilities {
                dom_read: true,
                dom_write: false,
            },
            Capabilities {
                dom_read: false,
                dom_write: true,
            },
        ] {
            assert!(matches!(
                Extension::load(&probe, Limits::default(), capabilities),
                Err(ExtensionError::Load(_))
            ));
        }
        assert!(Extension::load(&probe, Limits::default(), Capabilities::DOM).is_ok());
        // Un module qui ne demande rien se charge sans aucune capacité.
        let inert = wat::parse_str(r#"(module (func (export "run")))"#).expect("module");
        let mut ext =
            Extension::load(&inert, Limits::default(), Capabilities::default()).expect("inerte");
        assert_eq!(ext.call(&mut Document::new(), Access::None, "run"), Ok(()));
    }

    /// `garder` crée un élément détaché et garde son handle ; `rendre` le
    /// rend.
    const KEEPER: &str = r#"
        (module
          (import "rutilium_dom" "create_element" (func $create (param i32 i32) (result i64)))
          (import "rutilium_dom" "release" (func $release (param i64) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "div")
          (global $kept (mut i64) (i64.const 0))
          (func (export "garder")
            (global.set $kept (call $create (i32.const 0) (i32.const 3))))
          (func (export "rendre")
            (drop (call $release (global.get $kept)))))
    "#;

    #[test]
    fn a_node_an_extension_holds_is_not_freed() {
        let keeper = wat::parse_str(KEEPER).expect("module");
        let mut ext =
            Extension::load(&keeper, Limits::default(), Capabilities::DOM).expect("chargement");
        let mut doc = Document::new();
        let nothing = std::collections::HashSet::new();

        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "garder"), Ok(()));
        assert_eq!(ext.handles(), 1);
        // L'élément est détaché et aucun script ne le désigne : seul le
        // handle de l'extension le retient.
        assert!(doc.free_detached(&nothing).is_empty());

        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "rendre"), Ok(()));
        assert_eq!(doc.free_detached(&nothing).len(), 1);

        // Une extension déchargée ne retient plus rien.
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "garder"), Ok(()));
        ext.unload(&mut doc);
        assert_eq!(doc.free_detached(&nothing).len(), 1);
    }

    #[test]
    fn access_to_a_document_is_decided_at_each_call() {
        let probe = wat::parse_str(PROBE).expect("module");
        let mut ext =
            Extension::load(&probe, Limits::default(), Capabilities::DOM).expect("chargement");
        let mut doc = Document::new();
        let element = doc
            .create_element_checked("p", Namespace::Html)
            .expect("élément");
        doc.pre_insert(element, doc.root(), None)
            .expect("insertion");
        doc.record_mutations(true);

        // Aucun droit sur ce document : rien ne se lit, et l'hôte ne peut
        // pas non plus désigner un nœud à l'extension.
        assert_eq!(ext.call(&mut doc, Access::None, "nothing"), Ok(()));
        assert_eq!(
            ext.call_on(&mut doc, Access::None, "read_only", element),
            Err(ExtensionError::NotAllowed)
        );
        // Lecture seule : toute écriture est refusée, le document n'a pas bougé.
        assert_eq!(
            ext.call_on(&mut doc, Access::Read, "read_only", element),
            Ok(())
        );
        assert!(doc.take_mutations().is_empty());
        assert_eq!(doc.node(element).parent, Some(doc.root()));
        assert_eq!(ext.handles(), 0);
        // Le droit ne survit pas à l'appel : le même export, avec
        // l'écriture, voit ses écritures passer et s'arrête donc.
        assert!(matches!(
            ext.call_on(&mut doc, Access::ReadWrite, "read_only", element),
            Err(ExtensionError::Trap(_))
        ));
    }

    #[test]
    fn a_component_is_refused_at_load() {
        // wasmi n'exécute que des modules : un composant (Component Model)
        // est refusé proprement, il ne fait pas paniquer l'hôte.
        let component = wat::parse_str("(component)").expect("composant");
        assert!(matches!(
            Extension::load(&component, Limits::default(), Capabilities::DOM),
            Err(ExtensionError::Load(_))
        ));
    }

    #[test]
    fn memory_cannot_grow_past_its_limit() {
        // Une page de 64 Kio au départ, limite à deux pages : `memory.grow`
        // de trois pages échoue (-1) et le module s'arrête lui-même.
        let wasm = wat::parse_str(
            r#"(module
                 (memory (export "memory") 1)
                 (func (export "small")
                   (if (i32.eq (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable)))
                 (func (export "large")
                   (if (i32.ne (memory.grow (i32.const 3)) (i32.const -1)) (then unreachable))))"#,
        )
        .expect("module");
        let limits = Limits {
            memory_bytes: 2 * 65_536,
            ..Limits::default()
        };
        let mut ext = Extension::load(&wasm, limits, Capabilities::DOM).expect("chargement");
        let mut doc = Document::new();
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "small"), Ok(()));
        assert_eq!(ext.call(&mut doc, Access::ReadWrite, "large"), Ok(()));
    }
}
