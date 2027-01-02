//! Tas d'objets et ramasse-miettes traçant (marquage puis balayage).
//!
//! Le tas est une arène : les objets vivent dans un `Vec` et sont désignés
//! par leur index ([`ObjId`]). Ce choix garde le moteur en Rust sûr, sans
//! aucun pointeur brut. Les emplacements libérés sont réutilisés.
//!
//! INVARIANT : un `ObjId` atteignable depuis les racines désigne toujours un
//! emplacement occupé. Un identifiant périmé ne peut pas provoquer d'accès
//! mémoire invalide : il désigne au pire un autre objet ou l'objet vide.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use indexmap::IndexMap;

/// Properties whose key is a symbol. Most objects have none: the table is
/// created with the first one, and an object without any stays small.
#[derive(Clone, Debug, Default)]
pub(crate) struct SymbolMap(Option<Box<IndexMap<Symbol, Property, foldhash::fast::RandomState>>>);

impl SymbolMap {
    pub(crate) fn get(&self, key: &Symbol) -> Option<&Property> {
        self.0.as_ref()?.get(key)
    }

    pub(crate) fn get_mut(&mut self, key: &Symbol) -> Option<&mut Property> {
        self.0.as_mut()?.get_mut(key)
    }

    pub(crate) fn contains_key(&self, key: &Symbol) -> bool {
        self.get(key).is_some()
    }

    pub(crate) fn insert(&mut self, key: Symbol, property: Property) -> Option<Property> {
        self.0.get_or_insert_default().insert(key, property)
    }

    /// Removes `key`; the others keep their order.
    pub(crate) fn shift_remove(&mut self, key: &Symbol) -> Option<Property> {
        self.0.as_mut()?.shift_remove(key)
    }

    pub(crate) fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |map| map.len())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Properties in the order of their creation.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&Symbol, &Property)> {
        self.0.iter().flat_map(|map| map.iter())
    }
}

use crate::bytecode::{FunctionProto, Reg};
use crate::names::NameMap;
use crate::value::{JsStr, ObjId, PropertyKey, Symbol, Value};
use crate::vm::{NativeDataFn, NativeFn, Resume};

/// Référence à une cellule de variable capturée par une fermeture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UpId(pub(crate) u32);

/// Variable capturée : encore dans la pile de registres, ou déplacée dans le tas.
#[derive(Clone, Debug)]
pub(crate) enum Upvalue {
    /// Index absolu dans la pile de registres.
    Open(usize),
    Closed(Value),
}

/// Contenu d'une propriété.
#[derive(Clone, Debug)]
pub(crate) enum Slot {
    Data(Value),
    Accessor {
        get: Option<ObjId>,
        set: Option<ObjId>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Property {
    pub(crate) slot: Slot,
    pub(crate) writable: bool,
    pub(crate) enumerable: bool,
    pub(crate) configurable: bool,
}

impl Property {
    /// Propriété de données ordinaire (créée par affectation).
    pub(crate) fn data(value: Value) -> Self {
        Self {
            slot: Slot::Data(value),
            writable: true,
            enumerable: true,
            configurable: true,
        }
    }

    /// Propriété de données non énumérable (méthodes des objets natifs).
    pub(crate) fn hidden(value: Value) -> Self {
        Self {
            slot: Slot::Data(value),
            writable: true,
            enumerable: false,
            configurable: true,
        }
    }
}

/// Clé normalisée de `Map` et `Set` (égalité « SameValueZero »).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MapKey {
    Undefined,
    Null,
    Bool(bool),
    /// Bits du nombre, `-0` ramené à `+0` et `NaN` canonique.
    Number(u64),
    String(JsStr),
    Symbol(Symbol),
    BigInt(Arc<crate::bigint::BigInt>),
    Object(ObjId),
}

impl MapKey {
    pub(crate) fn from_value(value: &Value) -> Self {
        match value {
            Value::Undefined | Value::Hole => Self::Undefined,
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => {
                let normalized = if *n == 0.0 {
                    0.0
                } else if n.is_nan() {
                    f64::NAN
                } else {
                    *n
                };
                Self::Number(normalized.to_bits())
            }
            Value::String(s) => Self::String(JsStr::clone(s)),
            Value::Concat(c) => Self::String(c.flat()),
            Value::Symbol(s) => Self::Symbol(s.clone()),
            Value::BigInt(b) => Self::BigInt(Arc::clone(b)),
            Value::Object(id) => Self::Object(*id),
        }
    }
}

/// Fonction JavaScript compilée, avec les variables qu'elle capture.
#[derive(Clone, Debug)]
pub(crate) struct Closure {
    pub(crate) proto: Arc<FunctionProto>,
    held: Held,
}

/// What a function holds on to besides its code.
#[derive(Clone, Debug)]
enum Held {
    /// Up to three captured variables, and how many: most functions.
    Few(u8, [UpId; 3]),
    Many(Box<(Box<[UpId]>, Links)>),
}

/// What only methods, classes and the arrow functions written in them need.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Links {
    /// Lexical `this` of an arrow function.
    pub(crate) this: Option<Value>,
    /// `new.target` lexical d'une fonction fléchée.
    pub(crate) new_target: Value,
    /// Cellule du `this` d'un constructeur de classe dérivée, partagée par
    /// les fonctions fléchées créées avant `super()` : elles voient `this`
    /// dès qu'il est lié, et peuvent le lier elles-mêmes.
    pub(crate) this_cell: Option<UpId>,
    /// Constructeur de classe dérivée qui entoure une fonction fléchée :
    /// c'est lui que `super()` consulte.
    pub(crate) ctor: Option<ObjId>,
    /// Objet d'attache d'une méthode, pour résoudre `super`.
    pub(crate) home: Option<ObjId>,
    /// Constructeur de la classe mère (`super(...)`).
    pub(crate) parent: Option<ObjId>,
    /// Fonction d'initialisation des champs d'instance de la classe.
    pub(crate) fields: Option<ObjId>,
}

impl Links {
    pub(crate) const NONE: Self = Self {
        this: None,
        new_target: Value::Undefined,
        this_cell: None,
        ctor: None,
        home: None,
        parent: None,
        fields: None,
    };
}

/// The links of a function that has none.
static NO_LINKS: Links = Links::NONE;

impl Closure {
    pub(crate) fn new(proto: Arc<FunctionProto>, upvalues: Vec<UpId>, links: Links) -> Self {
        let mut few = [UpId(0); 3];
        let held = match (few.get_mut(..upvalues.len()), u8::try_from(upvalues.len())) {
            (Some(places), Ok(count)) if links == Links::NONE => {
                places.copy_from_slice(&upvalues);
                Held::Few(count, few)
            }
            _ => Held::Many(Box::new((upvalues.into_boxed_slice(), links))),
        };
        Self { proto, held }
    }

    /// The captured variables.
    pub(crate) fn upvalues(&self) -> &[UpId] {
        match &self.held {
            Held::Few(count, few) => few.get(..usize::from(*count)).unwrap_or_default(),
            Held::Many(held) => &held.0,
        }
    }

    pub(crate) fn links(&self) -> &Links {
        match &self.held {
            Held::Few(..) => &NO_LINKS,
            Held::Many(held) => &held.1,
        }
    }

    pub(crate) fn links_mut(&mut self) -> &mut Links {
        if let Held::Few(..) = self.held {
            let upvalues = self.upvalues().into();
            self.held = Held::Many(Box::new((upvalues, Links::NONE)));
        }
        match &mut self.held {
            Held::Many(held) => &mut held.1,
            Held::Few(..) => unreachable!("replaced just above"),
        }
    }
}

/// État d'un itérateur interne (`for…in`, `for…of`).
#[derive(Clone, Debug)]
pub(crate) enum IterState {
    /// Clés énumérables d'un objet, figées au début de la boucle.
    Keys {
        keys: Box<Walk<JsStr>>,
        /// Objet parcouru, pour sauter les clés supprimées en cours de route.
        target: Option<ObjId>,
    },
    /// Éléments d'un tableau, relus à chaque tour.
    Array { target: ObjId, index: usize },
    /// Entrées d'une `Map` ou d'un `Set`, relues à chaque tour : celles
    /// ajoutées en cours de route sont visitées, celles retirées ne le
    /// sont pas.
    Collection {
        target: ObjId,
        cursor: Cursor,
        kind: IndexedKind,
    },
    /// Valeurs figées (chaînes, itérables convertis).
    Values(Box<Walk<Value>>),
    /// Objet respectant le protocole d'itération (`next()` → `{ value, done }`).
    /// `done` : épuisé, ou fermé ; plus aucun appel ne lui sera fait.
    Protocol { source: Box<Source>, done: bool },
    /// Propriétés indexées d'un objet de type tableau, relues à chaque tour
    /// (`Array.prototype.keys`, `values`, `entries`).
    Indexed {
        target: ObjId,
        index: usize,
        kind: IndexedKind,
    },
}

