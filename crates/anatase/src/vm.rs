//! Machine virtuelle : interpréteur du bytecode à registres.
//!
//! Les appels de fonction JavaScript à fonction JavaScript n'utilisent pas la
//! pile native : chaque appel empile un [`Frame`]. Seules les fonctions
//! natives qui rappellent du JavaScript (`Array.prototype.map`…) relancent
//! une boucle d'interprétation imbriquée.
//!
//! Le ramasse-miettes ne s'exécute qu'entre deux instructions de la boucle la
//! plus externe : à cet instant, toute valeur vivante est atteignable depuis
//! les registres, les cadres ou les racines déclarées. Une fonction native
//! peut donc garder des identifiants d'objets dans des variables Rust.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use indexmap::IndexMap;

use crate::ast::BinaryOp;
use crate::builtins::promise::Job;
use crate::bytecode::{FunctionKind, FunctionProto, Op, Reg, UnaryKind};
use crate::heap::{
    Closure, CoKind, CoState, Coroutine, Heap, IterState, Kind, Links, Object, Property,
    SavedFrame, Slot, UpId, Upvalue, Walk,
};
use crate::object::Found;
use crate::value::{
    Concat, JsStr, ObjId, Symbol, Value, array_index, number_to_string, remainder, to_int32,
    to_uint32,
};

/// Résultat d'une opération qui peut lever une exception JavaScript.
pub type JsResult<T = Value> = Result<T, Value>;

/// Fonction native : reçoit la machine, `this` et les arguments.
pub type NativeFn = fn(&mut Vm, &Value, &[Value]) -> JsResult;

/// Fonction native à données capturées : reçoit la machine, ses données, `this`
/// et les arguments.
pub type NativeDataFn = fn(&mut Vm, &[Value], &Value, &[Value]) -> JsResult;

/// Façon de reprendre une coroutine suspendue.
#[derive(Clone, Debug)]
pub(crate) enum Resume {
    /// `next(v)` : `v` devient la valeur de l'expression `yield` / `await`.
    Next(Value),
    /// `throw(e)` : `e` est levée au point de suspension.
    Throw(Value),
    /// `return(v)` : la coroutine se termine avec `v`.
    Return(Value),
}

/// Issue de la reprise d'une coroutine.
pub(crate) enum CoOutcome {
    /// Suspendue de nouveau, en rendant cette valeur.
    Yield(Value),
    /// Suspendue par `await`, dans l'attente de cette valeur.
    Await(Value),
    /// Terminée avec cette valeur.
    Return(Value),
}

/// Profondeur maximale de la pile d'appels JavaScript.
const MAX_FRAMES: usize = 10_000;
/// How many functions that only pass a call on are followed in a row.
const MAX_FORWARDS: usize = 64;

/// Profondeur maximale de réentrance native → JavaScript, on a thread
/// whose stack size is unknown (see `Vm::enter_native`).
const MAX_NATIVE_DEPTH: usize = 120;
/// Taille maximale de la pile de registres.
const MAX_STACK: usize = 4_000_000;

/// Prototypes et constructeurs intégrés.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Intrinsics {
    pub(crate) object_proto: ObjId,
    pub(crate) function_proto: ObjId,
    /// `%ThrowTypeError%` : l'accesseur de `callee` sur un objet
    /// `arguments` non lié, et de `caller` et `arguments` sur
    /// `Function.prototype`.
    pub(crate) throw_type_error: ObjId,
    pub(crate) array_proto: ObjId,
    pub(crate) string_proto: ObjId,
    pub(crate) number_proto: ObjId,
    pub(crate) boolean_proto: ObjId,
    pub(crate) error_proto: ObjId,
    pub(crate) map_proto: ObjId,
    pub(crate) set_proto: ObjId,
    pub(crate) symbol_proto: ObjId,
    /// `%IteratorPrototype%` : ancêtre de tous les itérateurs intégrés.
    /// Prototype des itérateurs internes (porte `next`).
    /// `%ArrayIteratorPrototype%`, aussi celui des itérateurs internes.
    pub(crate) iterator_proto: ObjId,
    pub(crate) map_iterator_proto: ObjId,
    pub(crate) set_iterator_proto: ObjId,
    pub(crate) string_iterator_proto: ObjId,
    /// `Iterator.prototype`, racine de tous les itérateurs.
    pub(crate) iterator_root: ObjId,
    pub(crate) iterator_helper_proto: ObjId,
    pub(crate) wrap_iterator_proto: ObjId,
    pub(crate) regexp_string_iterator_proto: ObjId,
    /// Le constructeur `Iterator` (provisoire jusqu'à son installation).
    pub(crate) iterator_ctor: ObjId,
    pub(crate) generator_proto: ObjId,
    /// `GeneratorFunction.prototype`, `AsyncFunction.prototype` et
    /// `AsyncGeneratorFunction.prototype` : prototypes des fonctions de ces genres.
    pub(crate) generator_function_proto: ObjId,
    pub(crate) async_function_proto: ObjId,
    pub(crate) async_generator_function_proto: ObjId,
    pub(crate) promise_proto: ObjId,
    pub(crate) regexp_proto: ObjId,
    pub(crate) async_generator_proto: ObjId,
    pub(crate) array_buffer_proto: ObjId,
    pub(crate) data_view_proto: ObjId,
    pub(crate) bigint_proto: ObjId,
    pub(crate) date_proto: ObjId,
}

/// Symboles connus du langage (`Symbol.iterator`…).
#[derive(Clone, Debug)]
pub(crate) struct WellKnown {
    pub(crate) iterator: Symbol,
    pub(crate) async_iterator: Symbol,
    pub(crate) has_instance: Symbol,
    pub(crate) to_primitive: Symbol,
    pub(crate) to_string_tag: Symbol,
    pub(crate) is_concat_spreadable: Symbol,
    pub(crate) species: Symbol,
    pub(crate) unscopables: Symbol,
    pub(crate) match_: Symbol,
    pub(crate) match_all: Symbol,
    pub(crate) replace: Symbol,
    pub(crate) search: Symbol,
    pub(crate) split: Symbol,
    pub(crate) dispose: Symbol,
    pub(crate) async_dispose: Symbol,
}

/// Repère dans une chaîne lue par indice.
///
/// Les chaînes sont stockées en UTF-8 alors que JavaScript les indexe par
/// unité UTF-16 : sans repère, `s.length` et `s.charCodeAt(i)` relisent la
/// chaîne depuis son début, et une boucle sur ses caractères coûte le carré
/// de sa longueur. Le repère retient, pour la dernière chaîne lue, sa
/// longueur en unités et la position du dernier caractère atteint ; une
/// lecture en avançant repart de là.
///
/// INVARIANT : `byte` est le début d'un caractère de `text`, et `unit` le
/// rang de sa première unité UTF-16. La chaîne est gardée en vie ici : son
/// adresse ne peut donc pas désigner une autre chaîne.
struct StringCursor {
    text: JsStr,
    /// Vrai si la chaîne n'a que des caractères ASCII : unités et octets
    /// coïncident.
    ascii: bool,
    /// Longueur en unités UTF-16.
    units: usize,
    unit: usize,
    byte: usize,
}

/// Nombre de chaînes dont le repère est gardé.
const STRING_CURSORS: usize = 4;

impl StringCursor {
    /// Ramène le repère sur un caractère dont la première unité est au plus
    /// `unit` : en reculant caractère par caractère si c'est plus court que
    /// de repartir du début de la chaîne.
    fn rewind_to(&mut self, unit: usize) {
        if unit >= self.unit {
            return;
        }
        if self.unit - unit > unit {
            (self.unit, self.byte) = (0, 0);
            return;
        }
        let Some(head) = self.text.get(..self.byte) else {
            (self.unit, self.byte) = (0, 0);
            return;
        };
        for c in head.chars().rev() {
            if self.unit <= unit {
                break;
            }
            self.unit -= c.len_utf16();
            self.byte -= c.len_utf8();
        }
    }
}

/// Vrai quand chaque erreur levée par le moteur est notée dans la console.
static ERROR_TRACING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Demande que chaque erreur levée par le moteur (`TypeError`,
/// `ReferenceError`…) soit notée dans la console avec le niveau « levée »,
/// même si le script la rattrape : c'est ce qui montre, devant une page qui
/// ne dit rien, quelle fonction manquante elle a contournée. Vaut pour
/// toutes les machines du processus ; chaque ligne n'est écrite qu'une fois
/// par machine.
pub fn set_error_tracing(enabled: bool) {
    ERROR_TRACING.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

struct Frame {
    closure: ObjId,
    proto: Arc<FunctionProto>,
    pc: usize,
    /// Index absolu du registre 0 dans la pile.
    base: usize,
    this: Value,
    /// Cellule où ce cadre partage son `this` avec des fonctions fléchées
    /// (constructeur de classe dérivée, ou flèche créée avant `super()`).
    this_cell: Option<UpId>,
    new_target: Value,
    /// Arguments reçus (pour `arguments` et les paramètres de reste).
    args: Vec<Value>,
    /// Gestionnaires d'exception actifs : (cible, registre de l'exception).
    handlers: Vec<(u32, Reg)>,
    /// Index absolu du registre qui reçoit le résultat, ou `None` si l'appel
    /// vient d'une fonction native (le résultat est alors rendu par `run`).
    ret: Option<usize>,
    /// Appel par `new` : le résultat est `this` si la fonction ne rend pas un objet.
    construct: bool,
    /// Coroutine dont ce cadre exécute le corps.
    generator: Option<ObjId>,
    /// Portée de premier niveau du code exécuté (`None` : objet global).
    scope: Option<ObjId>,
    /// Royaume à rétablir quand ce cadre quitte la pile.
    prev_realm: u16,
}

/// Registers of the running functions, one function after the other.
///
/// The slots past the end stay allocated, all `undefined`: a call takes them
/// as they are.
#[derive(Default)]
struct Registers {
    slots: Vec<Value>,
    /// Number of slots in use.
    len: usize,
}

impl Registers {
    fn len(&self) -> usize {
        self.len
    }

    fn in_use(&self) -> &[Value] {
        self.slots.get(..self.len).unwrap_or_default()
    }

    #[inline]
    fn get(&self, index: usize) -> Option<&Value> {
        self.slots.get(index)
    }

    #[inline]
    fn get_mut(&mut self, index: usize) -> Option<&mut Value> {
        self.slots.get_mut(index)
    }

    /// The registers of the callers, and those from `base` on.
    #[inline]
    fn split_at_mut(&mut self, base: usize) -> Option<(&mut [Value], &mut [Value])> {
        self.slots.get_mut(..self.len)?.split_at_mut_checked(base)
    }

    /// Takes `count` more slots, `undefined`.
    #[inline]
    fn grow(&mut self, count: usize) {
        self.len += count;
        if self.len > self.slots.len() {
            self.slots.resize(self.len, Value::Undefined);
        }
    }

    /// Gives back the slots from `base` on.
    #[inline]
    fn truncate(&mut self, base: usize) {
        for slot in self.slots.get_mut(base..self.len).unwrap_or_default() {
            put(slot, Value::Undefined);
        }
        self.len = self.len.min(base);
    }

    /// Same as [`Registers::truncate`], and gives the values.
    fn split_off(&mut self, base: usize) -> Vec<Value> {
        let taken = self
            .slots
            .get_mut(base..self.len)
            .unwrap_or_default()
            .iter_mut()
            .map(|slot| std::mem::replace(slot, Value::Undefined))
            .collect();
        self.len = self.len.min(base);
        taken
    }

    fn extend(&mut self, values: Vec<Value>) {
        let base = self.len;
        self.grow(values.len());
        for (slot, value) in self.slots.iter_mut().skip(base).zip(values) {
            *slot = value;
        }
    }
}

/// Référence faible vers un objet, rendue par [`Vm::downgrade`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WeakObject {
    id: ObjId,
    generation: u32,
}

/// Objet gardé tant qu'il diffère de cet état d'origine.
struct ConditionalRoot {
    weak: WeakObject,
    props: usize,
    symbols: usize,
    proto: Option<ObjId>,
}

/// Ce que l'hôte dit d'une clé d'un de ses objets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKey {
    /// Clé ordinaire : l'objet se comporte comme un objet du langage.
    Ordinary,
    /// Propriété tenue par l'hôte : un script ne peut ni l'écrire ni la
    /// redéfinir. `enumerable` : elle paraît dans `Object.keys`.
    Fixed {
        /// La propriété est énumérable.
        enumerable: bool,
    },
    /// Clé réservée à l'hôte mais absente (un rang au-delà de la fin d'une
    /// collection) : un script ne peut ni l'écrire ni la définir.
    Reserved,
}

/// Classes d'objets de l'hôte et crochets d'accès à leurs propriétés.
#[derive(Clone, Copy)]
pub struct HostHooks {
    /// Lecture d'une propriété d'un objet hôte ; `None` : propriété ordinaire.
    pub get: fn(&mut Vm, u32, u64, &str) -> Option<JsResult>,
    /// Écriture d'une propriété d'un objet hôte ; `None` : propriété ordinaire.
    pub set: fn(&mut Vm, u32, u64, &str, &Value) -> Option<JsResult<()>>,
    /// Clés propres qu'un objet hôte ajoute aux siennes (les rangs d'une
    /// collection, par exemple), dans l'ordre.
    pub keys: fn(&mut Vm, u32, u64) -> Vec<String>,
    /// Items of a collection of the host, all at once: what reading `length`
    /// and then each index would give. `None`: not a collection.
    pub items: fn(&mut Vm, u32, u64) -> Option<Vec<Value>>,
    /// Statut d'une clé : ordinaire, tenue par l'hôte ou réservée.
    pub policy: fn(&mut Vm, u32, u64, &str) -> HostKey,
    /// Suppression d'une propriété d'un objet hôte ; `None` : propriété
    /// ordinaire, sinon le résultat de `delete`.
    pub delete: fn(&mut Vm, u32, u64, &str) -> Option<bool>,
    /// Vrai pour une classe dont les propriétés ordinaires posées par un
    /// script passent avant celles que l'hôte sert sous le même nom.
    pub own_first: fn(u32) -> bool,
    /// Valeur d'une propriété qu'un objet hôte ne porte pas, ni lui ni sa
    /// chaîne de prototypes (accès nommé aux éléments d'un document) ;
    /// `None` : la propriété n'existe pas.
    pub missing: fn(&mut Vm, u32, u64, &str) -> Option<Value>,
    /// Valeur d'une variable globale que ni les scripts ni l'objet global ne
    /// définissent (accès nommé aux éléments d'une page) ; `None` : la
    /// variable n'existe pas.
    pub global: fn(&mut Vm, &str) -> Option<Value>,
}

/// Machine virtuelle JavaScript : un tas, un objet global, une pile.
pub struct Vm {
    pub(crate) heap: Heap,
    stack: Registers,
    frames: Vec<Frame>,
    /// Cellules de variables capturées encore dans la pile : (index absolu, cellule).
    /// INVARIANT : triée par registre croissant, un registre au plus une fois.
    open_upvalues: Vec<(usize, UpId)>,
    pub(crate) global: ObjId,
    pub(crate) intrinsics: Intrinsics,
    pub(crate) error_protos: IndexMap<&'static str, ObjId>,
    pub(crate) well_known: WellKnown,
    /// Identifiant du prochain symbole créé.
    next_symbol: u64,
    /// Registre de `Symbol.for`.
    pub(crate) symbol_registry: IndexMap<JsStr, Symbol>,
    native_depth: usize,
    /// Expressions rationnelles compilées, par (motif, drapeaux).
    pub(crate) regex_cache: std::collections::HashMap<(JsStr, JsStr), Arc<crate::regexp::Regex>>,
    /// Méthodes et accesseurs d'origine de `RegExp.prototype` : tant qu'ils
    /// sont en place, les méthodes symboles prennent un raccourci.
    pub(crate) regexp_originals: Vec<(JsStr, ObjId)>,
    /// Accesseur d'origine de `RegExp[Symbol.species]`.
    pub(crate) regexp_species: Option<ObjId>,
    /// Environnement lexical global : liaisons `let`, `const` et `class` de
    /// premier niveau des scripts. Une valeur « trou » : pas encore
    /// initialisée ; non inscriptible : `const`.
    global_lexicals: ObjId,
    /// Noms déclarés par `var` ou par une fonction au premier niveau d'un script.
    global_vars: std::collections::HashSet<JsStr>,
    /// Objets des gabarits étiquetés déjà évalués, par fonction compilée et
    /// index ; la fonction est gardée pour que son adresse reste la sienne.
    template_objects: std::collections::HashMap<(usize, u32), (Arc<FunctionProto>, ObjId)>,
    /// Dernier texte préparé pour une recherche.
    pub(crate) regex_input: Option<(JsStr, Arc<crate::builtins::regexp::RegexInput>)>,
    /// Trace de la dernière recherche réussie, pour `RegExp.$1`, `lastMatch`…
    pub(crate) regexp_legacy: crate::builtins::regexp::LegacyStatics,
    /// Prototypes des tableaux typés, dans l'ordre de leurs types d'éléments.
    pub(crate) typed_protos: Vec<ObjId>,
    /// Modules chargés, par identifiant.
    pub(crate) modules: IndexMap<JsStr, crate::module::ModuleRecord>,
    /// Objets globaux dont `Temporal` n'est pas encore construit.
    pub(crate) lazy_temporal: Vec<ObjId>,
    /// Espaces de noms différés dont le module n'est pas encore évalué.
    pub(crate) deferred_namespaces: std::collections::HashMap<ObjId, JsStr>,
    /// Rang donné au prochain module à l'évaluation asynchrone.
    pub(crate) module_async_rank: u64,
    /// Fonction de l'hôte qui fournit le texte des modules importés.
    pub(crate) module_loader: Option<crate::module::ModuleLoader>,
    /// Préparation des `import()` par l'hôte.
    pub(crate) import_preparer: Option<crate::module::ImportPreparer>,
    /// `Array.prototype[Symbol.iterator]` et `next` des itérateurs internes,
    /// tels qu'installés : tant qu'ils sont en place, un tableau s'itère
    /// sans passer par le protocole.
    pub(crate) iteration_intrinsics: Option<(ObjId, ObjId)>,
    /// Identifiant des scripts classiques, référent de leurs `import()`.
    pub(crate) script_url: JsStr,
    /// Exception à lever à la prochaine instruction (reprise par `throw()`).
    pending_throw: Option<Value>,
    /// Functions compiled again after their code was given back.
    #[cfg(test)]
    pub(crate) compiled_again: usize,
    /// Repères dans les dernières chaînes lues par indice (voir
    /// [`StringCursor`]) ; la plus récente en dernier.
    string_cursors: Vec<StringCursor>,
    /// Compteur d'instructions et dernière ligne du journal des scripts longs.
    watch_count: u32,
    /// Erreurs déjà notées par [`Vm::trace_error`].
    traced_errors: std::collections::HashSet<String>,
    watch_last: Option<std::time::Instant>,
    /// Dernières exceptions levées, avec les fonctions alors en cours
    /// (la plus profonde d'abord) : pour dire où une erreur non rattrapée
    /// est née.
    throw_sites: VecDeque<(Value, Vec<Arc<FunctionProto>>)>,
    /// File des microtâches (réactions de promesses).
    pub(crate) jobs: VecDeque<Job>,
    /// Promesses rejetées sans gestionnaire, à signaler en fin de microtâches.
    pub(crate) rejections: Vec<ObjId>,
    /// Fonction de l'hôte appelée avec (promesse, raison) pour chaque
    /// promesse rejetée sans gestionnaire ; elle rend `true` si le rejet a
    /// été pris en charge (rien n'est alors écrit dans la console).
    pub(crate) rejection_handler: Option<Value>,
    /// Crochet de l'hôte, consulté avant chaque mise en file d'une
    /// micro-tâche et à chaque point de contrôle : la fonction qu'il rend
    /// est mise en file d'abord (remise des observateurs de mutation).
    pub(crate) microtask_hook: Option<fn(&mut Vm) -> Option<Value>>,
    /// Time source of `Date`, in milliseconds since 1970, when the host
    /// provides one.
    pub(crate) clock: Option<fn(&mut Vm) -> f64>,
    /// Vrai pendant l'appel d'un constructeur natif par `new`.
    pub(crate) constructing: bool,
    /// `new.target` du constructeur natif en cours d'appel.
    pub(crate) native_new_target: Value,
    /// Prototype que le constructeur natif en cours a déjà lu sur
    /// `new.target` ; `None` : il sera lu après la construction.
    native_proto: Option<ObjId>,
    /// Vrai si cet agent a le droit de s'endormir dans `Atomics.wait` : pas
    /// le fil principal d'une page, qui doit rester réactif.
    pub(crate) can_block: bool,
    /// `Function.prototype[Symbol.hasInstance]` d'origine : `instanceof` s'en
    /// passe et applique directement la règle ordinaire.
    pub(crate) has_instance_function: Option<ObjId>,
    /// Clés des emplacements internes posés par l'hôte, par nom.
    slot_keys: std::collections::HashMap<&'static str, Symbol, foldhash::fast::RandomState>,
    /// Le constructeur `Promise` d'origine : ses promesses sont créées et
    /// réglées directement, sans passer par un exécuteur.
    pub(crate) promise_ctor: Option<ObjId>,
    /// Intégrés écrits en JavaScript : `toString` les montre comme natifs.
    pub(crate) self_hosted: Vec<ObjId>,
    /// Le constructeur `Array` d'origine : un résultat qu'il bâtirait est
    /// un tableau ordinaire, créé directement.
    pub(crate) array_ctor: Option<ObjId>,
    /// La fonction `eval` d'origine : un appel écrit `eval(…)` qui la
    /// désigne est un « eval direct ».
    pub(crate) eval_function: Option<ObjId>,
    /// The original `Function.prototype.call` and `apply`: from a script,
    /// what they call runs in the same loop (see [`Vm::forwarded`]).
    pub(crate) forwarders: Option<(ObjId, ObjId)>,
    /// Objects that a native function keeps while it waits for a script,
    /// when it lets the garbage collector run (see [`Vm::run_rooted`]).
    held: Vec<Value>,
    /// How many of the native calls in progress do.
    rooted_depth: usize,
    /// Racines déclarées par l'hôte (écouteurs, minuteurs…).
    roots: Vec<Value>,
    /// Objets gardés tant qu'un script les a modifiés
    /// (voir [`Vm::root_while_modified`]), avec leur état d'origine.
    conditional_roots: Vec<ConditionalRoot>,
    /// Attentes d'`Atomics.waitAsync` en cours pour cet agent.
    pub(crate) async_waits: Vec<crate::builtins::AsyncWait>,
    /// Boîte où les autres agents déposent les réveils de ces attentes.
    pub(crate) async_mailbox: Arc<crate::heap::AsyncMailbox>,
    /// Dernier jeton donné à une attente asynchrone.
    pub(crate) wait_tokens: u64,
    /// Données de l'hôte accessibles aux fonctions natives.
    pub host: Option<Box<dyn Any + Send>>,
    pub(crate) host_hooks: Option<HostHooks>,
    /// Nombre d'instructions encore autorisées ; `None` : illimité.
    budget: Option<u64>,
    /// Instructions that can still be added to the budget, and until when.
    extension: Option<(u64, std::time::Instant)>,
    /// Vrai une fois le budget épuisé : l'exception ne peut pas être rattrapée.
    interrupted: bool,
    /// État du générateur pseudo-aléatoire de `Math.random`.
    pub(crate) rng: u64,
    /// Journaux des retraits des `Map` et des `Set` qu'on a parcourus.
    pub(crate) removal_logs: std::collections::HashMap<ObjId, crate::heap::RemovalLog>,
    /// Number of `removal_logs` past which those of gone objects are dropped.
    removal_logs_bound: usize,
    /// Messages de `console.*` en attente de lecture par l'hôte.
    pub(crate) console: Vec<crate::builtins::ConsoleMessage>,
    /// Royaumes de la machine, par numéro ; l'entrée du royaume courant est
    /// vide, son état étant dans les champs ci-dessus.
    realms: Vec<Option<RealmState>>,
    /// Numéro du royaume courant.
    realm: u16,
    /// Pour chaque royaume, la plage d'emplacements (début, taille) où son
    /// installation a créé ses intrinsèques, dans le même ordre pour tous.
    realm_spans: Vec<(u32, u32)>,
}

