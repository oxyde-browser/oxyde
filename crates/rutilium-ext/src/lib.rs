//! Liaison hôte des extensions WebAssembly (issue #73).
//!
//! Une extension ne voit jamais un nœud du DOM : elle tient un [`Handle`],
//! un index et une génération dans une table tenue par l'hôte
//! ([`HandleTable`]), une table par instance d'extension. Les erreurs du DOM
//! core lui parviennent sous forme de codes ([`ErrorCode`]).
//!
//! Ce crate ne contient aucune logique du DOM : il traduit des handles en
//! [`NodeId`] et des [`DomError`] en codes, et laisse `rutilium_dom` décider de
//! tout le reste. Il ne dépend d'aucun runtime Wasm ; les fonctions hôtes
//! qui s'en serviront viendront avec lui (issue #80).
//!
//! # Ce qu'un handle garantit
//!
//! - Un handle libéré est refusé ([`HandleError::Stale`]), même si son
//!   emplacement a été réattribué depuis : il ne désigne jamais un autre nœud.
//! - Après une navigation ([`HandleTable::clear`]), tous les handles
//!   d'avant sont refusés.
//! - Une instance ne lit que sa propre table. Un nombre copié depuis une
//!   autre extension y est soit refusé, soit le handle d'un nœud que
//!   l'instance tient déjà : il ne donne accès à rien de plus.
//!
//! LIMITES CONNUES : pas de permissions par extension ni par domaine (issue
//! #76) ; une génération qui a épuisé ses valeurs retire son
//! emplacement de la table plutôt que de revenir à zéro. Les 2³¹ générations
//! d'un emplacement tiennent le handle sur 63 bits.

use rutilium_dom::{DomError, DomErrorKind, NodeId};

mod host;

pub use host::{Access, Capabilities, Extension, ExtensionError, Limits};

/// Nombre maximal de handles vivants par instance : une extension qui en
/// demande sans jamais en rendre s'arrête là.
pub const MAX_HANDLES: usize = 1 << 20;

/// Dernière génération d'un emplacement : un handle tient ainsi sur 63 bits
/// et traverse la frontière Wasm comme un `i64` positif.
const MAX_GENERATION: u32 = i32::MAX as u32;

/// Handle d'un nœud, tel qu'une extension le tient : un index dans la table
/// de son instance et la génération de cet emplacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handle {
    index: u32,
    generation: u32,
}

impl Handle {
    /// Le handle sous la forme qui traverse la frontière Wasm : la
    /// génération dans les 32 bits de poids fort, l'index dans les autres.
    #[must_use]
    pub fn to_bits(self) -> u64 {
        (u64::from(self.generation) << 32) | u64::from(self.index)
    }