/// A list that does not change, and the rank of its next item.
#[derive(Clone, Debug)]
pub(crate) struct Walk<T> {
    pub(crate) items: Box<[T]>,
    pub(crate) index: usize,
}

impl<T> Walk<T> {
    pub(crate) fn new(items: Box<[T]>) -> Box<Self> {
        Box::new(Self { items, index: 0 })
    }
}

impl<T: Clone> Walk<T> {
    pub(crate) fn step(&mut self) -> Option<T> {
        let item = self.items.get(self.index)?.clone();
        self.index += 1;
        Some(item)
    }
}

/// An object that follows the iteration protocol, and its `next`.
#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub(crate) iterator: Value,
    pub(crate) next: Value,
}

/// Position d'un parcours de `Map` ou de `Set`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cursor {
    /// Rang de la prochaine entrée ; `usize::MAX` une fois le parcours fini.
    pub(crate) index: usize,
    /// Nombre de retraits du journal déjà pris en compte.
    pub(crate) seen: usize,
}

/// Journal des retraits d'une `Map` ou d'un `Set` qu'on parcourt : un
/// retrait décale les entrées qui le suivent, et chaque parcours en cours
/// recule d'autant.
///
/// LIMITE CONNUE : le journal ne garde que les derniers retraits ; un
/// parcours qui en laisse passer plus de [`RemovalLog::WINDOW`] entre deux
/// pas peut sauter ou revoir des entrées.
#[derive(Debug, Default)]
pub(crate) struct RemovalLog {
    /// Nombre de retraits oubliés, plus anciens que `removed`.
    base: usize,
    /// Rangs retirés, dans l'ordre ; [`RemovalLog::CLEARED`] pour un `clear`.
    removed: Vec<usize>,
}

impl RemovalLog {
    /// Marque d'un `clear` : toutes les entrées sont parties.
    pub(crate) const CLEARED: usize = usize::MAX;
    /// Nombre de retraits toujours gardés.
    const WINDOW: usize = 4096;

    pub(crate) fn record(&mut self, index: usize) {
        if self.removed.len() >= 2 * Self::WINDOW {
            self.removed.drain(..Self::WINDOW);
            self.base += Self::WINDOW;
        }
        self.removed.push(index);
    }

    /// Nombre de retraits enregistrés depuis le début.
    pub(crate) fn end(&self) -> usize {
        self.base + self.removed.len()
    }

    /// Applique à `cursor` les retraits qu'il n'a pas encore vus.
    pub(crate) fn catch_up(&self, cursor: &mut Cursor) {
        let from = cursor.seen.saturating_sub(self.base);
        for &removed in self.removed.get(from..).unwrap_or(&[]) {
            if removed == Self::CLEARED {
                cursor.index = 0;
            } else if removed < cursor.index {
                cursor.index -= 1;
            }
        }
        cursor.seen = self.end();
    }
}

/// Ce que rend un itérateur de tableau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IndexedKind {
    Keys,
    Values,
    Entries,
}

/// Cadre d'exécution d'une coroutine suspendue, sorti de la pile.
#[derive(Clone, Debug)]
pub(crate) struct SavedFrame {
    pub(crate) closure: ObjId,
    pub(crate) scope: Option<ObjId>,
    pub(crate) proto: Arc<FunctionProto>,
    pub(crate) pc: usize,
    pub(crate) this: Value,
    pub(crate) new_target: Value,
    pub(crate) args: Vec<Value>,
    pub(crate) handlers: Vec<(u32, Reg)>,
    /// Fenêtre de registres au moment de la suspension.
    pub(crate) registers: Vec<Value>,
    /// Variables capturées qui étaient encore dans la pile : (registre, cellule).
    /// Leur valeur vit dans la cellule pendant la suspension.
    pub(crate) upvalues: Vec<(usize, UpId)>,
    /// Registre qui reçoit la valeur transmise à la reprise.
    pub(crate) resume_reg: Reg,
    /// Vrai si la suspension vient d'un `await` (et non d'un `yield`).
    pub(crate) awaiting: bool,
}

/// Nature d'une coroutine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoKind {
    /// `function*`
    Generator,
    /// `async function`
    Async,
    /// `async function*`
    AsyncGenerator,
}

/// Appel à `next`, `return` ou `throw` d'un générateur async, en attente.
#[derive(Clone, Debug)]
pub(crate) struct AsyncRequest {
    /// Reprise demandée ; `None` une fois transmise au générateur.
    pub(crate) mode: Option<Resume>,
    /// Promesse rendue à l'appelant.
    pub(crate) promise: ObjId,
}

/// État d'une coroutine (générateur ou fonction async).
#[derive(Clone, Debug)]
pub(crate) enum CoState {
    /// Créée mais pas encore démarrée.
    Start {
        closure: ObjId,
        this: Value,
        args: Vec<Value>,
    },
    Suspended(Box<SavedFrame>),
    Running,
    Done,
}

#[derive(Clone, Debug)]
pub(crate) struct Coroutine {
    pub(crate) state: CoState,
    pub(crate) kind: CoKind,
    /// Promesse rendue par l'appel d'une fonction async.
    pub(crate) promise: Option<ObjId>,
    /// Requêtes d'un générateur async, la plus ancienne en tête.
    pub(crate) queue: std::collections::VecDeque<AsyncRequest>,
    /// Générateur async en cours d'exécution ou en attente d'une promesse.
    pub(crate) busy: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum PromiseState {
    Pending,
    Fulfilled(Value),
    Rejected(Value),
}

/// Ce que devient le résultat d'une réaction de promesse.
#[derive(Clone, Debug)]
pub(crate) enum Derived {
    /// Rien n'en dépend (`await`, combinateurs internes).
    None,
    /// Promesse ordinaire, résolue avec le résultat du gestionnaire.
    Promise(ObjId),
    /// Fonctions `resolve` et `reject` d'une promesse créée par un
    /// constructeur du script (sous-classe, `Symbol.species`).
    Functions(Box<(Value, Value)>),
}

impl Derived {
    /// Ajoute à `out` les valeurs gardées en vie.
    pub(crate) fn trace(&self, out: &mut Vec<Value>) {
        match self {
            Self::None => {}
            Self::Promise(id) => out.push(Value::Object(*id)),
            Self::Functions(functions) => {
                out.push(functions.0.clone());
                out.push(functions.1.clone());
            }
        }
    }
}

/// Réaction enregistrée par `then` sur une promesse en attente.
#[derive(Clone, Debug)]
pub(crate) struct Reaction {
    pub(crate) on_fulfilled: Value,
    pub(crate) on_rejected: Value,
    pub(crate) target: Derived,
}

#[derive(Clone, Debug)]
pub(crate) struct PromiseData {
    pub(crate) state: PromiseState,
    pub(crate) reactions: Vec<Reaction>,
    /// Vrai dès qu'un gestionnaire a été attaché (rejets non gérés).
    pub(crate) handled: bool,
}

/// Boîte où `Atomics.notify` dépose, pour un agent, les jetons des attentes
/// asynchrones qu'il vient de réveiller. L'agent la relève entre deux tâches.
#[derive(Debug, Default)]
pub(crate) struct AsyncMailbox {
    woken: Mutex<Vec<u64>>,
    signal: Condvar,
}

impl AsyncMailbox {
    fn deliver(&self, token: u64) {
        relock(&self.woken).push(token);
        self.signal.notify_all();
    }

    /// Retire et rend les jetons déposés.
    pub(crate) fn take(&self) -> Vec<u64> {
        std::mem::take(&mut *relock(&self.woken))
    }