/// Objets de base d'un royaume neuf : ses intrinsèques, son objet global
/// et son environnement lexical global.
fn fresh_realm_objects(heap: &mut Heap) -> (Intrinsics, ObjId, ObjId) {
    let object_proto = heap.alloc(Object::new(None, Kind::Ordinary));
    let proto = |heap: &mut Heap, kind: Kind| heap.alloc(Object::new(Some(object_proto), kind));
    let function_proto = proto(heap, Kind::Ordinary);
    let intrinsics = Intrinsics {
        object_proto,
        function_proto,
        array_proto: proto(heap, Kind::Array(Vec::new())),
        string_proto: proto(heap, Kind::Primitive(Value::string(""))),
        number_proto: proto(heap, Kind::Primitive(Value::Number(0.0))),
        boolean_proto: proto(heap, Kind::Primitive(Value::Bool(false))),
        error_proto: proto(heap, Kind::Ordinary),
        map_proto: proto(heap, Kind::Ordinary),
        set_proto: proto(heap, Kind::Ordinary),
        symbol_proto: proto(heap, Kind::Ordinary),
        iterator_proto: proto(heap, Kind::Ordinary),
        map_iterator_proto: proto(heap, Kind::Ordinary),
        set_iterator_proto: proto(heap, Kind::Ordinary),
        string_iterator_proto: proto(heap, Kind::Ordinary),
        iterator_root: proto(heap, Kind::Ordinary),
        iterator_helper_proto: proto(heap, Kind::Ordinary),
        wrap_iterator_proto: proto(heap, Kind::Ordinary),
        regexp_string_iterator_proto: proto(heap, Kind::Ordinary),
        iterator_ctor: object_proto,
        throw_type_error: object_proto,
        generator_proto: proto(heap, Kind::Ordinary),
        generator_function_proto: proto(heap, Kind::Ordinary),
        async_function_proto: proto(heap, Kind::Ordinary),
        async_generator_function_proto: proto(heap, Kind::Ordinary),
        promise_proto: proto(heap, Kind::Ordinary),
        regexp_proto: proto(heap, Kind::Ordinary),
        async_generator_proto: proto(heap, Kind::Ordinary),
        array_buffer_proto: proto(heap, Kind::Ordinary),
        data_view_proto: proto(heap, Kind::Ordinary),
        bigint_proto: proto(heap, Kind::Ordinary),
        date_proto: proto(heap, Kind::Ordinary),
    };
    let global = proto(heap, Kind::Ordinary);
    let global_lexicals = heap.alloc(Object::new(None, Kind::Ordinary));
    (intrinsics, global, global_lexicals)
}

/// État d'un royaume (ECMA-262 §9.3) qui n'est pas le royaume courant : son
/// objet global et ses intrinsèques. L'état du royaume courant vit dans les
/// champs de la machine ; changer de royaume les échange.
pub(crate) struct RealmState {
    global: ObjId,
    intrinsics: Intrinsics,
    error_protos: IndexMap<&'static str, ObjId>,
    regexp_originals: Vec<(JsStr, ObjId)>,
    regexp_species: Option<ObjId>,
    global_lexicals: ObjId,
    global_vars: std::collections::HashSet<JsStr>,
    typed_protos: Vec<ObjId>,
    iteration_intrinsics: Option<(ObjId, ObjId)>,
    has_instance_function: Option<ObjId>,
    promise_ctor: Option<ObjId>,
    array_ctor: Option<ObjId>,
    eval_function: Option<ObjId>,
    forwarders: Option<(ObjId, ObjId)>,
    /// Modules loaded in this realm: a module is evaluated once per realm,
    /// and its namespace never reaches the code of another.
    modules: IndexMap<JsStr, crate::module::ModuleRecord>,
    deferred_namespaces: std::collections::HashMap<ObjId, JsStr>,
}

impl RealmState {
    /// Ajoute à `out` les objets que ce royaume garde en vie.
    fn trace(&self, out: &mut Vec<Value>) {
        let intr = self.intrinsics;
        let fixed = [
            self.global,
            self.global_lexicals,
            intr.object_proto,
            intr.function_proto,
            intr.array_proto,
            intr.string_proto,
            intr.number_proto,
            intr.boolean_proto,
            intr.error_proto,
            intr.map_proto,
            intr.set_proto,
            intr.symbol_proto,
            intr.iterator_proto,
            intr.map_iterator_proto,
            intr.set_iterator_proto,
            intr.string_iterator_proto,
            intr.iterator_root,
            intr.iterator_helper_proto,
            intr.wrap_iterator_proto,
            intr.regexp_string_iterator_proto,
            intr.iterator_ctor,
            intr.generator_proto,
            intr.generator_function_proto,
            intr.async_function_proto,
            intr.async_generator_function_proto,
            intr.promise_proto,
            intr.regexp_proto,
            intr.async_generator_proto,
            intr.array_buffer_proto,
            intr.data_view_proto,
            intr.bigint_proto,
            intr.date_proto,
        ];
        out.extend(fixed.into_iter().map(Value::Object));
        out.extend(self.error_protos.values().map(|id| Value::Object(*id)));
        out.extend(self.typed_protos.iter().map(|id| Value::Object(*id)));
        out.extend(
            self.regexp_originals
                .iter()
                .map(|(_, id)| Value::Object(*id)),
        );
        let singles = [
            self.regexp_species,
            self.has_instance_function,
            self.promise_ctor,
            self.array_ctor,
            self.eval_function,
            self.forwarders.map(|(call, _)| call),
            self.forwarders.map(|(_, apply)| apply),
        ];
        out.extend(singles.into_iter().flatten().map(Value::Object));
        if let Some((iterator, next)) = self.iteration_intrinsics {
            out.push(Value::Object(iterator));
            out.push(Value::Object(next));
        }
        for module in self.modules.values() {
            module.trace(out);
        }
    }
}

/// Result of an equality operator on two values that are compared as they
/// are, without running a script nor building a string; `None` leaves the
/// operation to [`Vm::binary`].
fn equal_without_conversion(op: BinaryOp, a: &Value, b: &Value) -> Option<bool> {
    let building = |value: &Value| matches!(value, Value::Concat(_) | Value::Hole);
    match op {
        BinaryOp::StrictEq | BinaryOp::StrictNe if !building(a) && !building(b) => {
            Some((a == b) == (op == BinaryOp::StrictEq))
        }
        BinaryOp::Eq | BinaryOp::Ne => match (a, b) {
            (Value::String(x), Value::String(y)) => Some((x == y) == (op == BinaryOp::Eq)),
            _ => None,
        },
        _ => None,
    }
}

/// Graine du générateur pseudo-aléatoire : tirée de l'horloge, jamais nulle
/// (xorshift ne quitte pas l'état zéro).
fn seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    #[expect(
        clippy::cast_possible_truncation,
        reason = "seuls les bits de poids faible servent de graine"
    )]
    let mixed = (nanos as u64) ^ 0x9E37_79B9_7F4A_7C15;
    mixed | 1
}

impl std::fmt::Debug for Vm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vm")
            .field("objects", &self.heap.live_objects())
            .field("frames", &self.frames.len())
            .finish_non_exhaustive()
    }
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

/// `n` as the rank of an array element, if it can be one.
#[inline]
fn element_index(n: f64) -> Option<usize> {
    if !(n >= 0.0 && n.fract() == 0.0 && n < 4_294_967_295.0) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive integer, bounded just before"
    )]
    Some(n as usize)
}

/// Writes `value` in the register `target`. Most registers hold a number, a
/// boolean or an object, with nothing to release: the general release of a
/// value is a call, only made when needed.
#[inline]
fn put(target: &mut Value, value: Value) {
    let old = std::mem::replace(target, value);
    if matches!(
        old,
        Value::Undefined
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::Object(_)
            | Value::Hole
    ) {
        std::mem::forget(old);
    }
}

/// First bound of `removal_logs`.
const REMOVAL_LOGS: usize = 1024;

/// Value of `key` on `id` or on its prototypes, when reading it runs no script
/// and asks nothing of the host: a stored value, never an accessor. `None`
/// leaves the answer to [`Vm::get`]. `absent`: a name that is nowhere is
/// `undefined`.
fn stored_property(heap: &Heap, id: ObjId, key: &str, absent: bool) -> Option<Value> {
    /// Prototypes looked at; beyond, the general way answers.
    const PROTOTYPE_WALK: usize = 32;
    let mut current = Some(id);
    for _ in 0..PROTOTYPE_WALK {
        let Some(holder) = current else {
            return absent.then_some(Value::Undefined);
        };
        let object = heap.get(holder);
        match &object.kind {
            Kind::Ordinary
            | Kind::Error
            | Kind::Native { .. }
            | Kind::NativeData { .. }
            | Kind::Promise(_)
            | Kind::Map(_)
            | Kind::Set(_)
            | Kind::RegExp { .. }
            | Kind::Date(_) => {}
            Kind::Array(items) => {
                if key == "length" {
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "the length of an array is small next to 2^53"
                    )]
                    return Some(Value::Number(items.len() as f64));
                }
                if array_index(key).is_some() {
                    return None;
                }
            }
            Kind::Closure(_) if !matches!(key, "name" | "length" | "prototype") => {}
            Kind::Primitive(Value::String(_)) if key != "length" && array_index(key).is_none() => {}
            _ => return None,
        }
        match object.props.get(key).map(|property| &property.slot) {
            Some(Slot::Data(Value::Hole) | Slot::Accessor { .. }) => return None,
            Some(Slot::Data(value)) => return Some(value.clone()),
            None => current = object.proto,
        }
    }
    None
}

/// Writes `value` under `key` in the ordinary object `id` when that runs no
/// script: over a value already there, or as a new property that no prototype
/// intercepts. `false` leaves the write to [`Vm::put_named`].
pub(crate) fn store_property(heap: &mut Heap, id: ObjId, key: &JsStr, value: &Value) -> bool {
    /// Prototypes looked at; beyond, the general way answers.
    const PROTOTYPE_WALK: usize = 32;
    let object = heap.get_mut(id);
    if !matches!(object.kind, Kind::Ordinary) {
        return false;
    }
    if let Some(property) = object.props.get_mut(key) {
        return match &mut property.slot {
            Slot::Data(old) if property.writable && *old != Value::Hole => {
                *old = value.settled();
                true
            }
            _ => false,
        };
    }
    if !object.extensible {
        return false;
    }
    let mut current = object.proto;
    for _ in 0..PROTOTYPE_WALK {
        let Some(holder) = current else {
            heap.get_mut(id)
                .props
                .insert(JsStr::clone(key), Property::data(value.settled()));
            return true;
        };
        let object = heap.get(holder);
        if !matches!(object.kind, Kind::Ordinary) || object.props.contains_key(key) {
            return false;
        }
        current = object.proto;
    }
    false
}

impl Vm {
    /// Crée une machine avec la bibliothèque standard installée.
    #[must_use]
    pub fn new() -> Self {
        let mut heap = Heap::new();
        let (intrinsics, global, global_lexicals) = fresh_realm_objects(&mut heap);
        let known = |id: u64, name: &str| Symbol::new(id, Some(JsStr::from(name)));
        let well_known = WellKnown {
            iterator: known(1, "Symbol.iterator"),
            async_iterator: known(2, "Symbol.asyncIterator"),
            has_instance: known(3, "Symbol.hasInstance"),
            to_primitive: known(4, "Symbol.toPrimitive"),
            to_string_tag: known(5, "Symbol.toStringTag"),
            is_concat_spreadable: known(6, "Symbol.isConcatSpreadable"),
            species: known(7, "Symbol.species"),
            unscopables: known(8, "Symbol.unscopables"),
            match_: known(9, "Symbol.match"),
            match_all: known(10, "Symbol.matchAll"),
            replace: known(11, "Symbol.replace"),
            search: known(12, "Symbol.search"),
            split: known(13, "Symbol.split"),
            dispose: known(14, "Symbol.dispose"),
            async_dispose: known(15, "Symbol.asyncDispose"),
        };
        let mut vm = Self {
            heap,
            stack: Registers::default(),
            frames: Vec::new(),
            open_upvalues: Vec::new(),
            global,
            intrinsics,
            error_protos: IndexMap::new(),
            well_known,
            next_symbol: 16,
            symbol_registry: IndexMap::new(),
            native_depth: 0,
            regex_cache: std::collections::HashMap::new(),
            regexp_originals: Vec::new(),
            regexp_species: None,
            global_lexicals,
            global_vars: std::collections::HashSet::new(),
            template_objects: std::collections::HashMap::new(),
            regex_input: None,
            deferred_namespaces: std::collections::HashMap::new(),
            module_async_rank: 0,
            lazy_temporal: Vec::new(),
            regexp_legacy: crate::builtins::regexp::LegacyStatics::default(),
            typed_protos: Vec::new(),
            modules: IndexMap::new(),
            module_loader: None,
            import_preparer: None,
            iteration_intrinsics: None,
            script_url: JsStr::from(""),
            pending_throw: None,
            #[cfg(test)]
            compiled_again: 0,
            string_cursors: Vec::new(),
            watch_count: 0,
            traced_errors: std::collections::HashSet::new(),
            watch_last: None,
            throw_sites: VecDeque::new(),
            jobs: VecDeque::new(),
            rejections: Vec::new(),
            rejection_handler: None,
            microtask_hook: None,
            clock: None,
            constructing: false,
            native_new_target: Value::Undefined,
            native_proto: None,
            can_block: false,
            has_instance_function: None,
            slot_keys: std::collections::HashMap::default(),
            promise_ctor: None,
            self_hosted: Vec::new(),
            array_ctor: None,
            eval_function: None,
            forwarders: None,
            held: Vec::new(),
            rooted_depth: 0,
            roots: Vec::new(),
            conditional_roots: Vec::new(),
            async_waits: Vec::new(),
            async_mailbox: Arc::default(),
            wait_tokens: 0,
            host: None,
            host_hooks: None,
            budget: None,
            extension: None,
            interrupted: false,
            rng: seed(),
            removal_logs: std::collections::HashMap::new(),
            removal_logs_bound: REMOVAL_LOGS,
            console: Vec::new(),
            realms: vec![None],
            realm: 0,
            realm_spans: Vec::new(),
        };
        vm.heap.append_only = true;
        crate::builtins::install(&mut vm);
        vm.heap.append_only = false;
        vm.realm_spans.push((0, vm.heap.slots()));
        vm
    }

    /// Autorise ou non cet agent à s'endormir dans `Atomics.wait`. Un fil
    /// principal de page ne le peut pas ; un agent de travail, ou un
    /// lanceur de tests, le peut.
    pub fn set_can_block(&mut self, can_block: bool) {
        self.can_block = can_block;
    }

    /// Limite le nombre d'instructions exécutées jusqu'au prochain appel de
    /// cette méthode. Un script qui la dépasse est interrompu par une erreur
    /// qu'il ne peut pas rattraper. `None` : pas de limite.
    pub fn set_budget(&mut self, instructions: Option<u64>) {
        self.budget = instructions;
        self.extension = None;
        self.interrupted = false;
    }

    /// Lets the current budget grow by `instructions` at most once it is
    /// spent, as long as less than `time` has passed since this call. An
    /// instruction can cost a thousand times another, so a count alone
    /// bounds neither the time nor the memory that a script takes.
    pub fn allow_extension(&mut self, instructions: u64, time: std::time::Duration) {
        self.extension = std::time::Instant::now()
            .checked_add(time)
            .map(|end| (instructions, end));
    }

    /// Adds a part of the extension to a spent budget. The clock is read
    /// here only.
    fn extend_budget(&mut self) -> bool {
        /// Instructions added at a time.
        const PART: u64 = 20_000_000;
        let (Some(budget), Some((left, end))) = (&mut self.budget, &mut self.extension) else {
            return false;
        };
        if self.interrupted || *left == 0 || std::time::Instant::now() >= *end {
            return false;
        }
        let part = PART.min(*left);
        *left -= part;
        *budget += part;
        true
    }

    /// Takes `steps` from the budget; `false` when it does not hold them.
    fn spend(&mut self, mut steps: u64) -> bool {
        while let Some(budget) = &mut self.budget {
            if *budget >= steps {
                *budget -= steps;
                return true;
            }
            steps -= *budget;
            *budget = 0;
            if !self.extend_budget() {
                return false;
            }
        }
        true
    }

    /// Erreur d'accès à une liaison de module avant son initialisation.
    fn dead_zone(&mut self, name: &str) -> Value {
        self.error(
            "ReferenceError",
            &format!("{name} is used before its initialization"),
        )
    }

    /// Impute `steps` pas de travail natif (recherche d'expression
    /// rationnelle…) au budget d'instructions du script.
    pub(crate) fn charge(&mut self, steps: u64) {
        self.spend(steps);
    }

    /// Impute `steps` pas à une boucle native et l'arrête si le budget est
    /// épuisé : sans cela, une méthode appliquée à un objet de longueur
    /// démesurée (`{ length: 2 ** 53 }`) tournerait sans fin.
    ///
    /// # Errors
    /// `RangeError` que le script ne peut pas rattraper, comme pour le bytecode.
    pub fn tick(&mut self, steps: u64) -> JsResult<()> {
        if self.spend(steps) {
            return Ok(());
        }
        self.interrupted = true;
        Err(self.error("RangeError", "script interrupted: execution time exceeded"))
    }

    /// Vrai si le dernier script a été interrompu pour dépassement du budget.
    #[must_use]
    pub fn was_interrupted(&self) -> bool {
        self.interrupted
    }

    /// Déclare `value` comme racine : elle ne sera pas collectée.
    pub fn add_root(&mut self, value: Value) {
        self.roots.push(value);
    }

    /// Retire une racine déclarée par [`Vm::add_root`].
    pub fn remove_root(&mut self, value: &Value) {
        if let Some(index) = self.roots.iter().rposition(|v| v == value) {
            self.roots.swap_remove(index);
        }
    }

    /// Référence faible vers l'objet `id` : elle ne le garde pas en vie.
    /// [`Vm::upgrade`] dit plus tard s'il existe encore.
    ///
    /// Un identifiant d'objet seul ne suffit pas à cela : une fois l'objet
    /// collecté, son emplacement est repris par un autre.
    #[must_use]
    pub fn downgrade(&self, id: ObjId) -> WeakObject {
        WeakObject {
            id,
            generation: self.heap.generation(id),
        }
    }

    /// L'objet que désigne `weak`, s'il n'a pas été collecté.
    #[must_use]
    pub fn upgrade(&self, weak: WeakObject) -> Option<ObjId> {
        (self.heap.is_live(weak.id) && self.heap.generation(weak.id) == weak.generation)
            .then_some(weak.id)
    }

    /// Garde `id` en vie tant qu'un script l'a modifié : propriété ajoutée
    /// ou retirée, prototype changé, extension interdite. Tel qu'il est au
    /// moment de l'appel, l'objet reste collectable.
    ///
    /// C'est ce qu'il faut à l'enveloppe d'un objet de l'hôte, que l'hôte
    /// sait recréer à l'identique : la perdre ne se voit pas, sauf si un
    /// script y a rangé quelque chose.
    ///
    /// LIMITE : la modification se reconnaît au nombre de propriétés ; en
    /// retirer une puis en ajouter une autre passe inaperçu.
    pub fn root_while_modified(&mut self, id: ObjId) {
        let object = self.heap.get(id);
        let root = ConditionalRoot {
            weak: self.downgrade(id),
            props: object.props.len(),
            symbols: object.symbols.len(),
            proto: object.proto,
        };
        self.conditional_roots.push(root);
    }

    /// Les enveloppes modifiées, racines du prochain passage ; celles dont
    /// l'objet a disparu sont oubliées.
    fn modified_roots(&mut self) -> Vec<Value> {
        let heap = &self.heap;
        self.conditional_roots.retain(|root| {
            heap.is_live(root.weak.id) && heap.generation(root.weak.id) == root.weak.generation
        });
        self.conditional_roots
            .iter()
            .filter(|root| {
                let object = heap.get(root.weak.id);
                object.props.len() != root.props
                    || object.symbols.len() != root.symbols
                    || object.proto != root.proto
                    || !object.extensible
            })
            .map(|root| Value::Object(root.weak.id))
            .collect()
    }

    /// Installe la fonction appelée avec (promesse, raison) pour chaque
    /// promesse rejetée sans gestionnaire, en fin de microtâches. Elle rend
    /// `true` si l'hôte a pris le rejet en charge.
    pub fn set_rejection_handler(&mut self, handler: Value) {
        self.rejection_handler = Some(handler);
    }

    /// Installe le crochet consulté avant chaque mise en file d'une
    /// micro-tâche et à chaque point de contrôle : s'il rend une fonction,
    /// elle est mise en file à cet instant. L'hôte y range ses propres
    /// micro-tâches, à leur place parmi celles des scripts.
    pub fn set_microtask_hook(&mut self, hook: fn(&mut Vm) -> Option<Value>) {
        self.microtask_hook = Some(hook);
    }

    /// Makes `Date.now()` and `new Date()` read `clock` (milliseconds since
    /// 1970) instead of the system clock. A host that advances its own time
    /// faster than real time, such as an off-screen capture, keeps `Date`
    /// in step with its timers this way.
    pub fn set_clock(&mut self, clock: fn(&mut Vm) -> f64) {
        self.clock = Some(clock);
    }

    /// Installe les crochets d'accès aux objets de l'hôte.
    pub fn set_host_hooks(&mut self, hooks: HostHooks) {
        self.host_hooks = Some(hooks);
    }

    // ---- Royaumes -----------------------------------------------------------

    /// Numéro du royaume courant.
    #[must_use]
    pub fn realm(&self) -> usize {
        usize::from(self.realm)
    }

    /// Royaume d'où a été appelée la fonction en cours d'exécution : celui
    /// de l'appelant quand l'appel a traversé une frontière de royaumes,
    /// le royaume courant sinon. Vu d'une fonction native, la fonction en
    /// cours est la fonction de script qui l'appelle.
    #[must_use]
    pub fn caller_realm(&self) -> usize {
        usize::from(
            self.frames
                .last()
                .map_or(self.realm, |frame| frame.prev_realm),
        )
    }

    /// Royaume dans lequel `value` a été créé (0 pour une valeur primitive).
    #[must_use]
    pub fn realm_of(&self, value: &Value) -> usize {
        value
            .as_object()
            .map_or(0, |id| usize::from(self.heap.get(id).realm))
    }

    /// Crée un royaume : un objet global neuf et ses propres intrinsèques
    /// (`Object`, `Array`, `Function`…). Le royaume courant ne change pas.
    /// Renvoie `None` si la machine en a déjà trop.
    pub fn create_realm(&mut self) -> Option<usize> {
        let id = u16::try_from(self.realms.len()).ok()?;
        let previous = self.realm;
        self.heap.realm = id;
        self.heap.append_only = true;
        let base = self.heap.slots();
        let (intrinsics, global, global_lexicals) = fresh_realm_objects(&mut self.heap);
        self.heap.realm = previous;
        self.realms.push(Some(RealmState {
            global,
            intrinsics,
            error_protos: IndexMap::new(),
            regexp_originals: Vec::new(),
            regexp_species: None,
            global_lexicals,
            global_vars: std::collections::HashSet::new(),
            typed_protos: Vec::new(),
            iteration_intrinsics: None,
            has_instance_function: None,
            promise_ctor: None,
            array_ctor: None,
            eval_function: None,
            forwarders: None,
            modules: IndexMap::new(),
            deferred_namespaces: std::collections::HashMap::new(),
        }));
        self.switch_realm(id);
        crate::builtins::install(self);
        self.switch_realm(previous);
        self.heap.append_only = false;
        self.realm_spans
            .push((base, self.heap.slots().saturating_sub(base)));
        Some(usize::from(id))
    }

    /// Fait du royaume `id` le royaume courant : le code évalué ensuite voit
    /// son objet global. Sans effet si `id` n'existe pas. Un appel de
    /// fonction passe de lui-même dans le royaume de la fonction, le temps
    /// de l'appel.
    pub fn set_realm(&mut self, id: usize) {
        if let Ok(id) = u16::try_from(id) {
            self.switch_realm(id);
        }
    }