    /// Relit un handle venu de l'extension. Tout nombre est accepté ici ;
    /// c'est [`HandleTable::get`] qui dit s'il désigne quelque chose.
    #[must_use]
    pub fn from_bits(bits: u64) -> Self {
        Self {
            // Les 32 bits de poids faible, puis les 32 de poids fort.
            index: (bits & 0xffff_ffff) as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

/// Refus d'un handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleError {
    /// L'index ne désigne aucun emplacement de la table.
    Unknown,
    /// L'emplacement a été libéré, ou réattribué, depuis que ce handle a
    /// été donné.
    Stale,
    /// La table est pleine ([`MAX_HANDLES`]).
    Full,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    generation: u32,
    /// Le nœud désigné ; `None` si l'emplacement est libre.
    node: Option<NodeId>,
}

/// Table des handles d'une instance d'extension.
#[derive(Clone, Debug, Default)]
pub struct HandleTable {
    slots: Vec<Slot>,
    /// Emplacements libres et réutilisables.
    free: Vec<u32>,
    live: usize,
}

impl HandleTable {
    /// Table vide.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Nombre de handles vivants.
    #[must_use]
    pub fn len(&self) -> usize {
        self.live
    }

    /// Vrai si aucun handle n'est vivant.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Donne un handle pour `node`. Deux appels pour le même nœud donnent
    /// deux handles : c'est à l'extension de rendre ceux qu'elle ne garde pas.
    ///
    /// # Errors
    ///
    /// [`HandleError::Full`] si la table a atteint [`MAX_HANDLES`].
    pub fn insert(&mut self, node: NodeId) -> Result<Handle, HandleError> {
        if self.live >= MAX_HANDLES {
            return Err(HandleError::Full);
        }
        let index = match self.free.pop() {
            Some(index) => index,
            None => {
                let index = u32::try_from(self.slots.len()).map_err(|_| HandleError::Full)?;
                self.slots.push(Slot {
                    generation: 0,
                    node: None,
                });
                index
            }
        };
        let slot = self
            .slots
            .get_mut(index as usize)
            .ok_or(HandleError::Unknown)?;
        slot.node = Some(node);
        self.live += 1;
        Ok(Handle {
            index,
            generation: slot.generation,
        })
    }

    /// Le nœud que désigne `handle`.
    ///
    /// # Errors
    ///
    /// [`HandleError::Unknown`] pour un index hors de la table,
    /// [`HandleError::Stale`] pour un handle libéré ou d'avant une
    /// navigation.
    pub fn get(&self, handle: Handle) -> Result<NodeId, HandleError> {
        let slot = self
            .slots
            .get(handle.index as usize)
            .ok_or(HandleError::Unknown)?;
        match slot.node {
            Some(node) if slot.generation == handle.generation => Ok(node),
            _ => Err(HandleError::Stale),
        }
    }

    /// Libère `handle` : il sera refusé désormais, et son emplacement
    /// pourra resservir sous une autre génération.
    ///
    /// # Errors
    ///
    /// Comme [`HandleTable::get`] : on ne libère pas deux fois.
    pub fn release(&mut self, handle: Handle) -> Result<(), HandleError> {
        self.get(handle)?;
        self.retire(handle.index);
        Ok(())
    }

    /// Nœuds que désignent les handles vivants.
    #[must_use]
    pub fn nodes(&self) -> Vec<NodeId> {
        self.slots.iter().filter_map(|slot| slot.node).collect()
    }

    /// Navigation : tous les handles donnés jusqu'ici sont refusés.
    pub fn clear(&mut self) {
        for index in 0..self.slots.len() {
            if self.slots[index].node.is_some() {
                self.retire(u32::try_from(index).unwrap_or(u32::MAX));
            }
        }
    }

    /// Vide l'emplacement `index` et change sa génération.
    fn retire(&mut self, index: u32) {
        let Some(slot) = self.slots.get_mut(index as usize) else {
            return;
        };
        if slot.node.take().is_some() {
            self.live = self.live.saturating_sub(1);
        }
        // Quand toutes les générations ont servi, l'emplacement est retiré :
        // il n'est plus proposé.
        if slot.generation < MAX_GENERATION {
            slot.generation += 1;
            self.free.push(index);
        }
    }
}

/// Code d'erreur rendu à une extension (`dom-error`). Les valeurs sont
/// stables : elles font partie de l'interface des extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ErrorCode {
    /// `HierarchyRequestError`.
    HierarchyRequest = 1,
    /// `NotFoundError`.
    NotFound = 2,
    /// `InvalidNodeTypeError`.
    InvalidNodeType = 3,
    /// `IndexSizeError`.
    IndexSize = 4,
    /// `WrongDocumentError`.
    WrongDocument = 5,
    /// `InvalidStateError`.
    InvalidState = 6,
    /// `NotSupportedError`.
    NotSupported = 7,
    /// `InvalidCharacterError`.
    InvalidCharacter = 8,
    /// `NamespaceError`.
    Namespace = 9,
    /// `InUseAttributeError`.
    InUseAttribute = 10,
    /// `SyntaxError`.
    Syntax = 11,
    /// `NoModificationAllowedError`.
    NoModificationAllowed = 12,
    /// Handle inconnu, libéré ou d'avant une navigation.
    BadHandle = 100,
    /// Trop de handles vivants.
    TooManyHandles = 101,
    /// Adresse hors de la mémoire de l'extension, ou mémoire non exportée.
    BadMemory = 102,
    /// Octets qui ne sont pas de l'UTF-8 valide.
    BadString = 103,
    /// L'extension n'a pas ce droit sur le document prêté.
    NotAllowed = 104,
}

impl ErrorCode {
    /// La valeur qui traverse la frontière Wasm.
    #[must_use]
    pub fn to_u32(self) -> u32 {
        self as u32
    }
}

impl From<DomErrorKind> for ErrorCode {
    fn from(kind: DomErrorKind) -> Self {
        match kind {
            DomErrorKind::HierarchyRequest => Self::HierarchyRequest,
            DomErrorKind::NotFound => Self::NotFound,
            DomErrorKind::InvalidNodeType => Self::InvalidNodeType,
            DomErrorKind::IndexSize => Self::IndexSize,
            DomErrorKind::WrongDocument => Self::WrongDocument,
            DomErrorKind::InvalidState => Self::InvalidState,
            DomErrorKind::NotSupported => Self::NotSupported,
            DomErrorKind::InvalidCharacter => Self::InvalidCharacter,
            DomErrorKind::Namespace => Self::Namespace,
            DomErrorKind::InUseAttribute => Self::InUseAttribute,
            DomErrorKind::Syntax => Self::Syntax,
            DomErrorKind::NoModificationAllowed => Self::NoModificationAllowed,
        }
    }
}

impl From<&DomError> for ErrorCode {
    fn from(error: &DomError) -> Self {
        error.kind.into()
    }
}

impl From<HandleError> for ErrorCode {
    fn from(error: HandleError) -> Self {
        match error {
            HandleError::Unknown | HandleError::Stale => Self::BadHandle,
            HandleError::Full => Self::TooManyHandles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La description WIT est valide, et ses interfaces portent bien les
    /// fonctions que l'hôte offre aujourd'hui.
    #[test]
    fn the_wit_description_parses() {
        let mut resolve = wit_parser::Resolve::default();
        let package = resolve
            .push_str("dom.wit", include_str!("../wit/dom.wit"))
            .expect("WIT valide");
        let interfaces = &resolve.packages[package].interfaces;
        let functions = |name: &str| -> Vec<&str> {
            resolve.interfaces[interfaces[name]]
                .functions
                .keys()
                .map(String::as_str)
                .collect()
        };
        assert!(functions("read").contains(&"document"));
        for offered in ["create-element", "append-child", "set-attribute", "remove"] {
            assert!(functions("write").contains(&offered), "{offered}");
        }
        assert!(functions("events").contains(&"dispatch"));
        // Lecture et écriture ne partagent aucune fonction.
        assert!(
            functions("read")
                .iter()
                .all(|f| !functions("write").contains(f))
        );
        assert_eq!(resolve.packages[package].worlds.len(), 2);
    }
    use rutilium_dom::{Document, Namespace};

    fn nodes(count: usize) -> (Document, Vec<NodeId>) {
        let mut doc = Document::new();
        let nodes = (0..count)
            .map(|_| doc.create_element("div", Namespace::Html, Vec::new()))
            .collect();
        (doc, nodes)
    }

    #[test]
    fn a_released_handle_never_names_another_node() {
        let (_doc, n) = nodes(2);
        let mut table = HandleTable::new();
        let first = table.insert(n[0]).expect("handle");
        assert_eq!(table.get(first), Ok(n[0]));
        assert_eq!(table.release(first), Ok(()));
        assert_eq!(table.get(first), Err(HandleError::Stale));
        assert_eq!(table.release(first), Err(HandleError::Stale));
        // L'emplacement ressert, sous une autre génération.
        let second = table.insert(n[1]).expect("handle");
        assert_eq!(second.index, first.index);
        assert_ne!(second, first);
        assert_eq!(table.get(first), Err(HandleError::Stale));
        assert_eq!(table.get(second), Ok(n[1]));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn handles_do_not_survive_a_navigation() {
        let (_doc, n) = nodes(3);
        let mut table = HandleTable::new();
        let handles: Vec<Handle> = n
            .iter()
            .map(|node| table.insert(*node).expect("handle"))
            .collect();
        table.clear();
        assert!(table.is_empty());
        for handle in &handles {
            assert_eq!(table.get(*handle), Err(HandleError::Stale));
        }
        let fresh = table.insert(n[0]).expect("handle");
        assert!(!handles.contains(&fresh));
        assert_eq!(table.get(fresh), Ok(n[0]));
    }

    #[test]
    fn a_handle_from_another_instance_gives_nothing_more() {
        let (_doc, n) = nodes(3);
        let mut mine = HandleTable::new();
        let mut theirs = HandleTable::new();
        let my_node = mine.insert(n[0]).expect("handle");
        let _ = theirs.insert(n[1]).expect("handle");
        let their_secret = theirs.insert(n[2]).expect("handle");
        // Le nombre de l'autre instance, lu dans ma table : inconnu.
        assert_eq!(mine.get(their_secret), Err(HandleError::Unknown));
        // Ou, s'il tombe sur un de mes emplacements, un nœud que je tiens déjà.
        let copied = Handle::from_bits(my_node.to_bits());
        assert_eq!(mine.get(copied), Ok(n[0]));
    }

    #[test]
    fn handles_cross_the_boundary_as_numbers() {
        let (_doc, n) = nodes(1);
        let mut table = HandleTable::new();
        let first = table.insert(n[0]).expect("handle");
        table.release(first).expect("libéré");
        let second = table.insert(n[0]).expect("handle");
        assert_eq!(Handle::from_bits(second.to_bits()), second);
        assert_ne!(second.to_bits(), first.to_bits());
        // Un nombre quelconque est refusé, sans panique.
        for bits in [0, 1, u64::MAX, 1 << 32, 0xdead_beef_0000_0007] {
            let _ = table.get(Handle::from_bits(bits));
        }
        assert_eq!(
            table.get(Handle::from_bits(u64::MAX)),
            Err(HandleError::Unknown)
        );
    }

    #[test]
    fn an_exhausted_slot_is_retired() {
        let (_doc, n) = nodes(1);
        let mut table = HandleTable::new();
        let first = table.insert(n[0]).expect("handle");
        table.slots[0].generation = MAX_GENERATION;
        let last = Handle {
            index: first.index,
            generation: MAX_GENERATION,
        };
        assert_eq!(table.release(last), Ok(()));
        // L'emplacement ne revient pas à la génération 0.
        let next = table.insert(n[0]).expect("handle");
        assert_ne!(next.index, first.index);
        assert_eq!(table.get(first), Err(HandleError::Stale));
    }

    #[test]
    fn every_dom_error_has_a_code() {
        let doc = Document::new();
        let root = doc.root();
        // Une erreur du core, telle qu'elle en sort.
        let error = doc
            .substring_character_data(root, 1, 1)
            .expect_err("hors des données");
        assert_eq!(ErrorCode::from(&error), ErrorCode::IndexSize);
        assert_eq!(ErrorCode::from(&error).to_u32(), 4);
        assert_eq!(ErrorCode::from(HandleError::Stale), ErrorCode::BadHandle);
        assert_eq!(ErrorCode::from(HandleError::Full).to_u32(), 101);
    }
}