    /// Attend, `max` au plus, qu'un jeton soit déposé ; revient aussitôt
    /// s'il y en a déjà un.
    pub(crate) fn park(&self, max: std::time::Duration) {
        let woken = relock(&self.woken);
        if woken.is_empty() {
            drop(
                self.signal
                    .wait_timeout(woken, max)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }
}

/// Agent endormi par `Atomics.wait`, ou attente d'`Atomics.waitAsync`, sur
/// un octet d'un tampon partagé.
#[derive(Debug)]
struct Waiter {
    id: u64,
    /// Décalage, dans le tampon, de l'élément attendu.
    index: usize,
    notified: bool,
    /// Attente asynchrone : la boîte de son agent et le jeton à y déposer.
    mailbox: Option<(Arc<AsyncMailbox>, u64)>,
}

#[derive(Debug, Default)]
struct WaitList {
    waiters: Vec<Waiter>,
    next_id: u64,
}

/// Octets d'un `SharedArrayBuffer`. Plusieurs agents peuvent les lire et
/// les écrire en même temps : chaque octet est atomique, et les opérations
/// d'`Atomics`, qui portent sur plusieurs octets, se sérialisent par
/// [`SharedBytes::atomically`].
///
/// INVARIANT : `len` ne dépasse jamais `bytes.len()` (la capacité, fixée à
/// la création) et ne fait que croître.
#[derive(Debug)]
pub(crate) struct SharedBytes {
    bytes: Box<[AtomicU8]>,
    len: AtomicUsize,
    /// Verrou des opérations d'`Atomics`.
    operations: Mutex<()>,
    waiting: Mutex<WaitList>,
    wake: Condvar,
}

/// Verrou repris même empoisonné : les données qu'il garde restent
/// cohérentes après la panique d'un autre fil.
fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SharedBytes {
    /// Tampon partagé de `len` octets nuls, extensible jusqu'à `capacity`.
    pub(crate) fn new(len: usize, capacity: usize) -> Arc<Self> {
        let capacity = capacity.max(len);
        Arc::new(Self {
            bytes: (0..capacity).map(|_| AtomicU8::new(0)).collect(),
            len: AtomicUsize::new(len),
            operations: Mutex::new(()),
            waiting: Mutex::new(WaitList::default()),
            wake: Condvar::new(),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.len.load(Ordering::SeqCst)
    }

    /// Porte la longueur à `len` ; `false` si ce serait la réduire ou
    /// dépasser la capacité.
    pub(crate) fn grow(&self, len: usize) -> bool {
        if len > self.bytes.len() {
            return false;
        }
        // `fetch_max` : deux agents qui agrandissent en même temps ne se
        // font pas rétrécir l'un l'autre.
        let previous = self.len.fetch_max(len, Ordering::SeqCst);
        previous <= len
    }

    fn read(&self, start: usize, out: &mut [u8]) -> bool {
        let Some(cells) = start
            .checked_add(out.len())
            .filter(|end| *end <= self.len())
            .and_then(|end| self.bytes.get(start..end))
        else {
            return false;
        };
        for (slot, cell) in out.iter_mut().zip(cells) {
            *slot = cell.load(Ordering::Relaxed);
        }
        true
    }

    fn write(&self, start: usize, data: &[u8]) -> bool {
        let Some(cells) = start
            .checked_add(data.len())
            .filter(|end| *end <= self.len())
            .and_then(|end| self.bytes.get(start..end))
        else {
            return false;
        };
        for (cell, byte) in cells.iter().zip(data) {
            cell.store(*byte, Ordering::Relaxed);
        }
        true
    }

    /// Exécute `operation` sans qu'aucune autre opération d'`Atomics` ne
    /// s'intercale sur ce tampon.
    pub(crate) fn atomically<R>(&self, operation: impl FnOnce() -> R) -> R {
        let _guard = relock(&self.operations);
        operation()
    }

    /// `Atomics.wait` : endort l'agent sur l'élément de décalage `index`
    /// si `still_expected` est vrai au moment de s'endormir, `timeout` au
    /// plus. Renvoie `None` si la valeur avait changé, sinon `true` s'il a
    /// été réveillé par `notify`, `false` au terme du délai.
    pub(crate) fn wait(
        &self,
        index: usize,
        timeout: Option<std::time::Duration>,
        still_expected: impl FnOnce() -> bool,
    ) -> Option<bool> {
        let deadline = timeout.map(|t| std::time::Instant::now() + t);
        let mut list = relock(&self.waiting);
        // La comparaison se fait sous le verrou des dormeurs : un `notify`
        // ne peut pas passer entre elle et l'endormissement.
        if !self.atomically(still_expected) {
            return None;
        }
        list.next_id = list.next_id.wrapping_add(1);
        let id = list.next_id;
        list.waiters.push(Waiter {
            id,
            index,
            notified: false,
            mailbox: None,
        });
        loop {
            let position = list.waiters.iter().position(|w| w.id == id);
            if let Some(position) = position
                && list.waiters[position].notified
            {
                list.waiters.remove(position);
                return Some(true);
            }
            let remaining = match deadline {
                Some(deadline) => {
                    let now = std::time::Instant::now();
                    if now >= deadline {
                        list.waiters.retain(|w| w.id != id);
                        return Some(false);
                    }
                    Some(deadline - now)
                }
                None => None,
            };
            list = match remaining {
                Some(remaining) => {
                    self.wake
                        .wait_timeout(list, remaining)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self.wake.wait(list).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// `Atomics.waitAsync` : inscrit une attente sur l'élément de décalage
    /// `index` si `still_expected` est vrai à cet instant. Renvoie son
    /// numéro, ou `None` si la valeur avait changé. Au réveil, `token` est
    /// déposé dans `mailbox`.
    pub(crate) fn wait_async(
        &self,
        index: usize,
        mailbox: &Arc<AsyncMailbox>,
        token: u64,
        still_expected: impl FnOnce() -> bool,
    ) -> Option<u64> {
        let mut list = relock(&self.waiting);
        if !self.atomically(still_expected) {
            return None;
        }
        list.next_id = list.next_id.wrapping_add(1);
        let id = list.next_id;
        list.waiters.push(Waiter {
            id,
            index,
            notified: false,
            mailbox: Some((Arc::clone(mailbox), token)),
        });
        Some(id)
    }

    /// Retire l'attente asynchrone `id`, arrivée au terme de son délai.
    /// `false` si elle n'y est plus : un `notify` l'a réveillée entre-temps.
    pub(crate) fn cancel_async(&self, id: u64) -> bool {
        let mut list = relock(&self.waiting);
        let before = list.waiters.len();
        list.waiters.retain(|w| w.id != id);
        list.waiters.len() != before
    }

    /// `Atomics.notify` : réveille, dans l'ordre où ils se sont inscrits,
    /// `count` dormeurs au plus qui attendent sur `index`. Renvoie leur
    /// nombre. Une attente asynchrone quitte la liste aussitôt.
    pub(crate) fn notify(&self, index: usize, count: usize) -> usize {
        let mut list = relock(&self.waiting);
        let mut woken = 0;
        let mut asleep = false;
        let waiters = std::mem::take(&mut list.waiters);
        for mut waiter in waiters {
            if woken < count && waiter.index == index && !waiter.notified {
                woken += 1;
                if let Some((mailbox, token)) = waiter.mailbox.take() {
                    mailbox.deliver(token);
                    continue;
                }
                waiter.notified = true;
                asleep = true;
            }
            list.waiters.push(waiter);
        }
        drop(list);
        if asleep {
            self.wake.notify_all();
        }
        woken
    }
}

/// Octets d'un `ArrayBuffer` ou d'un `SharedArrayBuffer`.
#[derive(Clone, Debug)]
pub(crate) struct BufferData {
    /// Octets d'un tampon ordinaire ; vide pour un tampon partagé.
    bytes: Vec<u8>,
    /// Tampon détaché : il n'a plus d'octets et ses vues sont vides.
    pub(crate) detached: bool,
    /// Tampon immuable : ses octets ne changent plus, il ne se détache ni ne
    /// se redimensionne.
    pub(crate) immutable: bool,
    /// Taille maximale d'un tampon redimensionnable ; `None` : taille fixe.
    pub(crate) max_len: Option<usize>,
    /// Octets d'un `SharedArrayBuffer`.
    pub(crate) shared: Option<Arc<SharedBytes>>,
}

impl BufferData {
    /// Tampon ordinaire de `len` octets nuls.
    pub(crate) fn new(len: usize, max_len: Option<usize>) -> Self {
        Self {
            bytes: vec![0; len],
            detached: false,
            immutable: false,
            max_len,
            shared: None,
        }
    }

    /// Tampon partagé de `len` octets nuls.
    pub(crate) fn new_shared(len: usize, max_len: Option<usize>) -> Self {
        Self {
            bytes: Vec::new(),
            detached: false,
            immutable: false,
            max_len,
            shared: Some(SharedBytes::new(len, max_len.unwrap_or(len))),
        }
    }

    /// Vue sur un stockage partagé existant (tampon reçu d'un autre agent).
    pub(crate) fn from_shared(shared: Arc<SharedBytes>, max_len: Option<usize>) -> Self {
        Self {
            bytes: Vec::new(),
            detached: false,
            immutable: false,
            max_len,
            shared: Some(shared),
        }
    }

    /// Longueur courante, en octets.
    pub(crate) fn len(&self) -> usize {
        match &self.shared {
            Some(shared) => shared.len(),
            None => self.bytes.len(),
        }
    }

    /// Lit `size` octets (8 au plus) à partir de `start` ; `None` hors bornes.
    pub(crate) fn read(&self, start: usize, size: usize) -> Option<[u8; 8]> {
        let mut out = [0u8; 8];
        let slot = out.get_mut(..size)?;
        match &self.shared {
            Some(shared) => shared.read(start, slot).then_some(out),
            None => {
                let end = start.checked_add(size)?;
                slot.copy_from_slice(self.bytes.get(start..end)?);
                Some(out)
            }
        }
    }

    /// Écrit `data` à partir de `start` ; `false`, sans rien écrire, hors
    /// bornes.
    pub(crate) fn write(&mut self, start: usize, data: &[u8]) -> bool {
        match &self.shared {
            Some(shared) => shared.write(start, data),
            None => {
                let Some(slot) = start
                    .checked_add(data.len())
                    .and_then(|end| self.bytes.get_mut(start..end))
                else {
                    return false;
                };
                slot.copy_from_slice(data);
                true
            }
        }
    }

    /// Copie des `count` octets à partir de `start` ; vide hors bornes.
    pub(crate) fn copy_range(&self, start: usize, count: usize) -> Vec<u8> {
        match &self.shared {
            Some(shared) => {
                let mut out = vec![0; count];
                if shared.read(start, &mut out) {
                    out
                } else {
                    Vec::new()
                }
            }
            None => start
                .checked_add(count)
                .and_then(|end| self.bytes.get(start..end))
                .map(<[u8]>::to_vec)
                .unwrap_or_default(),
        }
    }

    /// The `count` bytes from `start` on, without a copy if they are not
    /// shared with another agent.
    pub(crate) fn bytes_at(&self, start: usize, count: usize) -> Option<Cow<'_, [u8]>> {
        if self.shared.is_some() {
            let out = self.copy_range(start, count);
            return (out.len() == count).then_some(Cow::Owned(out));
        }
        let end = start.checked_add(count)?;
        self.bytes.get(start..end).map(Cow::Borrowed)
    }

    /// Change la longueur d'un tampon ordinaire ; les octets ajoutés sont
    /// nuls. Sans effet sur un tampon partagé (voir [`SharedBytes::grow`]).
    pub(crate) fn resize(&mut self, len: usize) {
        if self.shared.is_none() {
            self.bytes.resize(len, 0);
        }
    }

    /// Retire ses octets à un tampon ordinaire, qui devient vide.
    pub(crate) fn take_bytes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    /// Donne ses octets à un tampon ordinaire.
    pub(crate) fn set_bytes(&mut self, bytes: Vec<u8>) {
        if self.shared.is_none() {
            self.bytes = bytes;
        }
    }
}

/// Type des éléments d'un tableau typé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ElementKind {
    Int8,
    Uint8,
    Uint8Clamped,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float16,
    Float32,
    Float64,
    BigInt64,
    BigUint64,
}

/// Vue typée sur un tampon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TypedArrayData {
    pub(crate) buffer: ObjId,
    pub(crate) kind: ElementKind,
    /// Décalage du premier élément, en octets.
    pub(crate) offset: usize,
    /// Nombre d'éléments ; `None` : la vue suit la longueur du tampon.
    pub(crate) length: Option<usize>,
}

/// A `DataView`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DataViewData {
    pub(crate) buffer: ObjId,
    pub(crate) offset: usize,
    /// `None` if the view follows the length of the buffer.
    pub(crate) length: Option<usize>,
}

/// Nature d'un objet (emplacements internes).
///
/// Every object has room for the largest variant: the large ones are boxed.
#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Ordinary,
    Array(Vec<Value>),
    Closure(Closure),
    Native {
        func: NativeFn,
        constructor: bool,
    },
    /// Fonction native accompagnée de valeurs capturées.
    NativeData {
        func: NativeDataFn,
        data: Box<[Value]>,
    },
    Coroutine(Box<Coroutine>),
    Promise(Box<PromiseData>),
    /// Date : valeur temporelle en millisecondes depuis 1970, ou `NaN`.
    Date(f64),
    ArrayBuffer(Box<BufferData>),
    TypedArray(Box<TypedArrayData>),
    /// Vue non typée sur un tampon ; `length` : `None` si elle suit sa longueur.
    DataView(Box<DataViewData>),
    /// Expression rationnelle compilée, avec le texte de son motif.
    RegExp {
        regex: Arc<crate::regexp::Regex>,
        source: JsStr,
        /// Créée par le constructeur `RegExp` lui-même, et non par une
        /// sous-classe : elle alimente `RegExp.$1` et accepte `compile`.
        legacy: bool,
    },
    Bound(Box<BoundData>),
    Error,
    /// Espace de noms d'un module (ECMA-262 §10.4.6) : ses propriétés de
    /// clé chaîne sont les liaisons exportées, vues comme des données.
    Namespace,
    /// Objet enveloppe de `Boolean`, `Number` ou `String`.
    Primitive(Value),
    Map(Box<IndexMap<MapKey, (Value, Value)>>),
    Set(Box<IndexMap<MapKey, Value>>),
    Iterator(IterState),
    /// Objet de l'hôte (nœud du DOM…) : classe et donnée opaques pour le moteur.
    Host {
        class: u32,
        data: u64,
    },
    /// Objet exotique `Proxy`.
    Proxy(ProxyData),
    /// Objet `arguments` : ses éléments et sa longueur sont des propriétés
    /// ordinaires.
    /// Objet `arguments`. Hors mode strict, ses premiers éléments sont liés
    /// aux paramètres de la fonction : capture du paramètre, ou `None` une
    /// fois le lien rompu.
    Arguments(Vec<Option<UpId>>),
    /// `WeakMap` et `WeakSet` (références fortes, voir `builtins::weak`).
    WeakMap(Box<IndexMap<MapKey, (Value, Value)>>),
    WeakSet(Box<IndexMap<MapKey, Value>>),
    /// `WeakRef` : sa cible.
    WeakRef(Value),
    FinalizationRegistry(Box<Registry>),
    /// Objet rendu par `JSON.rawJSON` : son texte est émis tel quel.
    RawJson,
    /// Objet rendu par une aide d'itérateur (`map`, `filter`, `Iterator.from`…).
    IteratorHelper(Box<IteratorHelper>),
}

/// What `bind` keeps: the function, its `this` and its first arguments.
#[derive(Clone, Debug)]
pub(crate) struct BoundData {
    pub(crate) target: ObjId,
    pub(crate) this: Value,
    pub(crate) args: Vec<Value>,
}

/// État d'un `FinalizationRegistry`.
#[derive(Clone, Debug)]
pub(crate) struct Registry {
    /// Fonction de nettoyage.
    pub(crate) cleanup: Value,
    /// Enregistrements : cible, valeur retenue, jeton de désinscription.
    pub(crate) cells: Vec<(Value, Value, Value)>,
}

/// Nature d'une aide d'itérateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HelperKind {
    Map,
    Filter,
    Take,
    Drop,
    FlatMap,
    /// `Iterator.concat` : parcourt `sources` l'une après l'autre.
    Concat,
    /// `chunks` : paquets de `remaining` valeurs.
    Chunks,
    /// `windows` : fenêtres glissantes de `remaining` valeurs.
    Windows,
    /// `Iterator.zip` et `zipKeyed` : état dans `zip`.
    Zip,
    /// Enveloppe de `Iterator.from` autour d'un itérateur étranger.
    Wrap,
    /// Itérateur de `String.prototype.matchAll` : `iterator` est
    /// l'expression, `next` le texte, `func` le drapeau global.
    RegExpString,
}

/// Ce que fait `Iterator.zip` quand ses itérateurs n'ont pas la même longueur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZipMode {
    /// S'arrête au premier épuisé.
    Shortest,
    /// Continue jusqu'au dernier, en complétant par le remplissage.
    Longest,
    /// Exige des longueurs égales.
    Strict,
}

/// État de `Iterator.zip` et `Iterator.zipKeyed`.
#[derive(Clone, Debug)]
pub(crate) struct ZipState {
    /// Itérateurs et leur `next` ; `None` : épuisé, le remplissage le remplace.
    pub(crate) iters: Vec<Option<(Value, Value)>>,
    /// Pour chaque rang, l'itérateur s'il est encore ouvert : c'est ce
    /// qu'il faut fermer si l'on s'arrête.
    pub(crate) open: Vec<Option<Value>>,
    pub(crate) mode: ZipMode,
    pub(crate) padding: Vec<Value>,
    /// `zipKeyed` : clés des résultats ; `None` : résultats en tableaux.
    pub(crate) keys: Option<Vec<crate::value::PropertyKey>>,
}

/// État d'une aide d'itérateur.
#[derive(Clone, Debug)]
pub(crate) struct IteratorHelper {
    pub(crate) kind: HelperKind,
    /// Itérateur sous-jacent et sa méthode `next`.
    pub(crate) iterator: Value,
    pub(crate) next: Value,
    /// Fonction de rappel (`map`, `filter`, `flatMap`).
    pub(crate) func: Value,
    /// Nombre de valeurs déjà passées à la fonction de rappel.
    pub(crate) counter: f64,
    /// Valeurs restant à prendre (`take`) ou à sauter (`drop`).
    pub(crate) remaining: f64,
    /// Itérateur interne en cours (`flatMap`, `concat`) et son `next`.
    pub(crate) inner: Option<(Value, Value)>,
    /// `concat` : (méthode d'itération, itérable) restant à parcourir.
    pub(crate) sources: Vec<(Value, Value)>,
    /// Valeurs en attente (`chunks`, `windows`).
    pub(crate) buffer: Vec<Value>,
    /// État de `Iterator.zip` et `zipKeyed`.
    pub(crate) zip: Option<Box<ZipState>>,
    pub(crate) started: bool,
    pub(crate) running: bool,
    pub(crate) done: bool,
}

/// Cible et gestionnaire d'un `Proxy` ; `None` une fois le proxy révoqué.
#[derive(Clone, Debug)]
pub(crate) struct ProxyData {
    pub(crate) target: Option<ObjId>,
    pub(crate) handler: Option<ObjId>,
    /// La cible était appelable à la création.
    pub(crate) callable: bool,
    /// La cible était un constructeur à la création.
    pub(crate) constructor: bool,
}

/// Objet hôte dont un script a changé le prototype (élément personnalisé) :
/// une propriété de sa chaîne de prototypes passe avant celle que l'hôte
/// servirait.
pub(crate) const CUSTOM_PROTO: u8 = 4;

/// `[[IsHTMLDDA]]` (ECMA-262 annex B.3.6), the case of `document.all`: false
/// in a condition, `"undefined"` for `typeof`, loosely equal to `undefined`
/// and `null`.
const UNDETECTABLE: u8 = 8;

#[derive(Clone, Debug)]
pub(crate) struct Object {
    pub(crate) proto: Option<ObjId>,
    pub(crate) props: NameMap,
    /// Propriétés dont la clé est un symbole (vide pour la plupart des objets).
    pub(crate) symbols: SymbolMap,
    pub(crate) kind: Kind,
    pub(crate) extensible: bool,
    /// [`crate::internal::DELETED_NAME`], [`crate::internal::DELETED_LENGTH`],
    /// [`CUSTOM_PROTO`] and [`UNDETECTABLE`].
    pub(crate) flags: u8,
    /// Royaume dans lequel l'objet a été créé ; pour une fonction, celui
    /// dans lequel elle s'exécute.
    pub(crate) realm: u16,
    /// See [`Object::scope`].
    scope: Option<ObjId>,
    /// Nested run during which the object was created or first changed (see
    /// [`Young::epoch`]).
    epoch: u32,
}

impl Object {
    /// For a function, top-level scope in which it looks up its free names:
    /// that of its module, or `None` for the global object.
    pub(crate) fn scope(&self) -> Option<ObjId> {
        self.scope
    }