    /// Objet global du royaume `id`.
    #[must_use]
    pub fn realm_global(&self, id: usize) -> Option<ObjId> {
        if id == usize::from(self.realm) {
            return Some(self.global);
        }
        self.realms.get(id)?.as_ref().map(|state| state.global)
    }

    /// Échange l'état du royaume courant avec celui du royaume `id`.
    #[inline]
    fn switch_realm(&mut self, id: u16) {
        // Checked at every call and return: nearly always the same one.
        if id != self.realm {
            self.exchange_realm(id);
        }
    }

    fn exchange_realm(&mut self, id: u16) {
        let Some(mut state) = self.realms.get_mut(usize::from(id)).and_then(Option::take) else {
            return;
        };
        std::mem::swap(&mut self.global, &mut state.global);
        std::mem::swap(&mut self.intrinsics, &mut state.intrinsics);
        std::mem::swap(&mut self.error_protos, &mut state.error_protos);
        std::mem::swap(&mut self.regexp_originals, &mut state.regexp_originals);
        std::mem::swap(&mut self.regexp_species, &mut state.regexp_species);
        std::mem::swap(&mut self.global_lexicals, &mut state.global_lexicals);
        std::mem::swap(&mut self.global_vars, &mut state.global_vars);
        std::mem::swap(&mut self.typed_protos, &mut state.typed_protos);
        std::mem::swap(
            &mut self.iteration_intrinsics,
            &mut state.iteration_intrinsics,
        );
        std::mem::swap(
            &mut self.has_instance_function,
            &mut state.has_instance_function,
        );
        std::mem::swap(&mut self.promise_ctor, &mut state.promise_ctor);
        std::mem::swap(&mut self.array_ctor, &mut state.array_ctor);
        std::mem::swap(&mut self.eval_function, &mut state.eval_function);
        std::mem::swap(&mut self.forwarders, &mut state.forwarders);
        std::mem::swap(&mut self.modules, &mut state.modules);
        std::mem::swap(
            &mut self.deferred_namespaces,
            &mut state.deferred_namespaces,
        );
        // `state` porte maintenant l'état du royaume que l'on quitte.
        if let Some(slot) = self.realms.get_mut(usize::from(self.realm)) {
            *slot = Some(state);
        }
        self.realm = id;
        self.heap.realm = id;
    }

    /// Nombre d'objets vivants dans le tas.
    #[must_use]
    pub fn live_objects(&self) -> usize {
        self.heap.live_objects()
    }

    /// Classe et donnée de chaque objet de l'hôte encore dans le tas, tous
    /// royaumes confondus : ceux que le dernier passage du ramasse-miettes
    /// a gardés et ceux créés depuis. L'hôte s'en sert pour savoir ce que
    /// les scripts peuvent encore désigner chez lui.
    #[must_use]
    pub fn host_objects(&self) -> Vec<(u32, u64)> {
        self.heap.host_objects()
    }

    /// Nombre de passages du ramasse-miettes depuis la création.
    #[must_use]
    pub fn collections(&self) -> usize {
        self.heap.collections
    }

    /// Force un passage du ramasse-miettes. Sans effet pendant l'exécution
    /// d'une fonction native appelée par un script.
    pub fn collect_garbage(&mut self) {
        if self.native_depth == 0 {
            self.collect(false);
        }
    }

    /// Frees what cannot be reached any more; with `young_only`, only among
    /// what the innermost nested run created (see [`Heap::enter_run`]).
    pub(crate) fn collect(&mut self, young_only: bool) {
        let modified = self.modified_roots();
        let intr = self.intrinsics;
        let fixed = [
            self.global,
            intr.object_proto,
            intr.function_proto,
            intr.array_proto,
            intr.string_proto,
            intr.number_proto,
            intr.boolean_proto,
            intr.error_proto,
            intr.map_proto,
            intr.set_proto,
            intr.symbol_proto,
            intr.iterator_proto,
            intr.map_iterator_proto,
            intr.set_iterator_proto,
            intr.string_iterator_proto,
            intr.iterator_root,
            intr.iterator_helper_proto,
            intr.wrap_iterator_proto,
            intr.regexp_string_iterator_proto,
            intr.iterator_ctor,
            intr.generator_proto,
            intr.generator_function_proto,
            intr.async_function_proto,
            intr.async_generator_function_proto,
            intr.promise_proto,
            intr.regexp_proto,
            intr.async_generator_proto,
            intr.array_buffer_proto,
            intr.data_view_proto,
            intr.bigint_proto,
            intr.date_proto,
        ];
        let frame_values = self.frames.iter().flat_map(|f| {
            [
                Value::Object(f.closure),
                f.this.clone(),
                f.new_target.clone(),
                f.generator.map_or(Value::Undefined, Value::Object),
                f.scope.map_or(Value::Undefined, Value::Object),
            ]
            .into_iter()
            .chain(f.args.iter().cloned())
        });
        let mut job_values = modified;
        for job in &self.jobs {
            job.trace(&mut job_values);
        }
        for module in self.modules.values() {
            module.trace(&mut job_values);
        }
        for state in self.realms.iter().flatten() {
            state.trace(&mut job_values);
        }
        let roots: Vec<Value> = fixed
            .into_iter()
            .map(Value::Object)
            .chain(self.error_protos.values().map(|id| Value::Object(*id)))
            .chain(self.stack.in_use().iter().cloned())
            .chain(frame_values)
            .chain(self.roots.iter().cloned())
            .chain(self.held.iter().cloned())
            .chain(
                // A page can delete every name that leads to these.
                [
                    self.has_instance_function,
                    self.promise_ctor,
                    self.array_ctor,
                    self.eval_function,
                    self.forwarders.map(|(call, _)| call),
                    self.forwarders.map(|(_, apply)| apply),
                ]
                .into_iter()
                .flatten()
                .map(Value::Object),
            )
            .chain(self.async_waits.iter().map(|w| Value::Object(w.promise)))
            .chain(job_values)
            .chain(self.rejections.iter().map(|id| Value::Object(*id)))
            .chain(self.rejection_handler.iter().cloned())
            .chain(self.typed_protos.iter().map(|id| Value::Object(*id)))
            .chain(self.pending_throw.iter().cloned())
            .chain(std::iter::once(Value::Object(self.global_lexicals)))
            .chain(
                self.template_objects
                    .values()
                    .map(|(_, id)| Value::Object(*id)),
            )
            .collect();
        let open: Vec<UpId> = self
            .open_upvalues
            .iter()
            .map(|(_, id)| *id)
            .chain(self.frames.iter().filter_map(|f| f.this_cell))
            .collect();
        self.heap.collect(roots.into_iter(), &open, young_only);
        if !young_only {
            self.heap.drop_idle_code();
        }
    }

    // ---- Création d'objets -------------------------------------------------

    /// Nouvel objet ordinaire.
    pub fn new_object(&mut self) -> ObjId {
        self.heap.alloc(Object::new(
            Some(self.intrinsics.object_proto),
            Kind::Ordinary,
        ))
    }

    /// Nouveau tableau contenant `items`.
    pub fn new_array(&mut self, items: Vec<Value>) -> Value {
        Value::Object(self.heap.alloc(Object::new(
            Some(self.intrinsics.array_proto),
            Kind::Array(items),
        )))
    }

    /// Nouveau symbole, distinct de tous les autres.
    pub fn new_symbol(&mut self, description: Option<&str>) -> Symbol {
        let id = self.next_symbol;
        self.next_symbol = self.next_symbol.saturating_add(1);
        Symbol::new(id, description.map(JsStr::from))
    }

    /// Nouvelle fonction native.
    pub fn new_function(&mut self, name: &str, arity: u32, func: NativeFn) -> ObjId {
        self.new_native(name, arity, func, false)
    }

    /// Nouvelle fonction native que `new` peut appeler. L'instance qu'elle
    /// rend reçoit ensuite le prototype de la classe dérivée, s'il y en a une.
    pub fn new_constructor(&mut self, name: &str, arity: u32, func: NativeFn) -> ObjId {
        self.new_native(name, arity, func, true)
    }

    /// Vrai pendant l'appel d'un constructeur natif par `new`.
    #[must_use]
    pub fn is_constructing(&self) -> bool {
        self.constructing
    }

    /// Clé de l'emplacement interne `name`, créée à la première demande.
    fn slot_key(&mut self, name: &'static str) -> Symbol {
        if let Some(key) = self.slot_keys.get(name) {
            return key.clone();
        }
        let id = self.next_symbol;
        self.next_symbol = self.next_symbol.saturating_add(1);
        let key = Symbol::new_private(id, JsStr::from(name));
        self.slot_keys.insert(name, key.clone());
        key
    }

    /// Range `value` dans l'emplacement interne `name` de `object` : un état
    /// que l'hôte attache à un objet et que les scripts ne peuvent ni lire ni
    /// énumérer.
    pub fn set_slot(&mut self, object: ObjId, name: &'static str, value: Value) {
        let key = self.slot_key(name);
        self.heap
            .get_mut(object)
            .symbols
            .insert(key, Property::hidden(value));
    }

    /// Valeur de l'emplacement interne `name` de `object`, s'il existe.
    #[must_use]
    pub fn slot(&self, object: ObjId, name: &'static str) -> Option<Value> {
        let key = self.slot_keys.get(name)?;
        match &self.heap.get(object).symbols.get(key)?.slot {
            Slot::Data(value) => Some(value.clone()),
            Slot::Accessor { .. } => None,
        }
    }

    pub(crate) fn new_native(
        &mut self,
        name: &str,
        arity: u32,
        func: NativeFn,
        constructor: bool,
    ) -> ObjId {
        let mut object = Object::new(
            Some(self.intrinsics.function_proto),
            Kind::Native { func, constructor },
        );
        let hidden = |value: Value| Property {
            slot: Slot::Data(value),
            writable: false,
            enumerable: false,
            configurable: true,
        };
        object.props.insert(
            JsStr::from("length"),
            hidden(Value::Number(f64::from(arity))),
        );
        object
            .props
            .insert(JsStr::from("name"), hidden(Value::string(name)));
        self.heap.alloc(object)
    }

    /// Nouvelle fonction native qui garde `data` à sa disposition.
    pub fn new_native_data(&mut self, func: NativeDataFn, data: Vec<Value>) -> Value {
        Value::Object(self.heap.alloc(Object::new(
            Some(self.intrinsics.function_proto),
            Kind::NativeData {
                func,
                data: data.into_boxed_slice(),
            },
        )))
    }

    /// Nouvel objet de l'hôte, de classe `class`, portant la donnée `data`.
    pub fn new_host_object(&mut self, proto: ObjId, class: u32, data: u64) -> ObjId {
        self.heap
            .alloc(Object::new(Some(proto), Kind::Host { class, data }))
    }

    /// Gives `id` the behaviour of `document.all` (`[[IsHTMLDDA]]`, ECMA-262
    /// annex B.3.6): false in a condition, `"undefined"` for `typeof`, loosely
    /// equal to `undefined` and `null`.
    pub fn mark_undetectable(&mut self, id: ObjId) {
        self.heap.mark_undetectable(id);
    }

    /// Classe et donnée d'un objet de l'hôte.
    #[must_use]
    pub fn host_data(&self, value: &Value) -> Option<(u32, u64)> {
        match self.heap.get(value.as_object()?).kind {
            Kind::Host { class, data } => Some((class, data)),
            _ => None,
        }
    }

    /// Objet global.
    #[must_use]
    pub fn global(&self) -> ObjId {
        self.global
    }

    /// Nouvelle erreur de la classe `class` (`"TypeError"`…), à lever avec `Err`.
    pub fn error(&mut self, class: &str, message: &str) -> Value {
        if ERROR_TRACING.load(std::sync::atomic::Ordering::Relaxed) {
            self.trace_error(class, message);
        }
        let proto = self
            .error_protos
            .get(class)
            .copied()
            .unwrap_or(self.intrinsics.error_proto);
        let mut object = Object::new(Some(proto), Kind::Error);
        object.props.insert(
            JsStr::from("message"),
            Property::hidden(Value::string(message)),
        );
        Value::Object(self.heap.alloc(object))
    }

    /// Note dans la console, une fois par message et par fonction, l'erreur
    /// que le moteur s'apprête à lever (voir [`set_error_tracing`]).
    fn trace_error(&mut self, class: &str, message: &str) {
        /// Nombre de lignes distinctes gardées par machine.
        const MAX_TRACED: usize = 400;
        let site = self.frames.last().map_or_else(String::new, |frame| {
            let proto = &frame.proto;
            let name = if proto.name.is_empty() {
                "(anonyme)"
            } else {
                &*proto.name
            };
            let position = proto.source.as_ref().map(|span| {
                let (line, column) = span.text.position(span.start);
                format!(" [{line}:{column}]")
            });
            format!(" (in {name}{})", position.unwrap_or_default())
        });
        let text = format!("{class}: {message}{site}");
        if self.traced_errors.len() < MAX_TRACED && self.traced_errors.insert(text.clone()) {
            crate::builtins::console_message(self, "thrown", text);
        }
    }

    pub(crate) fn type_error(&mut self, message: &str) -> Value {
        self.error("TypeError", message)
    }

    // ---- Registres ---------------------------------------------------------

    // INVARIANT : à l'entrée d'un cadre, la pile est agrandie à
    // `base + proto.registers` ; le compilateur ne produit que des numéros de
    // registre inférieurs à `proto.registers`. Les accès `get` ci-dessous ne
    // peuvent donc échouer que sur un bytecode corrompu, traité comme `undefined`.

    fn base(&self) -> usize {
        self.frames.last().map_or(0, |f| f.base)
    }

    fn reg(&self, r: Reg) -> Value {
        self.stack
            .get(self.base() + usize::from(r))
            .map_or(Value::Undefined, Value::settled)
    }

    /// Le registre tel quel : une chaîne en construction y reste en
    /// construction. Réservé aux copies de registre à registre ou vers une
    /// variable capturée, et à la concaténation.
    fn raw_reg(&self, r: Reg) -> Value {
        self.stack
            .get(self.base() + usize::from(r))
            .cloned()
            .unwrap_or(Value::Undefined)
    }

    /// `left + right` quand le résultat est une longue chaîne : il s'écrit à
    /// la suite de `left` au lieu de tout recopier. `None` laisse faire
    /// l'addition ordinaire.
    fn concat(&self, left: Reg, right: Reg) -> Option<Value> {
        let base = self.base();
        let (left, right) = (
            self.stack.get(base + usize::from(left))?,
            self.stack.get(base + usize::from(right))?,
        );
        let flat;
        let number;
        let right: &str = match right {
            Value::String(s) => s,
            Value::Concat(c) => {
                flat = c.flat();
                &flat
            }
            Value::Number(n) => {
                number = number_to_string(*n);
                &number
            }
            Value::Bool(true) => "true",
            Value::Bool(false) => "false",
            Value::Null => "null",
            Value::Undefined => "undefined",
            _ => return None,
        };
        match left {
            Value::Concat(c) => Some(Value::Concat(c.append(right))),
            Value::String(s) if s.len() + right.len() >= Concat::THRESHOLD => {
                Some(Value::Concat(Concat::start(s, right)))
            }
            _ => None,
        }
    }

    fn set_reg(&mut self, r: Reg, value: Value) {
        let index = self.base() + usize::from(r);
        if let Some(slot) = self.stack.get_mut(index) {
            *slot = value;
        }
    }

    fn constant(&self, index: u32) -> Value {
        self.frames
            .last()
            .and_then(|f| f.proto.constants.get(index as usize))
            .cloned()
            .unwrap_or(Value::Undefined)
    }

    fn name(&self, index: u32) -> JsStr {
        match self.constant(index) {
            Value::String(s) => s,
            _ => JsStr::from(""),
        }
    }

    // ---- Chaînes lues par indice -------------------------------------------

    /// Repère de la chaîne `text`, créé ou repris. Les repères des dernières
    /// chaînes lues sont gardés : un analyseur de texte en lit souvent
    /// plusieurs tour à tour.
    fn cursor_for(&mut self, text: &JsStr) -> &mut StringCursor {
        let found = self
            .string_cursors
            .iter()
            .position(|cursor| JsStr::ptr_eq(&cursor.text, text));
        let at = match found {
            Some(at) => at,
            None => {
                let ascii = text.is_ascii();
                if self.string_cursors.len() >= STRING_CURSORS {
                    self.string_cursors.remove(0);
                }
                self.string_cursors.push(StringCursor {
                    text: JsStr::clone(text),
                    ascii,
                    units: if ascii {
                        text.len()
                    } else {
                        text.encode_utf16().count()
                    },
                    unit: 0,
                    byte: 0,
                });
                self.string_cursors.len() - 1
            }
        };
        // Le repère qui vient de servir passe en fin de liste : c'est le
        // plus ancien qui cède sa place.
        let last = self.string_cursors.len() - 1;
        self.string_cursors.swap(at, last);
        &mut self.string_cursors[last]
    }

    /// Longueur de `text` en unités UTF-16 (`length`).
    pub(crate) fn string_units(&mut self, text: &JsStr) -> usize {
        // Une chaîne courte se compte plus vite qu'elle ne se retrouve.
        if text.len() < 32 {
            return crate::value::utf16_len(text);
        }
        self.cursor_for(text).units
    }

    /// Unité UTF-16 de rang `index` dans `text`, s'il y en a une.
    pub(crate) fn string_unit_at(&mut self, text: &JsStr, index: usize) -> Option<u16> {
        if text.len() < 32 {
            return text.encode_utf16().nth(index);
        }
        let cursor = self.cursor_for(text);
        if index >= cursor.units {
            return None;
        }
        if cursor.ascii {
            return text.as_bytes().get(index).map(|byte| u16::from(*byte));
        }
        cursor.rewind_to(index);
        // Avance de caractère en caractère jusqu'à celui qui porte l'unité.
        let mut chars = text.get(cursor.byte..)?.chars();
        loop {
            let c = chars.next()?;
            let width = c.len_utf16();
            if index < cursor.unit + width {
                let mut units = [0u16; 2];
                return c.encode_utf16(&mut units).get(index - cursor.unit).copied();
            }
            cursor.unit += width;
            cursor.byte += c.len_utf8();
        }
    }

    /// Octet où commence l'unité UTF-16 de rang `unit` dans `text` ; si
    /// l'unité est la seconde moitié d'un caractère, l'octet du caractère
    /// suivant ; la longueur en octets au-delà de la fin. Le booléen dit si
    /// `unit` tombe exactement au début d'un caractère (ou à la fin).
    pub(crate) fn string_byte_of_unit(&mut self, text: &JsStr, unit: usize) -> (usize, bool) {
        let cursor = self.cursor_for(text);
        if unit >= cursor.units {
            return (text.len(), unit == cursor.units);
        }
        if cursor.ascii {
            return (unit, true);
        }
        cursor.rewind_to(unit);
        for c in text.get(cursor.byte..).unwrap_or("").chars() {
            if cursor.unit >= unit {
                break;
            }
            cursor.unit += c.len_utf16();
            cursor.byte += c.len_utf8();
        }
        (cursor.byte, cursor.unit == unit)
    }

    /// Rang, en unités UTF-16, du caractère qui commence à l'octet `byte`
    /// de `text` (`byte` doit être un début de caractère).
    pub(crate) fn string_unit_of_byte(&mut self, text: &JsStr, byte: usize) -> usize {
        let cursor = self.cursor_for(text);
        if cursor.ascii {
            return byte.min(text.len());
        }
        if byte < cursor.byte {
            (cursor.unit, cursor.byte) = (0, 0);
        }
        for c in text.get(cursor.byte..).unwrap_or("").chars() {
            if cursor.byte >= byte {
                break;
            }
            cursor.unit += c.len_utf16();
            cursor.byte += c.len_utf8();
        }
        cursor.unit
    }

    /// Sous-chaîne de `text` entre les unités UTF-16 `start` et `end`.
    ///
    /// LIMITE : une borne qui coupe un caractère en deux laisse un
    /// demi-substitut isolé, rendu U+FFFD.
    pub(crate) fn string_slice(&mut self, text: &JsStr, start: usize, end: usize) -> Value {
        if end <= start {
            return Value::string("");
        }
        let total = self.cursor_for(text).units;
        let (first, first_exact) = self.string_byte_of_unit(text, start);
        let (last, last_exact) = self.string_byte_of_unit(text, end);
        if !(first_exact && last_exact) {
            let units: Vec<u16> = text.encode_utf16().skip(start).take(end - start).collect();
            return Value::string(&String::from_utf16_lossy(&units));
        }
        // La chaîne entière : la même, sans copie.
        if first == 0 && last == text.len() {
            return Value::String(JsStr::clone(text));
        }
        let piece = text.get(first..last).unwrap_or("");
        let result: JsStr = JsStr::from(piece);
        // La longueur de la tranche est connue ici : la noter épargne de la
        // recompter à la première lecture (un analyseur qui avance par
        // tranches successives relirait sinon chaque tranche en entier).
        if result.len() >= 32 {
            let ascii = piece.is_ascii();
            self.remember_string(StringCursor {
                text: JsStr::clone(&result),
                ascii,
                units: if ascii {
                    piece.len()
                } else {
                    end.min(total) - start
                },
                unit: 0,
                byte: 0,
            });
        }
        Value::String(result)
    }

    /// Range un repère déjà calculé parmi ceux des dernières chaînes lues.
    fn remember_string(&mut self, cursor: StringCursor) {
        if self.string_cursors.len() >= STRING_CURSORS {
            self.string_cursors.remove(0);
        }
        self.string_cursors.push(cursor);
    }

    // ---- Variables capturées -----------------------------------------------

    fn capture(&mut self, index: usize) -> UpId {
        match self
            .open_upvalues
            .binary_search_by_key(&index, |(at, _)| *at)
        {
            Ok(found) => self.open_upvalues.get(found).map_or(UpId(0), |(_, id)| *id),
            Err(place) => {
                let id = self.heap.alloc_upvalue(Upvalue::Open(index));
                self.open_upvalues.insert(place, (index, id));
                id
            }
        }
    }

    /// Range la cellule `id`, ouverte sur le registre `index`, à sa place
    /// dans la liste triée des cellules ouvertes.
    fn reopen_upvalue(&mut self, index: usize, id: UpId) {
        let place = self.open_upvalues.partition_point(|(at, _)| *at < index);
        self.open_upvalues.insert(place, (index, id));
    }

    /// Capture liée à l'élément `key` de l'objet `arguments` `id`, si le lien
    /// avec le paramètre tient toujours.
    pub(crate) fn mapped_argument(&self, id: ObjId, key: &str) -> Option<UpId> {
        let Kind::Arguments(map) = &self.heap.get(id).kind else {
            return None;
        };
        if map.is_empty() {
            return None;
        }
        map.get(crate::value::array_index(key)?).copied().flatten()
    }

    /// Rompt (`None`) ou rétablit le lien de l'élément `key` de `arguments`.
    pub(crate) fn map_argument(&mut self, id: ObjId, key: &str, cell: Option<UpId>) {
        if let Kind::Arguments(map) = &mut self.heap.get_mut(id).kind
            && let Some(slot) = crate::value::array_index(key).and_then(|i| map.get_mut(i))
        {
            *slot = cell;
        }
    }

    /// Valeur de la variable capturée `id`.
    pub(crate) fn cell_value(&self, id: UpId) -> Value {
        match self.heap.upvalue(id) {
            Some(Upvalue::Open(i)) => self.stack.get(*i).map_or(Value::Undefined, Value::settled),
            Some(Upvalue::Closed(v)) => v.settled(),
            None => Value::Undefined,
        }
    }

    /// Écrit la variable capturée `id`.
    pub(crate) fn set_cell_value(&mut self, id: UpId, value: Value) {
        match self.heap.upvalue_mut(id) {
            Some(Upvalue::Open(i)) => {
                let i = *i;
                if let Some(slot) = self.stack.get_mut(i) {
                    *slot = value;
                }
            }
            Some(cell) => *cell = Upvalue::Closed(value),
            None => {}
        }
    }

    /// Déplace dans le tas les variables capturées situées à partir de `from`.
    ///
    /// La liste est triée : seules les cellules à fermer sont parcourues, ce
    /// qui garde le retour d'une fonction indépendant du nombre de variables
    /// capturées dans les cadres plus anciens.
    fn close_upvalues(&mut self, from: usize) {
        if self.open_upvalues.last().is_none_or(|(at, _)| *at < from) {
            return;
        }
        let first = self.open_upvalues.partition_point(|(at, _)| *at < from);
        let closing = self.open_upvalues.split_off(first);
        for (index, id) in closing {
            let value = self.stack.get(index).cloned().unwrap_or(Value::Undefined);
            if let Some(cell) = self.heap.upvalue_mut(id) {
                *cell = Upvalue::Closed(value);
            }
        }
    }

    fn upvalue_id(&self, index: u16) -> Option<UpId> {
        let frame = self.frames.last()?;
        match &self.heap.get(frame.closure).kind {
            Kind::Closure(c) => c.upvalues().get(usize::from(index)).copied(),
            _ => None,
        }
    }

    /// Variable capturée, telle quelle (voir [`Vm::raw_reg`]) : ne sert
    /// qu'à la copier dans un registre.
    fn get_upvalue(&self, index: u16) -> Value {
        match self.upvalue_id(index).and_then(|id| self.heap.upvalue(id)) {
            Some(Upvalue::Open(i)) => self.stack.get(*i).cloned().unwrap_or(Value::Undefined),
            Some(Upvalue::Closed(v)) => v.clone(),
            None => Value::Undefined,
        }
    }

    fn set_upvalue(&mut self, index: u16, value: Value) {
        let Some(id) = self.upvalue_id(index) else {
            return;
        };
        match self.heap.upvalue_mut(id) {
            Some(Upvalue::Open(i)) => {
                let i = *i;
                if let Some(slot) = self.stack.get_mut(i) {
                    *slot = value;
                }
            }
            Some(cell @ Upvalue::Closed(_)) => *cell = Upvalue::Closed(value),
            None => {}
        }
    }

    // ---- Appels --------------------------------------------------------------

    /// Empile le cadre d'une fermeture. Le code s'exécutera dans la boucle `run`.
    fn push_frame(
        &mut self,
        closure: ObjId,
        this: Value,
        args: Vec<Value>,
        new_target: Value,
        ret: Option<usize>,
        construct: bool,
    ) -> JsResult<()> {
        let function = self.heap.get(closure);
        let Kind::Closure(c) = &function.kind else {
            return Err(self.type_error("the called value is not a function"));
        };
        let proto = Arc::clone(&c.proto);
        let now = self.heap.periods;
        if proto.used.load(Ordering::Relaxed) != now {
            proto.used.store(now, Ordering::Relaxed);
        }
        if !construct && matches!(proto.kind, FunctionKind::ClassConstructor { .. }) {
            return Err(self.type_error("a class constructor must be called with 'new'"));
        }
        let scope = function.scope();
        let lexical_this = c.links().this.is_some() || proto.plain_arrow;
        let this = c.links().this.clone().unwrap_or(this);
        let this_cell = c.links().this_cell;
        let new_target = if proto.kind == FunctionKind::Arrow {
            c.links().new_target.clone()
        } else {
            new_target
        };
        // Une flèche créée avant `super()` lit le `this` actuel du constructeur.
        let this = match this_cell {
            Some(cell) => self.cell_value(cell),
            None => this,
        };
        // Hors mode strict, `this` est toujours un objet.
        let this = if proto.strict || lexical_this || construct {
            this
        } else {
            self.sloppy_this(this)
        };
        let base = self.stack.len();
        if self.frames.len() >= MAX_FRAMES || base + usize::from(proto.registers) > MAX_STACK {
            return Err(self.error("RangeError", "call stack exceeded"));
        }
        self.stack.grow(usize::from(proto.registers));
        for (i, arg) in args.iter().take(usize::from(proto.param_count)).enumerate() {
            if let Some(slot) = self.stack.get_mut(base + i) {
                *slot = arg.clone();
            }
        }
        // La fonction s'exécute dans son royaume.
        let prev_realm = self.realm;
        self.switch_realm(self.heap.get(closure).realm);
        self.frames.push(Frame {
            closure,
            proto,
            pc: 0,
            base,
            this,
            this_cell,
            new_target,
            args,
            handlers: Vec::new(),
            ret,
            construct,
            generator: None,
            scope,
            prev_realm,
        });
        Ok(())
    }

    /// Gives its code back to the function that starts, and that has none left
    /// (see [`crate::heap::Heap::drop_idle_code`]).
    fn compile_again(&mut self) -> JsResult<()> {
        let Some(frame) = self.frames.last() else {
            return Ok(());
        };
        let (closure, empty) = (frame.closure, Arc::clone(&frame.proto));
        let Some(again) = &empty.again else {
            return Ok(());
        };
        let mut again = again.lock().unwrap_or_else(PoisonError::into_inner);
        let proto = match again.upgrade() {
            Some(proto) => proto,
            None => match crate::compiler::compile_again(&empty) {
                Ok(proto) => Arc::new(proto),
                Err(error) => return Err(self.error("SyntaxError", &error.message)),
            },
        };
        #[cfg(test)]
        {
            self.compiled_again += usize::from(again.strong_count() == 0);
        }
        *again = Arc::downgrade(&proto);
        proto.used.store(self.heap.periods, Ordering::Relaxed);
        if let Kind::Closure(function) = &mut self.heap.get_mut(closure).kind {
            function.proto = Arc::clone(&proto);
        }
        if let Some(frame) = self.frames.last_mut() {
            frame.proto = proto;
            frame.pc = 0;
        }
        Ok(())
    }

    /// Première moitié d'un pas de `yield*` (ECMA-262 §15.5.5) : transmet à
    /// l'itérateur délégué la reprise reçue (`mode` : 0 `next`, 1 `throw`,
    /// 2 `return`). Rend le résultat de l'appel ; le booléen est vrai si
    /// `return` est absent, auquel cas le résultat est la valeur reçue.
    fn delegate_call(
        &mut self,
        iterator: &Value,
        next: &Value,
        received: Value,
        mode: &Value,
    ) -> JsResult<(Value, bool)> {
        let returning = *mode == Value::Number(2.0);
        let result = if *mode == Value::Number(1.0) {
            let throw = self.get(iterator, "throw")?;
            if throw.is_nullish() {
                // Le délégué ne sait pas recevoir d'exception : on le ferme.
                let close = self.get(iterator, "return")?;
                if !close.is_nullish() {
                    let closed = self.call(&close, iterator, &[])?;
                    if closed.as_object().is_none() {
                        return Err(self.type_error("the result of 'return' must be an object"));
                    }
                }
                return Err(self.type_error("the delegated iterator has no 'throw' method"));
            }
            self.call(&throw, iterator, &[received])?
        } else if returning {
            let close = self.get(iterator, "return")?;
            if close.is_nullish() {
                return Ok((received, true));
            }
            self.call(&close, iterator, &[received])?
        } else {
            self.call(next, iterator, &[received])?
        };
        Ok((result, false))
    }

    /// Seconde moitié : lit `done` et `value` du résultat. Rend la valeur, si
    /// le délégué est terminé, et si le générateur doit lui-même se terminer
    /// (`return` honoré).
    fn delegate_finish(&mut self, result: &Value, mode: &Value) -> JsResult<(Value, bool, bool)> {
        let returning = *mode == Value::Number(2.0);
        if result.as_object().is_none() {
            return Err(self.type_error("the result of an iterator must be an object"));
        }
        let done = self.get(result, "done")?.truthy();
        let value = self.get(result, "value")?;
        Ok((value, done, done && returning))
    }

    /// Donne son nom à une méthode anonyme (clé calculée) : la clé, entre
    /// crochets pour un symbole, précédée de `prefix` pour un accesseur.
    fn name_member(&mut self, func: &Value, key: &crate::value::PropertyKey, prefix: &str) {
        let Some(id) = func.as_object() else { return };
        let object = self.heap.get(id);
        let anonymous = matches!(&object.kind, Kind::Closure(c) if c.proto.name.is_empty())
            && !object.props.contains_key("name");
        if !anonymous {
            return;
        }
        let base = match key {
            crate::value::PropertyKey::String(name) => name.to_string(),
            crate::value::PropertyKey::Symbol(symbol) => symbol
                .description()
                .map_or_else(String::new, |text| format!("[{text}]")),
        };
        let name = if prefix.is_empty() {
            base
        } else {
            format!("{prefix} {base}")
        };
        self.heap.get_mut(id).props.insert(
            JsStr::from("name"),
            Property {
                slot: Slot::Data(Value::string(&name)),
                writable: false,
                enumerable: false,
                configurable: true,
            },
        );
    }

    /// Contrôle l'ajout d'un membre privé à `id` : il ne doit pas déjà y
    /// figurer (sauf `merging`, la seconde moitié d'un accesseur), et l'objet
    /// doit être extensible.
    fn check_private_add(&mut self, id: ObjId, symbol: &Symbol, merging: bool) -> JsResult<()> {
        let object = self.heap.get(id);
        let name = symbol.description().unwrap_or("");
        if !merging && object.symbols.contains_key(symbol) {
            return Err(self.type_error(&format!(
                "the private member {name} is already defined on this object"
            )));
        }
        if !object.extensible {
            return Err(self.type_error(&format!(
                "the private member {name} cannot be added to a non-extensible object"
            )));
        }
        Ok(())
    }

    /// Refuse de redéfinir une propriété propre non configurable (membre
    /// statique `prototype` d'une classe).
    fn check_redefinable(&mut self, id: ObjId, key: &crate::value::PropertyKey) -> JsResult<()> {
        if self.heap.get(id).prop(key).is_some_and(|p| !p.configurable) {
            return Err(self.type_error(&format!(
                "property '{}' cannot be redefined",
                key.describe()
            )));
        }
        Ok(())
    }

    /// Crée, dans le cadre courant, la fermeture de la fonction `proto` : elle
    /// capture les registres et les captures du cadre que `proto` désigne.
    fn new_closure(&mut self, proto: Arc<FunctionProto>) -> Option<ObjId> {
        let frame = self.frames.last()?;
        let (base, parent, this) = (frame.base, frame.closure, frame.this.clone());
        let scope = frame.scope;
        let mut upvalues = Vec::with_capacity(proto.upvalues.len());
        for desc in &proto.upvalues {
            let id = if desc.from_parent_register {
                self.capture(base + usize::from(desc.index))
            } else {
                match &self.heap.get(parent).kind {
                    Kind::Closure(c) => c.upvalues().get(usize::from(desc.index)).copied(),
                    _ => None,
                }
                .unwrap_or_else(|| self.heap.alloc_upvalue(Upvalue::Closed(Value::Undefined)))
            };
            upvalues.push(id);
        }
        // Most arrow functions take nothing from the one around them but
        // variables.
        let is_arrow = proto.kind == FunctionKind::Arrow && !proto.plain_arrow;
        // Une fonction fléchée hérite de l'objet d'attache (pour `super`).
        let home = match (&self.heap.get(parent).kind, is_arrow) {
            (Kind::Closure(c), true) => c.links().home,
            _ => None,
        };
        let function_proto = match (proto.is_async, proto.is_generator) {
            (false, false) => self.intrinsics.function_proto,
            (false, true) => self.intrinsics.generator_function_proto,
            (true, false) => self.intrinsics.async_function_proto,
            (true, true) => self.intrinsics.async_generator_function_proto,
        };
        let (mut new_target, mut this_cell, mut ctor) = (Value::Undefined, None, None);
        if is_arrow && let Some(frame) = self.frames.last() {
            new_target = frame.new_target.clone();
            this_cell = frame.this_cell;
            ctor = if frame.proto.kind == (FunctionKind::ClassConstructor { derived: true }) {
                Some(parent)
            } else {
                match &self.heap.get(parent).kind {
                    Kind::Closure(c) => c.links().ctor,
                    _ => None,
                }
            };
            if this_cell.is_none() && this == Value::Hole {
                let cell = self.heap.alloc_upvalue(Upvalue::Closed(Value::Hole));
                this_cell = Some(cell);
                if let Some(frame) = self.frames.last_mut() {
                    frame.this_cell = this_cell;
                }
            }
        }
        let links = Links {
            new_target,
            this_cell,
            ctor,
            home,
            this: is_arrow.then_some(this),
            ..Links::NONE
        };
        let closure = Closure::new(proto, upvalues, links);
        let function = Object::new(Some(function_proto), Kind::Closure(closure)).with_scope(scope);
        Some(self.heap.alloc(function))
    }

    /// `eval` direct (ECMA-262 §19.2.1.1) : évalue `source` dans la portée
    /// de l'appelant. Le code est compilé comme une fonction fléchée créée
    /// dans le cadre courant, dont elle capture les variables.
    fn direct_eval(&mut self, source: &str, site: u16) -> JsResult {
        let Some(site) = self
            .frames
            .last()
            .and_then(|frame| frame.proto.eval_sites.get(usize::from(site)).cloned())
        else {
            return Ok(Value::Undefined);
        };
        let private_names: Vec<JsStr> = site
            .locals
            .iter()
            .map(|(name, ..)| name)
            .chain(site.upvalues.iter().map(|(name, ..)| name))
            .filter_map(|name| name.strip_prefix('#').map(JsStr::from))
            .collect();
        let compiled = crate::parser::parse_direct_eval(
            source,
            site.strict,
            !site.top_level,
            site.in_method,
            site.in_field_init,
            &private_names,
        )
        .and_then(|script| {
            crate::compiler::compile_direct_eval(&script.body, script.strict, &site)
        });
        let proto = match compiled {
            Ok(proto) => proto,
            Err(error) => return Err(self.error("SyntaxError", &error.message)),
        };
        let Some(closure) = self.new_closure(proto) else {
            return Ok(Value::Undefined);
        };
        self.call(&Value::Object(closure), &Value::Undefined, &[])
    }

    /// `GetTemplateObject` (ECMA-262 §13.2.8.4) : tableau figé des morceaux
    /// interprétés, portant le tableau figé `raw` des morceaux bruts. Un même
    /// gabarit rend toujours le même objet.
    fn template_object(&mut self, index: u32) -> JsResult {
        let Some(proto) = self.frames.last().map(|f| Arc::clone(&f.proto)) else {
            return Ok(Value::Undefined);
        };
        let key = (Arc::as_ptr(&proto) as usize, index);
        if let Some((_, id)) = self.template_objects.get(&key) {
            return Ok(Value::Object(*id));
        }
        let Some((cooked, raw)) = proto.templates.get(index as usize) else {
            return Ok(Value::Undefined);
        };
        let cooked: Vec<Value> = cooked
            .iter()
            .map(|part| part.clone().map_or(Value::Undefined, Value::String))
            .collect();
        let raw: Vec<Value> = raw.iter().cloned().map(Value::String).collect();
        let raw = self.new_array(raw);
        let strings = self.new_array(cooked);
        let (Some(raw_id), Some(id)) = (raw.as_object(), strings.as_object()) else {
            return Ok(Value::Undefined);
        };
        crate::builtins::freeze(self, raw_id)?;
        self.heap.get_mut(id).props.insert(
            JsStr::from("raw"),
            Property {
                slot: Slot::Data(raw),
                writable: false,
                enumerable: false,
                configurable: false,
            },
        );
        crate::builtins::freeze(self, id)?;
        self.template_objects.insert(key, (proto, id));
        Ok(strings)
    }

    /// `this` d'une fonction en mode non strict (ECMA-262 §10.2.1.2) :
    /// l'objet global pour `undefined` et `null`, un objet enveloppe pour une
    /// primitive.
    fn sloppy_this(&mut self, this: Value) -> Value {
        match this {
            Value::Undefined | Value::Null => Value::Object(self.global),
            Value::Object(_) | Value::Hole => this,
            primitive => self.to_object(&primitive).unwrap_or(primitive),
        }
    }

    /// Valeur de la liaison lexicale globale `name`, vue depuis la portée
    /// `scope` (une liaison propre à un module la masque). `ReferenceError`
    /// si elle n'est pas encore initialisée.
    fn global_lexical(&mut self, scope: ObjId, name: &JsStr) -> JsResult<Option<Value>> {
        let binding = match self.heap.get(self.global_lexicals).props.get(name) {
            Some(binding) => binding,
            None => return Ok(None),
        };
        let Slot::Data(value) = &binding.slot else {
            return Ok(None);
        };
        let value = value.clone();
        if scope != self.global && self.has_own(scope, name) {
            return Ok(None);
        }
        if value == Value::Hole {
            return Err(self.error(
                "ReferenceError",
                &format!("{name} is used before its initialization"),
            ));
        }
        Ok(Some(value))
    }

    /// Vrai si le code en cours d'exécution est en mode strict.
    fn strict(&self) -> bool {
        self.frames.last().is_some_and(|f| f.proto.strict)
    }

    /// Erreur d'une écriture refusée en mode strict.
    fn rejected_write(&mut self, key: &str) -> Value {
        self.type_error(&format!("cannot write property '{key}' (strict mode)"))
    }

    /// Objet où le code courant résout ses noms de premier niveau : la portée
    /// de son module, ou l'objet global. La portée d'un module a l'objet
    /// global pour prototype, si bien qu'une lecture y trouve aussi les globales.
    fn scope(&self) -> ObjId {
        self.frames
            .last()
            .and_then(|f| f.scope)
            .unwrap_or(self.global)
    }

    fn pop_frame(&mut self) -> Option<Frame> {
        let frame = self.frames.pop()?;
        self.switch_realm(frame.prev_realm);
        self.close_upvalues(frame.base);
        self.stack.truncate(frame.base);
        Some(frame)
    }

    /// Appelle `callee` avec `this` et `args`, et attend son résultat.
    ///
    /// # Errors
    /// La valeur levée par la fonction, ou une `TypeError` si `callee` n'est
    /// pas appelable.
    pub fn call(&mut self, callee: &Value, this: &Value, args: &[Value]) -> JsResult {
        let Some(id) = callee.as_object() else {
            return Err(self.type_error("the called value is not a function"));
        };
        match &self.heap.get(id).kind {
            Kind::Native { func, .. } => {
                let func = *func;
                self.enter_native()?;
                let saved = std::mem::replace(&mut self.constructing, false);
                let caller = self.realm;
                self.switch_realm(self.heap.get(id).realm);
                let result = func(self, this, args);
                self.switch_realm(caller);
                self.constructing = saved;
                self.native_depth -= 1;
                result
            }
            Kind::NativeData { func, data } => {
                let (func, data) = (*func, data.clone());
                self.enter_native()?;
                let saved = std::mem::replace(&mut self.constructing, false);
                let caller = self.realm;
                self.switch_realm(self.heap.get(id).realm);
                let result = func(self, &data, this, args);
                self.switch_realm(caller);
                self.constructing = saved;
                self.native_depth -= 1;
                result
            }
            Kind::Bound(bound) => {
                let (target, bound_this) = (Value::Object(bound.target), bound.this.clone());
                let mut all = bound.args.clone();
                all.extend_from_slice(args);
                self.call(&target, &bound_this, &all)
            }
            Kind::Closure(c) => {
                if c.proto.is_coroutine() {
                    return self.start_coroutine(id, this.clone(), args.to_vec());
                }
                let depth = self.frames.len();
                self.push_frame(
                    id,
                    this.clone(),
                    args.to_vec(),
                    Value::Undefined,
                    None,
                    false,
                )?;
                self.run_nested(depth)
            }
            Kind::Proxy(proxy) if proxy.callable => self.proxy_call(id, this, args),
            _ => Err(self.type_error("the called value is not a function")),
        }
    }

    fn enter_native(&mut self) -> JsResult<()> {
        // On a script thread the bound is the stack really used: pages nest
        // native calls by the hundred (custom element constructors that
        // create custom elements), far beyond the fixed bound, while the
        // stack is hardly touched. Elsewhere the stack size is unknown and
        // the fixed bound stands.
        let exhausted = match crate::native_stack_left() {
            Some(left) => !left,
            None => self.native_depth >= MAX_NATIVE_DEPTH,
        };
        if exhausted {
            return Err(self.error("RangeError", "call stack exceeded"));
        }
        self.native_depth += 1;
        Ok(())
    }

    /// Exécute le cadre qui vient d'être empilé jusqu'à son retour.
    fn run_nested(&mut self, depth: usize) -> JsResult {
        // Si un cadre JavaScript est déjà actif, on est dans une fonction
        // native : le ramasse-miettes ne touche pas à ce qu'elle peut tenir.
        if depth == 0 && self.native_depth == 0 {
            // Noted all the same: most of what a script makes is soon out of
            // use, and is found without going through the whole heap.
            let around = self.heap.enter_run();
            let result = self.run(depth);
            self.heap.leave_run(around);
            return result;
        }
        self.enter_native()?;
        let around = self.heap.enter_run();
        let result = self.run(depth);
        self.heap.leave_run(around);
        self.native_depth -= 1;
        result
    }

    /// Runs the frame just pushed, for a native function called by the loop
    /// itself and that keeps no object but those of `held`. The collector
    /// then goes on as if that function were not there, with what it may
    /// free unchanged: waiting for the innermost function that does keep
    /// some could take the whole life of a page whose scripts nest.
    fn run_rooted(&mut self, depth: usize) -> JsResult {
        if let Err(thrown) = self.enter_native() {
            while self.frames.len() > depth {
                self.pop_frame();
            }
            return Err(thrown);
        }
        self.rooted_depth += 1;
        let result = self.run(depth);
        self.rooted_depth -= 1;
        self.native_depth -= 1;
        result
    }