    pub(crate) fn with_scope(mut self, scope: Option<ObjId>) -> Self {
        self.scope = scope;
        self
    }

    pub(crate) fn new(proto: Option<ObjId>, kind: Kind) -> Self {
        Self {
            proto,
            props: NameMap::default(),
            symbols: SymbolMap::default(),
            kind,
            extensible: true,
            flags: 0,
            scope: None,
            realm: 0,
            epoch: 0,
        }
    }

    /// Propriété propre désignée par `key`.
    pub(crate) fn prop(&self, key: &PropertyKey) -> Option<&Property> {
        match key {
            PropertyKey::String(s) => self.props.get(s),
            PropertyKey::Symbol(s) => self.symbols.get(s),
        }
    }

    /// Crée ou remplace la propriété propre `key`.
    pub(crate) fn insert_prop(&mut self, key: PropertyKey, property: Property) {
        match key {
            PropertyKey::String(s) => {
                self.props.insert(s, property);
            }
            PropertyKey::Symbol(s) => {
                self.symbols.insert(s, property);
            }
        }
    }

    pub(crate) fn is_callable(&self) -> bool {
        matches!(
            self.kind,
            Kind::Closure(_)
                | Kind::Native { .. }
                | Kind::NativeData { .. }
                | Kind::Bound(_)
                | Kind::Proxy(ProxyData { callable: true, .. })
        )
    }
}

/// Nombre d'allocations entre deux passages du ramasse-miettes, au minimum.
const GC_MIN_THRESHOLD: usize = 4096;

/// Objects a heap may always gain before the next full collection, up to
/// twice what it holds: about 16 MB.
const GC_LARGE_GROWTH: usize = 65_536;

/// The scripts must have this many times what full collections take: beyond,
/// the next one waits for a heap three times as large.
const GC_WORK: u32 = 16;

/// Time set aside for full collections while there are few of them, at most:
/// a page that loads needs several in a row, and frees much.
const GC_SPARE: Duration = Duration::from_millis(500);

/// Time between two counts of the functions no longer called. A page that
/// loads still calls many of those it has just left.
const PERIOD: Duration = Duration::from_secs(5);

/// Objects that a nested run creates, at least, before what it left behind is
/// looked for.
const YOUNG_MIN_THRESHOLD: usize = 16_384;

/// What the collector knows of a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// Not looked at: in use, whatever leads to it.
    Kept,
    /// May be freed, unless something leads to it.
    Unseen,
    Seen,
}

/// Entry of the lists of [`Young`] whose slot was freed since.
const FREED: u32 = u32::MAX;

pub(crate) struct Heap {
    /// True once an object was marked `[[IsHTMLDDA]]`: before that, no
    /// conversion to a boolean reads the heap.
    has_undetectable: bool,
    objects: Vec<Option<Object>>,
    /// Nombre de fois où chaque emplacement a été libéré : ce qui distingue
    /// un objet de celui qui a repris sa place (références faibles).
    generations: Vec<u32>,
    free: Vec<u32>,
    upvalues: Vec<Option<Upvalue>>,
    free_upvalues: Vec<u32>,
    /// Objet renvoyé en lecture pour un identifiant périmé ; jamais modifié.
    empty: Object,
    /// Reçoit les écritures faites à travers un identifiant périmé.
    scratch: Object,
    /// Number of live objects at which a full collection is due.
    full_at: usize,
    /// End of the last full collection.
    full_end: Instant,
    /// Time that full collections may still take (see [`GC_SPARE`]).
    spare: Duration,
    /// See [`Heap::young_due`].
    nursery: usize,
    /// Nombre de passages du ramasse-miettes (pour les tests et le diagnostic).
    pub(crate) collections: usize,
    /// Periods so far: see [`Heap::drop_idle_code`].
    pub(crate) periods: u32,
    period_began: Instant,
    /// Length of a period, at least: [`PERIOD`], but in tests.
    pub(crate) period: Duration,
    /// Royaume courant, inscrit dans chaque objet créé.
    pub(crate) realm: u16,
    /// Vrai pendant l'installation d'un royaume : les objets sont créés à la
    /// suite, sans réemployer d'emplacement libre, pour que tous les royaumes
    /// rangent leurs intrinsèques dans le même ordre.
    pub(crate) append_only: bool,
    /// What was created since the oldest nested run began, oldest first
    /// (see [`Heap::enter_run`]).
    young: Young,
    /// Same as `epoch` of [`Object`], for each captured variable.
    upvalue_epochs: Vec<u32>,
}

/// Slots filled during nested runs of the interpreter, in the order they
/// were, and older ones changed meanwhile.
///
/// An object created before the innermost run leads to something younger only
/// if it was changed during that run. Every change goes through
/// [`Heap::get_mut`] or [`Heap::upvalue_mut`], which list it: looking for what
/// a run left behind does not have to go through the whole heap.
#[derive(Debug, Default)]
struct Young {
    objects: Vec<u32>,
    upvalues: Vec<u32>,
    /// Older objects and captured variables changed; may hold duplicates.
    changed: Vec<u32>,
    changed_upvalues: Vec<u32>,
    /// Nested runs in progress; nothing is listed when there is none.
    runs: usize,
    /// Where the innermost of them begins in the lists.
    start: RunStart,
    /// Changes each time a run begins or ends. What bears the current number
    /// was created, or listed as changed, since then.
    epoch: u32,
    /// Length of the lists of changes at which duplicates are removed.
    compact_at: usize,
}

impl Young {
    /// Empties the lists, and keeps their room unless it is large: most runs
    /// are short, and there are many.
    fn restart(&mut self) {
        for list in [
            &mut self.objects,
            &mut self.upvalues,
            &mut self.changed,
            &mut self.changed_upvalues,
        ] {
            list.clear();
            list.shrink_to(2 * YOUNG_MIN_THRESHOLD);
        }
        self.start = RunStart::default();
        self.compact_at = 0;
    }
}

/// Place of the start of a nested run in the lists of [`Young`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RunStart {
    objects: usize,
    upvalues: usize,
    changed: usize,
    changed_upvalues: usize,
    /// Number of listed objects at which the run is due for a collection.
    due: usize,
}

/// Makes room in a full `table`, by smaller steps than twice its size: those
/// of a heap are among the largest of a page, and they do not shrink.
fn grow_by_steps<T>(table: &mut Vec<T>) {
    if table.len() == table.capacity() {
        table.reserve_exact((table.len() / 8).max(1024));
    }
}

/// Removes the duplicates of `list` from `start` on.
fn compact(list: &mut Vec<u32>, start: usize) {
    let mut kept = list.split_off(start.min(list.len()));
    kept.sort_unstable();
    kept.dedup();
    list.append(&mut kept);
}

impl Heap {
    pub(crate) fn new() -> Self {
        Self {
            objects: Vec::new(),
            generations: Vec::new(),
            free: Vec::new(),
            upvalues: Vec::new(),
            free_upvalues: Vec::new(),
            empty: Object::new(None, Kind::Ordinary),
            scratch: Object::new(None, Kind::Ordinary),
            full_at: GC_MIN_THRESHOLD,
            full_end: Instant::now(),
            spare: Duration::ZERO,
            nursery: YOUNG_MIN_THRESHOLD,
            upvalue_epochs: Vec::new(),
            collections: 0,
            periods: 0,
            period_began: Instant::now(),
            period: PERIOD,
            realm: 0,
            append_only: false,
            young: Young::default(),
            has_undetectable: false,
        }
    }