    /// Runs `work`, the loop of a native function that calls a script again
    /// and again with [`Vm::call_repeated`]. The collector may free all that
    /// was made since the loop began, whatever the turn: the garbage of a
    /// turn does not wait for the end of the last one. Older objects count
    /// as in use, so `work` may keep them; an object made since and kept from
    /// one turn to the next must be given to [`Vm::hold`].
    pub(crate) fn repeat<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        let held = self.held.len();
        let around = self.heap.enter_run();
        let result = work(self);
        self.heap.leave_run(around);
        self.held.truncate(held);
        result
    }

    /// Keeps `value` in use until the loop around ends (see [`Vm::repeat`]).
    pub(crate) fn hold(&mut self, value: &Value) {
        if matches!(value, Value::Object(_)) {
            self.held.push(value.clone());
        }
    }

    /// Same as [`Vm::call_repeated`], for a caller that uses `kept` after.
    pub(crate) fn call_keeping(
        &mut self,
        kept: &Value,
        callee: &Value,
        this: &Value,
        args: Vec<Value>,
    ) -> JsResult {
        let held = self.held.len();
        self.hold(kept);
        let result = self.call_repeated(callee, this, args);
        self.held.truncate(held);
        result
    }

    /// Same as [`Vm::call`], for one turn of [`Vm::repeat`].
    pub(crate) fn call_repeated(
        &mut self,
        callee: &Value,
        this: &Value,
        args: Vec<Value>,
    ) -> JsResult {
        let mut next = Some((callee.clone(), this.clone(), args));
        for _ in 0..MAX_FORWARDS {
            let Some((callee, this, args)) = next.take() else {
                break;
            };
            if let Some(id) = callee.as_object()
                && matches!(&self.heap.get(id).kind, Kind::Closure(c) if !c.proto.is_coroutine())
            {
                let depth = self.frames.len();
                self.push_frame(id, this, args, Value::Undefined, None, false)?;
                if let Err(thrown) = self.enter_native() {
                    self.pop_frame();
                    return Err(thrown);
                }
                let result = self.run(depth);
                self.native_depth -= 1;
                return result;
            }
            next = self.forwarded(&callee, &this, &args)?;
            if next.is_none() {
                return self.call(&callee, &this, &args);
            }
        }
        match next {
            Some((callee, this, args)) => self.call(&callee, &this, &args),
            None => Ok(Value::Undefined),
        }
    }

    /// The function that `callee` only passes a call on to, with its `this`
    /// and its arguments: `callee` is the original `call` or `apply`, or a
    /// bound function. `None` for the others.
    fn forwarded(
        &mut self,
        callee: &Value,
        this: &Value,
        args: &[Value],
    ) -> JsResult<Option<(Value, Value, Vec<Value>)>> {
        let Some(id) = callee.as_object() else {
            return Ok(None);
        };
        if let Kind::Bound(bound) = &self.heap.get(id).kind {
            let mut all = Vec::with_capacity(bound.args.len() + args.len());
            all.extend_from_slice(&bound.args);
            all.extend_from_slice(args);
            return Ok(Some((Value::Object(bound.target), bound.this.clone(), all)));
        }
        let Some((call, apply)) = self.forwarders else {
            return Ok(None);
        };
        if (id != call && id != apply) || !crate::builtins::is_callable(self, this) {
            return Ok(None);
        }
        let list = if id == call {
            args.get(1..).unwrap_or_default().to_vec()
        } else {
            crate::builtins::apply_list(self, args)?
        };
        let receiver = args.first().cloned().unwrap_or(Value::Undefined);
        Ok(Some((this.clone(), receiver, list)))
    }

    /// `new Promise(executor)` written in a script, if `executor` is an
    /// ordinary function: it runs without holding the collector back, since
    /// scripts that wait for one another nest these calls deeply.
    fn promise_from_loop(&mut self, executor: ObjId) -> JsResult {
        let promise = self.new_promise();
        let (resolve, reject) = self.resolvers(promise);
        let held = self.held.len();
        self.held.extend([Value::Object(promise), reject.clone()]);
        let depth = self.frames.len();
        let args = vec![resolve, reject.clone()];
        let result = self
            .push_frame(
                executor,
                Value::Undefined,
                args,
                Value::Undefined,
                None,
                false,
            )
            .and_then(|()| self.run_rooted(depth));
        self.held.truncate(held);
        if let Err(thrown) = result {
            self.call(&reject, &Value::Undefined, &[thrown])?;
        }
        Ok(Value::Object(promise))
    }

    /// Royaume d'une fonction (ECMA-262 §7.3.24) : celui de la cible pour une
    /// fonction liée ou un mandataire.
    pub(crate) fn function_realm(&mut self, function: &Value) -> JsResult<u16> {
        let mut current = function.as_object();
        for _ in 0..10_000 {
            let Some(id) = current else { break };
            let object = self.heap.get(id);
            current = match &object.kind {
                Kind::Bound(bound) => Some(bound.target),
                Kind::Proxy(proxy) => match proxy.target {
                    Some(target) => Some(target),
                    None => return Err(self.type_error("the proxy is revoked")),
                },
                _ => return Ok(object.realm),
            };
        }
        Ok(self.realm)
    }

    /// L'intrinsèque du royaume `realm` qui correspond à `object`,
    /// intrinsèque d'un autre royaume : les royaumes s'installent dans le
    /// même ordre, l'objet cherché est au même rang. `None` si `object`
    /// n'est pas un intrinsèque.
    fn intrinsic_in_realm(&self, object: ObjId, realm: u16) -> Option<ObjId> {
        let from = self.heap.get(object).realm;
        if from == realm {
            return Some(object);
        }
        let (from_base, from_len) = *self.realm_spans.get(usize::from(from))?;
        let (to_base, to_len) = *self.realm_spans.get(usize::from(realm))?;
        let rank = object.rank().checked_sub(from_base)?;
        if from_len != to_len || rank >= from_len {
            return None;
        }
        let twin = ObjId::new(to_base.checked_add(rank)?);
        let same_kind = std::mem::discriminant(&self.heap.get(twin).kind)
            == std::mem::discriminant(&self.heap.get(object).kind);
        (self.heap.get(twin).realm == realm && same_kind).then_some(twin)
    }

    /// Lit dès maintenant le prototype que `new.target` destine à l'instance
    /// du constructeur natif en cours (`default` : son prototype habituel).
    /// Pour les constructeurs dont l'algorithme fait cette lecture, visible
    /// du script, avant ses dernières vérifications.
    pub(crate) fn fetch_new_target_proto(&mut self, default: ObjId) -> JsResult<()> {
        let new_target = self.native_new_target.clone();
        if new_target.as_object().is_some() {
            let proto = self.instance_proto(&new_target, Some(default))?;
            self.native_proto = Some(proto);
        }
        Ok(())
    }

    /// `Object.prototype` du royaume `realm`.
    fn object_proto_of(&self, realm: u16) -> ObjId {
        if realm == self.realm {
            return self.intrinsics.object_proto;
        }
        self.realms
            .get(usize::from(realm))
            .and_then(Option::as_ref)
            .map_or(self.intrinsics.object_proto, |state| {
                state.intrinsics.object_proto
            })
    }

    /// Prototype à donner aux instances créées par `new_target` (ECMA-262
    /// §10.1.14) : sa propriété `prototype` si c'est un objet, sinon le
    /// prototype par défaut `default` pris dans le royaume de `new_target`
    /// (`None` : `Object.prototype`).
    fn instance_proto(&mut self, new_target: &Value, default: Option<ObjId>) -> JsResult<ObjId> {
        let proto = self.get(new_target, "prototype")?;
        if let Some(proto) = proto.as_object() {
            return Ok(proto);
        }
        let realm = self.function_realm(new_target)?;
        Ok(match default {
            Some(default) => self.intrinsic_in_realm(default, realm).unwrap_or(default),
            None => self.object_proto_of(realm),
        })
    }

    /// `new callee(...args)`, avec `new_target` comme constructeur d'origine.
    ///
    /// # Errors
    /// La valeur levée par le constructeur, ou une `TypeError` si `callee`
    /// n'est pas un constructeur.
    pub fn construct(&mut self, callee: &Value, args: &[Value], new_target: &Value) -> JsResult {
        let Some(id) = callee.as_object() else {
            return Err(self.type_error("the value is not a constructor"));
        };
        match &self.heap.get(id).kind {
            Kind::Native {
                func,
                constructor: true,
            } => {
                let func = *func;
                self.enter_native()?;
                let saved = std::mem::replace(&mut self.constructing, true);
                let saved_target =
                    std::mem::replace(&mut self.native_new_target, new_target.clone());
                let saved_proto = self.native_proto.take();
                let caller = self.realm;
                self.switch_realm(self.heap.get(id).realm);
                let result = func(self, &Value::Undefined, args);
                self.switch_realm(caller);
                self.native_new_target = saved_target;
                let fetched = std::mem::replace(&mut self.native_proto, saved_proto);
                self.constructing = saved;
                self.native_depth -= 1;
                let result = result?;
                // Classe dérivée d'un constructeur natif : l'instance prend le
                // prototype de la classe dérivée.
                if new_target != callee
                    && let Some(instance) = result.as_object()
                {
                    let proto = match fetched {
                        Some(proto) => proto,
                        None => {
                            let default = self.heap.get(instance).proto;
                            self.instance_proto(new_target, default)?
                        }
                    };
                    self.heap.get_mut(instance).proto = Some(proto);
                }
                Ok(result)
            }
            Kind::Bound(bound) => {
                let target = Value::Object(bound.target);
                let mut all = bound.args.clone();
                all.extend_from_slice(args);
                let new_target = if new_target == callee {
                    target.clone()
                } else {
                    new_target.clone()
                };
                self.construct(&target, &all, &new_target)
            }
            Kind::Closure(c) => {
                let kind = c.proto.kind;
                let fields = c.links().fields;
                if !c.proto.is_constructor() {
                    return Err(self.type_error("the value is not a constructor"));
                }
                // Dans une classe dérivée, `this` n'existe qu'après `super()`.
                let this = if kind == (FunctionKind::ClassConstructor { derived: true }) {
                    Value::Hole
                } else {
                    // Un intégré écrit en JavaScript garde son prototype
                    // d'origine quand `new.target` n'en fournit pas.
                    let default = if self.self_hosted.contains(&id) {
                        self.get(callee, "prototype")?.as_object()
                    } else {
                        None
                    };
                    let proto = self.instance_proto(new_target, default)?;
                    let instance = self.heap.alloc(Object::new(Some(proto), Kind::Ordinary));
                    if let Some(fields) = fields {
                        self.call(&Value::Object(fields), &Value::Object(instance), &[])?;
                    }
                    Value::Object(instance)
                };
                let depth = self.frames.len();
                self.push_frame(id, this, args.to_vec(), new_target.clone(), None, true)?;
                self.run_nested(depth)
            }
            Kind::Proxy(proxy) if proxy.constructor => self.proxy_construct(id, args, new_target),
            _ => Err(self.type_error("the value is not a constructor")),
        }
    }

    /// Lance un appel depuis la boucle d'interprétation : une fermeture est
    /// empilée (son résultat ira dans `dst`), les autres fonctions sont
    /// exécutées immédiatement.
    fn call_from_loop(
        &mut self,
        dst: Reg,
        callee: &Value,
        this: Value,
        args: Vec<Value>,
    ) -> JsResult<()> {
        let (mut callee, mut this, mut args) = (callee.clone(), this, args);
        // A list that holds itself can make `apply` call itself without end:
        // past the bound, native calls have their own.
        for _ in 0..MAX_FORWARDS {
            let Some(next) = self.forwarded(&callee, &this, &args)? else {
                break;
            };
            (callee, this, args) = next;
        }
        if let Some(id) = callee.as_object()
            && matches!(&self.heap.get(id).kind, Kind::Closure(c) if !c.proto.is_coroutine())
        {
            let ret = self.base() + usize::from(dst);
            return self.push_frame(id, this, args, Value::Undefined, Some(ret), false);
        }
        let result = self.call(&callee, &this, &args)?;
        self.set_reg(dst, result);
        Ok(())
    }

    /// `new` depuis la boucle d'interprétation : le constructeur d'une
    /// fermeture est empilé comme un appel ordinaire, sans récursion native.
    /// Le corps du constructeur s'exécute ainsi dans la boucle externe, où le
    /// ramasse-miettes peut passer.
    fn construct_from_loop(&mut self, dst: Reg, callee: &Value, args: Vec<Value>) -> JsResult<()> {
        if let Some(id) = callee.as_object()
            && let Kind::Closure(c) = &self.heap.get(id).kind
        {
            let (kind, fields) = (c.proto.kind, c.links().fields);
            if !c.proto.is_constructor() {
                return Err(self.type_error("the value is not a constructor"));
            }
            let this = if kind == (FunctionKind::ClassConstructor { derived: true }) {
                Value::Hole
            } else {
                let proto = self.instance_proto(callee, None)?;
                let instance = self.heap.alloc(Object::new(Some(proto), Kind::Ordinary));
                if let Some(fields) = fields {
                    self.call(&Value::Object(fields), &Value::Object(instance), &[])?;
                }
                Value::Object(instance)
            };
            let ret = self.base() + usize::from(dst);
            return self.push_frame(id, this, args, callee.clone(), Some(ret), true);
        }
        let executor = args.first().and_then(Value::as_object).filter(
            |id| matches!(&self.heap.get(*id).kind, Kind::Closure(c) if !c.proto.is_coroutine()),
        );
        let value = match executor {
            Some(executor)
                if callee.as_object().is_some() && callee.as_object() == self.promise_ctor =>
            {
                self.promise_from_loop(executor)?
            }
            _ => self.construct(callee, &args, callee)?,
        };
        self.set_reg(dst, value);
        Ok(())
    }

    fn args_from_array(&mut self, array: &Value) -> Vec<Value> {
        match array.as_object().map(|id| &self.heap.get(id).kind) {
            Some(Kind::Array(items)) => items
                .iter()
                .map(|v| {
                    if *v == Value::Hole {
                        Value::Undefined
                    } else {
                        v.clone()
                    }
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    // ---- Boucle d'interprétation ---------------------------------------------

    /// Exécute d'une traite les instructions simples du cadre courant :
    /// copies, constantes, arithmétique et comparaisons de nombres, sauts.
    ///
    /// Ces instructions ne peuvent ni échouer, ni allouer, ni appeler de
    /// script : elles se passent des contrôles que la boucle générale refait
    /// avant chaque instruction (exception en attente, ramasse-miettes), et
    /// lisent le code et les registres sans repasser par la pile de cadres.
    /// La boucle s'arrête à la première instruction qui demande davantage ;
    /// elle est laissée à la boucle générale, compteur ordinal sur elle.
    #[inline(never)]
    fn run_simple_ops(&mut self) {
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        let base = frame.base;
        let code = frame.proto.code.as_slice();
        let constants = frame.proto.constants.as_slice();
        // The registers of the function, and those of its callers: a captured
        // variable may still live in one of them.
        let Some((below, stack)) = self.stack.split_at_mut(base) else {
            return;
        };
        let heap = &mut self.heap;
        let closure = frame.closure;
        let scope = frame.scope.unwrap_or(self.global);
        // Une lecture peut déclencher une construction différée (`Temporal`,
        // espace de noms d'un module différé) : la boucle générale s'en charge.
        let plain_reads = self.deferred_namespaces.is_empty();
        // Objet global d'un hôte : une propriété absente peut désigner un
        // élément de la page, ce que seul le chemin général sait demander.
        let named_global = self.host_hooks.map(|_| self.global);
        let lazy_temporal = !self.lazy_temporal.is_empty();
        let (global, global_lexicals) = (self.global, self.global_lexicals);
        let string_proto = self.intrinsics.string_proto;
        let (object_proto, array_proto) =
            (self.intrinsics.object_proto, self.intrinsics.array_proto);
        let has_instance = (&self.well_known.has_instance, self.has_instance_function);
        let (iterator, originals) = (&self.well_known.iterator, self.iteration_intrinsics);
        let iterator_proto = self.intrinsics.iterator_proto;
        // Le budget d'instructions vaut aussi ici ; la dernière unité est
        // laissée à la boucle générale, qui signale l'épuisement.
        let allowed = self
            .budget
            .map_or(u64::MAX, |budget| budget.saturating_sub(1));
        let mut done = 0u64;
        let mut pc = frame.pc;
        let slot = |r: Reg| usize::from(r);
        while done < allowed {
            let Some(op) = code.get(pc) else {
                break;
            };
            match *op {
                Op::Move { dst, src } => {
                    let Some(value) = stack.get(slot(src)).cloned() else {
                        break;
                    };
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::LoadConst { dst, index } => {
                    let (Some(value), Some(target)) =
                        (constants.get(index as usize), stack.get_mut(slot(dst)))
                    else {
                        break;
                    };
                    put(target, value.clone());
                    pc += 1;
                }
                Op::Binary {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    let (Some(a), Some(b)) = (stack.get(slot(left)), stack.get(slot(right))) else {
                        break;
                    };
                    let (Value::Number(x), Value::Number(y)) = (a, b) else {
                        let known = if op == BinaryOp::Instanceof {
                            crate::ops::plain_instance_of(heap, has_instance, a, b)
                        } else {
                            equal_without_conversion(op, a, b)
                        };
                        let Some(equal) = known else {
                            break;
                        };
                        let Some(target) = stack.get_mut(slot(dst)) else {
                            break;
                        };
                        put(target, Value::Bool(equal));
                        pc += 1;
                        done += 1;
                        continue;
                    };
                    let (x, y) = (*x, *y);
                    let value = match op {
                        BinaryOp::Add => Value::Number(x + y),
                        BinaryOp::Sub => Value::Number(x - y),
                        BinaryOp::Mul => Value::Number(x * y),
                        BinaryOp::Div => Value::Number(x / y),
                        BinaryOp::Rem => Value::Number(remainder(x, y)),
                        BinaryOp::Lt => Value::Bool(x < y),
                        BinaryOp::Le => Value::Bool(x <= y),
                        BinaryOp::Gt => Value::Bool(x > y),
                        BinaryOp::Ge => Value::Bool(x >= y),
                        BinaryOp::Eq | BinaryOp::StrictEq => Value::Bool(x == y),
                        BinaryOp::Ne | BinaryOp::StrictNe => Value::Bool(x != y),
                        BinaryOp::BitAnd => Value::Number(f64::from(to_int32(x) & to_int32(y))),
                        BinaryOp::BitOr => Value::Number(f64::from(to_int32(x) | to_int32(y))),
                        BinaryOp::BitXor => Value::Number(f64::from(to_int32(x) ^ to_int32(y))),
                        BinaryOp::Shl => {
                            Value::Number(f64::from(to_int32(x).wrapping_shl(to_uint32(y) & 31)))
                        }
                        BinaryOp::Shr => {
                            Value::Number(f64::from(to_int32(x).wrapping_shr(to_uint32(y) & 31)))
                        }
                        BinaryOp::UShr => {
                            Value::Number(f64::from(to_uint32(x).wrapping_shr(to_uint32(y) & 31)))
                        }
                        _ => break,
                    };
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::ToNumber { dst, src } => {
                    let Some(Value::Number(n)) = stack.get(slot(src)) else {
                        break;
                    };
                    let value = Value::Number(*n);
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::Step {
                    dst,
                    src,
                    increment,
                } => {
                    let Some(Value::Number(n)) = stack.get(slot(src)) else {
                        break;
                    };
                    let value = Value::Number(if increment { *n + 1.0 } else { *n - 1.0 });
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Data property of an object that computes none, or of a
                // string, found on it or on its prototypes.
                Op::GetProp { dst, obj, name } => {
                    if !plain_reads {
                        break;
                    }
                    let (Some(target), Some(Value::String(key))) =
                        (stack.get(slot(obj)), constants.get(name as usize))
                    else {
                        break;
                    };
                    if lazy_temporal && &**key == "Temporal" {
                        break;
                    }
                    let found = match target {
                        Value::Object(id) => {
                            stored_property(heap, *id, key, named_global != Some(*id))
                        }
                        Value::String(_) if &**key != "length" && array_index(key).is_none() => {
                            stored_property(heap, string_proto, key, true)
                        }
                        _ => None,
                    };
                    let (Some(value), Some(target)) = (found, stack.get_mut(slot(dst))) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Variable of the script or of the page, already initialized.
                Op::GetGlobal { dst, name } => {
                    let Some(Value::String(key)) = constants.get(name as usize) else {
                        break;
                    };
                    if !plain_reads || (lazy_temporal && &**key == "Temporal") {
                        break;
                    }
                    let found = match heap.get(global_lexicals).props.get(key) {
                        Some(binding) => match &binding.slot {
                            Slot::Data(value) if scope == global && *value != Value::Hole => {
                                Some(value.clone())
                            }
                            _ => None,
                        },
                        None => stored_property(heap, scope, key, false),
                    };
                    let (Some(value), Some(target)) = (found, stack.get_mut(slot(dst))) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Variable capturée : lue dans sa cellule, ou dans le
                // registre qu'elle désigne tant que sa portée est ouverte.
                Op::GetUpvalue { dst, index } => {
                    let Kind::Closure(function) = &heap.get(closure).kind else {
                        break;
                    };
                    let Some(cell) = function.upvalues().get(usize::from(index)).copied() else {
                        break;
                    };
                    let value = match heap.upvalue(cell) {
                        Some(Upvalue::Open(at)) => {
                            let held = match at.checked_sub(base) {
                                Some(own) => stack.get(own),
                                None => below.get(*at),
                            };
                            let Some(value) = held else {
                                break;
                            };
                            value.clone()
                        }
                        Some(Upvalue::Closed(value)) => value.clone(),
                        None => break,
                    };
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::SetUpvalue { index, src } => {
                    let Kind::Closure(function) = &heap.get(closure).kind else {
                        break;
                    };
                    let (Some(cell), Some(value)) = (
                        function.upvalues().get(usize::from(index)).copied(),
                        stack.get(slot(src)).cloned(),
                    ) else {
                        break;
                    };
                    match heap.upvalue_mut(cell) {
                        Some(Upvalue::Open(at)) => {
                            let held = match at.checked_sub(base) {
                                Some(own) => stack.get_mut(own),
                                None => below.get_mut(*at),
                            };
                            let Some(target) = held else {
                                break;
                            };
                            put(target, value);
                        }
                        Some(closed @ Upvalue::Closed(_)) => *closed = Upvalue::Closed(value),
                        None => break,
                    }
                    pc += 1;
                }
                // Liaison `let` ou `const` déjà initialisée.
                Op::CheckInit { src, .. } => {
                    if !matches!(stack.get(slot(src)), Some(value) if *value != Value::Hole) {
                        break;
                    }
                    pc += 1;
                }
                // Variable or property written without running a script.
                Op::SetProp { obj, name, src } => {
                    let (Some(Value::Object(id)), Some(value), Some(Value::String(key))) = (
                        stack.get(slot(obj)),
                        stack.get(slot(src)),
                        constants.get(name as usize),
                    ) else {
                        break;
                    };
                    if !plain_reads || *id == global || !store_property(heap, *id, key, value) {
                        break;
                    }
                    pc += 1;
                }
                Op::SetElem { obj, key, src } => {
                    let (Some(Value::Object(id)), Some(key), Some(value)) = (
                        stack.get(slot(obj)),
                        stack.get(slot(key)),
                        stack.get(slot(src)),
                    ) else {
                        break;
                    };
                    match key {
                        Value::String(key) => {
                            if !plain_reads
                                || *id == global
                                || !store_property(heap, *id, key, value)
                            {
                                break;
                            }
                        }
                        // Element already there.
                        Value::Number(n) => {
                            let Kind::Array(items) = &mut heap.get_mut(*id).kind else {
                                break;
                            };
                            let Some(item) = element_index(*n).and_then(|i| items.get_mut(i))
                            else {
                                break;
                            };
                            if *item == Value::Hole {
                                break;
                            }
                            put(item, value.settled());
                        }
                        _ => break,
                    }
                    pc += 1;
                }
                Op::GetElem { dst, obj, key }
                    if matches!(stack.get(slot(key)), Some(Value::String(_))) =>
                {
                    let (Some(Value::Object(id)), Some(Value::String(key))) =
                        (stack.get(slot(obj)), stack.get(slot(key)))
                    else {
                        break;
                    };
                    if !plain_reads || (lazy_temporal && &**key == "Temporal") {
                        break;
                    }
                    let found = stored_property(heap, *id, key, named_global != Some(*id));
                    let (Some(value), Some(target)) = (found, stack.get_mut(slot(dst))) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Élément présent d'un tableau, par un indice entier.
                Op::GetElem { dst, obj, key } => {
                    let (Some(Value::Object(id)), Some(Value::Number(n))) =
                        (stack.get(slot(obj)), stack.get(slot(key)))
                    else {
                        break;
                    };
                    let Kind::Array(items) = &heap.get(*id).kind else {
                        break;
                    };
                    let value = match element_index(*n).and_then(|i| items.get(i)) {
                        Some(Value::Hole) | None => break,
                        Some(value) => value.clone(),
                    };
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Next element of an array, or next key of a `for…in`, when
                // it can be read as it is.
                Op::IterNext { dst, iter, .. } | Op::IterNextOrUndefined { dst, iter } => {
                    let Some(Value::Object(id)) = stack.get(slot(iter)) else {
                        break;
                    };
                    let id = *id;
                    let Kind::Iterator(state) = &heap.get(id).kind else {
                        break;
                    };
                    let next = match state {
                        IterState::Array { target, index } => {
                            let Kind::Array(items) = &heap.get(*target).kind else {
                                break;
                            };
                            match items.get(*index) {
                                Some(Value::Hole) => break,
                                next => next.cloned(),
                            }
                        }
                        IterState::Keys {
                            keys,
                            target: Some(target),
                        } => match keys.items.get(keys.index) {
                            Some(key) if heap.get(*target).props.contains_key(key) => {
                                Some(Value::String(JsStr::clone(key)))
                            }
                            Some(_) => break,
                            None => None,
                        },
                        _ => break,
                    };
                    match &mut heap.get_mut(id).kind {
                        Kind::Iterator(IterState::Array { index, .. }) => *index += 1,
                        Kind::Iterator(IterState::Keys { keys, .. }) => keys.index += 1,
                        _ => {}
                    }
                    let value = match (next, *op) {
                        (Some(value), _) => value,
                        (None, Op::IterNext { done: end, .. }) => {
                            pc = end as usize;
                            done += 1;
                            continue;
                        }
                        (None, _) => Value::Undefined,
                    };
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // Declaration of names out of a plain array.
                Op::Unpack {
                    first,
                    src,
                    count,
                    target: general,
                } => {
                    let Some(source) = stack.get(slot(src)) else {
                        break;
                    };
                    let items = match source {
                        Value::Object(id) => match &heap.get(*id).kind {
                            Kind::Array(items)
                                if !items.iter().take(slot(count)).any(|v| *v == Value::Hole)
                                    && crate::object::array_iteration_intact(
                                        heap,
                                        originals,
                                        array_proto,
                                        iterator_proto,
                                        iterator,
                                        *id,
                                    ) =>
                            {
                                Some(items)
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    let Some(items) = items else {
                        pc = general as usize;
                        done += 1;
                        continue;
                    };
                    let first = slot(first);
                    let Some(targets) = stack.get_mut(first..first + slot(count)) else {
                        break;
                    };
                    for (i, target) in targets.iter_mut().enumerate() {
                        put(target, items.get(i).cloned().unwrap_or(Value::Undefined));
                    }
                    pc += 1;
                }
                Op::JumpIfNotUndefined { src, target } => {
                    let Some(value) = stack.get(slot(src)) else {
                        break;
                    };
                    pc = if *value == Value::Undefined {
                        pc + 1
                    } else {
                        target as usize
                    };
                }
                // Only the iterators of the scripts are told of the end.
                Op::IterClose { iter, .. } => {
                    let Some(Value::Object(id)) = stack.get(slot(iter)) else {
                        break;
                    };
                    if !matches!(
                        &heap.get(*id).kind,
                        Kind::Iterator(IterState::Array { .. } | IterState::Keys { .. })
                    ) {
                        break;
                    }
                    pc += 1;
                }
                Op::LoadCallee { dst } => {
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, Value::Object(closure));
                    pc += 1;
                }
                Op::Nop => pc += 1,
                Op::LoadThis { dst } if frame.this != Value::Hole => {
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, frame.this.clone());
                    pc += 1;
                }
                Op::Unary {
                    op: UnaryKind::Not,
                    dst,
                    src,
                } => {
                    let Some(value) = stack.get(slot(src)) else {
                        break;
                    };
                    let value = Value::Bool(!heap.truthy(value));
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::Unary {
                    op: UnaryKind::Typeof,
                    dst,
                    src,
                } => {
                    let Some(value) = stack.get(slot(src)) else {
                        break;
                    };
                    let value = crate::ops::type_name(heap, value);
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, value);
                    pc += 1;
                }
                // The garbage collector only runs in the general loop: a
                // script that does nothing but create objects goes back to
                // it when its turn comes.
                Op::NewObject { .. } | Op::NewArray { .. } if heap.should_collect() => break,
                Op::NewObject { dst } | Op::NewArray { dst } => {
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    let object = if matches!(*op, Op::NewArray { .. }) {
                        Object::new(Some(array_proto), Kind::Array(Vec::new()))
                    } else {
                        Object::new(Some(object_proto), Kind::Ordinary)
                    };
                    put(target, Value::Object(heap.alloc(object)));
                    pc += 1;
                }
                Op::InitProp { obj, name, src } => {
                    let (Some(Value::Object(id)), Some(value), Some(Value::String(name))) = (
                        stack.get(slot(obj)),
                        stack.get(slot(src)),
                        constants.get(name as usize),
                    ) else {
                        break;
                    };
                    heap.get_mut(*id)
                        .props
                        .insert(JsStr::clone(name), Property::data(value.settled()));
                    pc += 1;
                }
                Op::ArrayPush { array, src } => {
                    let (Some(Value::Object(id)), Some(value)) =
                        (stack.get(slot(array)), stack.get(slot(src)))
                    else {
                        break;
                    };
                    let Kind::Array(items) = &mut heap.get_mut(*id).kind else {
                        break;
                    };
                    items.push(value.settled());
                    pc += 1;
                }
                Op::PushHandler { target, reg } => {
                    frame.handlers.push((target, reg));
                    pc += 1;
                }
                Op::PopHandler => {
                    frame.handlers.pop();
                    pc += 1;
                }
                Op::LoadUndefined { dst } | Op::LoadNull { dst } | Op::LoadHole { dst } => {
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    let value = match *op {
                        Op::LoadNull { .. } => Value::Null,
                        Op::LoadHole { .. } => Value::Hole,
                        _ => Value::Undefined,
                    };
                    put(target, value);
                    pc += 1;
                }
                Op::LoadBool { dst, value } => {
                    let Some(target) = stack.get_mut(slot(dst)) else {
                        break;
                    };
                    put(target, Value::Bool(value));
                    pc += 1;
                }
                Op::Jump { target } => pc = target as usize,
                Op::JumpIfFalse { src, target } => {
                    let Some(value) = stack.get(slot(src)) else {
                        break;
                    };
                    pc = if heap.truthy(value) {
                        pc + 1
                    } else {
                        target as usize
                    };
                }
                Op::JumpIfTrue { src, target } => {
                    let Some(value) = stack.get(slot(src)) else {
                        break;
                    };
                    pc = if heap.truthy(value) {
                        target as usize
                    } else {
                        pc + 1
                    };
                }
                _ => break,
            }
            done += 1;
        }
        frame.pc = pc;
        if let Some(budget) = &mut self.budget {
            *budget = budget.saturating_sub(done);
        }
    }

    /// Journal des scripts longs, écrit sur la sortie d'erreur quand la
    /// variable d'environnement `RUTILIUM_JOURNAL` est définie : toutes les deux
    /// secondes d'exécution, les fonctions en cours et l'instruction courante.
    /// C'est ce qui dit, devant une page qui ne rend pas la main, quel code
    /// tourne.
    fn watch_long_script(&mut self) {
        /// Nombre d'instructions entre deux lectures de l'horloge.
        const EVERY: u32 = 2048;
        /// Intervalle entre deux lignes du journal.
        const PERIOD: std::time::Duration = std::time::Duration::from_secs(2);
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        self.watch_count = self.watch_count.wrapping_add(1);
        if !self.watch_count.is_multiple_of(EVERY)
            || !*ENABLED.get_or_init(|| std::env::var_os("RUTILIUM_JOURNAL").is_some())
        {
            return;
        }
        let now = std::time::Instant::now();
        let last = *self.watch_last.get_or_insert(now);
        if now.duration_since(last) < PERIOD {
            return;
        }
        self.watch_last = Some(now);
        let functions: Vec<String> = self
            .frames
            .iter()
            .rev()
            .take(6)
            .map(|frame| {
                let name = if frame.proto.name.is_empty() {
                    "(anonyme)"
                } else {
                    &*frame.proto.name
                };
                name.to_owned()
            })
            .collect();
        let op = self
            .frames
            .last()
            .and_then(|frame| frame.proto.code.get(frame.pc).copied());
        eprintln!(
            "[journal] script en cours : {} ; instruction {op:?} ; {} objets",
            functions.join(" < "),
            self.heap.live_objects()
        );
    }

    /// Retient les fonctions en cours au moment où `thrown` est levée. Une
    /// exception qui remonte à travers plusieurs appels natifs n'est notée
    /// qu'à sa naissance.
    fn note_throw_site(&mut self, thrown: &Value) {
        /// Nombre d'exceptions retenues, et de fonctions par exception.
        const KEPT: usize = 8;
        if self.throw_sites.iter().any(|(value, _)| value == thrown) {
            return;
        }
        let site: Vec<Arc<FunctionProto>> = self
            .frames
            .iter()
            .rev()
            .take(KEPT)
            .map(|frame| Arc::clone(&frame.proto))
            .collect();
        if site.is_empty() {
            return;
        }
        if self.throw_sites.len() >= KEPT {
            self.throw_sites.pop_front();
        }
        self.throw_sites.push_back((thrown.clone(), site));
    }

    /// Où l'exception `thrown` est née : les fonctions alors en cours, de la
    /// plus profonde à la plus extérieure, avec la ligne et la colonne où
    /// chacune est définie dans son script. `None` si ce n'est pas connu.
    ///
    /// LIMITE : la position est celle du début de la fonction, pas celle de
    /// l'instruction fautive (le code compilé ne garde pas les positions).
    #[must_use]
    pub fn throw_site(&self, thrown: &Value) -> Option<String> {
        let (_, site) = self
            .throw_sites
            .iter()
            .rev()
            .find(|(value, _)| value == thrown)?;
        let described: Vec<String> = site
            .iter()
            .map(|proto| {
                let name = if proto.name.is_empty() {
                    "(anonyme)"
                } else {
                    &*proto.name
                };
                let position = proto.source.as_ref().map(|span| {
                    let (line, column) = span.text.position(span.start);
                    format!(" [{line}:{column}]")
                });
                format!("{name}{}", position.unwrap_or_default())
            })
            .collect();
        Some(described.join(" < "))
    }

    /// Exécute jusqu'à ce que la pile de cadres redescende à `depth`.
    fn run(&mut self, depth: usize) -> JsResult {
        loop {
            match self.step(depth) {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => {}
                Err(thrown) => {
                    self.note_throw_site(&thrown);
                    // Déroule la pile jusqu'à un gestionnaire, sans dépasser `depth`.
                    let mut handled = false;
                    while self.frames.len() > depth {
                        let handler = if self.interrupted {
                            None
                        } else {
                            self.frames.last_mut().and_then(|f| f.handlers.pop())
                        };
                        if let Some((target, reg)) = handler {
                            if let Some(frame) = self.frames.last_mut() {
                                frame.pc = target as usize;
                            }
                            self.set_reg(reg, thrown.clone());
                            handled = true;
                            break;
                        }
                        self.pop_frame();
                    }
                    if !handled {
                        return Err(thrown);
                    }
                }
            }
        }
    }

    /// Exécute une instruction. `Ok(Some(v))` : le cadre d'entrée a rendu `v`.
    #[expect(
        clippy::too_many_lines,
        reason = "aiguillage central de l'interpréteur"
    )]
    fn step(&mut self, depth: usize) -> JsResult<Option<Value>> {
        // Les instructions s'enchaînent ici sans revenir à l'appelant :
        // seuls un retour, une suspension ou une erreur quittent la boucle.
        loop {
            if self.pending_throw.is_some()
                && let Some(thrown) = self.pending_throw.take()
            {
                return Err(thrown);
            }
            self.run_simple_ops();
            self.watch_long_script();
            if self.heap.should_collect() {
                let whole = self.native_depth == self.rooted_depth;
                // What was just made first, unless most of it is kept: it may
                // be enough.
                if self.heap.should_collect_young()
                    && !(whole && self.heap.keeps_most() && self.heap.should_collect_all())
                {
                    self.collect(true);
                }
                if whole && self.heap.should_collect_all() {
                    self.collect(false);
                }
            }
            self.tick(1)?;
            let Some(frame) = self.frames.last_mut() else {
                return Ok(Some(Value::Undefined));
            };
            let Some(op) = frame.proto.code.get(frame.pc).copied() else {
                // Fin de code sans `Return` : ne se produit pas avec le compilateur.
                return self.do_return(Value::Undefined, depth);
            };
            frame.pc += 1;
            match op {
                Op::Nop => {}
                Op::CompileAgain => self.compile_again()?,
                Op::PrivateSymbol { dst, name } => {
                    let name = self.name(name);
                    let id = self.next_symbol;
                    self.next_symbol = self.next_symbol.saturating_add(1);
                    self.set_reg(dst, Value::Symbol(Symbol::new_private(id, name)));
                }
                Op::AsyncIterStart { dst, src } => {
                    let iterator = self.async_iterator_for(&self.reg(src))?;
                    self.set_reg(dst, iterator);
                }
                Op::Yield { dst, src } | Op::Await { dst, src } => {
                    let value = self.reg(src);
                    let Some(coroutine) = self.frames.last().and_then(|f| f.generator) else {
                        return Err(self.error(
                            "SyntaxError",
                            "'yield' or 'await' outside a generator or an async function",
                        ));
                    };
                    // Le cadre quitte la pile ; il y reviendra à la reprise.
                    let Some(frame) = self.frames.pop() else {
                        return Ok(None);
                    };
                    self.switch_realm(frame.prev_realm);
                    let base = frame.base;
                    let upvalues: Vec<(usize, UpId)> = self
                        .open_upvalues
                        .iter()
                        .filter(|(index, _)| *index >= base)
                        .map(|(index, id)| (*index - base, *id))
                        .collect();
                    self.close_upvalues(base);
                    let registers = self.stack.split_off(base);
                    let saved = SavedFrame {
                        closure: frame.closure,
                        scope: frame.scope,
                        proto: frame.proto,
                        pc: frame.pc,
                        this: frame.this,
                        new_target: frame.new_target,
                        args: frame.args,
                        handlers: frame.handlers,
                        registers,
                        upvalues,
                        resume_reg: dst,
                        awaiting: matches!(op, Op::Await { .. }),
                    };
                    self.set_coroutine_state(coroutine, CoState::Suspended(Box::new(saved)));
                    return Ok(Some(value));
                }
                Op::LoadConst { dst, index } => {
                    let value = self.constant(index);
                    self.set_reg(dst, value);
                }
                Op::LoadUndefined { dst } => self.set_reg(dst, Value::Undefined),
                Op::LoadNull { dst } => self.set_reg(dst, Value::Null),
                Op::LoadBool { dst, value } => self.set_reg(dst, Value::Bool(value)),
                Op::LoadHole { dst } => self.set_reg(dst, Value::Hole),
                Op::Move { dst, src } => {
                    let value = self.raw_reg(src);
                    self.set_reg(dst, value);
                }
                Op::LoadThis { dst } => {
                    let this = self
                        .frames
                        .last()
                        .map_or(Value::Undefined, |f| f.this.clone());
                    if this == Value::Hole {
                        return Err(self.error(
                            "ReferenceError",
                            "'super()' must be called before using 'this'",
                        ));
                    }
                    self.set_reg(dst, this);
                }
                Op::LoadNewTarget { dst } => {
                    let value = self
                        .frames
                        .last()
                        .map_or(Value::Undefined, |f| f.new_target.clone());
                    self.set_reg(dst, value);
                }
                Op::ImportCall {
                    dst,
                    src,
                    options,
                    source,
                } => {
                    let specifier = self.reg(src).clone();
                    let options = self.reg(options);
                    let scope = self.frames.last().and_then(|f| f.scope);
                    let promise = self.dynamic_import(&specifier, scope, source, &options);
                    self.set_reg(dst, promise);
                }
                Op::LoadCallee { dst } => {
                    let value = self
                        .frames
                        .last()
                        .map_or(Value::Undefined, |f| Value::Object(f.closure));
                    self.set_reg(dst, value);
                }
                Op::GetGlobal { dst, name } => {
                    let (name, scope) = (self.name(name), self.scope());
                    if &*name == "Temporal" {
                        self.touch_deferred(self.global, Some("Temporal"))?;
                    }
                    if let Some(value) = self.global_lexical(scope, &name)? {
                        self.set_reg(dst, value);
                        return Ok(None);
                    }
                    if !self.has_property(scope, &name) {
                        let named = self
                            .host_hooks
                            .and_then(|hooks| (hooks.global)(self, &name));
                        let Some(value) = named else {
                            return Err(
                                self.error("ReferenceError", &format!("{name} is not defined"))
                            );
                        };
                        self.set_reg(dst, value);
                        return Ok(None);
                    }
                    let value = self.get(&Value::Object(scope), &name)?;
                    if value == Value::Hole {
                        return Err(self.dead_zone(&name));
                    }
                    self.set_reg(dst, value);
                }
                Op::SetGlobal { name, src } => {
                    let (name, value) = (self.name(name), self.reg(src));
                    let scope = self.scope();
                    if self.global_lexical(scope, &name)?.is_some() {
                        let lexicals = self.global_lexicals;
                        match self.heap.get_mut(lexicals).props.get_mut(&name) {
                            Some(binding) if binding.writable => binding.slot = Slot::Data(value),
                            _ => {
                                return Err(
                                    self.type_error(&format!("assignment to constant {name}"))
                                );
                            }
                        }
                        return Ok(None);
                    }
                    // Dans un module, affecter une variable globale existante ne
                    // doit pas créer une liaison locale qui la masquerait.
                    let target = if scope != self.global
                        && !self.has_own(scope, &name)
                        && self.has_property(self.global, &name)
                    {
                        self.global
                    } else {
                        scope
                    };
                    let uninitialized = matches!(
                        self.heap.get(target).props.get(&name).map(|p| &p.slot),
                        Some(Slot::Data(Value::Hole))
                    );
                    if uninitialized {
                        return Err(self.dead_zone(&name));
                    }
                    if self.strict() {
                        // Affecter une variable non déclarée est une erreur.
                        if !self.has_property(target, &name) {
                            return Err(
                                self.error("ReferenceError", &format!("{name} is not defined"))
                            );
                        }
                        if !self.put(&Value::Object(target), &name, value)? {
                            return Err(self.rejected_write(&name));
                        }
                    } else {
                        self.set(&Value::Object(target), &name, value)?;
                    }
                }
                Op::CheckGlobalDecl { name, lexical } => {
                    let name = self.name(name);
                    let lexicals = self.heap.get(self.global_lexicals);
                    let collides = if lexical {
                        lexicals.props.contains_key(&name)
                            || self.global_vars.contains(&name)
                            || self
                                .heap
                                .get(self.global)
                                .props
                                .get(&name)
                                .is_some_and(|p| !p.configurable)
                    } else {
                        lexicals.props.contains_key(&name)
                    };
                    if collides {
                        return Err(
                            self.error("SyntaxError", &format!("'{name}' is already declared"))
                        );
                    }
                }
                Op::DeclareLexical { name } => {
                    let name = self.name(name);
                    let lexicals = self.global_lexicals;
                    self.heap
                        .get_mut(lexicals)
                        .props
                        .insert(name, Property::data(Value::Hole));
                }
                Op::InitLexical {
                    name,
                    src,
                    constant,
                } => {
                    let (name, value) = (self.name(name), self.reg(src));
                    // Dans un module, les liaisons vivent dans sa portée.
                    let scope = self.scope();
                    let lexicals = if scope == self.global {
                        self.global_lexicals
                    } else {
                        scope
                    };
                    self.heap.get_mut(lexicals).props.insert(
                        name,
                        Property {
                            slot: Slot::Data(value),
                            writable: !constant,
                            enumerable: true,
                            configurable: false,
                        },
                    );
                }
                Op::InitGlobal {
                    name,
                    src,
                    declared,
                } => {
                    let (name, value) = (self.name(name), self.reg(src));
                    let scope = self.scope();
                    if declared && scope == self.global {
                        self.global_vars.insert(JsStr::clone(&name));
                    }
                    if value == Value::Hole {
                        // Déclaration `var` : ne remplace pas une variable existante.
                        if !self.heap.get(scope).props.contains_key(&name) {
                            if !self.heap.get(scope).extensible {
                                return Err(self.type_error(&format!(
                                    "cannot declare '{name}': the global object is not extensible"
                                )));
                            }
                            // Une variable de script ne se supprime pas ; celle
                            // que crée un `eval`, si.
                            self.heap.get_mut(scope).props.insert(
                                name,
                                Property {
                                    configurable: !declared,
                                    ..Property::data(Value::Undefined)
                                },
                            );
                        }
                    } else {
                        self.heap
                            .get_mut(scope)
                            .props
                            .insert(name, Property::data(value));
                    }
                }
                Op::TypeofGlobal { dst, name } => {
                    let (name, scope) = (self.name(name), self.scope());
                    if &*name == "Temporal" {
                        self.touch_deferred(self.global, Some("Temporal"))?;
                    }
                    let value = if let Some(value) = self.global_lexical(scope, &name)? {
                        value
                    } else if self.has_property(scope, &name) {
                        self.get(&Value::Object(scope), &name)?
                    } else {
                        // Accès nommé aux éléments de la page.
                        self.host_hooks
                            .and_then(|hooks| (hooks.global)(self, &name))
                            .unwrap_or(Value::Undefined)
                    };
                    if value == Value::Hole {
                        return Err(self.dead_zone(&name));
                    }
                    let type_name = self.type_of(&value);
                    self.set_reg(dst, Value::string(type_name));
                }
                Op::GetUpvalue { dst, index } => {
                    let value = self.get_upvalue(index);
                    self.set_reg(dst, value);
                }
                Op::SetUpvalue { index, src } => {
                    let value = self.raw_reg(src);
                    self.set_upvalue(index, value);
                }
                Op::CloseUpvalues { from } => {
                    let from = self.base() + usize::from(from);
                    self.close_upvalues(from);
                }
                Op::DelegateStart { base, src } => {
                    let source = self.reg(src);
                    let key = crate::value::PropertyKey::Symbol(self.well_known.iterator.clone());
                    let method = self.get_key(&source, &key)?;
                    if !crate::builtins::is_callable(self, &method) {
                        let shown = self.display(&source);
                        return Err(self.type_error(&format!("{shown} is not iterable")));
                    }
                    let iterator = self.call(&method, &source, &[])?;
                    if iterator.as_object().is_none() {
                        return Err(
                            self.type_error("Symbol.iterator must return an iterator object")
                        );
                    }
                    let next = self.get(&iterator, "next")?;
                    self.set_reg(base, iterator);
                    self.set_reg(base + 1, next);
                }
                Op::DelegateStartAsync { base, src } => {
                    let iterator = self.async_iterator_for(&self.reg(src))?;
                    let next = self.get(&iterator, "next")?;
                    self.set_reg(base, iterator);
                    self.set_reg(base + 1, next);
                }
                Op::DelegateStep { base } => {
                    let (iterator, next) = (self.reg(base), self.reg(base + 1));
                    let (received, mode) = (self.reg(base + 2), self.reg(base + 3));
                    let (result, absent) = self.delegate_call(&iterator, &next, received, &mode)?;
                    let (value, done, returning) = if absent {
                        (result, true, true)
                    } else {
                        self.delegate_finish(&result, &mode)?
                    };
                    self.set_reg(base + 4, value);
                    self.set_reg(base + 5, Value::Bool(done));
                    self.set_reg(base + 6, Value::Bool(returning));
                }
                Op::DelegateCall { base } => {
                    let (iterator, next) = (self.reg(base), self.reg(base + 1));
                    let (received, mode) = (self.reg(base + 2), self.reg(base + 3));
                    let (result, absent) = self.delegate_call(&iterator, &next, received, &mode)?;
                    self.set_reg(base + 4, result);
                    self.set_reg(base + 5, Value::Bool(absent));
                    self.set_reg(base + 6, Value::Bool(absent));
                }
                Op::DelegateFinish { base } => {
                    let (result, mode) = (self.reg(base + 4), self.reg(base + 3));
                    let (value, done, returning) = self.delegate_finish(&result, &mode)?;
                    self.set_reg(base + 4, value);
                    self.set_reg(base + 5, Value::Bool(done));
                    self.set_reg(base + 6, Value::Bool(returning));
                }
                Op::InitGlobalFunction {
                    name,
                    src,
                    declared,
                } => {
                    let (name, value) = (self.name(name), self.reg(src));
                    let scope = self.scope();
                    if declared && scope == self.global {
                        self.global_vars.insert(JsStr::clone(&name));
                    }
                    // `CreateGlobalFunctionBinding` : une propriété non
                    // configurable garde ses attributs, seule sa valeur change.
                    let object = self.heap.get_mut(scope);
                    match object.props.get_mut(&name) {
                        Some(existing) if !existing.configurable => {
                            existing.slot = Slot::Data(value);
                        }
                        _ => {
                            object.props.insert(
                                name,
                                Property {
                                    configurable: !declared,
                                    ..Property::data(value)
                                },
                            );
                        }
                    }
                }
                Op::DefineVar { obj, name } => {
                    let name = self.name(name);
                    if let Some(id) = self.reg(obj).as_object() {
                        let props = &mut self.heap.get_mut(id).props;
                        if !props.contains_key(&name) {
                            props.insert(name, Property::data(Value::Undefined));
                        }
                    }
                }
                Op::CheckGlobalFunction { name } => {
                    let name = self.name(name);
                    let scope = self.scope();
                    let object = self.heap.get(scope);
                    let allowed = match object.props.get(&name) {
                        None => object.extensible,
                        Some(existing) if existing.configurable => true,
                        Some(existing) => {
                            matches!(existing.slot, Slot::Data(_))
                                && existing.writable
                                && existing.enumerable
                        }
                    };
                    if !allowed {
                        return Err(self
                            .type_error(&format!("cannot declare the global function '{name}'")));
                    }
                }
                Op::TemplateObject { dst, index } => {
                    let object = self.template_object(index)?;
                    self.set_reg(dst, object);
                }
                Op::RequireObject { src } => {
                    if self.reg(src).as_object().is_none() {
                        return Err(self.type_error("the result of 'return' must be an object"));
                    }
                }
                Op::ToObject { dst, src } => {
                    let object = self.to_object(&self.reg(src))?;
                    self.set_reg(dst, object);
                }
                Op::WithHas { dst, obj, name } => {
                    let (object, name) = (self.reg(obj), self.name(name));
                    let mut found = false;
                    if let Some(id) = object.as_object() {
                        let key = crate::value::PropertyKey::String(JsStr::clone(&name));
                        found = self.has_property_op(id, &key)?;
                        if found {
                            let unscopables = crate::value::PropertyKey::Symbol(
                                self.well_known.unscopables.clone(),
                            );
                            let blocked = self.get_key(&object, &unscopables)?;
                            if blocked.as_object().is_some() {
                                found = !self.get(&blocked, &name)?.truthy();
                            }
                        }
                    }
                    self.set_reg(dst, Value::Bool(found));
                }
                Op::CheckInit { src, name } => {
                    if self.reg(src) == Value::Hole {
                        let name = self.name(name);
                        return Err(self.error(
                            "ReferenceError",
                            &format!("{name} is used before its initialization"),
                        ));
                    }
                }
                Op::ThrowConstAssign { name } => {
                    let name = self.name(name);
                    return Err(self.type_error(&format!("assignment to constant {name}")));
                }
                Op::GetProp { dst, obj, name } => {
                    let (target, name) = (self.reg(obj), self.name(name));
                    // Lecture sur `null` ou `undefined` : le message dit d'où
                    // vient cette valeur (« … de undefined, valeur de .x »).
                    if target.is_nullish()
                        && let Some(origin) = self.origin_of(obj)
                    {
                        let shown = self.display(&target);
                        return Err(self.type_error(&format!(
                            "cannot read property '{name}' of {shown} (value of {origin})"
                        )));
                    }
                    // The getter of an object runs in this loop, like any
                    // function that a script calls.
                    let value = match &target {
                        Value::Object(id) => match self.find(*id, &name, &target)? {
                            Found::Value(value) => value,
                            Found::Getter(getter) => {
                                let getter = Value::Object(getter);
                                self.call_from_loop(dst, &getter, target, Vec::new())?;
                                return Ok(None);
                            }
                        },
                        _ => self.get(&target, &name)?,
                    };
                    self.set_reg(dst, value);
                }
                Op::SetProp { obj, name, src } => {
                    let (target, name, value) = (self.reg(obj), self.name(name), self.reg(src));
                    if !self.put_named(&target, &name, value)? && self.strict() {
                        return Err(self.rejected_write(&name));
                    }
                }
                Op::GetElem { dst, obj, key } => {
                    let (target, key) = (self.reg(obj), self.reg(key));
                    let value = self.get_element(&target, &key)?;
                    self.set_reg(dst, value);
                }
                Op::SetElem { obj, key, src } => {
                    let (target, key, value) = (self.reg(obj), self.reg(key), self.reg(src));
                    if !self.put_element(&target, &key, value)? && self.strict() {
                        let shown = self.display(&key);
                        return Err(self.rejected_write(&shown));
                    }
                }
                Op::DeleteProp { dst, obj, name } => {
                    let (target, name) = (self.reg(obj), self.name(name));
                    let deleted = self.delete(&target, &name)?;
                    if !deleted && self.strict() {
                        return Err(self.type_error(&format!(
                            "cannot delete property '{name}' (strict mode)"
                        )));
                    }
                    self.set_reg(dst, Value::Bool(deleted));
                }
                Op::DeleteGlobal { dst, name } => {
                    let name = self.name(name);
                    let scope = self.scope();
                    let lexical = self
                        .heap
                        .get(self.global_lexicals)
                        .props
                        .contains_key(&name);
                    let deleted = !lexical && self.delete(&Value::Object(scope), &name)?;
                    self.set_reg(dst, Value::Bool(deleted));
                }
                Op::ThrowReference { message } => {
                    let message = self.name(message);
                    return Err(self.error("ReferenceError", &message));
                }
                Op::DeleteElem { dst, obj, key } => {
                    let target = self.reg(obj);
                    let key = self.to_key(&self.reg(key))?;
                    let deleted = self.delete_key(&target, &key)?;
                    if !deleted && self.strict() {
                        return Err(self.type_error(&format!(
                            "cannot delete property '{}' (strict mode)",
                            key.describe()
                        )));
                    }
                    self.set_reg(dst, Value::Bool(deleted));
                }
                Op::SuperBase { dst } => {
                    let home =
                        self.frames
                            .last()
                            .and_then(|f| match &self.heap.get(f.closure).kind {
                                Kind::Closure(c) => c.links().home,
                                _ => None,
                            });
                    let base = home
                        .and_then(|h| self.heap.get(h).proto)
                        .map_or(Value::Null, Value::Object);
                    self.set_reg(dst, base);
                }
                Op::GetSuper { dst, base, key } => {
                    let key = self.to_key(&self.reg(key))?;
                    let this = self
                        .frames
                        .last()
                        .map_or(Value::Undefined, |f| f.this.clone());
                    let Some(parent) = self.reg(base).as_object() else {
                        return Err(self.type_error(&format!(
                            "'super' has no prototype to read '{}' from",
                            key.describe()
                        )));
                    };
                    let value = self.get_key_with_receiver(parent, &key, &this)?;
                    self.set_reg(dst, value);
                }
                Op::SetSuper { base, key, src } => {
                    let key = self.to_key(&self.reg(key))?;
                    let value = self.reg(src);
                    let (this, strict) = match self.frames.last() {
                        Some(f) => match &self.heap.get(f.closure).kind {
                            Kind::Closure(c) => (f.this.clone(), c.proto.strict),
                            _ => (Value::Undefined, true),
                        },
                        None => (Value::Undefined, true),
                    };
                    let Some(parent) = self.reg(base).as_object() else {
                        return Err(self.type_error("'super' has no prototype to write to"));
                    };
                    if !self.set_with_receiver(parent, &key, value, &this)? && strict {
                        return Err(self.type_error(&format!(
                            "property '{}' cannot be written",
                            key.describe()
                        )));
                    }
                }
                Op::KeyOnce { obj, key } => {
                    let base = self.reg(obj);
                    if base.is_nullish() {
                        let shown = self.display(&base);
                        return Err(self.type_error(&format!("cannot read a property of {shown}")));
                    }
                    let current = self.reg(key);
                    if current.as_object().is_some() {
                        let converted = self.to_key(&current)?;
                        self.set_reg(key, converted.to_value());
                    }
                }
                Op::NewObject { dst } => {
                    let id = self.new_object();
                    self.set_reg(dst, Value::Object(id));
                }
                Op::NewArray { dst } => {
                    let array = self.new_array(Vec::new());
                    self.set_reg(dst, array);
                }
                Op::ArrayPush { array, src } => {
                    let value = self.reg(src);
                    if let Some(Kind::Array(items)) = self
                        .reg(array)
                        .as_object()
                        .map(|id| &mut self.heap.get_mut(id).kind)
                    {
                        items.push(value);
                    }
                }
                Op::ArrayHole { array } => {
                    if let Some(Kind::Array(items)) = self
                        .reg(array)
                        .as_object()
                        .map(|id| &mut self.heap.get_mut(id).kind)
                    {
                        items.push(Value::Hole);
                    }
                }
                Op::ArraySpread { array, src } => {
                    let values = self.iterate_to_vec(&self.reg(src))?;
                    if let Some(Kind::Array(items)) = self
                        .reg(array)
                        .as_object()
                        .map(|id| &mut self.heap.get_mut(id).kind)
                    {
                        items.extend(values);
                    }
                }
                Op::SetProto { obj, src } => {
                    let proto = match self.reg(src) {
                        Value::Object(proto) => Some(Some(proto)),
                        Value::Null => Some(None),
                        _ => None,
                    };
                    if let (Some(id), Some(proto)) = (self.reg(obj).as_object(), proto) {
                        self.heap.get_mut(id).proto = proto;
                    }
                }
                Op::ObjectSpread { obj, src } => {
                    let (target, source) = (self.reg(obj), self.reg(src));
                    self.copy_properties(&target, &source)?;
                }
                Op::InitProp { obj, name, src } => {
                    let (name, value) = (self.name(name), self.reg(src));
                    if let Some(id) = self.reg(obj).as_object() {
                        self.heap
                            .get_mut(id)
                            .props
                            .insert(name, Property::data(value));
                    }
                }
                Op::InitElem { obj, key, src } => {
                    let key = self.to_key(&self.reg(key))?;
                    let value = self.reg(src);
                    if let Some(id) = self.reg(obj).as_object() {
                        self.heap
                            .get_mut(id)
                            .insert_prop(key, Property::data(value));
                    }
                }
                Op::UsingStack { dst } => {
                    let create = self.using_operation("newStack")?;
                    let stack = self.call(&create, &Value::Undefined, &[])?;
                    self.set_reg(dst, stack);
                }
                Op::UsingAdd {
                    stack,
                    src,
                    is_async,
                } => {
                    let add = self.using_operation("addResource")?;
                    let args = [self.reg(stack), self.reg(src), Value::Bool(is_async)];
                    self.call(&add, &Value::Undefined, &args)?;
                }
                Op::UsingDispose {
                    dst,
                    stack,
                    error,
                    has_error,
                    is_async,
                } => {
                    let name = if is_async {
                        "disposeAsync"
                    } else {
                        "disposeSync"
                    };
                    let dispose = self.using_operation(name)?;
                    let pending = if has_error {
                        self.reg(error)
                    } else {
                        Value::Undefined
                    };
                    let stack_value = self.reg(stack);
                    let empty = is_async && self.get(&stack_value, "top")? == Value::Null;
                    if empty && has_error {
                        // Aucune ressource : l'exception en cours repart telle quelle.
                        return Err(pending);
                    }
                    let result = if empty {
                        // Rien à libérer, donc rien à attendre.
                        Value::Bool(false)
                    } else {
                        let args = [stack_value, Value::Bool(has_error), pending];
                        self.call(&dispose, &Value::Undefined, &args)?
                    };
                    self.set_reg(dst, result);
                }
                Op::NameMember { func, key } => {
                    let key = self.to_key(&self.reg(key))?;
                    let value = self.reg(func);
                    self.name_member(&value, &key, "");
                }
                Op::InitMethod { obj, key, func } => {
                    let key = self.to_key(&self.reg(key))?;
                    let value = self.reg(func);
                    self.name_member(&value, &key, "");
                    if let Some(id) = self.reg(obj).as_object() {
                        self.check_redefinable(id, &key)?;
                        // Une méthode privée ne se remplace pas.
                        let private =
                            matches!(&key, crate::value::PropertyKey::Symbol(s) if s.is_private());
                        self.heap.get_mut(id).insert_prop(
                            key,
                            Property {
                                writable: !private,
                                ..Property::hidden(value)
                            },
                        );
                    }
                }
                Op::DefineField { obj, key, src } => {
                    let key = self.to_key(&self.reg(key))?;
                    let value = self.reg(src);
                    if let Some(id) = self.reg(obj).as_object() {
                        if let crate::value::PropertyKey::Symbol(symbol) = &key
                            && symbol.is_private()
                        {
                            self.check_private_add(id, symbol, false)?;
                            self.heap
                                .get_mut(id)
                                .symbols
                                .insert(symbol.clone(), Property::data(value));
                        } else if !self.create_data_property(id, &key, value)? {
                            return Err(self.type_error(&format!(
                                "field '{}' cannot be defined",
                                key.describe()
                            )));
                        }
                    }
                }
                Op::InitPrivate {
                    obj,
                    key,
                    func,
                    kind,
                } => {
                    let key = self.to_key(&self.reg(key))?;
                    let function = self.reg(func);
                    if let (Some(id), crate::value::PropertyKey::Symbol(symbol)) =
                        (self.reg(obj).as_object(), key)
                    {
                        let accessor = function.as_object();
                        let existing = self
                            .heap
                            .get(id)
                            .symbols
                            .get(&symbol)
                            .map(|p| p.slot.clone());
                        let slot = match (kind, existing) {
                            (0, None) => Slot::Data(function),
                            (1, None) => Slot::Accessor {
                                get: accessor,
                                set: None,
                            },
                            (2, None) => Slot::Accessor {
                                get: None,
                                set: accessor,
                            },
                            (1, Some(Slot::Accessor { get: None, set })) => {
                                Slot::Accessor { get: accessor, set }
                            }
                            (2, Some(Slot::Accessor { get, set: None })) => {
                                Slot::Accessor { get, set: accessor }
                            }
                            _ => {
                                self.check_private_add(id, &symbol, false)?;
                                return Ok(None);
                            }
                        };
                        self.check_private_add(id, &symbol, true)?;
                        self.heap.get_mut(id).symbols.insert(
                            symbol,
                            Property {
                                slot,
                                writable: false,
                                enumerable: false,
                                configurable: false,
                            },
                        );
                    }
                }
                Op::InitGetter {
                    obj,
                    key,
                    func,
                    enumerable,
                }
                | Op::InitSetter {
                    obj,
                    key,
                    func,
                    enumerable,
                } => {
                    let key = self.to_key(&self.reg(key))?;
                    let accessor = self.reg(func).as_object();
                    let is_getter = matches!(op, Op::InitGetter { .. });
                    let function = self.reg(func);
                    self.name_member(&function, &key, if is_getter { "get" } else { "set" });
                    if let Some(id) = self.reg(obj).as_object() {
                        self.check_redefinable(id, &key)?;
                        let props = self.heap.get_mut(id);
                        let (mut get, mut set) = match props.prop(&key).map(|p| &p.slot) {
                            Some(Slot::Accessor { get, set }) => (*get, *set),
                            _ => (None, None),
                        };
                        if is_getter {
                            get = accessor;
                        } else {
                            set = accessor;
                        }
                        props.insert_prop(
                            key,
                            Property {
                                slot: Slot::Accessor { get, set },
                                writable: true,
                                enumerable,
                                configurable: true,
                            },
                        );
                    }
                }
                Op::Binary {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    if op == BinaryOp::Add
                        && let Some(value) = self.concat(left, right)
                    {
                        self.set_reg(dst, value);
                    } else {
                        let (l, r) = (self.reg(left), self.reg(right));
                        let value = self.binary(op, &l, &r)?;
                        self.set_reg(dst, value);
                    }
                }
                Op::Unary { op, dst, src } => {
                    let value = self.reg(src);
                    let result = self.unary(op, &value)?;
                    self.set_reg(dst, result);
                }
                Op::ToNumber { dst, src } => {
                    // `ToNumeric` : un BigInt reste un BigInt (`x++`).
                    let value = self.to_numeric(&self.reg(src))?;
                    self.set_reg(dst, value);
                }
                Op::Step {
                    dst,
                    src,
                    increment,
                } => {
                    // `ToNumeric` d'abord : un objet peut se convertir en BigInt.
                    let operand = self.reg(src);
                    let value = match self.to_numeric(&operand)? {
                        Value::BigInt(big) => {
                            let one =
                                crate::bigint::BigInt::from_i64(if increment { 1 } else { -1 });
                            match big.add(&one) {
                                Ok(result) => Value::BigInt(Arc::new(result)),
                                Err(_) => return Err(self.error("RangeError", "BigInt too large")),
                            }
                        }
                        other => {
                            let n = self.to_number(&other)?;
                            Value::Number(if increment { n + 1.0 } else { n - 1.0 })
                        }
                    };
                    self.set_reg(dst, value);
                }
                Op::ToString { dst, src } => {
                    let s = self.to_string(&self.reg(src))?;
                    self.set_reg(dst, Value::String(s));
                }
                Op::ToPropertyKey { dst, src } => {
                    let key = self.to_key(&self.reg(src))?;
                    self.set_reg(dst, key.to_value());
                }
                Op::Jump { target } => self.jump(target),
                Op::JumpIfFalse { src, target } => {
                    if !self.heap.truthy(&self.reg(src)) {
                        self.jump(target);
                    }
                }
                Op::JumpIfTrue { src, target } => {
                    if self.heap.truthy(&self.reg(src)) {
                        self.jump(target);
                    }
                }
                Op::JumpIfNullish { src, target } => {
                    if self.reg(src).is_nullish() {
                        self.jump(target);
                    }
                }
                Op::JumpIfNotNullish { src, target } => {
                    if !self.reg(src).is_nullish() {
                        self.jump(target);
                    }
                }
                Op::JumpIfNotUndefined { src, target } => {
                    if !matches!(self.reg(src), Value::Undefined | Value::Hole) {
                        self.jump(target);
                    }
                }
                Op::Closure { dst, index } => {
                    let proto = self
                        .frames
                        .last()
                        .and_then(|frame| frame.proto.functions.get(index as usize).cloned());
                    let Some(id) = proto.and_then(|proto| self.new_closure(proto)) else {
                        return Ok(None);
                    };
                    self.set_reg(dst, Value::Object(id));
                }
                Op::Call {
                    dst,
                    callee,
                    this,
                    first,
                    argc,
                } => {
                    let callee_reg = callee;
                    let (callee, this) = (self.reg(callee), self.reg(this));
                    // `f.call(x, …)` is a call of `f`: the registers that hold
                    // its receiver and its arguments follow one another.
                    let (mut callee, mut this, mut first, mut argc) = (callee, this, first, argc);
                    if argc > 0
                        && callee.as_object().is_some()
                        && callee.as_object() == self.forwarders.map(|(call, _)| call)
                        && crate::builtins::is_callable(self, &this)
                    {
                        callee = std::mem::replace(&mut this, self.reg(first));
                        first += 1;
                        argc -= 1;
                    }
                    // Fonction ordinaire qui ne lit ses arguments que par
                    // ses paramètres : ils passent d'un registre à l'autre,
                    // sans liste intermédiaire.
                    let params = callee
                        .as_object()
                        .and_then(|id| match &self.heap.get(id).kind {
                            Kind::Closure(c) if !c.proto.needs_args && !c.proto.is_coroutine() => {
                                Some((id, c.proto.param_count))
                            }
                            _ => None,
                        });
                    if let Some((id, params)) = params {
                        let caller = self.base();
                        let ret = caller + usize::from(dst);
                        self.push_frame(id, this, Vec::new(), Value::Undefined, Some(ret), false)?;
                        let callee_base = self.base();
                        for i in 0..usize::from(argc.min(params)) {
                            let value = self
                                .stack
                                .get(caller + usize::from(first) + i)
                                .map_or(Value::Undefined, Value::settled);
                            if let Some(slot) = self.stack.get_mut(callee_base + i) {
                                *slot = value;
                            }
                        }
                    } else if argc <= 2
                        && let Value::Object(id) = &callee
                        && matches!(self.heap.get(*id).kind, Kind::Native { .. })
                        && !self
                            .forwarders
                            .is_some_and(|(call, apply)| *id == call || *id == apply)
                    {
                        // Most built-in functions are called with two
                        // arguments or less: no list to allocate for them.
                        let result = match argc {
                            0 => self.call(&callee, &this, &[]),
                            1 => self.call(&callee, &this, &[self.reg(first)]),
                            _ => self.call(&callee, &this, &[self.reg(first), self.reg(first + 1)]),
                        }?;
                        self.set_reg(dst, result);
                    } else {
                        let args: Vec<Value> = (0..argc).map(|i| self.reg(first + i)).collect();
                        self.check_called(callee_reg, &callee)?;
                        self.call_from_loop(dst, &callee, this, args)?;
                    }
                }
                Op::TailCall {
                    dst,
                    callee,
                    this,
                    first,
                    argc,
                } => {
                    let callee_reg = callee;
                    let (callee, this) = (self.reg(callee), self.reg(this));
                    let args: Vec<Value> = (0..argc).map(|i| self.reg(first + i)).collect();
                    self.check_called(callee_reg, &callee)?;
                    // Fonction ordinaire appelée depuis un cadre ordinaire, sans
                    // gestionnaire d'exception actif : le cadre est remplacé.
                    let target = callee.as_object().filter(|id| {
                        matches!(
                            &self.heap.get(*id).kind,
                            Kind::Closure(c) if !c.proto.is_coroutine()
                                && !matches!(c.proto.kind, FunctionKind::ClassConstructor { .. })
                        )
                    });
                    let replaceable = self.frames.last().is_some_and(|f| {
                        !f.construct && f.handlers.is_empty() && f.generator.is_none()
                    });
                    if let Some(id) = target
                        && replaceable
                        && let Some(frame) = self.pop_frame()
                    {
                        self.push_frame(id, this, args, Value::Undefined, frame.ret, false)?;
                        return Ok(None);
                    }
                    self.call_from_loop(dst, &callee, this, args)?;
                }
                Op::DirectEval {
                    dst,
                    callee,
                    first,
                    argc,
                    site,
                } => {
                    let callee = self.reg(callee);
                    let args: Vec<Value> = (0..argc).map(|i| self.reg(first + i)).collect();
                    self.check_callable(&callee)?;
                    let is_eval =
                        callee.as_object().is_some() && callee.as_object() == self.eval_function;
                    if !is_eval {
                        self.call_from_loop(dst, &callee, Value::Undefined, args)?;
                        return Ok(None);
                    }
                    let result = match args.into_iter().next() {
                        Some(Value::String(source)) => self.direct_eval(&source, site)?,
                        Some(other) => other,
                        None => Value::Undefined,
                    };
                    self.set_reg(dst, result);
                }
                Op::CallSpread {
                    dst,
                    callee,
                    this,
                    args,
                } => {
                    let (callee, this) = (self.reg(callee), self.reg(this));
                    let args = self.args_from_array(&self.reg(args));
                    self.check_callable(&callee)?;
                    self.call_from_loop(dst, &callee, this, args)?;
                }
                Op::New {
                    dst,
                    callee,
                    first,
                    argc,
                } => {
                    let callee = self.reg(callee);
                    let args: Vec<Value> = (0..argc).map(|i| self.reg(first + i)).collect();
                    self.construct_from_loop(dst, &callee, args)?;
                }
                Op::NewSpread { dst, callee, args } => {
                    let callee = self.reg(callee);
                    let args = self.args_from_array(&self.reg(args));
                    self.construct_from_loop(dst, &callee, args)?;
                }
                Op::SuperCall { dst, args } => {
                    let args = self.args_from_array(&self.reg(args));
                    let Some(frame) = self.frames.last() else {
                        return Ok(None);
                    };
                    let (closure, new_target) = (frame.closure, frame.new_target.clone());
                    let this_cell = frame.this_cell;
                    // Dans une fonction fléchée, `super()` est celui du
                    // constructeur qui l'entoure.
                    let closure = match &self.heap.get(closure).kind {
                        Kind::Closure(c) if c.proto.kind == FunctionKind::Arrow => {
                            c.links().ctor.unwrap_or(closure)
                        }
                        _ => closure,
                    };
                    let (parent, fields) = match &self.heap.get(closure).kind {
                        Kind::Closure(c) => (c.links().parent, c.links().fields),
                        _ => (None, None),
                    };
                    if parent.is_none() {
                        return Err(self.type_error("'super()' outside a derived class"));
                    }
                    // Le constructeur parent est le prototype actuel de la
                    // classe, lu au moment de l'appel.
                    let parent = self
                        .heap
                        .get(closure)
                        .proto
                        .map_or(Value::Null, Value::Object);
                    if !self.is_constructor(&parent) {
                        return Err(self.type_error("the parent class is not a constructor"));
                    }
                    let instance = self.construct(&parent, &args, &new_target)?;
                    // `this` n'est lié qu'une fois, après le retour du constructeur parent.
                    let this_cell = this_cell.or(self.frames.last().and_then(|f| f.this_cell));
                    let bound = self.frames.last().is_some_and(|f| f.this != Value::Hole)
                        || this_cell.is_some_and(|cell| self.cell_value(cell) != Value::Hole);
                    if bound {
                        return Err(
                            self.error("ReferenceError", "'super()' has already been called")
                        );
                    }
                    if let Some(frame) = self.frames.last_mut() {
                        frame.this = instance.clone();
                    }
                    // Le constructeur et les flèches en cours d'exécution
                    // partagent ce `this`.
                    if let Some(cell) = this_cell {
                        self.set_cell_value(cell, instance.clone());
                        for frame in &mut self.frames {
                            if frame.this_cell == Some(cell) {
                                frame.this = instance.clone();
                            }
                        }
                    }
                    if let Some(fields) = fields {
                        self.call(&Value::Object(fields), &instance, &[])?;
                    }
                    self.set_reg(dst, instance);
                }
                Op::Return { src } => {
                    let value = self.reg(src);
                    return self.do_return(value, depth);
                }
                Op::Throw { src } => return Err(self.reg(src)),
                Op::PushHandler { target, reg } => {
                    if let Some(frame) = self.frames.last_mut() {
                        frame.handlers.push((target, reg));
                    }
                }
                Op::PopHandler => {
                    if let Some(frame) = self.frames.last_mut() {
                        frame.handlers.pop();
                    }
                }
                Op::ForInStart { dst, obj } => {
                    let object = self.reg(obj);
                    let keys = self.for_in_keys(&object)?;
                    let iter = self.new_iterator(IterState::Keys {
                        keys: Walk::new(keys.into_boxed_slice()),
                        target: object.as_object(),
                    });
                    self.set_reg(dst, iter);
                }
                Op::IterStart { dst, src } => {
                    let iter = self.iterator_for(&self.reg(src))?;
                    self.set_reg(dst, iter);
                }
                Op::IterNext { dst, iter, done } => match self.iterator_next(&self.reg(iter))? {
                    Some(value) => self.set_reg(dst, value),
                    None => self.jump(done),
                },
                Op::IterClose { iter, quiet } => {
                    let iterator = self.reg(iter);
                    self.iterator_close(&iterator, quiet)?;
                }
                // The quick loop does it all when it may.
                Op::Unpack { target, .. } => self.jump(target),
                Op::IterNextOrUndefined { dst, iter } => {
                    let value = self
                        .iterator_next(&self.reg(iter))?
                        .unwrap_or(Value::Undefined);
                    self.set_reg(dst, value);
                }
                Op::IterRest { dst, iter } => {
                    let iter = self.reg(iter);
                    let mut rest = Vec::new();
                    while let Some(value) = self.iterator_next(&iter)? {
                        rest.push(value);
                    }
                    let array = self.new_array(rest);
                    self.set_reg(dst, array);
                }
                Op::RestArgs { dst, from } => {
                    let rest: Vec<Value> = self
                        .frames
                        .last()
                        .map(|f| f.args.iter().skip(usize::from(from)).cloned().collect())
                        .unwrap_or_default();
                    let array = self.new_array(rest);
                    self.set_reg(dst, array);
                }
                Op::Arguments { dst } => {
                    let (args, callee, base, mapped) = match self.frames.last() {
                        Some(f) => (
                            f.args.clone(),
                            f.proto.arguments_callee.then_some(f.closure),
                            f.base,
                            if f.proto.mapped_arguments {
                                usize::from(f.proto.param_count).min(f.args.len())
                            } else {
                                0
                            },
                        ),
                        None => (Vec::new(), None, 0, 0),
                    };
                    // Chaque élément lié partage la cellule de son paramètre.
                    let map: Vec<Option<UpId>> =
                        (0..mapped).map(|i| Some(self.capture(base + i))).collect();
                    let object = self.heap.alloc(Object::new(
                        Some(self.intrinsics.object_proto),
                        Kind::Arguments(map),
                    ));
                    #[expect(clippy::cast_precision_loss, reason = "nombre d'arguments petit")]
                    let length = Value::Number(args.len() as f64);
                    let props = &mut self.heap.get_mut(object).props;
                    for (index, value) in args.into_iter().enumerate() {
                        props.insert(JsStr::from(index.to_string()), Property::data(value));
                    }
                    props.insert(JsStr::from("length"), Property::hidden(length));
                    let callee = match callee {
                        Some(callee) => Property::hidden(Value::Object(callee)),
                        None => Property {
                            slot: Slot::Accessor {
                                get: Some(self.intrinsics.throw_type_error),
                                set: Some(self.intrinsics.throw_type_error),
                            },
                            writable: false,
                            enumerable: false,
                            configurable: false,
                        },
                    };
                    self.heap
                        .get_mut(object)
                        .props
                        .insert(JsStr::from("callee"), callee);
                    let values = self.get(&Value::Object(self.intrinsics.array_proto), "values")?;
                    let iterator = self.well_known.iterator.clone();
                    self.define_hidden_symbol(object, &iterator, values);
                    self.set_reg(dst, Value::Object(object));
                }
                Op::RegExp {
                    dst,
                    pattern,
                    flags,
                } => {
                    let (pattern, flags) = (self.name(pattern), self.name(flags));
                    let regexp = self.new_regexp(&pattern, &flags)?;
                    self.set_reg(dst, regexp);
                }
                Op::MakeClass {
                    ctor,
                    proto,
                    parent,
                } => {
                    let ctor_id = self.reg(ctor).as_object();
                    let parent = parent.map(|r| self.reg(r));
                    let mut proto_parent = Some(self.intrinsics.object_proto);
                    let mut parent_ctor = None;
                    match &parent {
                        None => {}
                        Some(Value::Null) => proto_parent = None,
                        Some(value) => {
                            if !self.is_constructor(value) {
                                return Err(
                                    self.type_error("the parent class is not a constructor")
                                );
                            }
                            proto_parent = match self.get(value, "prototype")? {
                                Value::Object(id) => Some(id),
                                Value::Null => None,
                                _ => {
                                    return Err(self.type_error(
                                        "the prototype of the parent class is neither an object nor null",
                                    ));
                                }
                            };
                            parent_ctor = value.as_object();
                        }
                    }
                    let proto_id = self.heap.alloc(Object::new(proto_parent, Kind::Ordinary));
                    if let Some(ctor_id) = ctor_id {
                        self.heap.get_mut(proto_id).props.insert(
                            JsStr::from("constructor"),
                            Property::hidden(Value::Object(ctor_id)),
                        );
                        let object = self.heap.get_mut(ctor_id);
                        object.props.insert(
                            JsStr::from("prototype"),
                            Property {
                                slot: Slot::Data(Value::Object(proto_id)),
                                writable: false,
                                enumerable: false,
                                configurable: false,
                            },
                        );
                        if let Some(parent_ctor) = parent_ctor {
                            object.proto = Some(parent_ctor);
                        }
                        if let Kind::Closure(c) = &mut object.kind {
                            c.links_mut().parent = parent_ctor;
                        }
                    }
                    self.set_reg(proto, Value::Object(proto_id));
                }
                Op::SetHome { func, home } => {
                    let home = self.reg(home).as_object();
                    if let Some(Kind::Closure(c)) = self
                        .reg(func)
                        .as_object()
                        .map(|id| &mut self.heap.get_mut(id).kind)
                    {
                        c.links_mut().home = home;
                    }
                }
                Op::SetFields { ctor, func } => {
                    let fields = self.reg(func).as_object();
                    if let Some(Kind::Closure(c)) = self
                        .reg(ctor)
                        .as_object()
                        .map(|id| &mut self.heap.get_mut(id).kind)
                    {
                        c.links_mut().fields = fields;
                    }
                }
            }
        }
    }

    fn jump(&mut self, target: u32) {
        if let Some(frame) = self.frames.last_mut() {
            frame.pc = target as usize;
        }
    }

    /// D'où vient la valeur du registre `reg` : la propriété (`.nom`) ou la
    /// variable globale lue par une des instructions qui précèdent. Sert à
    /// nommer la valeur fautive dans un message d'erreur.
    fn origin_of(&self, reg: Reg) -> Option<String> {
        /// Nombre d'instructions remontées pour retrouver l'origine.
        const LOOK_BACK: usize = 16;
        let frame = self.frames.last()?;
        // L'instruction en cours est la dernière de l'intervalle : on part
        // de celle qui la précède.
        let end = frame.pc.min(frame.proto.code.len()).checked_sub(1)?;
        let code = frame.proto.code.get(..end)?;
        let constant = |index: u32| match frame.proto.constants.get(index as usize) {
            Some(Value::String(text)) => Some(text.to_string()),
            _ => None,
        };
        code.iter().rev().take(LOOK_BACK).find_map(|op| match op {
            Op::GetProp { dst, name, .. } if *dst == reg => {
                constant(*name).map(|n| format!(".{n}"))
            }
            Op::GetGlobal { dst, name } if *dst == reg => constant(*name),
            _ => None,
        })
    }

    /// Comme [`Vm::check_callable`], pour la valeur du registre `reg` : en
    /// cas d'échec, le message nomme la propriété ou la variable d'où elle
    /// vient (« x.f n'est pas une fonction »), retrouvée dans les
    /// instructions qui précèdent l'appel.
    fn check_called(&mut self, reg: Reg, callee: &Value) -> JsResult<()> {
        if callee
            .as_object()
            .is_some_and(|id| self.heap.get(id).is_callable())
        {
            return Ok(());
        }
        let origin = self.origin_of(reg);
        let shown = self.display(callee);
        Err(self.type_error(&match origin {
            Some(origin) => format!("{origin} is not a function (it is {shown})"),
            None => format!("{shown} is not a function"),
        }))
    }

    fn check_callable(&mut self, callee: &Value) -> JsResult<()> {
        if callee
            .as_object()
            .is_some_and(|id| self.heap.get(id).is_callable())
        {
            return Ok(());
        }
        let shown = self.display(callee);
        Err(self.type_error(&format!("{shown} is not a function")))
    }

    /// Termine le cadre courant avec `value`.
    fn do_return(&mut self, value: Value, depth: usize) -> JsResult<Option<Value>> {
        let Some(frame) = self.pop_frame() else {
            return Ok(Some(value));
        };
        let value = if frame.construct && value.as_object().is_none() {
            let derived = frame.proto.kind == (FunctionKind::ClassConstructor { derived: true });
            if derived && value != Value::Undefined {
                return Err(self.type_error(
                    "the constructor of a derived class can only return an object or undefined",
                ));
            }
            if frame.this == Value::Hole {
                return Err(self.error(
                    "ReferenceError",
                    "the constructor of a derived class must call 'super()'",
                ));
            }
            frame.this
        } else {
            value
        };
        match frame.ret {
            Some(index) if self.frames.len() > depth => {
                if let Some(slot) = self.stack.get_mut(index) {
                    *slot = value;
                }
                Ok(None)
            }
            _ => Ok(Some(value)),
        }
    }

    /// Exécute une fonction compilée de premier niveau (un script).
    pub(crate) fn run_script(&mut self, proto: Arc<FunctionProto>) -> JsResult {
        self.run_top_level(proto, None, Value::Object(self.global))
    }

    /// Exécute du code de premier niveau dans la portée `scope` (celle d'un
    /// module, ou `None` pour l'objet global), avec `this` pour receveur.
    pub(crate) fn run_top_level(
        &mut self,
        proto: Arc<FunctionProto>,
        scope: Option<ObjId>,
        this: Value,
    ) -> JsResult {
        let is_async = proto.is_async;
        let closure = Closure::new(proto, Vec::new(), Links::NONE);
        let proto = Some(self.intrinsics.function_proto);
        let function = Object::new(proto, Kind::Closure(closure)).with_scope(scope);
        let id = self.heap.alloc(function);
        if is_async {
            // Corps d'un module avec `await` : rend la promesse de sa fin.
            return self.start_coroutine(id, this, Vec::new());
        }
        let depth = self.frames.len();
        self.push_frame(id, this, Vec::new(), Value::Undefined, None, false)?;
        self.run_nested(depth)
    }

    /// Début d'un parcours de la `Map` ou du `Set` `target`.
    pub(crate) fn collection_cursor(&mut self, target: ObjId) -> crate::heap::Cursor {
        // Les journaux d'objets disparus (identifiant repris par autre
        // chose qu'une collection) sont écartés de temps en temps.
        if self.removal_logs.len() >= self.removal_logs_bound {
            let heap = &self.heap;
            self.removal_logs
                .retain(|id, _| matches!(heap.get(*id).kind, Kind::Map(_) | Kind::Set(_)));
            // Collections still in use stay: look again once as many more came.
            self.removal_logs_bound = (2 * self.removal_logs.len()).max(REMOVAL_LOGS);
        }
        let log = self.removal_logs.entry(target).or_default();
        crate::heap::Cursor {
            index: 0,
            seen: log.end(),
        }
    }

    /// Entrée suivante (clé, valeur) d'un parcours de `target` ; pour un
    /// `Set`, la valeur deux fois. Un parcours fini le reste.
    pub(crate) fn collection_step(
        &mut self,
        target: ObjId,
        cursor: &mut crate::heap::Cursor,
    ) -> Option<(Value, Value)> {
        if cursor.index == usize::MAX {
            return None;
        }
        if let Some(log) = self.removal_logs.get(&target) {
            log.catch_up(cursor);
        }
        let entry = match &self.heap.get(target).kind {
            Kind::Map(map) => map.get_index(cursor.index).map(|(_, pair)| pair.clone()),
            Kind::Set(set) => set
                .get_index(cursor.index)
                .map(|(_, value)| (value.clone(), value.clone())),
            _ => None,
        };
        cursor.index = match entry {
            Some(_) => cursor.index + 1,
            None => usize::MAX,
        };
        entry
    }

    /// Note le retrait de l'entrée de rang `index` de `target`
    /// ([`crate::heap::RemovalLog::CLEARED`] pour un `clear`), pour les
    /// parcours en cours.
    pub(crate) fn collection_removed(&mut self, target: ObjId, index: usize) {
        if let Some(log) = self.removal_logs.get_mut(&target) {
            log.record(index);
        }
    }

    pub(crate) fn new_iterator(&mut self, state: IterState) -> Value {
        let proto = match &state {
            IterState::Collection { target, .. } => match self.heap.get(*target).kind {
                Kind::Set(_) => self.intrinsics.set_iterator_proto,
                _ => self.intrinsics.map_iterator_proto,
            },
            _ => self.intrinsics.iterator_proto,
        };
        Value::Object(
            self.heap
                .alloc(Object::new(Some(proto), Kind::Iterator(state))),
        )
    }
}

// ---- Coroutines : générateurs et fonctions async ---------------------------------
//
// Une coroutine possède un cadre d'exécution qui peut quitter la pile
// (`Op::Yield`) puis y revenir (`Vm::resume`). INVARIANT : le cadre d'une
// coroutine est toujours le cadre d'entrée d'une boucle `run` imbriquée,
// lancée par `resume` ; `Op::Yield` peut donc rendre la main en renvoyant
// simplement une valeur à cette boucle.

impl Vm {
    fn set_coroutine_state(&mut self, coroutine: ObjId, state: CoState) {
        if let Kind::Coroutine(c) = &mut self.heap.get_mut(coroutine).kind {
            c.state = state;
        }
    }

    /// Appel d'un générateur ou d'une fonction async : crée la coroutine.
    /// Un générateur ne démarre qu'au premier `next()` ; une fonction async
    /// s'exécute tout de suite jusqu'à son premier `await`.
    fn start_coroutine(&mut self, closure: ObjId, this: Value, args: Vec<Value>) -> JsResult {
        let sloppy = matches!(
            &self.heap.get(closure).kind,
            Kind::Closure(c) if !(c.proto.strict || c.proto.plain_arrow || c.links().this.is_some())
        );
        let this = if sloppy { self.sloppy_this(this) } else { this };
        let kind = match &self.heap.get(closure).kind {
            Kind::Closure(c) if c.proto.is_async && c.proto.is_generator => CoKind::AsyncGenerator,
            Kind::Closure(c) if c.proto.is_async => CoKind::Async,
            _ => CoKind::Generator,
        };
        let state = CoState::Start {
            closure,
            this,
            args,
        };
        let coroutine = |promise| Coroutine {
            state,
            kind,
            promise,
            queue: std::collections::VecDeque::new(),
            busy: false,
        };
        if kind != CoKind::Async {
            let proto = if kind == CoKind::Generator {
                self.intrinsics.generator_proto
            } else {
                self.intrinsics.async_generator_proto
            };
            let generator = self.heap.alloc(Object::new(
                Some(proto),
                Kind::Coroutine(Box::new(coroutine(None))),
            ));
            // Les paramètres sont liés dès l'appel : le corps s'exécute
            // jusqu'au `yield` initial que le compilateur place après eux, et
            // une erreur levée par un paramètre remonte à l'appelant.
            self.enter_native()?;
            // Le prototype de l'objet est lu ensuite : `prototype` de la
            // fonction, tel que les paramètres l'ont peut-être modifié.
            let started = self
                .resume(generator, Resume::Next(Value::Undefined))
                .and_then(|_| self.get(&Value::Object(closure), "prototype"));
            self.native_depth -= 1;
            if let Some(proto) = started?.as_object() {
                self.heap.get_mut(generator).proto = Some(proto);
            }
            return Ok(Value::Object(generator));
        }
        let promise = self.new_promise();
        let coroutine = self.heap.alloc(Object::new(
            None,
            Kind::Coroutine(Box::new(coroutine(Some(promise)))),
        ));
        // Des identifiants d'objets vivent dans des variables Rust pendant
        // l'étape : le ramasse-miettes doit attendre.
        self.enter_native()?;
        self.async_step(coroutine, Resume::Next(Value::Undefined));
        self.native_depth -= 1;
        Ok(Value::Object(promise))
    }

    /// Reprend l'exécution de `coroutine` jusqu'à sa prochaine suspension ou
    /// sa fin.
    ///
    /// # Errors
    /// La valeur levée par le corps de la coroutine ; `TypeError` si elle est
    /// déjà en cours d'exécution.
    pub(crate) fn resume(&mut self, coroutine: ObjId, mode: Resume) -> JsResult<CoOutcome> {
        let state = match &mut self.heap.get_mut(coroutine).kind {
            Kind::Coroutine(c) => std::mem::replace(&mut c.state, CoState::Running),
            _ => return Err(self.type_error("the receiver is not a generator")),
        };
        let depth = self.frames.len();
        match state {
            CoState::Running => {
                return Err(self.type_error("the generator is already running"));
            }
            CoState::Done => {
                self.set_coroutine_state(coroutine, CoState::Done);
                return match mode {
                    Resume::Next(_) => Ok(CoOutcome::Return(Value::Undefined)),
                    Resume::Return(value) => Ok(CoOutcome::Return(value)),
                    Resume::Throw(thrown) => Err(thrown),
                };
            }
            CoState::Start {
                closure,
                this,
                args,
            } => {
                let early = match mode {
                    Resume::Next(_) => None,
                    Resume::Return(value) => Some(Ok(CoOutcome::Return(value))),
                    Resume::Throw(thrown) => Some(Err(thrown)),
                };
                if let Some(outcome) = early {
                    self.set_coroutine_state(coroutine, CoState::Done);
                    return outcome;
                }
                if let Err(thrown) =
                    self.push_frame(closure, this, args, Value::Undefined, None, false)
                {
                    self.set_coroutine_state(coroutine, CoState::Done);
                    return Err(thrown);
                }
                if let Some(frame) = self.frames.last_mut() {
                    frame.generator = Some(coroutine);
                }
            }
            CoState::Suspended(saved) => {
                let mut saved = *saved;
                // `return(v)` reprend le corps sur le chemin de retour que le
                // compilateur place après chaque `yield` (un saut l'enjambe en
                // reprise normale) : les blocs `finally` s'y exécutent.
                let return_path = !saved.awaiting
                    && matches!(saved.proto.code.get(saved.pc), Some(Op::Jump { .. }));
                let mode = match mode {
                    Resume::Return(value) if return_path => {
                        saved.pc += 1;
                        Resume::Next(value)
                    }
                    Resume::Return(value) => {
                        self.set_coroutine_state(coroutine, CoState::Done);
                        return Ok(CoOutcome::Return(value));
                    }
                    other => other,
                };
                let base = self.stack.len();
                if self.frames.len() >= MAX_FRAMES || base + saved.registers.len() > MAX_STACK {
                    self.set_coroutine_state(coroutine, CoState::Done);
                    return Err(self.error("RangeError", "call stack exceeded"));
                }
                self.stack.extend(saved.registers);
                // Les variables capturées reviennent dans la pile : leur
                // valeur, gardée par la cellule pendant la suspension, est
                // recopiée dans le registre, qui redevient la référence.
                for (offset, id) in saved.upvalues {
                    let index = base + offset;
                    let Some(Upvalue::Closed(value)) = self.heap.upvalue(id).cloned() else {
                        continue;
                    };
                    if let Some(slot) = self.stack.get_mut(index) {
                        *slot = value;
                    }
                    if let Some(cell) = self.heap.upvalue_mut(id) {
                        *cell = Upvalue::Open(index);
                    }
                    self.reopen_upvalue(index, id);
                }
                let prev_realm = self.realm;
                self.switch_realm(self.heap.get(saved.closure).realm);
                // Une flèche async créée avant `super()` relit `this` à la reprise.
                let this_cell = match &self.heap.get(saved.closure).kind {
                    Kind::Closure(c) => c.links().this_cell,
                    _ => None,
                };
                let resumed_this = match this_cell {
                    Some(cell) => self.cell_value(cell),
                    None => saved.this,
                };
                self.frames.push(Frame {
                    prev_realm,
                    closure: saved.closure,
                    proto: saved.proto,
                    pc: saved.pc,
                    base,
                    this: resumed_this,
                    this_cell,
                    new_target: saved.new_target,
                    args: saved.args,
                    handlers: saved.handlers,
                    ret: None,
                    construct: false,
                    generator: Some(coroutine),
                    scope: saved.scope,
                });
                match mode {
                    Resume::Next(value) => {
                        if let Some(slot) = self.stack.get_mut(base + usize::from(saved.resume_reg))
                        {
                            *slot = value;
                        }
                    }
                    Resume::Throw(thrown) => self.pending_throw = Some(thrown),
                    Resume::Return(_) => {}
                }
            }
        }
        let result = self.run_nested(depth);
        // Si la boucle n'a pas pu démarrer (pile native pleine), l'exception en
        // attente et le cadre empilé ne doivent pas survivre à cet appel.
        self.pending_throw = None;
        while self.frames.len() > depth {
            self.pop_frame();
        }
        // `Some(true)` : suspendue par `await` ; `Some(false)` : par `yield`.
        let suspended = match &self.heap.get(coroutine).kind {
            Kind::Coroutine(c) => match &c.state {
                CoState::Suspended(frame) => Some(frame.awaiting),
                _ => None,
            },
            _ => None,
        };
        match result {
            Ok(value) if suspended == Some(true) => Ok(CoOutcome::Await(value)),
            Ok(value) if suspended == Some(false) => Ok(CoOutcome::Yield(value)),
            Ok(value) => {
                self.set_coroutine_state(coroutine, CoState::Done);
                Ok(CoOutcome::Return(value))
            }
            Err(thrown) => {
                self.set_coroutine_state(coroutine, CoState::Done);
                Err(thrown)
            }
        }
    }

    /// Coroutine de générateur désignée par `value` (pas une fonction async).
    pub(crate) fn generator_id(&self, value: &Value) -> Option<ObjId> {
        let id = value.as_object()?;
        match &self.heap.get(id).kind {
            Kind::Coroutine(c) if c.kind == CoKind::Generator => Some(id),
            _ => None,
        }
    }

    /// Promesse résultat de la fonction async `coroutine`.
    pub(crate) fn coroutine_promise(&self, coroutine: ObjId) -> Option<ObjId> {
        match &self.heap.get(coroutine).kind {
            Kind::Coroutine(c) => c.promise,
            _ => None,
        }
    }

    /// Exécute `work` sans que le ramasse-miettes puisse passer : à utiliser
    /// quand du code Rust garde des identifiants d'objets non enracinés.
    pub(crate) fn without_gc<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        self.native_depth += 1;
        let result = work(self);
        self.native_depth -= 1;
        result
    }

    /// Vrai si aucun code natif n'est en cours : point où les microtâches
    /// peuvent s'exécuter.
    pub(crate) fn at_top_level(&self) -> bool {
        self.native_depth == 0 && self.frames.is_empty()
    }

    /// Vrai si le budget d'instructions est épuisé.
    pub(crate) fn is_interrupted(&self) -> bool {
        self.interrupted
    }
}