    /// Marks `id` as `[[IsHTMLDDA]]`.
    pub(crate) fn mark_undetectable(&mut self, id: ObjId) {
        self.has_undetectable = true;
        self.get_mut(id).flags |= UNDETECTABLE;
    }

    /// True if `value` is an object marked by [`Heap::mark_undetectable`].
    pub(crate) fn is_undetectable(&self, value: &Value) -> bool {
        self.has_undetectable
            && matches!(value, Value::Object(id) if self.get(*id).flags & UNDETECTABLE != 0)
    }

    /// `ToBoolean` (ECMA-262 §7.1.2), annex B included.
    pub(crate) fn truthy(&self, value: &Value) -> bool {
        value.truthy() && !self.is_undetectable(value)
    }

    pub(crate) fn alloc(&mut self, mut object: Object) -> ObjId {
        object.realm = self.realm;
        object.epoch = self.young.epoch;
        if !self.append_only
            && let Some(index) = self.free.pop()
            && let Some(slot) = self.objects.get_mut(index as usize)
        {
            *slot = Some(object);
            if self.young.runs > 0 {
                self.young.objects.push(index);
            }
            return ObjId::new(index);
        }
        let index = u32::try_from(self.objects.len()).unwrap_or(u32::MAX);
        grow_by_steps(&mut self.objects);
        self.objects.push(Some(object));
        if self.young.runs > 0 {
            self.young.objects.push(index);
        }
        ObjId::new(index)
    }

    /// Génération de l'emplacement de `id` : change quand l'objet est libéré.
    pub(crate) fn generation(&self, id: ObjId) -> u32 {
        self.generations.get(id.index()).copied().unwrap_or(0)
    }

    /// Vrai si `id` désigne un objet vivant.
    pub(crate) fn is_live(&self, id: ObjId) -> bool {
        matches!(self.objects.get(id.index()), Some(Some(_)))
    }

    /// Nombre d'emplacements d'objets, libres ou occupés.
    pub(crate) fn slots(&self) -> u32 {
        u32::try_from(self.objects.len()).unwrap_or(u32::MAX)
    }

    pub(crate) fn get(&self, id: ObjId) -> &Object {
        self.objects
            .get(id.index())
            .and_then(Option::as_ref)
            .unwrap_or(&self.empty)
    }

    pub(crate) fn get_mut(&mut self, id: ObjId) -> &mut Object {
        match self.objects.get_mut(id.index()) {
            Some(Some(object)) => {
                if object.epoch != self.young.epoch && self.young.runs > 0 {
                    object.epoch = self.young.epoch;
                    self.young.changed.push(id.rank());
                }
                object
            }
            // Identifiant périmé : les écritures partent dans un objet jetable, remis à neuf.
            _ => {
                self.scratch = Object::new(None, Kind::Ordinary);
                &mut self.scratch
            }
        }
    }

    /// Classe et donnée de chaque objet de l'hôte présent dans le tas.
    pub(crate) fn host_objects(&self) -> Vec<(u32, u64)> {
        self.objects
            .iter()
            .flatten()
            .filter_map(|object| match object.kind {
                Kind::Host { class, data } => Some((class, data)),
                _ => None,
            })
            .collect()
    }

    /// Nombre d'objets vivants.
    pub(crate) fn live_objects(&self) -> usize {
        self.objects.len() - self.free.len()
    }

    pub(crate) fn alloc_upvalue(&mut self, upvalue: Upvalue) -> UpId {
        if let Some(index) = self.free_upvalues.pop()
            && let Some(slot) = self.upvalues.get_mut(index as usize)
        {
            *slot = Some(upvalue);
            if let Some(epoch) = self.upvalue_epochs.get_mut(index as usize) {
                *epoch = self.young.epoch;
            }
            if self.young.runs > 0 {
                self.young.upvalues.push(index);
            }
            return UpId(index);
        }
        let index = u32::try_from(self.upvalues.len()).unwrap_or(u32::MAX);
        grow_by_steps(&mut self.upvalues);
        self.upvalues.push(Some(upvalue));
        self.upvalue_epochs.push(self.young.epoch);
        if self.young.runs > 0 {
            self.young.upvalues.push(index);
        }
        UpId(index)
    }

    pub(crate) fn upvalue(&self, id: UpId) -> Option<&Upvalue> {
        self.upvalues.get(id.0 as usize).and_then(Option::as_ref)
    }

    pub(crate) fn upvalue_mut(&mut self, id: UpId) -> Option<&mut Upvalue> {
        if self.young.runs > 0
            && let Some(epoch) = self.upvalue_epochs.get_mut(id.0 as usize)
            && *epoch != self.young.epoch
        {
            *epoch = self.young.epoch;
            self.young.changed_upvalues.push(id.0);
        }
        self.upvalues
            .get_mut(id.0 as usize)
            .and_then(Option::as_mut)
    }

    /// Gives back the code of the functions that were not called for a few
    /// periods, which end with a full collection: most of a large page is
    /// called once or never. What stays compiles it again if the function is
    /// called after all.
    pub(crate) fn drop_idle_code(&mut self) {
        if self.period_began.elapsed() < self.period {
            return;
        }
        self.period_began = Instant::now();
        self.periods = self.periods.saturating_add(1);
        let now = self.periods;
        let idle = |proto: &FunctionProto| {
            proto.recipe.is_some()
                && proto.again.is_none()
                && now.saturating_sub(proto.used.load(Ordering::Relaxed)) > proto.patience
        };
        let mut closures: Vec<(usize, usize)> = (self.objects.iter().enumerate())
            .filter_map(|(at, object)| match &object.as_ref()?.kind {
                Kind::Closure(closure) if idle(&closure.proto) => {
                    Some((Arc::as_ptr(&closure.proto).addr(), at))
                }
                _ => None,
            })
            .collect();
        closures.sort_unstable();
        // A function also held by the code it stands in goes after it: hence
        // the turns, as many as functions are nested.
        loop {
            let before = closures.len();
            let mut kept = Vec::new();
            for group in closures.chunk_by(|a, b| a.0 == b.0) {
                if !self.drop_code(group) {
                    kept.extend_from_slice(group);
                }
            }
            closures = kept;
            if closures.is_empty() || closures.len() == before {
                break;
            }
        }
    }

    fn closure_at(&mut self, at: usize) -> Option<&mut Closure> {
        match &mut self.objects.get_mut(at)?.as_mut()?.kind {
            Kind::Closure(closure) => Some(closure),
            _ => None,
        }
    }

    /// Gives back the code shared by the closures of `group`, unless
    /// something else holds it.
    fn drop_code(&mut self, group: &[(usize, usize)]) -> bool {
        let Some(first) = group.first().and_then(|(_, at)| self.closure_at(*at)) else {
            return false;
        };
        if Arc::strong_count(&first.proto) != group.len() {
            return false;
        }
        let empty = Arc::new(first.proto.without_code());
        for (_, at) in group {
            if let Some(closure) = self.closure_at(*at) {
                closure.proto = Arc::clone(&empty);
            }
        }
        true
    }

    /// True if enough objects were created for a collection of any kind.
    pub(crate) fn should_collect(&self) -> bool {
        self.should_collect_all() || self.should_collect_young()
    }

    /// True if the heap has grown enough to look for everything that is out
    /// of reach.
    pub(crate) fn should_collect_all(&self) -> bool {
        self.live_objects() >= self.full_at
    }

    /// Notes that a nested run of the interpreter begins: a native function
    /// has called a script. Gives what [`Heap::leave_run`] takes back.
    ///
    /// Native functions hold objects that no root leads to. One that waits
    /// for a script to return cannot hold an object created since the call:
    /// those, and those alone, can be freed during the run. Everything older
    /// counts as in use.
    pub(crate) fn enter_run(&mut self) -> RunStart {
        self.young.runs += 1;
        self.next_epoch();
        let due = if self.young.runs == 1 {
            self.young_due()
        } else {
            YOUNG_MIN_THRESHOLD.max(self.objects.len() / 16)
        };
        let young = &mut self.young;
        let start = RunStart {
            objects: young.objects.len(),
            upvalues: young.upvalues.len(),
            changed: young.changed.len(),
            changed_upvalues: young.changed_upvalues.len(),
            due: young.objects.len() + due,
        };
        std::mem::replace(&mut young.start, start)
    }

    /// True if most of what scripts made lately was still in use when it was
    /// looked at.
    pub(crate) fn keeps_most(&self) -> bool {
        self.nursery > YOUNG_MIN_THRESHOLD
    }

    /// Objects made by a run nothing waits around for, before what it left
    /// behind is looked for.
    fn young_due(&self) -> usize {
        self.nursery.max(self.live_objects() / 16)
    }

    /// Notes that the innermost nested run ends. What it created may now be
    /// held by the function that asked for it: it belongs to the run around.
    pub(crate) fn leave_run(&mut self, around: RunStart) {
        self.next_epoch();
        let young = &mut self.young;
        young.start = around;
        young.runs = young.runs.saturating_sub(1);
        if young.runs == 0 {
            young.restart();
            return;
        }
        // A long run around many short ones lists the same objects again for
        // each of them.
        let listed = young.changed.len() + young.changed_upvalues.len();
        if listed >= young.compact_at.max(1024) {
            compact(&mut young.changed, around.changed);
            compact(&mut young.changed_upvalues, around.changed_upvalues);
            young.compact_at = 2 * (young.changed.len() + young.changed_upvalues.len());
        }
    }

    fn next_epoch(&mut self) {
        self.young.epoch = self.young.epoch.wrapping_add(1);
        if self.young.epoch == 0 {
            // Back to numbers already given: none is left on an object.
            for object in self.objects.iter_mut().flatten() {
                object.epoch = 0;
            }
            self.upvalue_epochs.fill(0);
            self.young.epoch = 1;
        }
    }

    /// True if the innermost nested run has created enough objects for a
    /// collection limited to them.
    pub(crate) fn should_collect_young(&self) -> bool {
        self.young.runs > 0 && self.young.objects.len() >= self.young.start.due
    }

    /// What is known of each slot before a collection.
    fn unmarked(slots: usize, young: Option<&[u32]>) -> Vec<Mark> {
        let Some(young) = young else {
            return vec![Mark::Unseen; slots];
        };
        let mut marks = vec![Mark::Kept; slots];
        for index in young {
            if let Some(mark) = marks.get_mut(*index as usize) {
                *mark = Mark::Unseen;
            }
        }
        marks
    }

    /// Marque tout ce qui est atteignable depuis `roots` (valeurs) et
    /// `upvalue_roots` (cellules encore ouvertes), puis libère le reste.
    /// With `young_only`, only what the innermost nested run created is
    /// freed, and looked at (see [`Heap::enter_run`]).
    pub(crate) fn collect(
        &mut self,
        roots: impl Iterator<Item = Value>,
        upvalue_roots: &[UpId],
        young_only: bool,
    ) {
        let began = Instant::now();
        // The host may also ask for one.
        let due = self.should_collect_all();
        let Young {
            objects,
            upvalues,
            changed,
            changed_upvalues,
            start,
            ..
        } = &self.young;
        let created = objects.len().saturating_sub(start.objects);
        let listed = young_only.then(|| objects.get(start.objects..).unwrap_or_default());
        let mut marks = Self::unmarked(self.objects.len(), listed);
        let listed = young_only.then(|| upvalues.get(start.upvalues..).unwrap_or_default());
        let mut upvalue_marks = Self::unmarked(self.upvalues.len(), listed);
        let mut pending = Vec::new();
        let mut pending_upvalues = upvalue_roots.to_vec();
        pending.extend(roots.filter_map(|root| root.as_object()));
        if young_only {
            // What is older counts as in use; only what was changed can lead
            // to something younger.
            for index in changed.get(start.changed..).unwrap_or_default() {
                if let Some(Some(object)) = self.objects.get(*index as usize) {
                    trace(object, &marks, &mut pending, &mut pending_upvalues);
                }
            }
            for index in changed_upvalues
                .get(start.changed_upvalues..)
                .unwrap_or_default()
            {
                if let Some(Upvalue::Closed(Value::Object(id))) = self.upvalue(UpId(*index)) {
                    pending.push(*id);
                }
            }
        }
        loop {
            if let Some(up) = pending_upvalues.pop() {
                let Some(mark) = upvalue_marks.get_mut(up.0 as usize) else {
                    continue;
                };
                if *mark != Mark::Unseen {
                    continue;
                }
                *mark = Mark::Seen;
                if let Some(Upvalue::Closed(Value::Object(id))) = self.upvalue(up) {
                    pending.push(*id);
                }
                continue;
            }
            let Some(id) = pending.pop() else { break };
            let Some(mark) = marks.get_mut(id.index()) else {
                continue;
            };
            if *mark != Mark::Unseen {
                continue;
            }
            *mark = Mark::Seen;
            if let Some(Some(object)) = self.objects.get(id.index()) {
                trace(object, &marks, &mut pending, &mut pending_upvalues);
            }
        }
        self.sweep(&marks, &upvalue_marks, young_only);
        // The next one comes once the heap has grown in proportion, which
        // spreads the cost of looking at all of it. A large heap is allowed
        // less, for what it lets lie is megabytes of objects nobody uses:
        // as long as the scripts have most of the time.
        if !young_only {
            let live = self.live_objects();
            let worked = began.saturating_duration_since(self.full_end);
            self.full_end = Instant::now();
            let spent = self.full_end.saturating_duration_since(began);
            self.spare = (self.spare + worked / GC_WORK).min(GC_SPARE);
            let hurried = due && spent > self.spare;
            if due {
                self.spare = self.spare.saturating_sub(spent);
            }
            self.full_at = live
                + (if hurried { live * 2 } else { live / 2 })
                    .max((live * 2).min(GC_LARGE_GROWTH))
                    .max(GC_MIN_THRESHOLD);
        }
        if self.young.runs == 1 {
            // Nothing waits around for what this run made. What is left
            // counts as old from now on, and only the whole heap tells when
            // it goes: looking at it each time would cost a script that keeps
            // what it makes far more. When most of it is kept, there is little
            // to find, and less often is enough.
            if 2 * self.young.objects.len() <= created {
                self.nursery = (self.nursery / 4).max(YOUNG_MIN_THRESHOLD);
            } else if young_only {
                let most = GC_LARGE_GROWTH.max(self.live_objects() / 2);
                self.nursery = (4 * self.nursery).min(most);
            }
            self.next_epoch();
            self.young.restart();
            self.young.start.due = self.young_due();
            self.collections += 1;
            return;
        }
        let young = &mut self.young;
        let survivors = young.objects.len().saturating_sub(young.start.objects);
        young.start.due = young.objects.len()
            + survivors
                .max(YOUNG_MIN_THRESHOLD)
                .max(self.objects.len() / 16);
        self.collections += 1;
    }

    /// Frees the slots that nothing led to.
    fn sweep(&mut self, marks: &[Mark], upvalue_marks: &[Mark], young_only: bool) {
        let unseen = |marks: &[Mark], index: u32| {
            marks
                .get(index as usize)
                .is_some_and(|mark| *mark == Mark::Unseen)
        };
        let mut free = |index: u32| {
            let Some(slot) = self.objects.get_mut(index as usize) else {
                return;
            };
            if slot.take().is_none() {
                return;
            }
            if self.generations.len() <= index as usize {
                self.generations.resize(index as usize + 1, 0);
            }
            if let Some(generation) = self.generations.get_mut(index as usize) {
                *generation = generation.wrapping_add(1);
            }
            self.free.push(index);
        };
        let mut free_upvalue = |index: u32| {
            if let Some(slot) = self.upvalues.get_mut(index as usize)
                && slot.take().is_some()
            {
                self.free_upvalues.push(index);
            }
        };
        let Young {
            objects,
            upvalues,
            start,
            ..
        } = &mut self.young;
        if young_only {
            let young = objects.get(start.objects..).unwrap_or_default();
            young
                .iter()
                .filter(|index| unseen(marks, **index))
                .for_each(|index| free(*index));
            let young = upvalues.get(start.upvalues..).unwrap_or_default();
            young
                .iter()
                .filter(|index| unseen(upvalue_marks, **index))
                .for_each(|index| free_upvalue(*index));
        } else {
            (0..)
                .zip(marks)
                .filter(|(_, mark)| **mark == Mark::Unseen)
                .for_each(|(index, _)| free(index));
            (0..)
                .zip(upvalue_marks)
                .filter(|(_, mark)| **mark == Mark::Unseen)
                .for_each(|(index, _)| free_upvalue(index));
        }
        // A freed slot is listed again when it is filled again. The runs
        // around know their start by its place: nothing moves before the
        // start of the innermost one.
        for (list, start, marks) in [
            (objects, start.objects, marks),
            (upvalues, start.upvalues, upvalue_marks),
        ] {
            let mut young = list.split_off(start.min(list.len()));
            young.retain(|index| !unseen(marks, *index));
            for index in list.iter_mut() {
                if unseen(marks, *index) {
                    *index = FREED;
                }
            }
            list.append(&mut young);
        }
    }
}

/// Adds to `pending` and `pending_upvalues` what `object` leads to.
fn trace(
    object: &Object,
    marks: &[Mark],
    pending: &mut Vec<ObjId>,
    pending_upvalues: &mut Vec<UpId>,
) {
    let push = |value: &Value, pending: &mut Vec<ObjId>| {
        if let Value::Object(id) = value
            && marks
                .get(id.index())
                .is_some_and(|mark| *mark == Mark::Unseen)
        {
            pending.push(*id);
        }
    };
    pending.extend(object.proto);
    pending.extend(object.scope());
    for property in object
        .props
        .values()
        .chain(object.symbols.iter().map(|(_, property)| property))
    {
        match &property.slot {
            Slot::Data(value) => push(value, pending),
            Slot::Accessor { get, set } => {
                pending.extend(*get);
                pending.extend(*set);
            }
        }
    }
    match &object.kind {
        Kind::Arguments(map) => pending_upvalues.extend(map.iter().flatten().copied()),
        Kind::Ordinary
        | Kind::Namespace
        | Kind::Native { .. }
        | Kind::Error
        | Kind::RawJson
        | Kind::Host { .. }
        | Kind::Date(_)
        | Kind::ArrayBuffer(_)
        | Kind::RegExp { .. } => {}
        Kind::TypedArray(view) => pending.push(view.buffer),
        Kind::DataView(view) => pending.push(view.buffer),
        Kind::Array(items) => items.iter().for_each(|v| push(v, pending)),
        Kind::Closure(closure) => {
            let links = closure.links();
            pending_upvalues.extend(closure.upvalues());
            if let Some(this) = &closure.links().this {
                push(this, pending);
            }
            push(&links.new_target, pending);
            pending_upvalues.extend(links.this_cell);
            pending.extend(links.ctor);
            pending.extend(links.home);
            pending.extend(links.parent);
            pending.extend(links.fields);
        }
        Kind::Bound(bound) => {
            let BoundData { target, this, args } = &**bound;
            pending.push(*target);
            push(this, pending);
            args.iter().for_each(|v| push(v, pending));
        }
        Kind::Primitive(value) => push(value, pending),
        Kind::Proxy(proxy) => {
            pending.extend(proxy.target);
            pending.extend(proxy.handler);
        }
        Kind::IteratorHelper(helper) => {
            for value in [&helper.iterator, &helper.next, &helper.func] {
                push(value, pending);
            }
            for (a, b) in helper.inner.iter().chain(&helper.sources) {
                push(a, pending);
                push(b, pending);
            }
            for value in &helper.buffer {
                push(value, pending);
            }
            if let Some(zip) = &helper.zip {
                for (a, b) in zip.iters.iter().flatten() {
                    push(a, pending);
                    push(b, pending);
                }
                for value in zip.open.iter().flatten().chain(&zip.padding) {
                    push(value, pending);
                }
            }
        }
        Kind::NativeData { data, .. } => data.iter().for_each(|v| push(v, pending)),
        Kind::Coroutine(coroutine) => {
            pending.extend(coroutine.promise);
            for request in &coroutine.queue {
                pending.push(request.promise);
                match &request.mode {
                    Some(Resume::Next(v) | Resume::Throw(v) | Resume::Return(v)) => {
                        push(v, pending);
                    }
                    None => {}
                }
            }
            match &coroutine.state {
                CoState::Start {
                    closure,
                    this,
                    args,
                } => {
                    pending.push(*closure);
                    push(this, pending);
                    args.iter().for_each(|v| push(v, pending));
                }
                CoState::Suspended(frame) => {
                    pending.push(frame.closure);
                    pending.extend(frame.scope);
                    push(&frame.this, pending);
                    push(&frame.new_target, pending);
                    frame.args.iter().for_each(|v| push(v, pending));
                    frame.registers.iter().for_each(|v| push(v, pending));
                    pending_upvalues.extend(frame.upvalues.iter().map(|(_, id)| *id));
                }
                CoState::Running | CoState::Done => {}
            }
        }
        Kind::Promise(promise) => {
            match &promise.state {
                PromiseState::Pending => {}
                PromiseState::Fulfilled(value) | PromiseState::Rejected(value) => {
                    push(value, pending);
                }
            }
            for reaction in &promise.reactions {
                push(&reaction.on_fulfilled, pending);
                push(&reaction.on_rejected, pending);
                let mut kept = Vec::new();
                reaction.target.trace(&mut kept);
                for value in &kept {
                    push(value, pending);
                }
            }
        }
        Kind::Map(map) | Kind::WeakMap(map) => {
            for (key, value) in map.values() {
                push(key, pending);
                push(value, pending);
            }
        }
        Kind::Set(set) | Kind::WeakSet(set) => set.values().for_each(|v| push(v, pending)),
        Kind::WeakRef(target) => push(target, pending),
        Kind::FinalizationRegistry(registry) => {
            push(&registry.cleanup, pending);
            for (target, held, token) in &registry.cells {
                push(target, pending);
                push(held, pending);
                push(token, pending);
            }
        }
        Kind::Iterator(state) => match state {
            IterState::Keys { target, .. } => pending.extend(*target),
            IterState::Array { target, .. } | IterState::Collection { target, .. } => {
                pending.push(*target);
            }
            IterState::Values(values) => values.items.iter().for_each(|v| push(v, pending)),
            IterState::Protocol { source, .. } => {
                push(&source.iterator, pending);
                push(&source.next, pending);
            }
            IterState::Indexed { target, .. } => pending.push(*target),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary(heap: &mut Heap) -> ObjId {
        heap.alloc(Object::new(None, Kind::Ordinary))
    }

    #[test]
    fn unreachable_objects_are_freed_and_slots_reused() {
        let mut heap = Heap::new();
        let root = ordinary(&mut heap);
        let child = ordinary(&mut heap);
        let garbage = ordinary(&mut heap);
        heap.get_mut(root)
            .props
            .insert(JsStr::from("c"), Property::data(Value::Object(child)));
        // Cycle entre deux objets inatteignables.
        let cycle = ordinary(&mut heap);
        heap.get_mut(garbage).proto = Some(cycle);
        heap.get_mut(cycle)
            .props
            .insert(JsStr::from("g"), Property::data(Value::Object(garbage)));

        heap.collect(std::iter::once(Value::Object(root)), &[], false);
        assert_eq!(heap.live_objects(), 2);
        assert_eq!(heap.collections, 1);
        assert!(heap.get(root).props.contains_key("c"));
        let reused = ordinary(&mut heap);
        assert!(
            reused == garbage || reused == cycle,
            "un emplacement libéré est réutilisé"
        );
    }

    #[test]
    fn closed_upvalues_keep_their_values_alive() {
        let mut heap = Heap::new();
        let captured = ordinary(&mut heap);
        let up = heap.alloc_upvalue(Upvalue::Closed(Value::Object(captured)));
        let dead_up = heap.alloc_upvalue(Upvalue::Closed(Value::Null));
        heap.collect(std::iter::empty(), &[up], false);
        assert_eq!(heap.live_objects(), 1);
        assert!(heap.upvalue(up).is_some());
        assert!(heap.upvalue(dead_up).is_none());
    }

    /// Scripts create objects by the million: a new large variant of `Kind`
    /// belongs in a box.
    #[test]
    fn objects_stay_small() {
        assert!(size_of::<Object>() <= 120);
    }

    #[test]
    fn stale_ids_are_harmless() {
        let mut heap = Heap::new();
        let id = ordinary(&mut heap);
        heap.collect(std::iter::empty(), &[], false);
        assert!(heap.get(id).props.is_empty());
        heap.get_mut(id)
            .props
            .insert(JsStr::from("x"), Property::data(Value::Null));
        assert!(heap.get(ObjId::new(9999)).props.is_empty());
    }

    #[test]
    fn map_keys_follow_same_value_zero() {
        let key = |v: Value| MapKey::from_value(&v);
        assert_eq!(key(Value::Number(0.0)), key(Value::Number(-0.0)));
        assert_eq!(key(Value::Number(f64::NAN)), key(Value::Number(-f64::NAN)));
        assert_ne!(key(Value::Number(1.0)), key(Value::string("1")));
    }
}
