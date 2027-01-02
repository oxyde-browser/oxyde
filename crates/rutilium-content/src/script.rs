//! Liaison entre le moteur JavaScript et le DOM : objets `window`,
//! `document`, nœuds, événements et minuteurs.
//!
//! Les interfaces (prototypes, constructeurs, constantes, répartition et
//! arité des opérations) viennent de la table produite par `rutilium_bindings` à
//! partir des fichiers Web IDL du dossier `idl/`. Le corps des opérations et
//! les attributs restent écrits à la main dans ce module.
//!
//! LIMITES CONNUES : les modules sont chargés entièrement avant toute
//! exécution et sans contrôle CORS ; le corps d'une requête `fetch` est pris pour du texte, et la
//! réponse est lue d'un bloc (pas de flux, `text()` et `json()` seulement) ;
//! pas de `MutationObserver`
//! ni `getBoundingClientRect` réel ; `getElementsBy…` et `querySelectorAll`
//! renvoient des tableaux figés ; `document.write` n'existe pas ; les scripts
//! s'exécutent après l'analyse complète du document, dans l'ordre du source ;
//! les enveloppes de nœuds ne sont jamais libérées tant que la page vit.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anatase::{ConsoleMessage, HostHooks, HostKey, JsResult, NativeFn, ObjId, Value, Vm};
use brookite::selector::{Selector, parse_selector_list};
use brookite::syntax::tokenize;
use rutilium_bindings::InterfaceDescriptor;
use rutilium_dom::{Document, ElementData, Namespace, NodeData, NodeId};
use url::Url;

mod animations;
mod attrs;
mod bytes;
pub(crate) mod canvas;
mod crypto;
mod documents;
mod dom_ops;
mod events;
mod focus;
pub(crate) use focus::{is_text_area, is_text_input, labeled_control};
mod backgrounds;
mod frames;
mod geometry;
mod lists;
mod modules;
mod mutation;
mod names;
mod range;
mod reactions;
mod scripts;
mod sockets;
mod storage;
mod tasks;
mod tokens;
mod traversal;
mod tree;
mod webgl;
mod workers;

pub use events::{EventReply, HostEvent};
use events::{Listener, add_event_listener, dispatch, remove_event_listener};

const CLASS_NODE: u32 = 1;
const CLASS_STYLE: u32 = 2;
const CLASS_LIST: u32 = 3;
const CLASS_STORAGE: u32 = 4;
const CLASS_DATASET: u32 = 5;
const CLASS_RANGE: u32 = 6;
const CLASS_ATTRS: u32 = 7;
const CLASS_LIVE: u32 = 8;
const CLASS_COMPUTED: u32 = 9;

/// Instructions accordées par défaut à une tâche (script, événement,
/// minuteur) avant interruption : un script emballé ne fige pas l'onglet.
/// Réglable par [`ScriptEngine::set_task_budget`].
const TASK_BUDGET: u64 = 200_000_000;
/// Instructions that a task may run beyond [`TASK_BUDGET`] while it has
/// taken less than [`TASK_TIME`]. Pages that check their visitor before
/// showing anything compute that much in one task (650 million on Stack
/// Overflow); cutting them short leaves a blank page.
const TASK_EXTENSION: u64 = 800_000_000;
/// Time after which a task gets no more than [`TASK_BUDGET`].
const TASK_TIME: Duration = Duration::from_secs(15);
/// Nombre maximal de minuteurs exécutés par appel de [`ScriptEngine::run_timers`].
const MAX_TIMERS_PER_TICK: usize = 500;
/// Nombre maximal de minuteurs en attente.
const MAX_TIMERS: usize = 10_000;
/// Délai minimal d'un minuteur répété, pour ne pas monopoliser le fil.
const MIN_INTERVAL: Duration = Duration::from_millis(4);

/// Table read at each access to a node. Hashing is the one of `foldhash`:
/// much faster than SipHash on such short keys, with a seed drawn at random
/// at each run.
type Table<K, V> = HashMap<K, V, foldhash::fast::RandomState>;

struct Timer {
    id: u32,
    due: Instant,
    callback: Value,
    args: Vec<Value>,
    repeat: Option<Duration>,
    /// An animation frame callback: it receives the current time, as
    /// `performance.now()` gives it, instead of stored arguments.
    frame: bool,
}

/// État de l'hôte vu par les fonctions natives.
struct DomHost {
    doc: Document,
    url: Url,
    /// Enveloppes des nœuds, par index : des références faibles, pour que
    /// le ramasse-miettes reprenne celles que plus rien ne retient
    /// (voir [`wrap`]).
    wrappers: Table<u32, anatase::WeakObject>,
    /// Objet JavaScript qui tient en vie les enveloppes remises pendant la
    /// tâche en cours : du code Rust peut les garder le temps de la tâche.
    pins: Option<ObjId>,
    /// Index des nœuds dont l'enveloppe est déjà épinglée pour cette tâche.
    pinned: std::collections::HashSet<u32, foldhash::fast::RandomState>,
    /// Profondeur des tâches en cours ([`ScriptEngine::run`]).
    task_depth: u32,
    /// Number of the running task: a transaction of IndexedDB is active
    /// only in the task that created it or that answers one of its requests.
    task_serial: u64,
    /// Taille de la table des enveloppes qui déclenche son ménage.
    prune_at: usize,
    /// Nature des documents autres que celui de la page, par index de nœud.
    kinds: Table<u32, documents::DocumentKind>,
    /// Collections vivantes créées par les scripts.
    lists: Vec<lists::LiveList>,
    node_proto: ObjId,
    style_proto: ObjId,
    class_list_proto: ObjId,
    /// Prototype des objets `dataset`.
    dataset_proto: ObjId,
    /// Entrées de `localStorage` (0) et `sessionStorage` (1), dans l'ordre
    /// de leur création, for each origin that has windows in the page.
    storage: HashMap<String, [Vec<(String, String)>; 2]>,
    /// Prototype de chaque interface décrite par l'IDL, par nom.
    protos: HashMap<&'static str, ObjId>,
    listeners: Vec<Listener>,
    /// Événement que la distribution a placé dans `window.event` ; `None`
    /// quand elle y a laissé `undefined`. Une autre valeur lue dans
    /// `window.event` est celle de la page : on n'y touche plus.
    window_event: Option<ObjId>,
    /// `document.readyState` of the page: `loading` while its scripts
    /// run, `interactive` from then to the `load` event, then `complete`.
    ready_state: &'static str,
    /// Écouteurs de molette posés depuis le chargement : 0 aucun, 1 des
    /// passifs seulement, 2 au moins un qui peut annuler le défilement.
    wheel_listeners: u8,
    /// Observateurs de mutation en activité.
    observers: Vec<mutation::Observer>,
    /// Micro-tâche de remise aux observateurs de mutation : la fonction à
    /// mettre en file, et si elle y est déjà.
    observers_notify: Option<Value>,
    observers_queued: bool,
    /// Une modification a touché un nœud observé depuis la dernière remise.
    observers_touched: bool,
    /// Navigations demandées par les scripts, pas encore prises en charge
    /// par l'embarqueur.
    navigations: Vec<crate::Navigation>,
    /// Fonctions du prélude que le moteur appelle en retour.
    hooks: Option<Value>,
    /// Fonction de `components.js` qui exécute une réaction d'élément
    /// personnalisé dans la fenêtre courante.
    reaction_handler: Option<Value>,
    /// Fonctions d'activation au clic (`before`, `after`).
    activation: Option<Value>,
    /// Styles calculés sans mise en page, pour les lectures de style qui
    /// n'en dépendent pas.
    styles_only: Option<geometry::StylesOnly>,
    /// Script en cours d'exécution : `document.currentScript`.
    current_script: Option<NodeId>,
    /// Éléments `<script>` déjà pris en charge (index de nœud) ; `None`
    /// tant que ceux du HTML reçu n'ont pas été relevés.
    scripts_started: Option<std::collections::HashSet<usize>>,
    /// Version du document au dernier relevé des scripts insérés.
    scripts_scanned: u64,
    /// Valeur du champ de texte qui a le focus, telle qu'elle était quand il
    /// l'a reçu : pour l'événement `change` à la perte du focus.
    focus_value: Option<String>,
    /// The user was last at the keyboard, or has done nothing yet.
    keyboard: bool,
    /// The element that matches `:target`.
    target: Option<NodeId>,
    /// Texte copié ou coupé dans un champ (Ctrl C, Ctrl X), en attente du
    /// presse-papiers de l'embarqueur.
    copied: Option<String>,
    /// Prototype des éléments HTML de chaque balise.
    tag_protos: HashMap<String, ObjId>,
    /// Document de la fenêtre du royaume courant (`window.document`).
    document: NodeId,
    /// Restrictions of the document of the current realm, if it is that
    /// of a sandboxed frame.
    sandbox: crate::Sandbox,
    /// Royaume dont l'état occupe les champs propres à un royaume (`url`,
    /// `document`, prototypes, fonctions du prélude).
    realm: usize,
    /// État des autres royaumes, par numéro.
    parked: HashMap<usize, RealmHost>,
    /// Royaume des documents qui ne sont pas ceux du royaume 0.
    doc_realms: Table<u32, usize>,
    /// Contexte de chaque cadre, par index de son élément `<iframe>`.
    frames: HashMap<u32, frames::FrameContext>,
    /// Source déjà prise en compte pour chaque `<iframe>` (voir
    /// [`frames::fingerprint`]) : un changement relance un chargement.
    frame_sources: HashMap<u32, String>,
    /// Documents de cadres à charger par l'embarqueur : élément et adresse.
    frame_requests: Vec<frames::FrameRequest>,
    /// True if this page is the document of a frame of another process.
    embedded: bool,
    /// Messages for windows of other processes, to be carried by the
    /// embedder.
    remote_messages: Vec<crate::RemoteMessage>,
    /// Version du document au dernier relevé des cadres.
    frames_scanned: Option<u64>,
    /// Surfaces de dessin des canevas, par index de leur nœud.
    canvases: HashMap<u32, canvas::Surface>,
    /// WebGL contexts, by surface of their canvas.
    webgl: HashMap<u32, Box<rutilium_webgl::Context>>,
    /// Memory that they share.
    webgl_pool: rutilium_webgl::Pool,
    /// Connexions WebSocket en cours : le rappel du script, par identifiant.
    sockets: HashMap<u64, Value>,
    /// Ordres WebSocket à exécuter par l'embarqueur.
    socket_commands: Vec<crate::SocketCommand>,
    /// Nombre de workers créés par la page.
    workers: usize,
    /// Contenu et type des adresses `blob:` vivantes.
    blob_urls: HashMap<String, (Vec<u8>, String)>,
    /// Adresse de base du document de la page (`<base href>`), et la
    /// version du document pour laquelle elle vaut.
    base_cache: Option<(u64, String)>,
    /// Elements that the page can read by their name on a document.
    named: NamedElements,
    /// De quoi mettre le document en page à la demande d'un script.
    layout_env: Option<crate::LayoutEnv>,
    /// Géométrie de la dernière mise en page demandée par un script.
    geometry: Option<geometry::Geometry>,
    /// That of the documents of the frames, by document.
    frame_geometry: HashMap<NodeId, geometry::FrameGeometry>,
    /// Boxes kept from one of those layouts to the next.
    layout_cache: rutilium_layout::LayoutCache,
    /// Selectors read from the texts that scripts gave (see [`selectors`]).
    selectors: Table<String, std::sync::Arc<Vec<Selector>>>,
    /// Polices et tampons de texte de ces mises en page.
    text: Option<rutilium_text::TextContext>,
    /// Prototype des objets rendus par `getComputedStyle`.
    computed_proto: Option<ObjId>,
    /// Texte de `document.cookie`, fourni par l'embarqueur.
    cookies: String,
    /// Écritures dans `document.cookie` à remettre à l'embarqueur.
    cookie_writes: Vec<String>,
    /// Identifiant du prochain écouteur enregistré.
    next_listener: u64,
    timers: Vec<Timer>,
    next_timer: u32,
    /// Vrai si le DOM a changé depuis la dernière mise en page.
    dirty: bool,
    viewport: (f32, f32),
    started: Instant,
    /// Instant le plus avancé communiqué par la page : un lanceur de tests
    /// fait avancer le temps plus vite que l'horloge réelle.
    clock: Instant,
    /// Requêtes `fetch` que l'embarqueur n'a pas encore prises en charge.
    fetch_queue: Vec<crate::FetchRequest>,
    /// Synchronous fetcher lent by the embedder (`importScripts`).
    blocking_fetcher: Option<crate::BlockingFetcher>,
    /// Requêtes `fetch` en attente de réponse, par identifiant.
    fetches: HashMap<u64, PendingFetch>,
    /// Texte des modules importables, par adresse.
    modules: HashMap<String, String>,
    /// Carte d'import de la page (`<script type="importmap">`).
    import_map: std::sync::Arc<crate::ImportMap>,
    /// Imports en attente de leurs modules ; un emplacement libre vaut `None`.
    module_loads: Vec<Option<modules::ModuleLoad>>,
}

/// État du DOM propre à un royaume : un cadre a sa fenêtre, donc ses
/// prototypes d'interfaces, son adresse et son document.
struct RealmHost {
    url: Url,
    document: NodeId,
    sandbox: crate::Sandbox,
    node_proto: ObjId,
    style_proto: ObjId,
    class_list_proto: ObjId,
    dataset_proto: ObjId,
    protos: HashMap<&'static str, ObjId>,
    hooks: Option<Value>,
    /// Fonction de `components.js` qui exécute une réaction d'élément
    /// personnalisé dans cette fenêtre.
    reaction_handler: Option<Value>,
    activation: Option<Value>,
    tag_protos: HashMap<String, ObjId>,
}

impl DomHost {
    /// Instant courant : l'horloge réelle, ou l'instant le plus avancé que
    /// la page a communiqué s'il la devance (temps virtuel).
    fn now(&self) -> Instant {
        self.clock.max(Instant::now())
    }

    /// Millisecondes écoulées depuis la création du moteur.
    fn elapsed_ms(&self) -> f64 {
        self.now()
            .saturating_duration_since(self.started)
            .as_secs_f64()
            * 1000.0
    }

    /// Échange l'état du royaume courant avec `other`.
    fn swap_realm(&mut self, other: &mut RealmHost) {
        std::mem::swap(&mut self.url, &mut other.url);
        std::mem::swap(&mut self.document, &mut other.document);
        std::mem::swap(&mut self.sandbox, &mut other.sandbox);
        std::mem::swap(&mut self.node_proto, &mut other.node_proto);
        std::mem::swap(&mut self.style_proto, &mut other.style_proto);
        std::mem::swap(&mut self.class_list_proto, &mut other.class_list_proto);
        std::mem::swap(&mut self.dataset_proto, &mut other.dataset_proto);
        std::mem::swap(&mut self.protos, &mut other.protos);
        std::mem::swap(&mut self.hooks, &mut other.hooks);
        std::mem::swap(&mut self.reaction_handler, &mut other.reaction_handler);
        std::mem::swap(&mut self.activation, &mut other.activation);
        std::mem::swap(&mut self.tag_protos, &mut other.tag_protos);
    }

    /// Address in the name of which the current window makes a request:
    /// that of its document, or `about:blank` for a sandboxed document of
    /// opaque origin, which is at home nowhere: every server is then
    /// another site, and no response is its own.
    fn initiator(&self) -> Url {
        if self.sandbox.is_opaque()
            && let Ok(nowhere) = Url::parse("about:blank")
        {
            return nowhere;
        }
        self.url.clone()
    }

    /// Passe dans le royaume `realm`, s'il est connu.
    fn enter(&mut self, realm: usize) {
        if let Some(mut incoming) = self.parked.remove(&realm) {
            self.swap_realm(&mut incoming);
            self.parked.insert(self.realm, incoming);
            self.realm = realm;
        }
    }

    /// Enregistre l'état `fresh` d'un royaume neuf et y passe.
    fn adopt(&mut self, realm: usize, mut fresh: RealmHost) {
        self.swap_realm(&mut fresh);
        self.parked.insert(self.realm, fresh);
        self.realm = realm;
    }
}

/// État de l'hôte, réglé sur le royaume courant de la machine : une fonction
/// native s'exécute dans son royaume, et y trouve ses prototypes.
fn host(vm: &mut Vm) -> Option<&mut DomHost> {
    let realm = vm.realm();
    let h = vm.host.as_mut()?.downcast_mut::<DomHost>()?;
    if h.realm != realm {
        h.enter(realm);
    }
    Some(h)
}

/// `DOMException` de nom `name` (`HierarchyRequestError`, `NotFoundError`…).
fn dom_exception(vm: &mut Vm, name: &str, message: &str) -> Value {
    let hooks = host(vm).and_then(|h| h.hooks.clone());
    if let Some(hooks) = hooks
        && let Ok(make) = vm.get(&hooks, "domException")
        && let Ok(exception) = vm.call(
            &make,
            &hooks,
            &[Value::string(name), Value::string(message)],
        )
    {
        return exception;
    }
    // Avant l'installation du prélude : une erreur ordinaire.
    vm.error("Error", &format!("{name} : {message}"))
}

/// Rend le résultat d'une opération du DOM core ; un refus devient la
/// `DOMException` du même nom.
fn dom_result<T>(vm: &mut Vm, outcome: Result<T, rutilium_dom::DomError>) -> JsResult<T> {
    outcome.map_err(|error| dom_exception(vm, error.kind.name(), error.message))
}

fn arg(args: &[Value], i: usize) -> Value {
    args.get(i).cloned().unwrap_or(Value::Undefined)
}

fn string(s: &str) -> JsResult {
    Ok(Value::string(s))
}

#[expect(clippy::cast_precision_loss, reason = "petits entiers")]
fn number(n: usize) -> Value {
    Value::Number(n as f64)
}

/// Nœud désigné par une enveloppe JavaScript.
fn node_of(vm: &mut Vm, value: &Value) -> Option<NodeId> {
    let (class, data) = vm.host_data(value)?;
    if class != CLASS_NODE {
        return None;
    }
    host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)
}

fn this_node(vm: &mut Vm, this: &Value) -> JsResult<NodeId> {
    match node_of(vm, this) {
        Some(node) => Ok(node),
        None => Err(vm.error(
            "TypeError",
            "this method expects a DOM node as the receiver",
        )),
    }
}

/// Tient l'enveloppe `id` du nœud d'index `index` en vie jusqu'à la fin de
/// la tâche en cours.
fn pin(vm: &mut Vm, index: u32, id: ObjId) {
    let Some(h) = host(vm) else { return };
    if !h.pinned.insert(index) {
        return;
    }
    let pins = match h.pins {
        Some(pins) => pins,
        None => {
            let pins = vm.new_object();
            vm.add_root(Value::Object(pins));
            if let Some(h) = host(vm) {
                h.pins = Some(pins);
            }
            pins
        }
    };
    vm.define_hidden(pins, &index.to_string(), Value::Object(id));
}

/// Fin d'une tâche : les enveloppes qu'elle a reçues ne sont plus tenues
/// que par ce qui les référence vraiment.
fn unpin_all(vm: &mut Vm) {
    let Some(h) = host(vm) else { return };
    h.pinned.clear();
    let crowded = h.wrappers.len() > h.prune_at;
    if let Some(pins) = h.pins.take() {
        vm.remove_root(&Value::Object(pins));
    }
    if crowded {
        prune_wrappers(vm);
    }
}

/// Retire de la table les enveloppes que le ramasse-miettes a reprises ;
/// rend le nombre de celles qui vivent encore.
fn prune_wrappers(vm: &mut Vm) -> usize {
    let entries: Vec<(u32, anatase::WeakObject)> = host(vm).map_or_else(Vec::new, |h| {
        h.wrappers
            .iter()
            .map(|(index, weak)| (*index, *weak))
            .collect()
    });
    let dead: Vec<u32> = entries
        .iter()
        .filter(|(_, weak)| vm.upgrade(*weak).is_none())
        .map(|(index, _)| *index)
        .collect();
    let alive = entries.len() - dead.len();
    if let Some(h) = host(vm) {
        for index in dead {
            h.wrappers.remove(&index);
        }
        // Prochain ménage quand la table aura doublé.
        h.prune_at = alive * 2 + 1024;
    }
    alive
}

/// Vrai si l'enveloppe de `node` ne doit jamais être reprise : un document,
/// ou un élément personnalisé, dont l'enveloppe porte la classe et l'état
/// privé que l'hôte ne saurait pas recréer.
fn keeps_wrapper(doc: &Document, node: NodeId) -> bool {
    match &doc.node(node).data {
        NodeData::Document => true,
        NodeData::Element(element) => {
            element.name.contains('-') || element.attrs.iter().any(|a| a.name == "is")
        }
        _ => false,
    }
}

/// Enveloppe JavaScript du nœud `node` (toujours la même pour un nœud donné).
///
/// L'enveloppe n'est gardée en vie que par ce qui la référence : un script,
/// une table de la liaison, ou une modification qu'un script y a faite
/// (`Vm::root_while_modified`). Sinon le ramasse-miettes la reprend, et la
/// prochaine demande en crée une autre, que rien ne distingue de la première.
fn wrap(vm: &mut Vm, node: NodeId) -> Value {
    let index = u32::try_from(node.index()).unwrap_or(u32::MAX);
    let Some(h) = host(vm) else {
        return Value::Null;
    };
    if let Some(weak) = h.wrappers.get(&index).copied()
        && let Some(id) = vm.upgrade(weak)
    {
        pin(vm, index, id);
        return Value::Object(id);
    }
    let Some(h) = host(vm) else {
        return Value::Null;
    };
    // L'enveloppe prend le prototype de l'interface du nœud.
    let interface = match &h.doc.node(node).data {
        NodeData::Document if h.kinds.get(&index).is_some_and(|k| k.xml_interface) => "XMLDocument",
        NodeData::Document => "Document",
        NodeData::CData(_) => "CDATASection",
        NodeData::ProcessingInstruction { .. } => "ProcessingInstruction",
        NodeData::Attr(_) => "Attr",
        NodeData::Doctype { .. } => "DocumentType",
        NodeData::Element(element) if element.ns == Namespace::Html => "HTMLElement",
        NodeData::Element(_) => "Element",
        NodeData::Text(_) => "Text",
        NodeData::Comment(_) => "Comment",
        NodeData::Fragment => "DocumentFragment",
    };
    // Un élément HTML prend le prototype de l'interface de sa balise.
    // … dans le royaume de son document.
    let owner = if h.doc.is_document(node) {
        node
    } else {
        h.doc.owner(node)
    };
    let realm = u32::try_from(owner.index())
        .ok()
        .and_then(|i| h.doc_realms.get(&i))
        .copied()
        .unwrap_or(0);
    let (protos, tag_protos, node_proto) = match h.parked.get(&realm) {
        Some(parked) if realm != h.realm => (&parked.protos, &parked.tag_protos, parked.node_proto),
        _ => (&h.protos, &h.tag_protos, h.node_proto),
    };
    let by_tag = match &h.doc.node(node).data {
        NodeData::Element(element) if element.ns == Namespace::Html => {
            tag_protos.get(element.name.as_str()).copied()
        }
        _ => None,
    };
    let proto = by_tag
        .or_else(|| protos.get(interface).copied())
        .unwrap_or(node_proto);
    let id = vm.new_host_object(proto, CLASS_NODE, u64::from(index));
    let keep = host(vm).is_some_and(|h| keeps_wrapper(&h.doc, node));
    if keep {
        vm.add_root(Value::Object(id));
    } else {
        vm.root_while_modified(id);
    }
    let weak = vm.downgrade(id);
    if let Some(h) = host(vm) {
        h.wrappers.insert(index, weak);
    }
    pin(vm, index, id);
    Value::Object(id)
}

fn wrap_opt(vm: &mut Vm, node: Option<NodeId>) -> Value {
    node.map_or(Value::Null, |n| wrap(vm, n))
}

/// Liste de nœuds (`NodeList`) : un tableau dont le prototype porte `item`.
fn wrap_all(vm: &mut Vm, nodes: Vec<NodeId>) -> Value {
    wrap_list(vm, nodes, "NodeList")
}

/// Collection d'éléments (`HTMLCollection`) : `item` et `namedItem`.
///
/// Accès nommé (DOM Standard §4.2.10.2) : la collection porte aussi une
/// propriété par identifiant et par nom d'élément HTML, pour le premier
/// élément qui le porte (`document.forms.recherche`).
fn wrap_collection(vm: &mut Vm, nodes: Vec<NodeId>) -> Value {
    let mut names: Vec<(String, NodeId)> = Vec::new();
    if let Some(h) = host(vm) {
        for node in &nodes {
            let Some(element) = h.doc.element(*node) else {
                continue;
            };
            let name = element
                .attr("name")
                .filter(|_| element.ns == rutilium_dom::Namespace::Html);
            for key in [element.id(), name].into_iter().flatten() {
                // Un rang ou un nom déjà pris ne se remplace pas.
                let free = !key.is_empty()
                    && key.parse::<u32>().is_err()
                    && !matches!(key, "length" | "item" | "namedItem")
                    && names.iter().all(|(taken, _)| taken != key);
                if free {
                    names.push((key.to_owned(), *node));
                }
            }
        }
    }
    let list = wrap_list(vm, nodes, "HTMLCollection");
    if let Some(id) = list.as_object() {
        for (name, node) in names {
            let item = wrap(vm, node);
            vm.define_hidden(id, &name, item);
        }
    }
    list
}

fn wrap_list(vm: &mut Vm, nodes: Vec<NodeId>, interface: &str) -> Value {
    let items = nodes.into_iter().map(|n| wrap(vm, n)).collect();
    let list = vm.new_array(items);
    if let (Some(id), Some(proto)) = (
        list.as_object(),
        host(vm).and_then(|h| h.protos.get(interface).copied()),
    ) {
        // Tableau tout juste créé : son prototype se change toujours.
        let _ = vm.set_prototype(id, Some(proto));
    }
    list
}

// ---- Sérialisation et analyse de fragments -------------------------------------

const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

/// Sérialise `node` (et ses descendants) en HTML.
fn serialize(doc: &Document, node: NodeId, out: &mut String) {
    // Parcours itératif : `Some(nœud)` à ouvrir, `None` + nom à fermer.
    let mut stack: Vec<Result<NodeId, String>> = vec![Ok(node)];
    while let Some(item) = stack.pop() {
        let current = match item {
            Ok(n) => n,
            Err(name) => {
                out.push_str("</");
                out.push_str(&name);
                out.push('>');
                continue;
            }
        };
        match &doc.node(current).data {
            NodeData::Text(text) => {
                let raw = doc
                    .node(current)
                    .parent
                    .and_then(|p| doc.element(p))
                    .is_some_and(|e| matches!(e.name.as_str(), "script" | "style"));
                if raw {
                    out.push_str(text)
                } else {
                    escape(text, false, out)
                }
            }
            NodeData::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
            NodeData::CData(text) => escape(text, false, out),
            NodeData::ProcessingInstruction { target, data } => {
                out.push_str("<?");
                out.push_str(target);
                out.push(' ');
                out.push_str(data);
                out.push('>');
            }
            NodeData::Attr(_) => {}
            NodeData::Element(element) => {
                out.push('<');
                out.push_str(&element.name);
                for attr in &element.attrs {
                    out.push(' ');
                    out.push_str(&attr.name);
                    out.push_str("=\"");
                    escape(&attr.value, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID_ELEMENTS.contains(&element.name.as_str()) {
                    continue;
                }
                stack.push(Err(element.name.clone()));
                let children: Vec<NodeId> = doc.children(current).collect();
                stack.extend(children.into_iter().rev().map(Ok));
            }
            NodeData::Document | NodeData::Doctype { .. } | NodeData::Fragment => {
                let children: Vec<NodeId> = doc.children(current).collect();
                stack.extend(children.into_iter().rev().map(Ok));
            }
        }
    }
}

fn inner_html(doc: &Document, node: NodeId) -> String {
    let mut out = String::new();
    for child in doc.children(node) {
        serialize(doc, child, &mut out);
    }
    out
}

/// Parses the markup `html` as the content of `context`, for `innerHTML` and
/// the like; returns the document it is in and the node whose children are
/// the result. What is not an element stands for a `<body>`, except a shadow
/// tree, which stands for its host.
fn parse_markup(doc: &Document, context: NodeId, html: &str) -> (Document, NodeId) {
    let node = doc.shadow_host(context).unwrap_or(context);
    let in_form = std::iter::once(node)
        .chain(doc.ancestors(node))
        .any(|n| doc.element(n).is_some_and(|e| e.is_html("form")));
    let body = ElementData {
        name: "body".to_owned(),
        ns: Namespace::Html,
        prefix: None,
        attrs: Vec::new(),
    };
    let element = doc.element(node).unwrap_or(&body);
    rutilium_html::parse_fragment(html, element, in_form, doc.quirks_mode)
}

/// Remplace les enfants de `node` par le résultat de l'analyse de `html`.
fn set_inner_html(doc: &mut Document, node: NodeId, html: &str) {
    let (fragment, root) = parse_markup(doc, node, html);
    doc.replace_children_with_copies(node, &fragment, root);
}

/// `outerHTML` en écriture : remplace `node` par le résultat de l'analyse
/// de `html`. Sans effet hors d'un parent ; refusé si le parent est un
/// document.
fn set_outer_html(
    doc: &mut Document,
    node: NodeId,
    html: &str,
) -> Result<(), rutilium_dom::DomError> {
    let Some(parent) = doc.outer_replacement_parent(node)? else {
        return Ok(());
    };
    let (fragment, root) = parse_markup(doc, parent, html);
    doc.replace_with_copies(node, &fragment, root)
}

/// Most texts of selectors kept, and the longest one. A script asks the
/// same few of every element (`matches()`, `closest()`).
const KEPT_SELECTORS: usize = 512;
const LONGEST_KEPT_SELECTOR: usize = 2048;

fn selectors(vm: &mut Vm, source: &Value) -> JsResult<std::sync::Arc<Vec<Selector>>> {
    let text = vm.to_string(source)?;
    if let Some(list) = host(vm).and_then(|h| h.selectors.get(&*text)) {
        return Ok(std::sync::Arc::clone(list));
    }
    match parse_selector_list(&tokenize(&text)) {
        Some(list) => {
            let list = std::sync::Arc::new(list);
            if text.len() <= LONGEST_KEPT_SELECTOR
                && let Some(h) = host(vm)
            {
                if h.selectors.len() >= KEPT_SELECTORS {
                    h.selectors.clear();
                }
                h.selectors
                    .insert(text.to_string(), std::sync::Arc::clone(&list));
            }
            Ok(list)
        }
        None => Err(dom_exception(
            vm,
            "SyntaxError",
            &format!("invalid selector: {text}"),
        )),
    }
}

fn is_element(doc: &Document, node: NodeId) -> bool {
    doc.element(node).is_some()
}

fn element_sibling(doc: &Document, node: NodeId, forward: bool) -> Option<NodeId> {
    let step = |n: NodeId| {
        if forward {
            doc.node(n).next_sibling
        } else {
            doc.node(n).prev_sibling
        }
    };
    std::iter::successors(step(node), |n| step(*n)).find(|n| is_element(doc, *n))
}

// ---- Attributs de style et de classe ---------------------------------------------

/// `backgroundColor` → `background-color`.
fn css_name(property: &str) -> String {
    if property.contains('-') {
        return property.to_owned();
    }
    let mut out = String::new();
    // `webkitLineClamp`: `-webkit-line-clamp`.
    if property.starts_with("webkit") {
        out.push('-');
    }
    for c in property.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    match out.as_str() {
        "css-float" => "float".to_owned(),
        // Another name of the same property.
        "-webkit-filter" => "filter".to_owned(),
        _ => out,
    }
}

fn style_declarations(doc: &Document, node: NodeId) -> Vec<(String, String)> {
    let text = doc
        .element(node)
        .and_then(|e| e.attr("style"))
        .unwrap_or("");
    text.split(';')
        .filter_map(|decl| {
            let (name, value) = decl.split_once(':')?;
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
            (!name.is_empty() && !value.is_empty()).then(|| (name, value.to_owned()))
        })
        .collect()
}

fn write_style(doc: &mut Document, node: NodeId, declarations: &[(String, String)]) {
    let text: Vec<String> = declarations
        .iter()
        .map(|(n, v)| format!("{n}: {v}"))
        .collect();
    if text.is_empty() {
        doc.remove_attr(node, "style");
    } else {
        doc.set_attr(node, "style", &text.join("; "));
    }
}

fn set_style_property(vm: &mut Vm, node: NodeId, name: &str, value: &str) {
    let Some(h) = host(vm) else { return };
    let mut declarations = style_declarations(&h.doc, node);
    declarations.retain(|(n, _)| n != name);
    // Une valeur contenant `;` romprait la liste de déclarations.
    if !value.trim().is_empty() && !value.contains(';') {
        declarations.push((name.to_owned(), value.trim().to_owned()));
    }
    write_style(&mut h.doc, node, &declarations);
    h.dirty = true;
}

/// Nœud d'un objet `style` ou `classList`.
fn owner_node(vm: &mut Vm, value: &Value, class: u32) -> Option<NodeId> {
    let (found, data) = vm.host_data(value)?;
    if found != class {
        return None;
    }
    host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)
}

fn style_set_property(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (name, value) = (vm.to_string(&arg(args, 0))?, vm.to_string(&arg(args, 1))?);
    if let Some(node) = owner_node(vm, this, CLASS_STYLE) {
        set_style_property(vm, node, &name.to_ascii_lowercase(), &value);
    }
    Ok(Value::Undefined)
}

fn style_get_property_value(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 0))?.to_ascii_lowercase();
    let Some(node) = owner_node(vm, this, CLASS_STYLE) else {
        return string("");
    };
    let value = host(vm)
        .and_then(|h| {
            style_declarations(&h.doc, node)
                .into_iter()
                .rev()
                .find(|(n, _)| *n == name)
        })
        .map(|(_, v)| v)
        .unwrap_or_default();
    string(&value)
}

fn style_remove_property(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 0))?.to_ascii_lowercase();
    if let Some(node) = owner_node(vm, this, CLASS_STYLE) {
        set_style_property(vm, node, &name, "");
    }
    Ok(Value::Undefined)
}

// ---- Crochets d'accès aux propriétés ---------------------------------------------

/// Attributs reflétés tels quels par une propriété du même nom.
const REFLECTED: &[&str] = &[
    "id",
    "value",
    "type",
    "name",
    "alt",
    "title",
    "placeholder",
    "lang",
    "rel",
    "target",
];

/// `setInterface(object, prototype)`: the prototype of the object's own
/// interface, unlike `Object.setPrototypeOf`, after which what the prototype
/// defines goes before what the host serves.
fn set_interface(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    if let (Value::Object(object), Value::Object(prototype)) = (arg(args, 0), arg(args, 1)) {
        vm.set_prototype(object, Some(prototype))?;
    }
    Ok(Value::Undefined)
}

/// True if the interface of `element` has the reflected attribute `key`. On
/// the others the name is free: a page may keep any value under it, and a
/// component library does (`data`, `value`, `type`…).
///
/// Elements outside HTML keep every name: their interfaces are not told apart
/// here.
fn reflects(element: &rutilium_dom::ElementData, key: &str) -> bool {
    let tags: &[&str] = match key {
        "value" => &[
            "button", "data", "input", "li", "meter", "option", "output", "param", "progress",
            "select", "textarea",
        ],
        "type" => &[
            "a", "button", "embed", "fieldset", "input", "li", "link", "menu", "object", "ol",
            "output", "param", "script", "select", "source", "style", "textarea", "ul",
        ],
        "name" => &[
            "a", "button", "details", "embed", "fieldset", "form", "frame", "iframe", "img",
            "input", "map", "meta", "object", "output", "param", "select", "slot", "textarea",
        ],
        "alt" => &["applet", "area", "img", "input"],
        "placeholder" => &["input", "textarea"],
        "rel" => &["a", "area", "form", "link"],
        "target" => &["a", "area", "base", "form", "link"],
        "href" => &["a", "area", "base", "link"],
        "src" => &[
            "audio", "embed", "frame", "iframe", "img", "input", "script", "source", "track",
            "video",
        ],
        _ => return true,
    };
    element.ns != Namespace::Html || tags.contains(&element.name.as_str())
}

/// `nodeName` de `node` ; `html_document` : son document est un document
/// HTML, où les noms des éléments HTML se lisent en majuscules.
fn node_name(doc: &Document, node: NodeId, html_document: bool) -> String {
    match &doc.node(node).data {
        NodeData::Document => "#document".to_owned(),
        NodeData::Doctype { name, .. } => name.clone(),
        NodeData::Text(_) => "#text".to_owned(),
        NodeData::Comment(_) => "#comment".to_owned(),
        NodeData::Fragment => "#document-fragment".to_owned(),
        NodeData::Element(e) if e.ns == Namespace::Html && html_document => {
            e.qualified().to_ascii_uppercase()
        }
        NodeData::Element(e) => e.qualified().into_owned(),
        NodeData::CData(_) => "#cdata-section".to_owned(),
        NodeData::ProcessingInstruction { target, .. } => target.clone(),
        NodeData::Attr(attr) => attr.qualified(),
    }
}

fn document_title(doc: &Document, document: NodeId) -> String {
    doc.find_html_element(document, "title")
        .map(|n| {
            doc.text_content(n)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// Adresse de base du document (HTML Standard §2.4.1) : le `href` du
/// premier `<base>` qui en porte un, résolu contre l'adresse du document ;
/// à défaut, ou si ce `href` ne se résout pas ou désigne une adresse
/// `data:` ou `javascript:`, l'adresse du document.
///
/// LIMITE : seul le document de la page est consulté, pas ceux des cadres.
fn document_base(doc: &Document, url: &Url) -> String {
    doc.descendants(doc.root())
        .find_map(|node| {
            doc.element(node)
                .filter(|e| e.is_html("base"))
                .and_then(|e| e.attr("href"))
        })
        .and_then(|href| url.join(href).ok())
        .filter(|base| !matches!(base.scheme(), "data" | "javascript"))
        .map_or_else(|| url.as_str().to_owned(), |base| base.as_str().to_owned())
}

fn get_node_property(vm: &mut Vm, data: u64, key: &str) -> Option<JsResult> {
    let h = host(vm)?;
    let node = h.doc.id_from_index(usize::try_from(data).ok()?)?;
    let doc = &h.doc;
    let is_document = doc.is_document(node);
    let html_document = || {
        u32::try_from(doc.owner(node).index())
            .ok()
            .and_then(|owner| h.kinds.get(&owner))
            .is_none_or(|kind| kind.html)
    };
    let links = doc.node(node);
    let (parent, first, last, next, prev) = (
        links.parent,
        links.first_child,
        links.last_child,
        links.next_sibling,
        links.prev_sibling,
    );
    let attr = |name: &str| {
        doc.element(node)
            .and_then(|e| e.attr(name))
            .unwrap_or("")
            .to_owned()
    };
    Some(match key {
        "name" | "nodeName" | "localName" | "prefix" | "namespaceURI" | "value" | "nodeValue"
        | "textContent" | "specified" | "ownerElement"
            if matches!(links.data, NodeData::Attr(_)) =>
        {
            return attrs::property(vm, node, key);
        }
        "attributes" if is_element(doc, node) => {
            return Some(Ok(attrs::named_node_map(vm, node)));
        }
        // État de l'image d'un `<img>` : sa taille propre une fois reçue, et
        // `complete` tant qu'aucun chargement n'est en cours.
        "naturalWidth" | "naturalHeight" | "complete"
            if doc.element(node).is_some_and(|e| e.is_html("img")) =>
        {
            let env = h.layout_env.as_ref();
            Ok(if key == "complete" {
                Value::Bool(env.is_none_or(|env| !env.loading.contains(&node)))
            } else {
                let (width, height) = env
                    .and_then(|env| env.sizes.get(&node).copied())
                    .unwrap_or((0.0, 0.0));
                let side = if key == "naturalWidth" { width } else { height };
                Value::Number(f64::from(side.round()))
            })
        }
        "offsetWidth" | "offsetHeight" | "offsetTop" | "offsetLeft" | "offsetParent"
        | "clientWidth" | "clientHeight" | "clientTop" | "clientLeft" | "scrollWidth"
        | "scrollHeight" | "scrollTop" | "scrollLeft"
            if is_element(doc, node) =>
        {
            return geometry::property(vm, node, key);
        }
        "nodeType" => Ok(Value::Number(match &links.data {
            NodeData::Attr(_) => 2.0,
            NodeData::Element(_) => 1.0,
            NodeData::Text(_) => 3.0,
            NodeData::Comment(_) => 8.0,
            NodeData::CData(_) => 4.0,
            NodeData::ProcessingInstruction { .. } => 7.0,
            NodeData::Document => 9.0,
            NodeData::Doctype { .. } => 10.0,
            NodeData::Fragment => 11.0,
        })),
        "nodeName" => string(&node_name(doc, node, html_document())),
        "tagName" if is_element(doc, node) => string(&node_name(doc, node, html_document())),
        "localName" if is_element(doc, node) => {
            string(doc.element(node).map_or("", |e| e.name.as_str()))
        }
        "textContent" | "innerText" => match &links.data {
            NodeData::Document | NodeData::Doctype { .. } => Ok(Value::Null),
            NodeData::Comment(t) | NodeData::ProcessingInstruction { data: t, .. } => string(t),
            _ => string(&doc.text_content(node)),
        },
        "nodeValue" | "data" => match doc.character_data(node) {
            Some(t) => string(t),
            None if key == "data" => return None,
            None => Ok(Value::Null),
        },
        "target" => match &links.data {
            NodeData::ProcessingInstruction { target, .. } => string(target),
            _ => return None,
        },
        "implementation" if is_document => {
            return Some(Ok(documents::implementation(vm, node)));
        }
        "innerHTML" => string(&inner_html(doc, node)),
        "outerHTML" => {
            let mut out = String::new();
            serialize(doc, node, &mut out);
            string(&out)
        }
        "className" => string(&attr("class")),
        "href" | "src" if doc.element(node).is_some_and(|e| reflects(e, key)) => {
            let raw = attr(key);
            // Comme dans un navigateur, la propriété donne l'adresse absolue,
            // résolue contre l'adresse de base du document (`<base href>`).
            if raw.is_empty() {
                string(&raw)
            } else {
                let version = doc.version();
                let base = match &h.base_cache {
                    Some((known, base)) if *known == version => base.clone(),
                    _ => {
                        let base = document_base(doc, &h.url);
                        h.base_cache = Some((version, base.clone()));
                        base
                    }
                };
                let resolved = Url::parse(&base)
                    .ok()
                    .and_then(|base| base.join(&raw).ok())
                    .map_or(raw, String::from);
                string(&resolved)
            }
        }
        "hidden" if is_element(doc, node) => Ok(Value::Bool(
            doc.element(node).is_some_and(|e| e.has_attr("hidden")),
        )),
        // `value` d'une liste ou d'une zone de texte : voir `elements.js`.
        "value" if doc.element(node).is_some_and(has_own_value) => {
            return None;
        }
        name if REFLECTED.contains(&name)
            && doc.element(node).is_some_and(|e| reflects(e, name)) =>
        {
            string(&attr(name))
        }
        "childElementCount" => Ok(number(
            doc.children(node).filter(|c| is_element(doc, *c)).count(),
        )),
        "isConnected" => Ok(Value::Bool(doc.is_document(doc.composed_root(node)))),
        "parentNode" => return Some(Ok(wrap_opt(vm, parent))),
        "parentElement" => {
            let parent = parent.filter(|p| is_element(doc, *p));
            return Some(Ok(wrap_opt(vm, parent)));
        }
        "firstChild" => return Some(Ok(wrap_opt(vm, first))),
        "lastChild" => return Some(Ok(wrap_opt(vm, last))),
        "nextSibling" => return Some(Ok(wrap_opt(vm, next))),
        "previousSibling" => return Some(Ok(wrap_opt(vm, prev))),
        "firstElementChild" => {
            let found = doc.children(node).find(|c| is_element(doc, *c));
            return Some(Ok(wrap_opt(vm, found)));
        }
        "lastElementChild" => {
            let found = doc.children(node).filter(|c| is_element(doc, *c)).last();
            return Some(Ok(wrap_opt(vm, found)));
        }
        "nextElementSibling" => {
            let found = element_sibling(doc, node, true);
            return Some(Ok(wrap_opt(vm, found)));
        }
        "previousElementSibling" => {
            let found = element_sibling(doc, node, false);
            return Some(Ok(wrap_opt(vm, found)));
        }
        "children" => return Some(lists::same_object(vm, node, true)),
        "dataset" if is_element(doc, node) => {
            let proto = h.dataset_proto;
            return Some(Ok(Value::Object(vm.new_host_object(
                proto,
                CLASS_DATASET,
                data,
            ))));
        }
        "childNodes" => return Some(lists::same_object(vm, node, false)),
        "ownerDocument" => {
            let root = doc.owner(node);
            return Some(Ok(if is_document {
                Value::Null
            } else {
                wrap(vm, root)
            }));
        }
        "style" if is_element(doc, node) => {
            let proto = h.style_proto;
            return Some(Ok(Value::Object(vm.new_host_object(
                proto,
                CLASS_STYLE,
                data,
            ))));
        }
        "classList" if is_element(doc, node) => {
            return Some(Ok(tokens::token_list(vm, node, tokens::CLASS)));
        }
        "relList"
            if doc.element(node).is_some_and(|e| {
                e.is_html("link") || e.is_html("a") || e.is_html("area") || e.is_html("form")
            }) =>
        {
            return Some(Ok(tokens::token_list(vm, node, tokens::REL)));
        }
        "sandbox" if doc.element(node).is_some_and(|e| e.is_html("iframe")) => {
            return Some(Ok(tokens::token_list(vm, node, tokens::SANDBOX)));
        }
        "body" | "head" if is_document => {
            let found = doc.find_html_element(node, key);
            return Some(Ok(wrap_opt(vm, found)));
        }
        "documentElement" if is_document => {
            let found = doc.children(node).find(|c| is_element(doc, *c));
            return Some(Ok(wrap_opt(vm, found)));
        }
        "title" if is_document => string(&document_title(doc, node)),
        "URL" | "documentURI" if is_document => {
            // Le document d'une fenêtre porte son adresse ; les autres sont vides.
            let realm = u32::try_from(data)
                .ok()
                .and_then(|i| h.doc_realms.get(&i))
                .copied()
                .unwrap_or(0);
            let (document, url) = match h.parked.get(&realm) {
                Some(parked) if realm != h.realm => (parked.document, &parked.url),
                _ => (h.document, &h.url),
            };
            string(if document == node {
                url.as_str()
            } else {
                "about:blank"
            })
        }
        "contentWindow" | "contentDocument"
            if doc.element(node).is_some_and(|e| e.is_html("iframe")) =>
        {
            return Some(frames::property(vm, node, key));
        }
        "readyState" if is_document => {
            // Only the document of the page is ever seen loading.
            if node == h.doc.root() {
                string(h.ready_state)
            } else {
                string("complete")
            }
        }
        "baseURI" => {
            let version = h.doc.version();
            let cached = h
                .base_cache
                .as_ref()
                .filter(|(known, _)| *known == version)
                .map(|(_, base)| base.clone());
            let base = cached.unwrap_or_else(|| {
                let base = document_base(&h.doc, &h.url);
                h.base_cache = Some((version, base.clone()));
                base
            });
            return Some(string(&base));
        }
        "length" if doc.character_data(node).is_some() => Ok(number(
            doc.character_data(node)
                .map_or(0, |t| t.encode_utf16().count()),
        )),
        "wholeText" if matches!(links.data, NodeData::Text(_)) => string(&doc.whole_text(node)),
        "characterSet" | "charset" | "inputEncoding" if is_document => string("UTF-8"),
        "compatMode" if is_document => {
            // The mode is that of the page: a document made by a script is
            // never in quirks mode.
            let quirks = node == doc.root() && doc.quirks_mode == rutilium_dom::QuirksMode::Quirks;
            string(if quirks { "BackCompat" } else { "CSS1Compat" })
        }
        "contentType" if is_document => string(
            u32::try_from(data)
                .ok()
                .and_then(|i| h.kinds.get(&i))
                .map_or("text/html", |kind| kind.content_type),
        ),
        "referrer" | "dir" if is_document => string(""),
        "cookie" if is_document => {
            // The embedder keeps one cookie string, that of the page: a
            // document of another origin sees none.
            if frames::shares_page_origin(vm, node) {
                string(host(vm).map_or("", |h| h.cookies.as_str()))
            } else {
                string("")
            }
        }
        "designMode" if is_document => string("off"),
        "visibilityState" if is_document => string("visible"),
        "hidden" if is_document => Ok(Value::Bool(false)),
        "domain" if is_document => string(h.url.host_str().unwrap_or("")),
        "currentScript" if is_document => {
            // Only a script of this very document: the page and its frames
            // share the tree of nodes.
            let current = h.current_script.filter(|script| {
                let root = doc.ancestors(*script).last().unwrap_or(*script);
                root == node
                    || (root != doc.root() && !h.frames.values().any(|f| f.document == root))
            });
            return Some(Ok(match current {
                Some(script) => wrap(vm, script),
                None => Value::Null,
            }));
        }
        "defaultView" if is_document => {
            // Un document créé par un script (`createHTMLDocument`,
            // `new Document()`, `DOMParser`) n'a pas de fenêtre.
            let scripted = u32::try_from(data)
                .is_ok_and(|index| h.kinds.get(&index).is_some_and(|kind| !kind.windowed));
            return Some(Ok(if scripted {
                Value::Null
            } else {
                Value::Object(vm.global())
            }));
        }
        "doctype" if is_document => {
            let found = doc
                .children(node)
                .find(|c| matches!(doc.node(*c).data, NodeData::Doctype { .. }));
            return Some(Ok(wrap_opt(vm, found)));
        }
        "forms" | "images" | "links" | "scripts" | "embeds" | "plugins" if is_document => {
            let wanted: &[&str] = match key {
                "forms" => &["form"],
                "images" => &["img"],
                "links" => &["a", "area"],
                "scripts" => &["script"],
                _ => &["embed"],
            };
            let nodes: Vec<NodeId> = doc
                .descendants(node)
                .filter(|n| {
                    doc.element(*n).is_some_and(|e| {
                        wanted.iter().any(|name| e.is_html(name))
                            // `links` ne retient que les éléments munis de `href`.
                            && (key != "links" || e.has_attr("href"))
                    })
                })
                .collect();
            return Some(Ok(wrap_collection(vm, nodes)));
        }
        "name" | "publicId" | "systemId" if matches!(links.data, NodeData::Doctype { .. }) => {
            match &links.data {
                NodeData::Doctype {
                    name,
                    public_id,
                    system_id,
                } => string(match key {
                    "name" => name,
                    "publicId" => public_id,
                    _ => system_id,
                }),
                _ => return None,
            }
        }
        "namespaceURI" if is_element(doc, node) => Ok(doc
            .element(node)
            .and_then(|e| doc.namespace_uri(e.ns))
            .map_or(Value::Null, Value::string)),
        "prefix" if is_element(doc, node) => Ok(doc
            .element(node)
            .and_then(|e| e.prefix.as_deref())
            .map_or(Value::Null, Value::string)),
        "slot" | "dir" | "accessKey" | "nonce" if is_element(doc, node) => {
            string(&attr(&key.to_ascii_lowercase()))
        }
        "draggable" | "inert" | "autofocus" if is_element(doc, node) => {
            Ok(Value::Bool(doc.element(node).is_some_and(|e| match key {
                "draggable" => e.attr("draggable") == Some("true"),
                _ => e.has_attr(key),
            })))
        }
        "spellcheck" | "translate" if is_element(doc, node) => {
            Ok(Value::Bool(!doc.element(node).is_some_and(|e| {
                matches!(e.attr(key), Some("false" | "no"))
            })))
        }
        "tabIndex" if is_element(doc, node) => Ok(Value::Number(
            doc.element(node)
                .and_then(|e| e.attr("tabindex"))
                .and_then(|v| v.trim().parse::<f64>().ok())
                .unwrap_or(-1.0),
        )),
        "outerText" if is_element(doc, node) => string(&doc.text_content(node)),
        "accessKeyLabel" if is_element(doc, node) => string(""),
        _ => return None,
    })
}

fn set_node_property(vm: &mut Vm, data: u64, key: &str, value: &Value) -> Option<JsResult<()>> {
    let node = host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)?;
    // Valeur d'un nœud d'attribut.
    if matches!(key, "value" | "nodeValue" | "textContent")
        && host(vm)?.doc.attr_data(node).is_some()
    {
        let text = match value {
            Value::Null if key != "value" => String::new(),
            other => match vm.to_string(other) {
                Ok(text) => text.to_string(),
                Err(thrown) => return Some(Err(thrown)),
            },
        };
        let h = host(vm)?;
        h.doc.set_attr_value(node, &text);
        h.dirty = true;
        return Some(Ok(()));
    }
    if matches!(key, "scrollTop" | "scrollLeft") && host(vm)?.doc.element(node).is_some() {
        return Some(geometry::set_scroll_property(vm, node, key, value));
    }
    // `value` d'une liste ou d'une zone de texte : voir `elements.js`.
    if key == "value" && host(vm)?.doc.element(node).is_some_and(has_own_value) {
        return None;
    }
    // `document.cookie = "nom=valeur; …"` : l'embarqueur tient le pot.
    if key == "cookie" && host(vm)?.doc.is_document(node) {
        let text = match vm.to_string(value) {
            Ok(text) => text.to_string(),
            Err(thrown) => return Some(Err(thrown)),
        };
        // A document of another origin than the page has no cookies yet:
        // its writes would land in the page's.
        if !frames::shares_page_origin(vm, node) {
            return Some(Ok(()));
        }
        let h = host(vm)?;
        note_cookie_write(&mut h.cookies, &text);
        if h.cookie_writes.len() < MAX_COOKIE_WRITES {
            h.cookie_writes.push(text);
        }
        return Some(Ok(()));
    }
    // `frame.sandbox = "…"` writes the attribute (PutForwards=value).
    let is_frame = |e: &rutilium_dom::ElementData| e.is_html("iframe");
    if key == "sandbox" && host(vm)?.doc.element(node).is_some_and(is_frame) {
        let tokens = match vm.to_string(value) {
            Ok(tokens) => tokens,
            Err(thrown) => return Some(Err(thrown)),
        };
        let h = host(vm)?;
        h.doc.set_attr(node, "sandbox", &tokens);
        h.dirty = true;
        return Some(Ok(()));
    }
    let is_text_key = matches!(
        key,
        "textContent"
            | "innerText"
            | "innerHTML"
            | "outerHTML"
            | "style"
            | "nodeValue"
            | "data"
            | "className"
            | "href"
            | "src"
    ) || REFLECTED.contains(&key);
    if !is_text_key && key != "hidden" {
        return None;
    }
    // A name that the interface of the node does not have is free: the value
    // stays an ordinary property, whatever it is.
    let doc = &host(vm)?.doc;
    let served = match (key, doc.element(node)) {
        ("data", _) => doc.character_data(node).is_some(),
        (_, Some(element)) => reflects(element, key),
        _ => true,
    };
    if !served {
        return None;
    }
    let text = match vm.to_string(value) {
        Ok(text) => text,
        Err(thrown) => return Some(Err(thrown)),
    };
    // `null` vaut la chaîne vide pour le contenu textuel.
    let text: String = if (matches!(value, Value::Null)
        && matches!(key, "textContent" | "nodeValue" | "data"))
        || (matches!(value, Value::Undefined) && matches!(key, "textContent" | "nodeValue"))
    {
        String::new()
    } else {
        text.to_string()
    };
    let truthy = value.truthy();
    let h = host(vm)?;
    let doc = &mut h.doc;
    let is_document = doc.is_document(node);
    match key {
        "textContent" | "innerText" => doc.set_text_content(node, &text),
        "nodeValue" | "data" => doc.set_node_value(node, &text),
        "innerHTML" if !is_document => {
            set_inner_html(doc, node, &text);
            let read: Vec<NodeId> = doc.children(node).collect();
            scripts::note_read(h, &read);
        }
        "outerHTML" if !is_document => {
            let parent = doc.node(node).parent;
            let before: std::collections::HashSet<NodeId> =
                parent.into_iter().flat_map(|p| doc.children(p)).collect();
            if let Err(error) = set_outer_html(doc, node, &text) {
                return Some(dom_result(vm, Err(error)));
            }
            let mut read: Vec<NodeId> = parent.map_or(Vec::new(), |p| doc.children(p).collect());
            read.retain(|child| !before.contains(child));
            scripts::note_read(h, &read);
        }
        "className" => doc.set_attr(node, "class", &text),
        // `element.style = "…"` écrit l'attribut `style` (PutForwards=cssText).
        "style" if doc.element(node).is_some() => doc.set_attr(node, "style", &text),
        "title" if is_document => {
            // HTML Standard §3.1.6: without a title element one is created
            // in the head; without a head the write does nothing.
            let title = doc.find_html_element(node, "title").or_else(|| {
                let head = doc.find_html_element(node, "head")?;
                let title = doc.create_element("title", Namespace::Html, Vec::new());
                doc.insert_before(head, title, None);
                Some(title)
            });
            if let Some(title) = title {
                doc.remove_children(title);
                doc.insert_text(title, None, &text);
            }
        }
        "hidden" => {
            if truthy {
                doc.set_attr(node, "hidden", "");
            } else {
                doc.remove_attr(node, "hidden");
            }
        }
        name => doc.set_attr(node, name, &text),
    }
    h.dirty = true;
    // Un script relié au document qui reçoit son texte s'exécute aussitôt.
    if matches!(key, "textContent" | "innerText")
        && h.doc.element(node).is_some_and(|e| e.is_html("script"))
    {
        scripts::run_inserted(vm, &[node]);
    }
    Some(Ok(()))
}

/// Slot of the global object that keeps the `components.js` function which
/// installs the accessors, until it has run.
const ACCESSORS: &str = "fenêtre.accesseurs";

/// Installs the attribute accessors on the prototypes of the current
/// window, once: at its first task, when `document` exists.
fn install_accessors(vm: &mut Vm) {
    let global = vm.global();
    let Some(install) = vm
        .slot(global, ACCESSORS)
        .filter(|f| f.as_object().is_some())
    else {
        return;
    };
    vm.set_slot(global, ACCESSORS, Value::Undefined);
    if let Err(thrown) = vm.call(&install, &Value::Undefined, &[]) {
        report(vm, &thrown);
    }
    // The probes read `baseURI` before a frame's window was attached to its
    // parent: the cached answer no longer holds.
    if let Some(h) = host(vm) {
        h.base_cache = None;
    }
}

// ---- IDL attributes seen as prototype accessors -------------------------------------
//
// A node's attributes (`firstChild`, `textContent`…) are served by the hooks
// below, on the object itself. A page may also ask for them through their
// descriptor (`Object.getOwnPropertyDescriptor(Node.prototype,
// "firstChild").get`): `components.js` therefore installs accessors on the
// prototypes, which go through these three functions.

/// Class and data of the node `receiver`, or the error of an accessor called
/// on something that is not a node.
fn attribute_receiver(vm: &mut Vm, receiver: &Value) -> JsResult<(u32, u64)> {
    match vm.host_data(receiver) {
        Some((CLASS_NODE, data)) => Ok((CLASS_NODE, data)),
        _ => Err(vm.error(
            "TypeError",
            "illegal invocation: the receiver is not a node",
        )),
    }
}

/// `hostServes(node, name)`: true if the read hook serves `name` for this
/// node.
fn attribute_served(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 1))?;
    let Some((class, data)) = vm.host_data(&arg(args, 0)) else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(host_get(vm, class, data, &name).is_some()))
}

/// `hostGet(node, name)`: the value the read hook serves.
fn attribute_get(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 1))?;
    let (class, data) = attribute_receiver(vm, &arg(args, 0))?;
    host_get(vm, class, data, &name).unwrap_or(Ok(Value::Undefined))
}

/// `hostSet(node, name, value)`: writes through the write hook; returns
/// false if it does not serve this name.
fn attribute_set(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 1))?;
    let (class, data) = attribute_receiver(vm, &arg(args, 0))?;
    match host_set(vm, class, data, &name, &arg(args, 2)) {
        Some(outcome) => outcome.map(|()| Value::Bool(true)),
        None => Ok(Value::Bool(false)),
    }
}

fn host_get(vm: &mut Vm, class: u32, data: u64, key: &str) -> Option<JsResult> {
    match class {
        CLASS_NODE => get_node_property(vm, data, key),
        CLASS_STYLE => {
            let h = host(vm)?;
            let node = h.doc.id_from_index(usize::try_from(data).ok()?)?;
            if key == "cssText" {
                return Some(string(
                    h.doc
                        .element(node)
                        .and_then(|e| e.attr("style"))
                        .unwrap_or(""),
                ));
            }
            // Les méthodes (`setProperty`…) vivent sur le prototype.
            if matches!(
                key,
                "setProperty"
                    | "getPropertyValue"
                    | "removeProperty"
                    | "item"
                    | "constructor"
                    | "toString"
                    | "valueOf"
            ) {
                return None;
            }
            // Énumération : les propriétés déclarées, dans l'ordre, sans doublon.
            if key == "length" || key.parse::<usize>().is_ok() {
                let mut names: Vec<String> = Vec::new();
                for (name, _) in style_declarations(&h.doc, node) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                return match key.parse::<usize>() {
                    Ok(rank) => names.get(rank).map(|name| string(name)),
                    Err(_) => Some(Ok(number(names.len()))),
                };
            }
            let name = css_name(key);
            let value = style_declarations(&h.doc, node)
                .into_iter()
                .rev()
                .find(|(n, _)| *n == name);
            Some(string(&value.map(|(_, v)| v).unwrap_or_default()))
        }
        CLASS_LIST => tokens::property(vm, data, key),
        CLASS_RANGE => range::property(vm, data, key),
        CLASS_ATTRS => attrs::map_property(vm, data, key),
        CLASS_LIVE => lists::property(vm, data, key),
        CLASS_COMPUTED => geometry::computed_property(vm, data, key),
        CLASS_STORAGE => {
            let area = usize::from(data != 0);
            match key {
                "length" => Some(Ok(storage::length(vm, area))),
                // Les méthodes ne sont jamais masquées par une entrée.
                "getItem" | "setItem" | "removeItem" | "clear" | "key" | "constructor" => None,
                _ => storage::stored(vm, area, key).map(|value| string(&value)),
            }
        }
        CLASS_DATASET => {
            let node = storage::dataset_owner(vm, data)?;
            storage::dataset_get(vm, node, key).map(|value| string(&value))
        }
        _ => None,
    }
}

/// Accès nommé sur un formulaire (HTML Standard §4.10.3) : `form.q` rend le
/// contrôle du formulaire dont l'identifiant ou le nom vaut `q`, à défaut
/// l'image qui le porte ; `form[0]` rend son premier contrôle.
///
/// LIMITES : le premier élément trouvé, jamais une `RadioNodeList` ; une
/// propriété du prototype passe avant (la norme donne la priorité au
/// contrôle) ; l'attribut `form` d'un contrôle placé hors du formulaire et
/// les anciens noms d'un contrôle renommé ne sont pas suivis.
fn form_named(doc: &Document, form: NodeId, key: &str) -> Option<NodeId> {
    const LISTED: [&str; 7] = [
        "button", "fieldset", "input", "object", "output", "select", "textarea",
    ];
    // Éléments de ce formulaire, pas ceux d'un formulaire imbriqué.
    let owned = |node: &NodeId| {
        doc.ancestors(*node)
            .find(|a| doc.element(*a).is_some_and(|e| e.is_html("form")))
            == Some(form)
    };
    let listed = |node: &NodeId| {
        doc.element(*node)
            .is_some_and(|e| LISTED.iter().any(|tag| e.is_html(tag)))
    };
    if let Ok(rank) = key.parse::<usize>() {
        return doc
            .descendants(form)
            .filter(|n| listed(n) && owned(n))
            // Un bouton image ne fait pas partie des contrôles énumérés.
            .filter(|n| {
                doc.element(*n)
                    .is_none_or(|e| !(e.is_html("input") && e.attr("type") == Some("image")))
            })
            .nth(rank);
    }
    let carries = |node: &NodeId| {
        doc.element(*node)
            .is_some_and(|e| e.id() == Some(key) || e.attr("name") == Some(key))
    };
    doc.descendants(form)
        .find(|n| listed(n) && carries(n) && owned(n))
        .or_else(|| {
            doc.descendants(form).find(|n| {
                doc.element(*n).is_some_and(|e| e.is_html("img")) && carries(n) && owned(n)
            })
        })
}

/// Elements that `window.name` and `document.name` find in one document, by
/// name: the first in the order of the tree.
///
/// Scripts often read a property that neither object has, and the answer then
/// takes a walk of the whole page. The list is made at the second question
/// about the same state of the document: a script that asks once between two
/// changes does not pay for it.
#[derive(Default)]
struct NamedElements {
    /// Document and version of the last question.
    asked: Option<(NodeId, u64)>,
    /// True if the two lists hold for `asked`.
    ready: bool,
    window: HashMap<String, NodeId>,
    document: HashMap<String, NodeId>,
    seen: names::SeenNames,
}

/// Which object is asked for a named element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NamedOn {
    Window,
    Document,
}

/// Names under which `on` gives the element `e`.
fn names_on(e: &rutilium_dom::ElementData, on: NamedOn) -> [Option<&str>; 2] {
    let is = |tags: &[&str]| tags.iter().any(|tag| e.is_html(tag));
    let (id, name) = (e.id(), e.attr("name"));
    match on {
        NamedOn::Window => [id, name.filter(|_| is(&["embed", "form", "img", "object"]))],
        NamedOn::Document => [
            id.filter(|_| is(&["object"]) || (name.is_some() && is(&["img"]))),
            name.filter(|_| is(&["embed", "form", "iframe", "img", "object"])),
        ],
    }
}

/// First element of `root` that `on` gives for `name`.
fn named_element(h: &mut DomHost, root: NodeId, on: NamedOn, name: &str) -> Option<NodeId> {
    let (doc, named) = (&h.doc, &mut h.named);
    if !named.seen.may_have(doc, name) {
        return None;
    }
    let state = Some((root, doc.version()));
    if named.asked != state {
        named.asked = state;
        named.ready = false;
        return doc.descendants(root).find(|node| {
            doc.element(*node)
                .is_some_and(|e| names_on(e, on).contains(&Some(name)))
        });
    }
    if !named.ready {
        named.window.clear();
        named.document.clear();
        for node in doc.descendants(root) {
            let Some(e) = doc.element(node) else { continue };
            for (on, list) in [
                (NamedOn::Window, &mut named.window),
                (NamedOn::Document, &mut named.document),
            ] {
                for name in names_on(e, on).into_iter().flatten() {
                    if !list.contains_key(name) {
                        list.insert(name.to_owned(), node);
                    }
                }
            }
        }
        named.ready = true;
    }
    let list = match on {
        NamedOn::Window => &named.window,
        NamedOn::Document => &named.document,
    };
    list.get(name).copied()
}

/// Accès nommé sur `window` (HTML Standard §7.2.2.3) : une variable globale
/// inconnue désigne l'élément du document qui porte cet identifiant, ou
/// l'élément `embed`, `form`, `img` ou `object` qui porte ce nom.
fn named_global(vm: &mut Vm, name: &str) -> Option<Value> {
    if name.is_empty() {
        return None;
    }
    let h = host(vm)?;
    let found = named_element(h, h.document, NamedOn::Window, name)?;
    Some(wrap(vm, found))
}

/// `cssSupports(propriété, valeur)` : le moteur de style accepte-t-il cette
/// déclaration ?
fn css_supports(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let property = vm.to_string(&arg(args, 0))?;
    let value = vm.to_string(&arg(args, 1))?;
    Ok(Value::Bool(brookite::supports(&property, &value)))
}

/// Nombre maximal d'écritures de cookies gardées entre deux relevés.
const MAX_COOKIE_WRITES: usize = 1000;

/// Reporte dans `view` (le texte de `document.cookie`) l'écriture `text`,
/// en attendant que l'embarqueur rende la vue exacte de son pot : le nom
/// prend sa nouvelle valeur, ou disparaît si l'écriture le périme.
fn note_cookie_write(view: &mut String, text: &str) {
    let mut parts = text.split(';');
    let pair = parts.next().unwrap_or("").trim();
    let (name, value) = match pair.split_once('=') {
        Some((name, value)) => (name.trim(), value.trim()),
        None => ("", pair),
    };
    let mut expired = false;
    for attribute in parts {
        let (key, setting) = match attribute.split_once('=') {
            Some((key, setting)) => (key.trim().to_ascii_lowercase(), setting.trim()),
            None => (attribute.trim().to_ascii_lowercase(), ""),
        };
        match key.as_str() {
            // Un script ne pose pas de cookie `HttpOnly`.
            "httponly" => return,
            "max-age" => expired = setting.parse::<i64>().is_ok_and(|seconds| seconds <= 0),
            _ => {}
        }
    }
    if name.is_empty() && value.is_empty() {
        return;
    }
    let mut kept: Vec<String> = view
        .split("; ")
        .filter(|entry| !entry.is_empty())
        .filter(|entry| entry.split_once('=').map_or("", |(n, _)| n) != name)
        .map(str::to_owned)
        .collect();
    if !expired {
        kept.push(if name.is_empty() {
            value.to_owned()
        } else {
            format!("{name}={value}")
        });
    }
    *view = kept.join("; ");
}

/// Clés propres que l'objet hôte ajoute aux siennes.
fn host_keys(vm: &mut Vm, class: u32, data: u64) -> Vec<String> {
    match class {
        CLASS_LIVE => lists::keys(vm, data),
        CLASS_LIST => tokens::keys(vm, data),
        CLASS_ATTRS => attrs::map_keys(vm, data),
        CLASS_DATASET => storage::dataset_keys(vm, data),
        _ => Vec::new(),
    }
}

/// Statut de la clé `key` : les rangs et les noms d'une collection sont
/// tenus par l'hôte.
fn host_policy(vm: &mut Vm, class: u32, data: u64, key: &str) -> HostKey {
    match class {
        CLASS_LIVE => lists::policy(vm, data, key),
        CLASS_ATTRS => attrs::map_policy(vm, data, key),
        _ => HostKey::Ordinary,
    }
}

/// `delete objet[key]` : refusé pour ce qu'une collection tient ; retire
/// l'attribut `data-*` pour un `dataset`.
fn host_delete(vm: &mut Vm, class: u32, data: u64, key: &str) -> Option<bool> {
    match class {
        CLASS_LIVE | CLASS_ATTRS => match host_policy(vm, class, data, key) {
            HostKey::Ordinary => None,
            HostKey::Fixed { .. } => Some(false),
            HostKey::Reserved => Some(true),
        },
        CLASS_DATASET => {
            let node = storage::dataset_owner(vm, data)?;
            storage::dataset_get(vm, node, key)?;
            let h = host(vm)?;
            h.doc.remove_attr(node, &storage::data_attribute(key));
            h.dirty = true;
            Some(true)
        }
        _ => None,
    }
}

/// Accès nommé sur un document (HTML Standard §3.1.6) : `document.nom`
/// désigne l'élément `embed`, `form`, `iframe`, `img` ou `object` de ce
/// nom, ou l'`object` (ou l'`img` nommée) de cet identifiant.
///
/// LIMITES : le premier élément trouvé, jamais une collection ; une
/// propriété du prototype de `Document` passe avant.
fn host_missing(vm: &mut Vm, class: u32, data: u64, key: &str) -> Option<Value> {
    if class != CLASS_NODE || key.is_empty() {
        return None;
    }
    let h = host(vm)?;
    let doc = &h.doc;
    let node = doc.id_from_index(usize::try_from(data).ok()?)?;
    if doc.element(node).is_some_and(|e| e.is_html("form")) {
        let found = form_named(doc, node, key)?;
        return Some(wrap(vm, found));
    }
    if !doc.is_document(node) {
        return None;
    }
    let found = named_element(h, node, NamedOn::Document, key)?;
    Some(wrap(vm, found))
}

/// Elements whose `value` is not the text of their attribute: their
/// interface in `elements.js` defines it (a number, or the content).
fn has_own_value(element: &rutilium_dom::ElementData) -> bool {
    ["select", "textarea", "progress", "meter", "output"]
        .iter()
        .any(|name| element.is_html(name))
}

/// Classes dont une propriété posée par un script masque le nom que la
/// collection servirait.
fn host_own_first(class: u32) -> bool {
    matches!(class, CLASS_LIVE | CLASS_ATTRS)
}

/// The nodes of a live collection, for who reads all of them.
fn host_items(vm: &mut Vm, class: u32, data: u64) -> Option<Vec<Value>> {
    (class == CLASS_LIVE).then(|| lists::items(vm, data))?
}

fn host_set(vm: &mut Vm, class: u32, data: u64, key: &str, value: &Value) -> Option<JsResult<()>> {
    // Une écriture (`id`, `innerHTML`, `classList.value`…) est une
    // opération `[CEReactions]`.
    reactions::with_queue(vm, |vm| host_set_inner(vm, class, data, key, value))
}

fn host_set_inner(
    vm: &mut Vm,
    class: u32,
    data: u64,
    key: &str,
    value: &Value,
) -> Option<JsResult<()>> {
    match class {
        CLASS_NODE => set_node_property(vm, data, key, value),
        CLASS_STYLE => {
            let text = match vm.to_string(value) {
                Ok(text) => text,
                Err(thrown) => return Some(Err(thrown)),
            };
            let node = host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)?;
            if key == "cssText" {
                let h = host(vm)?;
                h.doc.set_attr(node, "style", &text);
                h.dirty = true;
            } else {
                set_style_property(vm, node, &css_name(key), &text);
            }
            Some(Ok(()))
        }
        CLASS_LIST => tokens::set_property(vm, data, key, value),
        CLASS_STORAGE => {
            let text = match vm.to_string(value) {
                Ok(text) => text,
                Err(thrown) => return Some(Err(thrown)),
            };
            Some(storage::store(vm, usize::from(data != 0), key, &text))
        }
        CLASS_DATASET => {
            let text = match vm.to_string(value) {
                Ok(text) => text,
                Err(thrown) => return Some(Err(thrown)),
            };
            let node = storage::dataset_owner(vm, data)?;
            let h = host(vm)?;
            h.doc.set_attr(node, &storage::data_attribute(key), &text);
            h.dirty = true;
            Some(Ok(()))
        }
        _ => None,
    }
}

// ---- Méthodes des nœuds ------------------------------------------------------------

fn node_arg(vm: &mut Vm, value: &Value) -> JsResult<NodeId> {
    match node_of(vm, value) {
        Some(node) => Ok(node),
        None => Err(vm.error("TypeError", "a DOM node is expected as an argument")),
    }
}

fn matching(vm: &mut Vm, scope: NodeId, list: &[Selector], first_only: bool) -> Vec<NodeId> {
    let Some(h) = host(vm) else { return Vec::new() };
    let doc = &h.doc;
    let mut found = Vec::new();
    for node in doc.descendants(scope) {
        // `:scope` désigne l'élément sur lequel la recherche est lancée.
        let reference = doc.element(scope).map(|_| scope);
        if list.iter().any(|s| s.matches_in(doc, node, reference)) {
            found.push(node);
            if first_only {
                break;
            }
        }
    }
    found
}

fn query_selector(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let scope = this_node(vm, this)?;
    let list = selectors(vm, &arg(args, 0))?;
    let found = matching(vm, scope, &list, true).into_iter().next();
    Ok(wrap_opt(vm, found))
}

fn query_selector_all(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let scope = this_node(vm, this)?;
    let list = selectors(vm, &arg(args, 0))?;
    let found = matching(vm, scope, &list, false);
    Ok(wrap_all(vm, found))
}

fn element_matches(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let list = selectors(vm, &arg(args, 0))?;
    Ok(Value::Bool(host(vm).is_some_and(|h| {
        list.iter().any(|s| s.matches_in(&h.doc, node, Some(node)))
    })))
}

fn closest(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let list = selectors(vm, &arg(args, 0))?;
    let found = host(vm).and_then(|h| {
        let doc = &h.doc;
        std::iter::once(node)
            .chain(doc.ancestors(node))
            .find(|n| list.iter().any(|s| s.matches_in(doc, *n, Some(node))))
    });
    Ok(wrap_opt(vm, found))
}

fn get_element_by_id(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let scope = this_node(vm, this)?;
    let id = vm.to_string(&arg(args, 0))?;
    if id.is_empty() {
        return Ok(Value::Null);
    }
    let found = host(vm).and_then(|h| {
        let doc = &h.doc;
        doc.descendants(scope)
            .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some(&*id)))
    });
    Ok(wrap_opt(vm, found))
}

fn create_element(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let raw = vm.to_string(&arg(args, 0))?.to_string();
    let html = node_of(vm, this).is_none_or(|d| documents::is_html_document(vm, d));
    let name = if html { raw.to_ascii_lowercase() } else { raw };
    let ns = node_of(vm, this).map_or(Namespace::Html, |d| documents::element_namespace(vm, d));
    let created = host(vm).map(|h| h.doc.create_element_checked(&name, ns));
    let node = created.map(|outcome| dom_result(vm, outcome)).transpose()?;
    Ok(documents::created_by(vm, this, node))
}

fn contains(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let other = node_of(vm, &arg(args, 0));
    Ok(Value::Bool(other.is_some_and(|o| {
        host(vm).is_some_and(|h| h.doc.contains(node, o))
    })))
}

// ---- Événements ----------------------------------------------------------------------

/// Nombre de relevés de cadres enchaînés à la fin d'une tâche : le
/// chargement d'un cadre peut en insérer un autre.
const MAX_FRAME_ROUNDS: usize = 16;

/// Écrit `text` dans la console de la page, au niveau « error », sans passer
/// par l'objet `console` que la page peut avoir remplacé.
fn console_line(vm: &mut Vm, text: &str) {
    vm.push_console("error", text.to_owned());
}

/// Signale une exception non rattrapée : événement `error` sur la fenêtre
/// (`window.onerror`), puis console de la page si rien ne l'a annulé.
fn report(vm: &mut Vm, thrown: &Value) {
    let mut message = vm.display(thrown);
    if let Some(site) = vm.throw_site(thrown) {
        message.push_str("\n    at ");
        message.push_str(&site);
    }
    // An exception is an object of the window whose code threw it: it is
    // reported there, never to a window of another origin, which would
    // receive one of that window's objects.
    let current = vm.realm();
    let home = match thrown {
        Value::Object(_) => vm.realm_of(thrown),
        _ => current,
    };
    let foreign = home != current && !frames::same_origin_realms(vm, current, home);
    if foreign {
        vm.set_realm(home);
    }
    // Une interruption (script trop long) n'est pas une exception de la page.
    let hooks = if vm.was_interrupted() {
        None
    } else {
        host(vm).and_then(|h| h.hooks.clone())
    };
    let reported = if let Some(hooks) = hooks
        && let Ok(report) = vm.get(&hooks, "report")
        && report.as_object().is_some()
    {
        vm.call(&report, &hooks, &[thrown.clone(), Value::string(&message)])
            .is_ok()
    } else {
        false
    };
    if foreign {
        vm.set_realm(current);
    }
    if reported {
        // La page a reçu l'exception (`window.onerror`) et peut l'avoir
        // tue : le diagnostic la montre quand même.
        if crate::diagnostics() {
            console_line(vm, &format!("Exception reported to the page: {message}"));
        }
        return;
    }
    let console = Value::Object(vm.global());
    if let Ok(console) = vm.get(&console, "console")
        && let Ok(error) = vm.get(&console, "error")
    {
        let _ = vm.call(
            &error,
            &console,
            &[Value::string(&format!("Uncaught exception: {message}"))],
        );
    }
}

/// Octets aléatoires tirés de la source du système, pour `crypto` : un
/// tableau de `n` nombres de 0 à 255 (`n` borné à 65 536).
fn random_bytes(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let wanted = vm.to_number(&arg(args, 0))?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "valeur bornée juste avant"
    )]
    let count = if wanted.is_finite() {
        wanted.clamp(0.0, 65_536.0) as usize
    } else {
        0
    };
    let mut bytes = vec![0u8; count];
    if getrandom::fill(&mut bytes).is_err() {
        return Err(vm.error("Error", "the system random source is unavailable"));
    }
    let items = bytes
        .into_iter()
        .map(|byte| Value::Number(f64::from(byte)))
        .collect();
    Ok(vm.new_array(items))
}

/// Distribue `click` sur `node`, entouré des fonctions d'activation (case
/// cochée, bouton radio, envoi de formulaire). Renvoie `true` si un script
/// a annulé l'action par défaut.
/// Distribue l'événement de souris `kind` sur `target` (le document à
/// défaut). `related` : l'élément quitté ou rejoint ; `delta` : le
/// défilement demandé par la molette. Renvoie `true` si un script a annulé
/// l'action par défaut.
fn fire_mouse(
    vm: &mut Vm,
    kind: &str,
    target: Option<NodeId>,
    related: Option<NodeId>,
    input: &crate::MouseInput,
    delta: (f32, f32),
    cancelable: bool,
) -> bool {
    fire_mouse_as(vm, kind, target, related, input, delta, cancelable, true)
}

/// Comme [`fire_mouse`] ; `trusted` : faux quand l'événement vient d'un
/// script (`element.click()`), qui ne doit pas passer pour un geste de
/// l'utilisateur (`isTrusted`).
#[allow(clippy::too_many_arguments)]
fn fire_mouse_as(
    vm: &mut Vm,
    kind: &str,
    target: Option<NodeId>,
    related: Option<NodeId>,
    input: &crate::MouseInput,
    delta: (f32, f32),
    cancelable: bool,
    trusted: bool,
) -> bool {
    let Some(hooks) = host(vm).and_then(|h| h.hooks.clone()) else {
        return false;
    };
    let related = wrap_opt(vm, related);
    let args = [
        Value::string(kind),
        Value::Number(f64::from(input.x)),
        Value::Number(f64::from(input.y)),
        Value::Number(f64::from(input.button)),
        Value::Number(f64::from(input.buttons)),
        Value::Number(f64::from(input.detail)),
        Value::Bool(input.ctrl),
        Value::Bool(input.shift),
        Value::Bool(input.alt),
        Value::Bool(input.meta),
        related,
        Value::Number(f64::from(delta.0)),
        Value::Number(f64::from(delta.1)),
        Value::Bool(cancelable),
    ];
    match vm
        .get(&hooks, "mouse")
        .and_then(|f| vm.call(&f, &hooks, &args))
    {
        Ok(event) => {
            let document = host(vm).map(|h| h.doc.root());
            events::fire_built(vm, target.or(document), &event, trusted)
        }
        Err(thrown) => {
            report(vm, &thrown);
            false
        }
    }
}

/// Clic sur `node` : `pointer` décrit le pointeur pour un clic de
/// l'utilisateur ; sans lui (`element.click()`, touche Entrée) l'événement
/// porte des coordonnées nulles. `trusted` : vrai si le clic vient du
/// navigateur (souris, clavier), faux s'il vient d'un script.
fn activate(vm: &mut Vm, node: NodeId, pointer: Option<&crate::MouseInput>, trusted: bool) -> bool {
    with_activation(vm, node, trusted, |vm| {
        fire_mouse_as(
            vm,
            "click",
            Some(node),
            None,
            pointer.unwrap_or(&crate::MouseInput::default()),
            (0.0, 0.0),
            true,
            trusted,
        )
    })
}

/// Runs `dispatch`, which dispatches a click on `node` and says whether it
/// was canceled, between the activation steps (HTML Standard, activation
/// behavior): a checkbox or radio button changes state before the
/// listeners run, and afterwards the change is undone if the event was
/// canceled, or announced, or the form is submitted. `trusted`: the click is
/// one of the user.
fn with_activation(
    vm: &mut Vm,
    node: NodeId,
    trusted: bool,
    dispatch: impl FnOnce(&mut Vm) -> bool,
) -> bool {
    let activation = host(vm).and_then(|h| h.activation.clone());
    let target = wrap(vm, node);
    let hook = |vm: &mut Vm, name: &str, args: &[Value]| {
        let hooks = activation.clone()?;
        match vm.get(&hooks, name).and_then(|f| vm.call(&f, &hooks, args)) {
            Ok(value) => Some(value),
            Err(thrown) => {
                report(vm, &thrown);
                None
            }
        }
    };
    let state = hook(vm, "before", &[target]).unwrap_or(Value::Null);
    // The activation state lives for the whole dispatch: listeners and
    // their microtasks can trigger the garbage collector.
    vm.add_root(state.clone());
    let prevented = dispatch(vm);
    let after = [state.clone(), Value::Bool(prevented), Value::Bool(trusted)];
    hook(vm, "after", &after);
    vm.remove_root(&state);
    prevented
}

/// Has a `toggle` event sent to each `<details>` element that opened or closed
/// since the last call.
fn announce_toggled(vm: &mut Vm) {
    let Some(h) = host(vm).filter(|h| h.doc.has_toggled()) else {
        return;
    };
    let toggled = h.doc.take_toggled();
    let Some(hooks) = h.activation.clone() else {
        return;
    };
    for rutilium_dom::Toggled { node, open } in toggled {
        let details = wrap(vm, node);
        let called = vm
            .get(&hooks, "detailsToggled")
            .and_then(|f| vm.call(&f, &hooks, &[details, Value::Bool(open)]));
        if let Err(thrown) = called {
            report(vm, &thrown);
        }
    }
}

/// True if `event`, about to be dispatched by a script, is an activation
/// event: a `MouseEvent` of type `click` (DOM Standard §2.9).
fn is_activation_event(vm: &mut Vm, event: &Value, target: &Value) -> bool {
    let Some(hooks) = host(vm).and_then(|h| h.activation.clone()) else {
        return false;
    };
    vm.get(&hooks, "isActivation")
        .and_then(|f| vm.call(&f, &hooks, &[event.clone(), target.clone()]))
        .is_ok_and(|v| v.truthy())
}

fn element_click(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let disabled = host(vm).and_then(|h| h.doc.element(node)).is_some_and(|e| {
        let controls = ["button", "input", "select", "textarea"];
        e.has_attr("disabled") && controls.iter().any(|name| e.is_html(name))
    });
    if disabled {
        return Ok(Value::Undefined);
    }
    // Comme un clic de l'utilisateur : la case se coche, le bouton envoie.
    // Mais l'événement vient d'un script : il n'est pas « de confiance ».
    let link = link_around(vm, node);
    if !activate(vm, node, None, false) {
        follow_link(vm, link)?;
    }
    Ok(Value::Undefined)
}

/// `clickAsBrowser(élément)` des interfaces d'éléments : le clic que le
/// navigateur émet de lui-même (soumission implicite d'un formulaire),
/// « de confiance » à la différence de `element.click()`.
fn click_as_browser(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    if let Some(node) = node_of(vm, &arg(args, 0)) {
        activate(vm, node, None, true);
    }
    Ok(Value::Undefined)
}

// ---- Minuteurs et fenêtre --------------------------------------------------------------

fn add_timer(
    vm: &mut Vm,
    args: &[Value],
    repeat: bool,
    default_delay: f64,
    frame: bool,
) -> JsResult {
    let mut callback = arg(args, 0);
    let mut extra = args.get(2..).unwrap_or(&[]).to_vec();
    if callback.as_object().is_none() {
        // Gestionnaire donné en code (HTML Standard §8.6) : le texte est
        // compilé en fonction globale, sans arguments.
        // LIMITE : une erreur de syntaxe est levée ici, à l'appel, et non
        // signalée à l'échéance.
        let code = vm.to_string(&callback)?;
        let global = Value::Object(vm.global());
        let function = vm.get(&global, "Function")?;
        callback = vm.call(&function, &Value::Undefined, &[Value::string(&code)])?;
        extra.clear();
    }
    let delay = match args.get(1) {
        Some(value) => vm.to_number(value)?,
        None => default_delay,
    };
    // Délai ramené dans [0, un jour] ; NaN compte pour zéro.
    let delay = Duration::from_secs_f64(
        if delay.is_nan() {
            0.0
        } else {
            delay.clamp(0.0, 86_400_000.0)
        } / 1000.0,
    );
    let Some(h) = host(vm) else {
        return Ok(Value::Number(0.0));
    };
    if h.timers.len() >= MAX_TIMERS {
        return Err(vm.error("RangeError", "too many pending timers"));
    }
    h.next_timer = h.next_timer.wrapping_add(1).max(1);
    let id = h.next_timer;
    h.timers.push(Timer {
        id,
        due: h.now() + delay,
        callback: callback.clone(),
        args: extra.clone(),
        repeat: repeat.then(|| delay.max(MIN_INTERVAL)),
        frame,
    });
    vm.add_root(callback);
    for value in extra {
        vm.add_root(value);
    }
    Ok(Value::Number(f64::from(id)))
}

/// Number of the running task, for the setup scripts that tell one task
/// from the next.
#[allow(clippy::cast_precision_loss)]
fn task_serial(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Number(
        host(vm).map_or(0.0, |h| h.task_serial as f64),
    ))
}

fn set_timeout(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    add_timer(vm, args, false, 0.0, false)
}

fn set_interval(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    add_timer(vm, args, true, 0.0, false)
}

fn request_animation_frame(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    add_timer(vm, args.get(..1).unwrap_or(&[]), false, 16.0, true)
}

fn unroot_timer(vm: &mut Vm, timer: &Timer) {
    vm.remove_root(&timer.callback);
    for value in &timer.args {
        vm.remove_root(value);
    }
}

fn clear_timer(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let id = vm.to_number(&arg(args, 0))?;
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    if let Some(index) = h.timers.iter().position(|t| f64::from(t.id) == id) {
        let timer = h.timers.swap_remove(index);
        unroot_timer(vm, &timer);
    }
    Ok(Value::Undefined)
}

/// `encodingName(étiquette)` : nom de l'encodage que désigne l'étiquette
/// (`"latin1"` donne `"windows-1252"`), ou `null` s'il n'est pas pris en
/// charge.
fn encoding_name(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let label = vm.to_string(&arg(args, 0))?;
    // `replacement` ne se choisit pas par script.
    Ok(rutilium_html::encoding::Encoding::for_label(&label)
        .filter(|encoding| !encoding.is_replacement())
        .map_or(Value::Null, |encoding| Value::string(encoding.name())))
}

/// `callerWindow()` : objet global du royaume d'où a été appelée la
/// fonction de script en cours (la fenêtre qui appelle `postMessage` sur
/// une autre).
fn caller_window(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let caller = vm.caller_realm();
    Ok(Value::Object(
        vm.realm_global(caller).unwrap_or_else(|| vm.global()),
    ))
}

/// `decodeBytes(nom, octets, strict, flux)` : décode `octets` (une chaîne
/// dont chaque caractère vaut un octet) dans l'encodage `nom`, sans traiter
/// de marque d'ordre d'octets. Rend `null` si `strict` et que la suite est
/// invalide. Si `flux`, d'autres octets suivront : le premier caractère du
/// résultat vaut alors le nombre d'octets de fin laissés de côté (début
/// d'un caractère à plusieurs octets), et le texte vient après.
fn decode_bytes(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 0))?;
    let data = vm.to_string(&arg(args, 1))?;
    let strict = arg(args, 2).truthy();
    let Some(encoding) = rutilium_html::encoding::Encoding::for_label(&name) else {
        return Ok(Value::Null);
    };
    // Un caractère au-delà de U+00FF n'est pas un octet : il est ignoré.
    let bytes: Vec<u8> = data
        .chars()
        .filter_map(|c| u8::try_from(u32::from(c)).ok())
        .collect();
    let (text, replaced) = if arg(args, 3).truthy() {
        let (text, replaced, pending) = encoding.decode_partial(&bytes);
        // Au plus trois octets en attente : toujours un caractère.
        let count = u32::try_from(pending)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or('\0');
        (format!("{count}{text}"), replaced)
    } else {
        encoding.decode_raw(&bytes)
    };
    Ok(if strict && replaced {
        Value::Null
    } else {
        Value::string(&text)
    })
}

/// Ramène un instant, en millisecondes, à une résolution de 0,1 ms : une
/// horloge plus fine sert aux attaques par mesure du temps.
fn coarsen(milliseconds: f64) -> f64 {
    (milliseconds * 10.0).floor() / 10.0
}

/// Time source of `Date`: the system clock, plus the lead of the page's
/// clock over real time. An off-screen capture advances the page's clock
/// faster than real time; `Date.now()` must follow it like
/// `performance.now()` and the timers do, or an animation timed with `Date`
/// never moves. In a window the lead is zero and `Date` is the system
/// clock, corrections of the time and sleep included.
fn date_clock(vm: &mut Vm) -> f64 {
    let lead = host(vm).map_or(0.0, |h| {
        h.now()
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            * 1000.0
    });
    anatase::system_ms() + lead
}

fn performance_now(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let elapsed = host(vm).map_or(0.0, |h| h.elapsed_ms());
    Ok(Value::Number(coarsen(elapsed)))
}

fn window_alert(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    // LIMITE : pas encore de boîte de dialogue ; le message part dans la console.
    let text = vm.to_string(&arg(args, 0))?;
    let global = Value::Object(vm.global());
    let console = vm.get(&global, "console")?;
    let log = vm.get(&console, "log")?;
    vm.call(&log, &console, &[Value::string(&format!("alert : {text}"))])
}

fn window_confirm(_vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Bool(false))
}

fn window_prompt(_vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Null)
}

fn window_inner_width(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Number(f64::from(geometry::window_size(vm).0)))
}

fn window_inner_height(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Number(f64::from(geometry::window_size(vm).1)))
}

fn define_getter(vm: &mut Vm, target: ObjId, name: &str, func: NativeFn) -> JsResult<()> {
    let global = Value::Object(vm.global());
    let object = vm.get(&global, "Object")?;
    let define = vm.get(&object, "defineProperty")?;
    let descriptor = Value::Object(vm.new_object());
    let getter = Value::Object(vm.new_function(name, 0, func));
    vm.set(&descriptor, "get", getter)?;
    vm.set(&descriptor, "configurable", Value::Bool(true))?;
    vm.call(
        &define,
        &object,
        &[Value::Object(target), Value::string(name), descriptor],
    )?;
    Ok(())
}

// ---- Interfaces décrites par l'IDL -----------------------------------------------

/// Opérations implémentées : (interface, nom, fonction). Une interface vide
/// désigne une implémentation valable pour toute interface de nœud qui
/// déclare l'opération ; l'IDL décide sur quels prototypes elle est installée
/// et avec quelle arité.
/// Fait d'une fonction native une opération `[CEReactions]` : une file de
/// réactions est ouverte pour elle et vidée avant son retour. Toutes les
/// opérations du DOM le sont : une file vide ne coûte rien.
macro_rules! ce {
    ($native:path) => {{
        fn with_reactions(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
            reactions::with_queue(vm, |vm| $native(vm, this, args))
        }
        with_reactions
    }};
}

const OPERATIONS: &[(&str, &str, NativeFn)] = &[
    ("", "appendChild", ce!(tree::append_child)),
    ("", "insertBefore", ce!(tree::insert_before)),
    ("", "removeChild", ce!(tree::remove_child)),
    ("", "remove", ce!(tree::remove)),
    ("", "append", ce!(tree::append)),
    ("", "prepend", ce!(tree::prepend)),
    ("", "getAttribute", ce!(attrs::get_attribute)),
    ("", "setAttribute", ce!(attrs::set_attribute)),
    ("", "removeAttribute", ce!(attrs::remove_attribute)),
    ("", "hasAttribute", ce!(attrs::has_attribute)),
    ("", "querySelector", ce!(query_selector)),
    ("", "querySelectorAll", ce!(query_selector_all)),
    ("", "matches", ce!(element_matches)),
    ("", "closest", ce!(closest)),
    ("", "getElementById", ce!(get_element_by_id)),
    (
        "",
        "getElementsByTagName",
        ce!(lists::get_elements_by_tag_name),
    ),
    (
        "",
        "getElementsByClassName",
        ce!(lists::get_elements_by_class_name),
    ),
    ("", "createElement", ce!(create_element)),
    ("", "createTextNode", ce!(documents::create_text_node)),
    ("", "contains", ce!(contains)),
    ("", "cloneNode", ce!(documents::clone_node)),
    ("", "addEventListener", ce!(add_event_listener)),
    ("", "removeEventListener", ce!(remove_event_listener)),
    ("", "click", ce!(element_click)),
    ("", "focus", ce!(focus::element_focus)),
    ("", "blur", ce!(focus::element_blur)),
    ("", "scrollIntoView", ce!(geometry::scroll_into_view)),
    ("", "scrollTo", ce!(geometry::element_scroll_to)),
    ("", "scroll", ce!(geometry::element_scroll_to)),
    ("", "scrollBy", ce!(geometry::element_scroll_by)),
    (
        "",
        "getBoundingClientRect",
        ce!(geometry::get_bounding_client_rect),
    ),
    ("", "getClientRects", ce!(geometry::get_client_rects)),
    ("", "dispatchEvent", ce!(events::dispatch_event)),
    ("Event", "preventDefault", ce!(events::prevent_default)),
    ("Event", "stopPropagation", ce!(events::stop_propagation)),
    (
        "Event",
        "stopImmediatePropagation",
        ce!(events::stop_immediate_propagation),
    ),
    ("Event", "composedPath", ce!(events::composed_path)),
    ("Event", "initEvent", ce!(events::init_event)),
    (
        "CustomEvent",
        "initCustomEvent",
        ce!(events::init_custom_event),
    ),
    (
        "",
        "createDocumentFragment",
        ce!(documents::create_document_fragment),
    ),
    (
        "",
        "createCDATASection",
        ce!(documents::create_cdata_section),
    ),
    (
        "",
        "createProcessingInstruction",
        ce!(documents::create_processing_instruction),
    ),
    (
        "DOMImplementation",
        "createDocumentType",
        ce!(documents::create_document_type),
    ),
    (
        "DOMImplementation",
        "createDocument",
        ce!(documents::create_document),
    ),
    (
        "DOMImplementation",
        "createHTMLDocument",
        ce!(documents::create_html_document),
    ),
    (
        "DOMImplementation",
        "hasFeature",
        ce!(documents::has_feature),
    ),
    ("", "createRange", ce!(range::create_range)),
    ("", "moveBefore", ce!(tree::move_before)),
    (
        "",
        "getElementsByTagNameNS",
        ce!(lists::get_elements_by_tag_name_ns),
    ),
    ("", "getAttributeNode", ce!(attrs::get_attribute_node)),
    ("", "getAttributeNodeNS", ce!(attrs::get_attribute_node_ns)),
    ("", "setAttributeNode", ce!(attrs::set_attribute_node)),
    ("", "setAttributeNodeNS", ce!(attrs::set_attribute_node)),
    ("", "removeAttributeNode", ce!(attrs::remove_attribute_node)),
    ("", "createAttribute", ce!(attrs::create_attribute)),
    ("", "createAttributeNS", ce!(attrs::create_attribute_ns)),
    ("", "lookupNamespaceURI", ce!(attrs::lookup_namespace_uri)),
    ("", "lookupPrefix", ce!(attrs::lookup_prefix)),
    ("", "isDefaultNamespace", ce!(attrs::is_default_namespace)),
    ("NamedNodeMap", "item", ce!(attrs::map_item)),
    ("NamedNodeMap", "getNamedItem", ce!(attrs::map_get)),
    ("NamedNodeMap", "getNamedItemNS", ce!(attrs::map_get_ns)),
    ("NamedNodeMap", "setNamedItem", ce!(attrs::map_set)),
    ("NamedNodeMap", "setNamedItemNS", ce!(attrs::map_set)),
    ("NamedNodeMap", "removeNamedItem", ce!(attrs::map_remove)),
    (
        "NamedNodeMap",
        "removeNamedItemNS",
        ce!(attrs::map_remove_ns),
    ),
    ("Range", "setStart", ce!(range::set_start)),
    ("Range", "setEnd", ce!(range::set_end)),
    ("Range", "setStartBefore", ce!(range::set_start_before)),
    ("Range", "setStartAfter", ce!(range::set_start_after)),
    ("Range", "setEndBefore", ce!(range::set_end_before)),
    ("Range", "setEndAfter", ce!(range::set_end_after)),
    ("Range", "collapse", ce!(range::collapse)),
    ("Range", "selectNode", ce!(range::select_node)),
    (
        "Range",
        "selectNodeContents",
        ce!(range::select_node_contents),
    ),
    (
        "Range",
        "compareBoundaryPoints",
        ce!(range::compare_boundary_points),
    ),
    ("Range", "deleteContents", ce!(range::delete_contents)),
    ("Range", "extractContents", ce!(range::extract_contents)),
    ("Range", "cloneContents", ce!(range::clone_contents)),
    (
        "Range",
        "createContextualFragment",
        ce!(range::create_contextual_fragment),
    ),
    ("Range", "insertNode", ce!(range::insert_node)),
    ("Range", "surroundContents", ce!(range::surround_contents)),
    ("Range", "cloneRange", ce!(range::clone_range)),
    ("Range", "detach", ce!(range::detach)),
    ("Range", "isPointInRange", ce!(range::is_point_in_range)),
    ("Range", "comparePoint", ce!(range::compare_point)),
    ("Range", "intersectsNode", ce!(range::intersects_node)),
    ("Range", "toString", ce!(range::to_string)),
    ("Storage", "getItem", ce!(storage::get_item)),
    ("Storage", "setItem", ce!(storage::set_item)),
    ("Storage", "removeItem", ce!(storage::remove_item)),
    ("Storage", "clear", ce!(storage::clear)),
    ("Storage", "key", ce!(storage::key)),
    ("NodeList", "item", ce!(storage::list_item)),
    ("HTMLCollection", "item", ce!(storage::list_item)),
    ("HTMLCollection", "namedItem", ce!(storage::list_named_item)),
    ("", "hasChildNodes", ce!(dom_ops::has_child_nodes)),
    ("", "isSameNode", ce!(dom_ops::is_same_node)),
    ("", "getRootNode", ce!(dom_ops::get_root_node)),
    ("", "replaceChild", ce!(tree::replace_child)),
    ("", "normalize", ce!(dom_ops::normalize)),
    ("", "isEqualNode", ce!(dom_ops::is_equal_node)),
    (
        "",
        "compareDocumentPosition",
        ce!(dom_ops::compare_document_position),
    ),
    ("", "before", ce!(tree::before)),
    ("", "after", ce!(tree::after)),
    ("", "replaceWith", ce!(tree::replace_with)),
    ("", "replaceChildren", ce!(tree::replace_children)),
    ("", "hasAttributes", ce!(attrs::has_attributes)),
    ("", "getAttributeNames", ce!(attrs::get_attribute_names)),
    ("", "toggleAttribute", ce!(attrs::toggle_attribute)),
    ("", "getAttributeNS", ce!(attrs::get_attribute_ns)),
    ("", "hasAttributeNS", ce!(attrs::has_attribute_ns)),
    ("", "setAttributeNS", ce!(attrs::set_attribute_ns)),
    ("", "removeAttributeNS", ce!(attrs::remove_attribute_ns)),
    ("", "webkitMatchesSelector", ce!(element_matches)),
    (
        "",
        "insertAdjacentElement",
        ce!(dom_ops::insert_adjacent_element),
    ),
    ("", "insertAdjacentText", ce!(dom_ops::insert_adjacent_text)),
    ("", "insertAdjacentHTML", ce!(dom_ops::insert_adjacent_html)),
    ("", "substringData", ce!(dom_ops::substring_data)),
    ("", "appendData", ce!(dom_ops::append_data)),
    ("", "insertData", ce!(dom_ops::insert_data)),
    ("", "deleteData", ce!(dom_ops::delete_data)),
    ("", "replaceData", ce!(dom_ops::replace_data)),
    ("", "splitText", ce!(dom_ops::split_text)),
    ("", "createComment", ce!(documents::create_comment)),
    ("", "createElementNS", ce!(attrs::create_element_ns)),
    ("", "importNode", ce!(documents::import_node)),
    ("", "adoptNode", ce!(documents::adopt_node)),
    ("", "getElementsByName", ce!(dom_ops::get_elements_by_name)),
    ("", "hasFocus", ce!(dom_ops::has_focus)),
    ("DOMTokenList", "item", ce!(tokens::item)),
    ("DOMTokenList", "replace", ce!(tokens::replace)),
    ("DOMTokenList", "supports", ce!(tokens::supports)),
    (
        "CSSStyleDeclaration",
        "setProperty",
        ce!(style_set_property),
    ),
    (
        "CSSStyleDeclaration",
        "getPropertyValue",
        ce!(style_get_property_value),
    ),
    (
        "CSSStyleDeclaration",
        "removeProperty",
        ce!(style_remove_property),
    ),
    ("DOMTokenList", "add", ce!(tokens::add)),
    ("DOMTokenList", "remove", ce!(tokens::remove)),
    ("DOMTokenList", "toggle", ce!(tokens::toggle)),
    ("DOMTokenList", "contains", ce!(tokens::contains)),
    ("DOMTokenList", "toString", ce!(tokens::to_string)),
];

fn interface(name: &str) -> Option<&'static InterfaceDescriptor> {
    crate::dom_idl::INTERFACES.iter().find(|i| i.name == name)
}

/// Vrai si `name` est `EventTarget` ou en hérite : ses instances sont des
/// nœuds, auxquels s'appliquent les implémentations génériques.
fn is_node_interface(name: &str) -> bool {
    let mut current = interface(name);
    // Borne : une table générée à partir d'un IDL valide n'a pas de cycle.
    for _ in 0..64 {
        match current {
            Some(i) if i.name == "EventTarget" => return true,
            Some(i) => current = i.parent.and_then(interface),
            None => return false,
        }
    }
    false
}

/// Implémentation de l'opération `name` déclarée par l'interface `interface`.
fn implementation(interface: &str, name: &str) -> Option<NativeFn> {
    let find = |wanted: &str| {
        OPERATIONS
            .iter()
            .find(|(i, n, _)| *i == wanted && *n == name)
            .map(|(_, _, func)| *func)
    };
    find(interface).or_else(|| is_node_interface(interface).then(|| find("")).flatten())
}

/// Constructeurs des interfaces qu'un script peut instancier.
const CONSTRUCTORS: &[(&str, NativeFn)] = &[
    ("Event", events::event_ctor),
    ("CustomEvent", events::custom_event_ctor),
    ("EventTarget", events::event_target_ctor),
    ("Document", documents::document_ctor),
    ("DocumentFragment", documents::fragment_ctor),
    ("Text", documents::text_ctor),
    ("Comment", documents::comment_ctor),
    ("Range", range::range_ctor),
];

/// Les autres objets interface ne se construisent pas depuis un script.
fn illegal_constructor(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Err(vm.error("TypeError", "illegal constructor"))
}

/// Crée, pour chaque interface de la table générée, son prototype et son
/// objet interface global (`Node`, `Element`…), avec la chaîne d'héritage,
/// les constantes et les opérations implémentées. Renvoie les prototypes.
fn install_interfaces(vm: &mut Vm) -> JsResult<HashMap<&'static str, ObjId>> {
    let global = vm.global();
    let symbol = vm.get(&Value::Object(global), "Symbol")?;
    let tag = vm.get(&symbol, "toStringTag")?;
    let mut protos = HashMap::new();
    let mut constructors = HashMap::new();
    for interface in crate::dom_idl::INTERFACES {
        let proto = vm.new_object();
        let arity = interface.constructor.unwrap_or(0);
        let constructor = match CONSTRUCTORS
            .iter()
            .find(|(name, _)| *name == interface.name)
        {
            Some((_, func)) => vm.new_constructor(interface.name, arity, *func),
            None => vm.new_function(interface.name, arity, illegal_constructor),
        };
        vm.define_hidden(constructor, "prototype", Value::Object(proto));
        vm.define_hidden(proto, "constructor", Value::Object(constructor));
        if let Value::Symbol(tag) = &tag {
            vm.define_hidden_symbol(proto, tag, Value::string(interface.name));
        }
        for (name, value) in interface.constants {
            vm.define_hidden(constructor, name, Value::Number(*value));
            vm.define_hidden(proto, name, Value::Number(*value));
        }
        vm.define_hidden(global, interface.name, Value::Object(constructor));
        protos.insert(interface.name, proto);
        constructors.insert(interface.name, constructor);
    }
    for interface in crate::dom_idl::INTERFACES {
        let (Some(proto), Some(constructor)) = (
            protos.get(interface.name).copied(),
            constructors.get(interface.name).copied(),
        ) else {
            continue;
        };
        if let Some(parent) = interface.parent
            && let (Some(parent_proto), Some(parent_constructor)) = (
                protos.get(parent).copied(),
                constructors.get(parent).copied(),
            )
        {
            vm.set_prototype(proto, Some(parent_proto))?;
            vm.set_prototype(constructor, Some(parent_constructor))?;
        }
        for operation in interface.operations {
            if let Some(func) = implementation(interface.name, operation.name) {
                let target = if operation.is_static {
                    constructor
                } else {
                    proto
                };
                vm.define_method(target, operation.name, operation.length, func);
            }
        }
    }
    Ok(protos)
}

/// Installe `window`, `document` et leurs méthodes dans une machine neuve.
fn install(vm: &mut Vm, url: &Url) -> JsResult<()> {
    let protos = install_interfaces(vm)?;
    let proto_of = |name: &str| protos.get(name).copied();
    let (Some(node_proto), Some(style_proto), Some(class_list_proto)) = (
        proto_of("Node"),
        proto_of("CSSStyleDeclaration"),
        proto_of("DOMTokenList"),
    ) else {
        return Err(vm.error(
            "TypeError",
            "DOM interfaces missing from the generated table",
        ));
    };
    // Une `DOMTokenList` hérite de `Array.prototype`. `NodeList` n'en reçoit
    // que l'itération (`forEach`, `keys`, `values`, `entries`), et
    // `HTMLCollection` le seul itérateur, comme le veut la norme.
    let array = vm.get(&Value::Object(vm.global()), "Array")?;
    if let Some(array_proto) = vm.get(&array, "prototype")?.as_object() {
        if let Some(proto) = proto_of("DOMTokenList") {
            vm.set_prototype(proto, Some(array_proto))?;
            // `String(liste)` rend l'attribut tel quel, pas ses jetons joints.
            vm.define_method(proto, "toString", 0, tokens::to_string);
        }
        let source = Value::Object(array_proto);
        let iterator = vm.get(&source, "values")?;
        let symbol = vm.get(&Value::Object(vm.global()), "Symbol")?;
        let key = vm.get(&symbol, "iterator")?;
        for (name, methods) in [
            ("NodeList", &["forEach", "keys", "values", "entries"][..]),
            ("HTMLCollection", &[][..]),
        ] {
            let Some(proto) = proto_of(name) else {
                continue;
            };
            for method in methods {
                let function = vm.get(&source, method)?;
                vm.define_hidden(proto, method, function);
            }
            if let Value::Symbol(symbol) = &key {
                vm.define_hidden_symbol(proto, symbol, iterator.clone());
            }
        }
    }
    let dataset_proto = vm.new_object();
    vm.add_root(Value::Object(dataset_proto));
    let storage_proto = proto_of("Storage");
    let blank = Document::new();
    let fresh = RealmHost {
        url: url.clone(),
        document: blank.root(),
        sandbox: crate::Sandbox::default(),
        node_proto,
        style_proto,
        class_list_proto,
        dataset_proto,
        protos,
        hooks: None,
        reaction_handler: None,
        activation: None,
        tag_protos: HashMap::new(),
    };
    let realm = vm.realm();
    if let Some(h) = vm.host.as_mut().and_then(|h| h.downcast_mut::<DomHost>()) {
        // Royaume d'un cadre : l'hôte existe, il gagne un état de plus.
        h.adopt(realm, fresh);
    } else {
        vm.host = Some(Box::new(DomHost {
            doc: blank,
            url: fresh.url,
            wrappers: Table::default(),
            pins: None,
            pinned: std::collections::HashSet::default(),
            task_depth: 0,
            task_serial: 0,
            prune_at: 1024,
            kinds: Table::default(),
            lists: Vec::new(),
            node_proto: fresh.node_proto,
            style_proto: fresh.style_proto,
            class_list_proto: fresh.class_list_proto,
            dataset_proto: fresh.dataset_proto,
            storage: HashMap::new(),
            protos: fresh.protos,
            listeners: Vec::new(),
            window_event: None,
            ready_state: "complete",
            wheel_listeners: 0,
            observers: Vec::new(),
            observers_notify: None,
            observers_queued: false,
            observers_touched: false,
            navigations: Vec::new(),
            hooks: None,
            reaction_handler: None,
            activation: None,
            tag_protos: HashMap::new(),
            document: fresh.document,
            sandbox: fresh.sandbox,
            realm,
            parked: HashMap::new(),
            doc_realms: Table::default(),
            frames: HashMap::new(),
            frame_sources: HashMap::new(),
            frame_requests: Vec::new(),
            embedded: false,
            remote_messages: Vec::new(),
            frames_scanned: None,
            canvases: HashMap::new(),
            webgl: HashMap::new(),
            webgl_pool: rutilium_webgl::Pool::default(),
            sockets: HashMap::new(),
            socket_commands: Vec::new(),
            workers: 0,
            blob_urls: HashMap::new(),
            base_cache: None,
            named: NamedElements::default(),
            layout_env: None,
            geometry: None,
            selectors: Table::default(),
            layout_cache: rutilium_layout::LayoutCache::default(),
            text: None,
            computed_proto: None,
            cookies: String::new(),
            cookie_writes: Vec::new(),
            next_listener: 0,
            timers: Vec::new(),
            fetch_queue: Vec::new(),
            blocking_fetcher: None,
            fetches: HashMap::new(),
            modules: HashMap::new(),
            import_map: std::sync::Arc::default(),
            module_loads: Vec::new(),
            next_timer: 0,
            dirty: false,
            focus_value: None,
            keyboard: true,
            target: None,
            copied: None,
            current_script: None,
            styles_only: None,
            frame_geometry: HashMap::new(),
            scripts_started: None,
            scripts_scanned: 0,
            viewport: (0.0, 0.0),
            started: Instant::now(),
            clock: Instant::now(),
        }));
    }
    vm.set_host_hooks(HostHooks {
        get: host_get,
        set: host_set,
        keys: host_keys,
        items: host_items,
        policy: host_policy,
        delete: host_delete,
        own_first: host_own_first,
        missing: host_missing,
        global: named_global,
    });
    events::install_attributes(vm)?;
    // Prototype des styles calculés : celui de `CSSStyleDeclaration`, avec
    // une lecture de propriété qui lui est propre.
    let computed_proto = vm.new_object();
    vm.set_prototype(computed_proto, Some(style_proto))?;
    vm.define_method(
        computed_proto,
        "getPropertyValue",
        1,
        geometry::computed_get_property_value,
    );
    vm.add_root(Value::Object(computed_proto));
    if let Some(h) = host(vm) {
        h.computed_proto = Some(computed_proto);
    }
    if let Some(proto) = storage_proto {
        for (name, area) in [("localStorage", 0), ("sessionStorage", 1)] {
            let object = vm.new_host_object(proto, CLASS_STORAGE, area);
            vm.define_hidden(vm.global(), name, Value::Object(object));
        }
    }

    let global = vm.global();
    let window = Value::Object(global);
    for name in ["window", "self", "top", "parent"] {
        vm.define_hidden(global, name, window.clone());
    }
    let window_methods: &[(&str, u32, NativeFn)] = &[
        ("fetch", 1, fetch),
        ("setTimeout", 2, set_timeout),
        ("setInterval", 2, set_interval),
        ("clearTimeout", 1, clear_timer),
        ("clearInterval", 1, clear_timer),
        ("requestAnimationFrame", 1, request_animation_frame),
        ("cancelAnimationFrame", 1, clear_timer),
        ("addEventListener", 2, add_event_listener),
        ("removeEventListener", 2, remove_event_listener),
        ("dispatchEvent", 1, events::dispatch_event),
        ("getComputedStyle", 1, geometry::get_computed_style),
        ("scrollTo", 2, geometry::window_scroll_to),
        ("scroll", 2, geometry::window_scroll_to),
        ("scrollBy", 2, geometry::window_scroll_by),
        ("alert", 1, window_alert),
        ("confirm", 1, window_confirm),
        ("prompt", 1, window_prompt),
    ];
    for (name, arity, func) in window_methods {
        vm.define_method(global, name, *arity, *func);
    }
    define_getter(vm, global, "innerWidth", window_inner_width)?;
    define_getter(vm, global, "innerHeight", window_inner_height)?;
    for name in ["scrollX", "pageXOffset"] {
        define_getter(vm, global, name, geometry::window_scroll_x)?;
    }
    for name in ["scrollY", "pageYOffset"] {
        define_getter(vm, global, name, geometry::window_scroll_y)?;
    }

    let performance = vm.new_object();
    vm.define_method(performance, "now", 0, performance_now);
    vm.define_hidden(global, "performance", Value::Object(performance));
    // `window.event` existe d'emblée, sans valeur hors d'un écouteur.
    vm.define_hidden(global, "event", Value::Undefined);

    let navigator = Value::Object(vm.new_object());
    vm.set(
        &navigator,
        "userAgent",
        Value::string("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Rutilium/0.1"),
    )?;
    vm.set(&navigator, "language", Value::string("fr-FR"))?;
    // Pendant de l'en-tête `Sec-GPC: 1` envoyé par `sagenite`.
    vm.set(&navigator, "globalPrivacyControl", Value::Bool(true))?;
    let languages = vm.new_array(vec![Value::string("fr-FR"), Value::string("fr")]);
    vm.set(&navigator, "languages", languages)?;
    vm.define_hidden(global, "navigator", navigator);

    // Prélude : `URL`, `Headers`, `AbortController`… écrits en JavaScript. Il
    // s'appuie sur les objets installés ci-dessus.
    let prelude = vm.eval_shared_script(include_str!("script/prelude.js"))?;
    let bytes_to_text = Value::Object(vm.new_function("bytesToText", 1, bytes::bytes_to_text));
    let text_to_bytes = Value::Object(vm.new_function("textToBytes", 1, bytes::text_to_bytes));
    let helpers = [
        Value::Object(vm.new_function("parseUrl", 2, parse_url)),
        Value::Object(vm.new_function("changeUrl", 3, change_url)),
        Value::Object(vm.new_function("observe", 4, mutation::observe)),
        Value::Object(vm.new_function("disconnect", 1, mutation::disconnect)),
        Value::Object(vm.new_function("takeRecords", 1, mutation::take_records)),
        Value::Object(vm.new_function("locationHref", 0, location_href)),
        Value::Object(vm.new_function("navigate", 2, navigate)),
        Value::Object(vm.new_function("focusedElement", 0, focus::focused_element)),
        Value::Object(vm.new_function("randomBytes", 1, random_bytes)),
        Value::Object(vm.new_function("fireTrusted", 2, events::dispatch_trusted)),
        Value::Object(vm.new_function("encodingName", 1, encoding_name)),
        Value::Object(vm.new_function("decodeBytes", 4, decode_bytes)),
        Value::Object(vm.new_function("callerWindow", 0, caller_window)),
        Value::Object(vm.new_function("foreign", 4, frames::foreign)),
        bytes_to_text.clone(),
        text_to_bytes.clone(),
        Value::Object(vm.new_function("utf8Bytes", 1, bytes::utf8_bytes)),
        Value::Object(vm.new_function("base64Encode", 1, bytes::base64_encode)),
        Value::Object(vm.new_function("base64Decode", 1, bytes::base64_decode)),
        Value::Object(vm.new_function("scrollToFragment", 0, geometry::scroll_to_fragment)),
        Value::Object(vm.new_function("scrollWindow", 2, geometry::window_scroll_to)),
    ];
    let hooks = vm.call(&prelude, &Value::Undefined, &helpers)?;
    vm.add_root(hooks.clone());
    if let Some(h) = host(vm) {
        h.hooks = Some(hooks.clone());
    }
    // Observateurs de mutation : prévenus par une micro-tâche, mise en file
    // dès la première modification.
    let notify = Value::Object(vm.new_function("notifyMutationObservers", 0, mutation::notify));
    vm.add_root(notify.clone());
    if let Some(h) = host(vm) {
        h.observers_notify = Some(notify);
    }
    vm.set_microtask_hook(mutation::pending);
    vm.set_clock(date_clock);
    // Promesses rejetées sans gestionnaire : événement `unhandledrejection`.
    let rejection = vm.get(&hooks, "rejection")?;
    vm.set_rejection_handler(rejection);
    // `Intl` : mise en forme des nombres et des dates selon la langue.
    vm.eval_shared_script(include_str!("script/intl.js"))?;
    // Flux : `ReadableStream`, `WritableStream`, `TransformStream`.
    let is_disturbed = vm.eval_shared_script(include_str!("script/streams.js"))?;
    vm.add_root(is_disturbed.clone());
    // IndexedDB, kept in memory.
    let factory = vm.eval_shared_script(include_str!("script/indexeddb.js"))?;
    let task = Value::Object(vm.new_function("task", 0, task_serial));
    vm.call(&factory, &Value::Undefined, &[task])?;
    // Observables : `Observable`, `Subscriber`, `EventTarget.when()`.
    let observable = vm.eval_shared_script(include_str!("script/observable.js"))?;
    let abort = vm.get(&hooks, "abort")?;
    vm.call(&observable, &Value::Undefined, &[abort])?;
    // API Web Animations : `Element.animate()`, `Animation`, `KeyframeEffect`.
    let factory = vm.eval_shared_script(include_str!("script/animations.js"))?;
    let helpers = [
        Value::Object(vm.new_function("animate", 8, animations::animate)),
        Value::Object(vm.new_function("animationControl", 3, animations::control)),
    ];
    let finished = vm.call(&factory, &Value::Undefined, &helpers)?;
    vm.set(&hooks, "animationFinished", finished)?;
    // Interfaces des éléments HTML et formulaires.
    let elements = vm.eval_shared_script(include_str!("script/elements.js"))?;
    let helpers = [
        Value::Object(vm.new_function("registerInterface", 2, register_interface)),
        Value::Object(vm.new_function("parseUrl", 2, parse_url)),
        Value::Object(vm.new_function("changeUrl", 3, change_url)),
        Value::Object(vm.new_function("locationHref", 0, location_href)),
        Value::Object(vm.new_function("navigate", 3, navigate)),
        Value::Object(vm.new_function("setElementState", 3, dom_ops::set_element_state)),
        Value::Object(vm.new_function("clickAsBrowser", 1, click_as_browser)),
        Value::Object(vm.new_function("fireTrusted", 2, events::dispatch_trusted)),
    ];
    let activation = vm.call(&elements, &Value::Undefined, &helpers)?;
    vm.add_root(activation.clone());
    if let Some(h) = host(vm) {
        h.activation = Some(activation);
    }
    // `CSS`, `document.fonts`, `FontFace`.
    let cssom = vm.eval_shared_script(include_str!("script/cssom.js"))?;
    let helpers = [Value::Object(vm.new_function(
        "cssSupports",
        2,
        css_supports,
    ))];
    vm.call(&cssom, &Value::Undefined, &helpers)?;
    // Éléments personnalisés, `DOMParser`, contenu des gabarits.
    let components = vm.eval_shared_script(include_str!("script/components.js"))?;
    let helpers = [
        Value::Object(vm.new_function("parseHtmlDocument", 1, documents::parse_html_document)),
        Value::Object(vm.new_function("attachShadowRoot", 2, dom_ops::shadow_attach)),
        Value::Object(vm.new_function("shadowRootOf", 1, dom_ops::shadow_root_of)),
        Value::Object(vm.new_function("shadowHostOf", 1, dom_ops::shadow_host_of)),
        Value::Object(vm.new_function("assignedSlotOf", 1, dom_ops::assigned_slot_of)),
        Value::Object(vm.new_function("assignedNodesOf", 1, dom_ops::assigned_nodes_of)),
        Value::Object(vm.new_function("deepFocused", 0, focus::deep_focused_element)),
        Value::Object(vm.new_function("shadowRootList", 0, dom_ops::shadow_root_list)),
        Value::Object(vm.new_function("parseXmlDocument", 2, documents::parse_xml_document)),
        Value::Object(vm.new_function("defineCustomElement", 2, reactions::define)),
        Value::Object(vm.new_function("markCustomElement", 1, reactions::mark)),
        Value::Object(vm.new_function("setReactionHandler", 1, reactions::set_handler)),
        Value::Object(vm.new_function("setSheetText", 2, dom_ops::set_sheet_text)),
        Value::Object(vm.new_function("sheetNumber", 1, dom_ops::sheet_number)),
        Value::Object(vm.new_function("elementsUnder", 2, geometry::elements_under)),
        Value::Object(vm.new_function("hostServes", 2, attribute_served)),
        Value::Object(vm.new_function("hostGet", 2, attribute_get)),
        Value::Object(vm.new_function("hostSet", 3, attribute_set)),
        Value::Object(vm.new_function("setInterface", 2, set_interface)),
        Value::Object(vm.new_function("documentAll", 1, lists::document_all)),
        Value::Object(vm.new_function("shadowGetter", 1, dom_ops::shadow_getter)),
        Value::Object(vm.new_function("setTemplateContent", 2, dom_ops::set_template_content)),
    ];
    let accessors = vm.call(&components, &Value::Undefined, &helpers)?;
    let global = vm.global();
    vm.set_slot(global, ACCESSORS, accessors);
    // Parcours de l'arbre et sélection.
    let traversal = vm.eval_shared_script(include_str!("script/traversal.js"))?;
    let helpers = [
        Value::Object(vm.new_function("iterNew", 1, traversal::iter_new)),
        Value::Object(vm.new_function("iterGet", 1, traversal::iter_get)),
        Value::Object(vm.new_function("iterSet", 3, traversal::iter_set)),
    ];
    vm.call(&traversal, &Value::Undefined, &helpers)?;
    let original_fetch = vm.get(&window, "fetch")?;
    // `Blob`, `Request`, `Response` et le `fetch` du standard, bâti sur
    // celui du moteur.
    let factory = vm.eval_shared_script(include_str!("script/fetch.js"))?;
    let helpers = [
        original_fetch,
        Value::Object(vm.new_function("blobUrlPut", 3, workers::blob_url_put)),
        Value::Object(vm.new_function("blobUrlGet", 1, workers::blob_url_get)),
        Value::Object(vm.new_function("blobUrlDelete", 1, workers::blob_url_delete)),
        bytes_to_text.clone(),
        text_to_bytes.clone(),
        is_disturbed,
        Value::Object(vm.new_function("fetchNow", 2, fetch_now)),
    ];
    let made = vm.call(&factory, &Value::Undefined, &helpers)?;
    let (fetch, fetch_now) = (vm.get(&made, "fetch")?, vm.get(&made, "fetchNow")?);
    // `XMLHttpRequest`, écrit en JavaScript : le script rend une fabrique
    // qui reçoit le `fetch` du moteur ; une page qui remplace
    // `window.fetch` ne change pas son comportement.
    let factory = vm.eval_shared_script(include_str!("script/xhr.js"))?;
    let xhr = vm.call(&factory, &Value::Undefined, &[fetch.clone(), fetch_now])?;
    vm.define_hidden(global, "XMLHttpRequest", xhr);
    vm.define_hidden(global, "fetch", fetch);
    // `crypto.subtle`.
    let subtle = vm.eval_shared_script(include_str!("script/subtle.js"))?;
    let helpers = [
        Value::Object(vm.new_function("cryptoDigest", 2, crypto::digest)),
        Value::Object(vm.new_function("cryptoHmac", 3, crypto::hmac)),
        Value::Object(vm.new_function("cryptoEqual", 2, crypto::equal)),
        Value::Object(vm.new_function("cryptoAesGcm", 5, crypto::aes_gcm_native)),
        Value::Object(vm.new_function("cryptoPbkdf2", 5, crypto::pbkdf2)),
        Value::Object(vm.new_function("cryptoHkdf", 5, crypto::hkdf)),
        bytes_to_text.clone(),
        text_to_bytes.clone(),
    ];
    vm.call(&subtle, &Value::Undefined, &helpers)?;
    // `WebSocket`.
    let websocket = vm.eval_shared_script(include_str!("script/websocket.js"))?;
    let helpers = [
        Value::Object(vm.new_function("socketOpen", 3, sockets::socket_open)),
        Value::Object(vm.new_function("socketSend", 3, sockets::socket_send)),
        Value::Object(vm.new_function("socketClose", 3, sockets::socket_close)),
        bytes_to_text.clone(),
        text_to_bytes.clone(),
    ];
    vm.call(&websocket, &Value::Undefined, &helpers)?;
    // `EventSource`, par le même canal.
    let event_source = vm.eval_shared_script(include_str!("script/eventsource.js"))?;
    let helpers = [
        Value::Object(vm.new_function("socketOpen", 3, sockets::socket_open)),
        Value::Object(vm.new_function("socketClose", 3, sockets::socket_close)),
        text_to_bytes.clone(),
    ];
    vm.call(&event_source, &Value::Undefined, &helpers)?;
    // Canevas 2D.
    let canvas_script = vm.eval_shared_script(include_str!("script/canvas.js"))?;
    let helpers = [
        Value::Object(vm.new_function("canvasId", 1, canvas::id_of)),
        Value::Object(vm.new_function("canvasResize", 3, canvas::resize)),
        Value::Object(vm.new_function("canvasFill", 5, canvas::fill)),
        Value::Object(vm.new_function("canvasStroke", 5, canvas::stroke)),
        Value::Object(vm.new_function("canvasClip", 4, canvas::clip)),
        Value::Object(vm.new_function("canvasImage", 6, canvas::image)),
        Value::Object(vm.new_function("canvasGetPixels", 5, canvas::get_pixels)),
        Value::Object(vm.new_function("canvasPutPixels", 9, canvas::put_pixels)),
        Value::Object(vm.new_function("canvasPng", 1, canvas::png)),
        Value::Object(vm.new_function("canvasSourceSize", 2, canvas::source_size)),
        Value::Object(vm.new_function("parseCssColor", 1, canvas::parse_css_color)),
        Value::Object(vm.new_function("canvasDecode", 2, canvas::decode)),
        Value::Object(vm.new_function("canvasText", 7, canvas::text)),
        Value::Object(vm.new_function("canvasMeasure", 2, canvas::measure)),
        bytes_to_text.clone(),
        text_to_bytes.clone(),
        Value::Object(vm.new_function("loadWebgl", 1, load_webgl)),
    ];
    vm.call(&canvas_script, &Value::Undefined, &helpers)?;
    // `Worker` : son script se lit par le `fetch` du standard.
    let workers = vm.eval_shared_script(include_str!("script/workers.js"))?;
    let create = Value::Object(vm.new_function("createWorker", 4, workers::create_worker));
    vm.call(&workers, &Value::Undefined, &[create])?;
    Ok(())
}

/// `loadWebgl(tools)`: runs the script of WebGL, which most pages never
/// need. `tools` is what `canvas.js` lends to it.
fn load_webgl(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let script = vm.eval_shared_script(include_str!("script/webgl.js"))?;
    let natives = webgl::natives(vm);
    vm.call(&script, &Value::Undefined, &[natives, arg(args, 0)])
}

pub(crate) use frames::FrameDocument;
pub(crate) use frames::fingerprint as frame_fingerprint;
pub(crate) use frames::remote_address as remote_frame_address;

/// Moteur de script d'une page : la machine JavaScript et ses liaisons au DOM.
pub(crate) struct ScriptEngine {
    vm: Vm,
    /// Instructions accordées à chaque tâche.
    task_budget: u64,
    /// Instructions beyond the budget for a task that is not too long.
    task_extension: u64,
}

impl std::fmt::Debug for ScriptEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptEngine")
            .field("vm", &self.vm)
            .finish()
    }
}

impl ScriptEngine {
    pub(crate) fn new(url: &Url) -> Self {
        let mut vm = Vm::new();
        if let Err(thrown) = install(&mut vm, url) {
            report(&mut vm, &thrown);
        }
        // Les modules : fournis d'avance par l'embarqueur, ou chargés à la
        // demande d'un `import()`.
        vm.set_module_loader(load_module);
        vm.set_import_preparer(modules::prepare);
        vm.set_script_url(url.as_str());
        Self {
            vm,
            task_budget: TASK_BUDGET,
            task_extension: TASK_EXTENSION,
        }
    }

    /// Exécute `task` avec le document `doc` prêté à la machine, sur un fil à
    /// grande pile et avec un budget d'instructions.
    /// Charge dans le cadre `element` le document `received`, et exécute ses scripts classiques dans le royaume du cadre.
    pub(crate) fn load_frame(
        &mut self,
        doc: &mut Document,
        element: NodeId,
        received: &FrameDocument,
    ) {
        self.run(doc, |vm| frames::load(vm, element, received));
    }

    /// Note que le document de la page est un document XML de type MIME
    /// `content_type` (`contentType`, `createElement` sans mise en
    /// minuscules…).
    pub(crate) fn set_xml_document(&mut self, document: NodeId, content_type: &'static str) {
        documents::set_windowed_kind(&mut self.vm, document, Some(content_type));
    }

    /// Signale les cadres que l'embarqueur charge lui-même avec la page :
    /// élément et empreinte de sa source. Ils ne sont pas redemandés.
    pub(crate) fn note_static_frames(&mut self, frames: &[(NodeId, String)]) {
        if let Some(h) = host(&mut self.vm) {
            for (element, print) in frames {
                let key = u32::try_from(element.index()).unwrap_or(u32::MAX);
                h.frame_sources.insert(key, print.clone());
            }
        }
    }

    /// Puts the document of the page under the restrictions `sandbox`.
    pub(crate) fn set_sandbox(&mut self, sandbox: crate::Sandbox) {
        self.vm.set_realm(0);
        if let Some(h) = host(&mut self.vm) {
            h.sandbox = sandbox;
        }
    }

    /// Restrictions of a document loaded now in the frame `element`.
    pub(crate) fn sandbox_for(&mut self, doc: &mut Document, element: NodeId) -> crate::Sandbox {
        self.with_document(doc, |vm| frames::sandbox_for_element(vm, element))
    }

    /// The frames whose current document has an opaque origin.
    pub(crate) fn opaque_frames(&mut self) -> std::collections::HashSet<u32> {
        let frames: Vec<(u32, usize)> = host(&mut self.vm)
            .map(|h| h.frames.iter().map(|(key, f)| (*key, f.realm)).collect())
            .unwrap_or_default();
        frames
            .into_iter()
            .filter(|(_, realm)| frames::sandbox_of(&mut self.vm, *realm).is_opaque())
            .map(|(key, _)| key)
            .collect()
    }

    /// Restrictions of the document that holds `node`.
    pub(crate) fn sandbox_around(&mut self, doc: &mut Document, node: NodeId) -> crate::Sandbox {
        self.with_document(doc, |vm| {
            let document = host(vm).map_or(node, |h| h.doc.owner(node));
            let realm = frames::realm_of_document(vm, document);
            frames::sandbox_of(vm, realm)
        })
    }

    /// Lends `doc` to the engine for a question that runs no script.
    fn with_document<T>(&mut self, doc: &mut Document, ask: impl FnOnce(&mut Vm) -> T) -> T {
        let vm = &mut self.vm;
        if let Some(h) = host(vm) {
            std::mem::swap(&mut h.doc, doc);
        }
        let answer = ask(vm);
        if let Some(h) = host(vm) {
            std::mem::swap(&mut h.doc, doc);
        }
        answer
    }

    /// Makes the page the document of a frame of another process.
    pub(crate) fn embed(&mut self) {
        frames::embed(&mut self.vm);
    }

    /// Messages that scripts sent to windows of other processes since the
    /// last call.
    pub(crate) fn take_remote_messages(&mut self) -> Vec<crate::RemoteMessage> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.remote_messages))
            .unwrap_or_default()
    }

    /// Delivers a message sent by a window of another process.
    pub(crate) fn deliver_remote_message(
        &mut self,
        doc: &mut Document,
        source: crate::RemoteWindow,
        text: &str,
        target_origin: &str,
        origin: &str,
    ) {
        self.run(doc, |vm| {
            frames::deliver_remote(vm, source, text, target_origin, origin);
            tasks::checkpoint(vm);
        });
    }

    /// Documents de cadres demandés par les scripts depuis le dernier appel.
    pub(crate) fn take_frame_requests(&mut self) -> Vec<frames::FrameRequest> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.frame_requests))
            .unwrap_or_default()
    }

    /// Remet au moteur de quoi mettre le document en page à la demande.
    pub(crate) fn set_layout_env(&mut self, env: crate::LayoutEnv) {
        if let Some(h) = host(&mut self.vm) {
            h.layout_env = Some(env);
            h.geometry = None;
            h.frame_geometry.clear();
        }
    }

    /// Fixe le texte que `document.cookie` rend aux scripts.
    pub(crate) fn set_cookies(&mut self, cookies: &str) {
        if let Some(h) = host(&mut self.vm) {
            cookies.clone_into(&mut h.cookies);
        }
    }

    /// Écritures dans `document.cookie` depuis le dernier appel.
    pub(crate) fn take_cookie_writes(&mut self) -> Vec<String> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.cookie_writes))
            .unwrap_or_default()
    }

    /// Lends, or withdraws, the embedder's synchronous fetcher.
    pub(crate) fn set_blocking_fetcher(&mut self, fetcher: Option<crate::BlockingFetcher>) {
        if let Some(h) = host(&mut self.vm) {
            h.blocking_fetcher = fetcher;
        }
    }

    /// Change le nombre d'instructions accordées à chaque tâche, which
    /// then depends on no clock.
    pub(crate) fn set_task_budget(&mut self, budget: u64) {
        self.task_budget = budget;
        self.task_extension = 0;
    }

    fn run<T: Send>(&mut self, doc: &mut Document, task: impl FnOnce(&mut Vm) -> T + Send) -> T {
        let (budget, extension) = (self.task_budget, self.task_extension);
        let vm = &mut self.vm;
        // Une tâche commence dans le royaume de la page.
        vm.set_realm(0);
        if let Some(h) = host(vm) {
            std::mem::swap(&mut h.doc, doc);
            h.task_depth += 1;
            if h.task_depth == 1 {
                h.task_serial += 1;
            }
        }
        scripts::note_existing(vm);
        // Le temps des animations n'avance pas pendant la tâche.
        let clock = host(vm).and_then(|h| {
            h.layout_env
                .as_ref()
                .map(|env| std::sync::Arc::clone(&env.animations))
        });
        if let Some(clock) = &clock {
            clock.freeze(true);
        }
        // `document` désigne la racine du document prêté.
        let document = host(vm).map(|h| h.doc.root());
        if let Some(root) = document {
            let wrapper = wrap(vm, root);
            let global = vm.global();
            vm.define_hidden(global, "document", wrapper);
            install_accessors(vm);
        }
        vm.set_budget(Some(budget));
        vm.allow_extension(extension, TASK_TIME);
        let result = anatase::with_large_stack(|| {
            let result = task(vm);
            // Fin de la tâche : point de contrôle des micro-tâches.
            tasks::checkpoint(vm);
            // Les cadres apparus pendant la tâche prennent leur contenu ;
            // leur chargement peut en faire apparaître d'autres (borné).
            for _ in 0..MAX_FRAME_ROUNDS {
                if !frames::scan(vm) {
                    break;
                }
                tasks::checkpoint(vm);
            }
            // Les scripts insérés pendant la tâche s'exécutent ou se chargent.
            scripts::scan(vm);
            result
        });
        if let Some(clock) = &clock {
            clock.freeze(false);
        }
        let outermost = host(vm).is_some_and(|h| {
            std::mem::swap(&mut h.doc, doc);
            h.task_depth = h.task_depth.saturating_sub(1);
            h.task_depth == 0
        });
        if outermost {
            unpin_all(vm);
        }
        result
    }

    /// Force un passage du ramasse-miettes et rend ce qu'il reste : le
    /// nombre d'enveloppes de nœuds vivantes et le nombre d'objets
    /// JavaScript. Pour les tests et les mesures.
    pub(crate) fn collect_garbage(&mut self) -> (usize, usize) {
        let vm = &mut self.vm;
        vm.collect_garbage();
        let alive = prune_wrappers(vm);
        (alive, vm.live_objects())
    }

    /// Libère les nœuds détachés de `doc` que plus rien ne désigne : ni un
    /// objet JavaScript encore dans le tas, ni une table de la liaison, ni
    /// `extra` (ce que l'appelant tient de son côté). Les écouteurs posés
    /// sur un nœud libéré partent avec lui. Rend le nombre de nœuds libérés.
    ///
    /// À appeler entre deux tâches seulement. Le ramasse-miettes passe
    /// d'abord : un objet mort mais pas encore repris retiendrait son nœud.
    pub(crate) fn free_detached_nodes(&mut self, doc: &mut Document, extra: &[NodeId]) -> usize {
        let vm = &mut self.vm;
        vm.collect_garbage();
        prune_wrappers(vm);
        let mut indexes: Vec<u64> = Vec::new();
        let objects = vm.host_objects();
        let Some(h) = host(vm) else { return 0 };
        if h.task_depth > 0 {
            return 0;
        }
        for (class, data) in objects {
            match class {
                CLASS_NODE | CLASS_STYLE | CLASS_DATASET | CLASS_ATTRS | CLASS_COMPUTED => {
                    indexes.push(data);
                }
                // Le rang de l'attribut occupe les bits hauts.
                CLASS_LIST => indexes.push(data & 0xFFFF_FFFF),
                CLASS_LIVE => {
                    let list = usize::try_from(data).ok().and_then(|at| h.lists.get(at));
                    indexes.extend(list.map(|list| list.root().index() as u64));
                }
                // Les plages sont gardées par le document ; le stockage ne
                // désigne aucun nœud.
                _ => {}
            }
        }
        let tables = h
            .pinned
            .iter()
            .chain(h.kinds.keys())
            .chain(h.doc_realms.keys())
            .chain(h.frames.keys())
            .chain(h.frame_sources.keys())
            .chain(h.canvases.keys())
            .chain(h.webgl.keys())
            .copied()
            .chain(events::host_listener_nodes(&h.listeners))
            .chain(mutation::observed_nodes(&h.observers));
        indexes.extend(tables.map(u64::from));
        let mut held: std::collections::HashSet<NodeId> = extra.iter().copied().collect();
        held.extend(h.current_script);
        held.extend(h.frame_requests.iter().map(|request| request.element));
        held.extend(h.frames.values().map(|frame| frame.document));
        held.extend(
            indexes
                .into_iter()
                .filter_map(|index| doc.id_from_index(usize::try_from(index).ok()?)),
        );
        let freed = doc.free_detached(&held);
        if freed.is_empty() {
            return 0;
        }
        let gone: std::collections::HashSet<u32> = freed
            .iter()
            .map(|node| u32::try_from(node.index()).unwrap_or(u32::MAX))
            .collect();
        if let Some(h) = host(vm) {
            h.wrappers.retain(|index, _| !gone.contains(index));
        }
        events::forget_nodes(vm, &gone);
        freed.len()
    }

    /// Exécute une tâche de l'hôte : `task` modifie le document sans passer
    /// par un script, puis la tâche se termine comme les autres, par le
    /// point de contrôle des micro-tâches. Les observateurs de mutation et
    /// les éléments personnalisés de la page voient donc ses modifications.
    pub(crate) fn run_host_task(
        &mut self,
        doc: &mut Document,
        task: impl FnOnce(&mut Document) + Send,
    ) {
        self.run(doc, |vm| {
            if let Some(h) = host(vm) {
                task(&mut h.doc);
            }
        });
    }

    /// Exécute le script classique de l'élément `element`, que désigne
    /// `document.currentScript` pendant l'exécution.
    pub(crate) fn eval_element(
        &mut self,
        doc: &mut Document,
        element: Option<NodeId>,
        source: &str,
    ) {
        self.run(doc, |vm| scripts::run_classic(vm, element, source));
    }

    /// Fournit le texte des modules que les scripts pourront importer ; ceux
    /// qu'un `import()` a déjà fait charger restent connus.
    pub(crate) fn set_modules(&mut self, modules: HashMap<String, String>) {
        if let Some(h) = host(&mut self.vm) {
            h.modules.extend(modules);
        }
    }

    /// Fixe la carte d'import de la page.
    pub(crate) fn set_import_map(&mut self, map: std::sync::Arc<crate::ImportMap>) {
        if let Some(h) = host(&mut self.vm) {
            h.import_map = map;
        }
    }

    /// Exécute un script de type module, d'identifiant (adresse) `id` ; une
    /// erreur est signalée dans la console.
    pub(crate) fn eval_module(&mut self, doc: &mut Document, source: &str, id: &str) {
        self.run(doc, |vm| {
            if host(vm).is_none_or(|h| h.sandbox.blocks_scripts()) {
                return;
            }
            if let Err(error) = vm.eval_module(source, id) {
                let message = Value::string(&format!("Uncaught exception: {error}"));
                let global = Value::Object(vm.global());
                if let Ok(console) = vm.get(&global, "console")
                    && let Ok(log) = vm.get(&console, "error")
                {
                    let _ = vm.call(&log, &console, &[message]);
                }
            }
        });
    }

    /// Distribue l'événement `kind` sur `target` (`None` : la fenêtre).
    /// Renvoie `true` si l'action par défaut a été annulée.
    pub(crate) fn dispatch(
        &mut self,
        doc: &mut Document,
        target: Option<NodeId>,
        kind: &str,
    ) -> bool {
        self.run(doc, |vm| dispatch(vm, target, kind))
    }

    /// Enregistre un écouteur de l'hôte sur `node` pour les événements
    /// `kind`. Rend son identité, à donner à
    /// [`ScriptEngine::remove_host_listener`].
    pub(crate) fn add_host_listener(
        &mut self,
        node: NodeId,
        kind: &str,
        capture: bool,
        listener: events::HostListener,
    ) -> Option<u64> {
        events::add_host_listener(&mut self.vm, node, kind, capture, listener)
    }

    /// Distribue sur `node` un événement émis par l'hôte, dans une tâche.
    /// Renvoie `true` si l'événement a été annulé.
    pub(crate) fn dispatch_from_host(
        &mut self,
        doc: &mut Document,
        node: NodeId,
        kind: &str,
        bubbles: bool,
        cancelable: bool,
    ) -> bool {
        self.run(doc, |vm| {
            events::dispatch_from_host(vm, node, kind, bubbles, cancelable)
        })
    }

    /// Retire un écouteur de l'hôte. Renvoie `false` s'il n'existe pas.
    pub(crate) fn remove_host_listener(&mut self, id: u64) -> bool {
        events::remove_host_listener(&mut self.vm, id)
    }

    /// Exécute les minuteurs arrivés à échéance à l'instant `now`.
    pub(crate) fn run_timers(&mut self, doc: &mut Document, now: Instant) {
        if let Some(h) = host(&mut self.vm) {
            h.clock = h.clock.max(now);
        }
        if !host(&mut self.vm).is_some_and(|h| h.timers.iter().any(|t| t.due <= now)) {
            return;
        }
        self.run(doc, |vm| {
            for _ in 0..MAX_TIMERS_PER_TICK {
                let Some(h) = host(vm) else { return };
                // Le minuteur échu le plus ancien d'abord.
                let Some(index) = h
                    .timers
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.due <= now)
                    .min_by_key(|(_, t)| (t.due, t.id))
                    .map(|(i, _)| i)
                else {
                    return;
                };
                // Each callback is a task of its own.
                h.task_serial += 1;
                let callback = h.timers[index].callback.clone();
                let args = if h.timers[index].frame {
                    // HTML Standard §8.10: the callback receives the
                    // current high resolution time.
                    vec![Value::Number(coarsen(h.elapsed_ms()))]
                } else {
                    h.timers[index].args.clone()
                };
                match h.timers[index].repeat {
                    Some(period) => h.timers[index].due = now + period,
                    None => {
                        let timer = h.timers.swap_remove(index);
                        unroot_timer(vm, &timer);
                    }
                }
                if let Err(thrown) = vm.call(&callback, &Value::Undefined, &args) {
                    report(vm, &thrown);
                }
                // Point de contrôle des microtâches après chaque rappel.
                tasks::checkpoint(vm);
                if vm.was_interrupted() {
                    // Un script qui boucle perd ses minuteurs : la page reste utilisable.
                    if let Some(h) = host(vm) {
                        h.timers.clear();
                    }
                    return;
                }
            }
        });
    }

    /// Navigations demandées par les scripts depuis le dernier appel.
    pub(crate) fn take_navigations(&mut self) -> Vec<crate::Navigation> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.navigations))
            .unwrap_or_default()
    }

    /// L'embarqueur a parcouru l'historique de `delta` entrées sans changer
    /// de document : l'adresse devient `url`, et les scripts en sont prévenus
    /// (`popstate`, `hashchange`).
    pub(crate) fn traverse(&mut self, doc: &mut Document, url: &Url, delta: i32) {
        self.run(doc, |vm| {
            let Some(h) = host(vm) else { return };
            let before = Value::string(h.url.as_str());
            h.url = url.clone();
            let Some(hooks) = h.hooks.clone() else { return };
            let outcome = vm
                .get(&hooks, "traverse")
                .and_then(|f| vm.call(&f, &hooks, &[Value::Number(f64::from(delta)), before]));
            if let Err(thrown) = outcome {
                report(vm, &thrown);
            }
        });
    }

    /// Goes to `url`, an address of this document that names an element of it:
    /// see [`same_document`].
    pub(crate) fn go_to_fragment(&mut self, doc: &mut Document, url: &Url) {
        self.run(doc, |vm| {
            if let Err(thrown) = to_fragment(vm, url, false) {
                report(vm, &thrown);
            }
        });
    }

    /// Scrolls to the element that the address of the page names, if it is
    /// there.
    pub(crate) fn scroll_to_fragment(&mut self, doc: &mut Document) -> bool {
        self.run(doc, |vm| {
            geometry::scroll_to_fragment(vm, &Value::Undefined, &[])
                .is_ok_and(|found| found == Value::Bool(true))
        })
    }

    /// Clic sur `node` : comportement d'activation (case cochée, bouton de
    /// formulaire) autour de l'événement `click`. Renvoie `true` si un script
    /// a annulé l'action par défaut.
    /// Distribue l'événement de souris `kind` sur `target` ; voir
    /// [`fire_mouse`]. Renvoie `true` si un script l'a annulé.
    pub(crate) fn mouse_event(
        &mut self,
        doc: &mut Document,
        kind: &str,
        target: Option<NodeId>,
        related: Option<NodeId>,
        input: &crate::MouseInput,
    ) -> bool {
        self.run(doc, |vm| {
            fire_mouse(vm, kind, target, related, input, (0.0, 0.0), true)
        })
    }

    /// Molette de (`dx`, `dy`) au-dessus de `target` : `wheel`, puis
    /// l'ancien `mousewheel`. Ils ne s'annulent que si un écouteur non
    /// passif existe. Renvoie `true` si le défilement est annulé.
    pub(crate) fn wheel_event(
        &mut self,
        doc: &mut Document,
        target: Option<NodeId>,
        input: &crate::MouseInput,
        delta: (f32, f32),
    ) -> bool {
        self.run(doc, |vm| {
            let cancelable = host(vm).is_some_and(|h| h.wheel_listeners >= 2);
            let wheel = fire_mouse(vm, "wheel", target, None, input, delta, cancelable);
            let legacy = fire_mouse(vm, "mousewheel", target, None, input, delta, cancelable);
            wheel || legacy
        })
    }

    /// Point de contact `id` au point (`x`, `y`) de la fenêtre, la page
    /// ayant défilé de `scroll` : `kind` vaut `touchstart` (sur `target`),
    /// `touchmove`, `touchend` ou `touchcancel` (sur l'élément où le contact
    /// a commencé). `touchstart` et `touchmove` ne s'annulent que si un
    /// écouteur non passif les attend. Renvoie `true` si un script a annulé
    /// l'événement.
    pub(crate) fn touch_event(
        &mut self,
        doc: &mut Document,
        kind: &str,
        target: Option<NodeId>,
        id: u32,
        at: (f32, f32),
        scroll: (f32, f32),
    ) -> bool {
        self.run(doc, |vm| {
            let cancelable = match kind {
                "touchend" => true,
                "touchcancel" => false,
                _ => events::has_active_listener(vm, kind),
            };
            let Some(hooks) = host(vm).and_then(|h| h.hooks.clone()) else {
                return false;
            };
            let args = [
                Value::string(kind),
                wrap_opt(vm, target),
                Value::Number(f64::from(id)),
                Value::Number(f64::from(at.0)),
                Value::Number(f64::from(at.1)),
                Value::Number(f64::from(scroll.0)),
                Value::Number(f64::from(scroll.1)),
                Value::Bool(cancelable),
            ];
            let built = vm
                .get(&hooks, "touch")
                .and_then(|f| vm.call(&f, &hooks, &args));
            match built {
                Ok(pair @ Value::Object(_)) => {
                    let event = vm.get(&pair, "0").unwrap_or(Value::Undefined);
                    let origin = vm.get(&pair, "1").unwrap_or(Value::Undefined);
                    let node = node_of(vm, &origin);
                    events::fire_built(vm, node, &event, true)
                }
                Ok(_) => false,
                Err(thrown) => {
                    report(vm, &thrown);
                    false
                }
            }
        })
    }

    /// Écouteurs de molette de la page : 0 aucun, 1 des passifs seulement,
    /// 2 au moins un qui peut annuler le défilement.
    pub(crate) fn wheel_listeners(&mut self) -> u8 {
        host(&mut self.vm).map_or(0, |h| h.wheel_listeners)
    }

    pub(crate) fn click(
        &mut self,
        doc: &mut Document,
        node: NodeId,
        pointer: Option<&crate::MouseInput>,
    ) -> bool {
        self.run(doc, |vm| {
            if let Some(h) = host(vm) {
                h.keyboard = false;
            }
            // Le focus va à l'élément cliqué, ou quitte celui qui l'avait.
            let target = host(vm).and_then(|h| focus::focus_target(&h.doc, node));
            focus::move_focus(vm, target);
            let prevented = activate(vm, node, pointer, true);
            // A script may have turned the button into a field.
            if let Some(h) = host(vm) {
                focus::show_focus(h);
            }
            // Second clic d'un double clic.
            if let Some(pointer) = pointer.filter(|pointer| pointer.detail == 2) {
                fire_mouse(vm, "dblclick", Some(node), None, pointer, (0.0, 0.0), true);
            }
            prevented
        })
    }

    /// Touche enfoncée (`down`) ou relâchée : distribue `keydown` (et
    /// `keypress`) ou `keyup`. Renvoie `true` si un script a annulé l'action
    /// par défaut.
    pub(crate) fn key_event(
        &mut self,
        doc: &mut Document,
        down: bool,
        input: &crate::KeyInput<'_>,
    ) -> bool {
        self.run(doc, |vm| {
            if let Some(h) = host(vm).filter(|_| down && !input.ctrl && !input.alt && !input.meta) {
                h.keyboard = true;
                focus::show_focus(h);
            }
            let Some(hooks) = host(vm).and_then(|h| h.hooks.clone()) else {
                return false;
            };
            // La cible : l'élément qui a le focus, fût-il dans un arbre fantôme.
            let focused = host(vm).and_then(|h| h.doc.focus());
            let focused = wrap_opt(vm, focused);
            let args = [
                Value::Bool(down),
                Value::string(input.key),
                Value::string(input.code),
                Value::Bool(input.ctrl),
                Value::Bool(input.shift),
                Value::Bool(input.alt),
                Value::Bool(input.meta),
                Value::Bool(input.repeat),
                focused,
            ];
            match vm
                .get(&hooks, "key")
                .and_then(|f| vm.call(&f, &hooks, &args))
            {
                Ok(proceed) => {
                    // Aucun script ne s'y oppose : la touche fait son office.
                    if down && proceed.truthy() {
                        focus::default_key(vm, input);
                    }
                    !proceed.truthy()
                }
                Err(thrown) => {
                    report(vm, &thrown);
                    false
                }
            }
        })
    }

    /// Requêtes `fetch` émises par les scripts depuis le dernier appel.
    pub(crate) fn take_fetches(&mut self) -> Vec<crate::FetchRequest> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.fetch_queue))
            .unwrap_or_default()
    }

    /// Ordres WebSocket émis par les scripts depuis le dernier appel.
    pub(crate) fn take_socket_commands(&mut self) -> Vec<crate::SocketCommand> {
        host(&mut self.vm)
            .map(|h| std::mem::take(&mut h.socket_commands))
            .unwrap_or_default()
    }

    /// Vrai si la connexion WebSocket `id` est en cours dans cette page.
    pub(crate) fn has_socket(&mut self, id: u64) -> bool {
        sockets::known(&mut self.vm, id)
    }

    /// Remet aux scripts l'événement `event` de la connexion WebSocket `id`.
    pub(crate) fn socket_event(&mut self, doc: &mut Document, id: u64, event: crate::SocketEvent) {
        self.run(doc, |vm| sockets::deliver(vm, id, event));
    }

    /// Conclut la requête `fetch` d'identifiant `id` et exécute la suite du
    /// script qui l'attendait.
    pub(crate) fn complete_fetch(
        &mut self,
        doc: &mut Document,
        id: u64,
        result: Result<crate::FetchResponse, String>,
    ) {
        self.run(doc, |vm| settle_fetch(vm, id, result));
    }

    /// Distribue l'événement `scroll` aux zones `ids` qui ont défilé, puis
    /// `scrollend` aux zones `ended` dont le défilement s'est arrêté : sur
    /// le document pour la fenêtre, sur l'élément sinon.
    pub(crate) fn scroll_events(&mut self, doc: &mut Document, ids: &[u32], ended: &[u32]) {
        self.run(doc, |vm| {
            for (kind, list) in [("scroll", ids), ("scrollend", ended)] {
                for id in list {
                    let Some(h) = host(vm) else { return };
                    if *id == rutilium_compositor::ROOT_SCROLLER {
                        let document = h.doc.root();
                        events::dispatch_simple(vm, document, kind, true);
                    } else if let Some(document) = h.frames.get(id).map(|f| f.document) {
                        events::dispatch_simple(vm, document, kind, true);
                    } else if let Some(node) = h.doc.id_from_index(*id as usize)
                        // Une zone retirée du document entre-temps ne reçoit rien.
                        && h.doc.is_connected(node)
                    {
                        events::dispatch_simple(vm, node, kind, false);
                    }
                    tasks::checkpoint(vm);
                }
            }
        });
    }

    /// Distribue aux scripts les événements d'animation et de transition.
    pub(crate) fn animation_events(
        &mut self,
        doc: &mut Document,
        events: &[brookite::AnimationEvent],
    ) {
        self.run(doc, |vm| {
            for event in events {
                // Fin d'une animation de script : son `Animation` est prévenue.
                if event.kind == "finish" {
                    let hooks = host(vm).and_then(|h| h.hooks.clone());
                    if let Some(hooks) = hooks
                        && let Ok(finished) = vm.get(&hooks, "animationFinished")
                        && finished.as_object().is_some()
                    {
                        let id = event.name.parse::<f64>().unwrap_or(0.0);
                        if let Err(thrown) = vm.call(&finished, &hooks, &[Value::Number(id)]) {
                            report(vm, &thrown);
                        }
                    }
                    tasks::checkpoint(vm);
                    continue;
                }
                let transition = event.kind.starts_with("transition");
                let (interface, key) = if transition {
                    ("TransitionEvent", "propertyName")
                } else {
                    ("AnimationEvent", "animationName")
                };
                let global = Value::Object(vm.global());
                let outcome = (|| -> JsResult {
                    let constructor = vm.get(&global, interface)?;
                    let init = Value::Object(vm.new_object());
                    vm.set(&init, key, Value::string(&event.name))?;
                    vm.set(&init, "elapsedTime", Value::Number(event.elapsed))?;
                    vm.set(&init, "bubbles", Value::Bool(true))?;
                    let object = vm.construct(
                        &constructor,
                        &[Value::string(event.kind), init],
                        &constructor,
                    )?;
                    let target = wrap(vm, event.node);
                    let dispatch = vm.get(&target, "dispatchEvent")?;
                    vm.call(&dispatch, &target, &[object])
                })();
                if let Err(thrown) = outcome {
                    report(vm, &thrown);
                }
                tasks::checkpoint(vm);
            }
        });
    }

    /// Échéance du prochain minuteur.
    pub(crate) fn next_due(&mut self) -> Option<Instant> {
        host(&mut self.vm)?.timers.iter().map(|t| t.due).min()
    }

    /// Texte copié ou coupé dans un champ depuis le dernier appel.
    pub(crate) fn take_copied(&mut self) -> Option<String> {
        host(&mut self.vm).and_then(|h| h.copied.take())
    }

    /// Cadres chargés : l'élément `<iframe>` et le nœud de son document.
    pub(crate) fn frame_documents(&mut self, doc: &Document) -> Vec<(NodeId, NodeId)> {
        let Some(h) = host(&mut self.vm) else {
            return Vec::new();
        };
        let mut frames: Vec<(NodeId, NodeId)> = h
            .frames
            .iter()
            .filter_map(|(element, context)| {
                Some((doc.id_from_index(*element as usize)?, context.document))
            })
            .collect();
        frames.sort_by_key(|(element, _)| element.index());
        frames
    }

    /// Canevas redessinés depuis le dernier appel : index du nœud, largeur,
    /// hauteur et pixels RGBA non prémultipliés.
    pub(crate) fn take_canvas_frames(&mut self) -> Vec<(u32, u32, u32, Vec<u8>)> {
        canvas::take_frames(&mut self.vm)
    }

    /// Donne le focus au premier élément `autofocus`, si rien ne l'a.
    pub(crate) fn autofocus(&mut self, doc: &mut Document) {
        self.run(doc, focus::autofocus);
    }

    /// Colle `text` dans le champ qui a le focus.
    pub(crate) fn paste(&mut self, doc: &mut Document, text: &str) {
        self.run(doc, |vm| focus::paste(vm, text));
    }

    /// Vrai si le DOM a changé depuis le dernier appel.
    pub(crate) fn take_dirty(&mut self) -> bool {
        host(&mut self.vm).is_some_and(|h| std::mem::take(&mut h.dirty))
    }

    /// Moves `document.readyState` on and, past `loading`, tells the
    /// document with a `readystatechange` event.
    pub(crate) fn set_ready_state(&mut self, doc: &mut Document, state: &'static str) {
        if let Some(h) = host(&mut self.vm) {
            h.ready_state = state;
        }
        if state != "loading" {
            let root = doc.root();
            self.run(doc, |vm| {
                events::dispatch_progress(vm, root, "readystatechange")
            });
        }
    }

    pub(crate) fn set_viewport(&mut self, width: f32, height: f32) {
        if let Some(h) = host(&mut self.vm) {
            h.viewport = (width, height);
        }
    }

    pub(crate) fn take_console(&mut self) -> Vec<ConsoleMessage> {
        self.vm.take_console()
    }
}

// ---- Modules ---------------------------------------------------------------------

/// Chargeur de modules de la page : les textes ont été fournis d'avance par
/// l'embarqueur (voir `Page::pending_modules`).
fn load_module(vm: &mut Vm, specifier: &str, referrer: &str) -> Result<(String, String), String> {
    let referrer = Url::parse(referrer).map_err(|e| e.to_string())?;
    let map = host(vm).map(|h| std::sync::Arc::clone(&h.import_map));
    let url = map
        .and_then(|map| map.resolve(&referrer, specifier))
        .ok_or("this specifier names neither a path nor an address")?;
    let id = url.to_string();
    let source = host(vm)
        .and_then(|h| h.modules.get(&id))
        .ok_or_else(|| format!("{id} could not be loaded"))?
        .clone();
    Ok((id, source))
}

// ---- fetch -----------------------------------------------------------------------
//
// La page ne fait pas de réseau elle-même : `fetch` enregistre une requête que
// l'embarqueur exécute (voir `Page::take_fetches`), puis la réponse revient
// par `Page::complete_fetch`. La politique de même origine est appliquée ici,
// au moment de livrer la réponse au script.

/// Nombre maximal de requêtes en cours pour une page, toutes natures
/// confondues (`fetch`, modules, scripts ajoutés) : elles partagent la même
/// table, et le graphe de modules d'une application en occupe vite une
/// centaine.
const MAX_PENDING_FETCHES: usize = 512;

/// Identifiants de requêtes, uniques dans tout le processus : une réponse
/// tardive ne peut pas être prise pour celle d'une autre page.
static NEXT_FETCH_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct PendingFetch {
    /// Adresse demandée (avant redirections).
    url: Url,
    resolve: Value,
    reject: Value,
    /// Élément `<script>` dont la réponse est le source : elle n'est pas
    /// remise à un script, donc pas soumise à la politique de même origine.
    script: Option<NodeId>,
    /// Chargement de modules auquel la réponse est destinée.
    module: Option<usize>,
    /// Realm of the window that asked: the response is checked against its
    /// origin and handed to it, whichever window is current when it comes.
    realm: usize,
    /// What the script may read of the answer.
    mode: crate::FetchMode,
    credentials: crate::Credentials,
}

/// Rejette la promesse d'un `fetch` avec une `TypeError`.
fn reject_fetch(vm: &mut Vm, reject: &Value, message: &str) -> JsResult<()> {
    let error = vm.error("TypeError", &format!("fetch : {message}"));
    vm.call(reject, &Value::Undefined, &[error]).map(|_| ())
}

/// En-têtes d'une requête donnés par un script : un objet `{ nom: valeur }`
/// ou un tableau de paires. Les en-têtes interdits sont écartés sans bruit ;
/// un nom ou une valeur invalide est une erreur.
fn request_headers(vm: &mut Vm, source: &Value) -> JsResult<Result<Vec<(String, String)>, String>> {
    let mut headers = Vec::new();
    if source.as_object().is_none() {
        return Ok(Ok(headers));
    }
    let global = Value::Object(vm.global());
    let array = vm.get(&global, "Array")?;
    // Itérable (tableau de paires, `Headers`, `Map`) : `Array.from` en tire
    // les paires ; sinon ce sont les propriétés de l'objet.
    let symbol = vm.get(&global, "Symbol")?;
    let iterator = vm.get(&symbol, "iterator")?;
    let iterable = match vm.to_key(&iterator) {
        Ok(key) => {
            let method = vm.get_key(source, &key)?;
            vm.type_of(&method) == "function"
        }
        Err(_) => false,
    };
    let pairs = if iterable {
        let from = vm.get(&array, "from")?;
        vm.call(&from, &array, std::slice::from_ref(source))?
    } else {
        let object = vm.get(&global, "Object")?;
        let entries = vm.get(&object, "entries")?;
        vm.call(&entries, &object, std::slice::from_ref(source))?
    };
    let length = vm.get(&pairs, "length")?;
    let count = vm.to_number(&length)?;
    let mut index = 0.0;
    while index < count {
        let pair = vm.get(&pairs, &index.to_string())?;
        index += 1.0;
        let (name, value) = (vm.get(&pair, "0")?, vm.get(&pair, "1")?);
        let name = vm.to_string(&name)?.to_string();
        let value = vm.to_string(&value)?.trim().to_owned();
        if !crate::cors::is_header_name(&name) {
            return Ok(Err(format!("invalid header name: '{name}'")));
        }
        if !crate::cors::is_header_value(&value) {
            return Ok(Err(format!("invalid value for header '{name}'")));
        }
        if !crate::cors::is_forbidden_header(&name) {
            headers.push((name, value));
        }
    }
    Ok(Ok(headers))
}

/// Requête décrite par les arguments de `fetch`, ou la raison de son refus.
struct Outgoing {
    address: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    mode: crate::FetchMode,
    credentials: crate::Credentials,
    redirect: crate::RedirectMode,
}

fn outgoing(vm: &mut Vm, args: &[Value]) -> JsResult<Result<Outgoing, String>> {
    // Adresse : chaîne, ou objet muni d'une propriété `url`.
    let input = arg(args, 0);
    let address = match &input {
        Value::Object(_) => {
            let url = vm.get(&input, "url")?;
            if url == Value::Undefined {
                vm.to_string(&input)?
            } else {
                vm.to_string(&url)?
            }
        }
        other => vm.to_string(other)?,
    }
    .to_string();
    let init = arg(args, 1);
    let member = |vm: &mut Vm, name: &str| -> JsResult {
        if init.as_object().is_some() {
            vm.get(&init, name)
        } else {
            Ok(Value::Undefined)
        }
    };
    let method = match member(vm, "method")? {
        Value::Undefined => "GET".to_owned(),
        other => {
            let name = vm.to_string(&other)?;
            if !crate::cors::is_allowed_method(&name) {
                return Ok(Err(format!("method '{name}' is not allowed")));
            }
            crate::cors::normalize_method(&name)
        }
    };
    // `fetch.js` has checked these words.
    let word = |vm: &mut Vm, name: &str| -> JsResult<String> {
        Ok(match member(vm, name)? {
            Value::String(word) => word.to_string(),
            _ => String::new(),
        })
    };
    let mode = match word(vm, "mode")?.as_str() {
        "no-cors" => crate::FetchMode::NoCors,
        "same-origin" => crate::FetchMode::SameOrigin,
        _ => crate::FetchMode::Cors,
    };
    let credentials = match word(vm, "credentials")?.as_str() {
        "omit" => crate::Credentials::Omit,
        "include" => crate::Credentials::Include,
        _ => crate::Credentials::SameOrigin,
    };
    let redirect = match word(vm, "redirect")?.as_str() {
        "error" => crate::RedirectMode::Error,
        "manual" => crate::RedirectMode::Manual,
        _ => crate::RedirectMode::Follow,
    };
    let header_source = member(vm, "headers")?;
    let mut headers = match request_headers(vm, &header_source)? {
        Ok(headers) => headers,
        Err(message) => return Ok(Err(message)),
    };
    let body = match member(vm, "body")? {
        Value::Undefined | Value::Null => Vec::new(),
        other => {
            if matches!(method.as_str(), "GET" | "HEAD") {
                return Ok(Err(format!("a {method} request cannot have a body")));
            }
            // LIMITE : le corps est pris pour du texte ; des paramètres
            // d'URL partent comme un formulaire.
            let form = match &other {
                Value::Object(_) => {
                    let constructor = vm.get(&other, "constructor")?;
                    let name = vm.get(&constructor, "name")?;
                    name == Value::string("URLSearchParams")
                }
                _ => false,
            };
            let text = vm.to_string(&other)?;
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            {
                headers.push((
                    "Content-Type".to_owned(),
                    if form {
                        "application/x-www-form-urlencoded;charset=UTF-8".to_owned()
                    } else {
                        "text/plain;charset=UTF-8".to_owned()
                    },
                ));
            }
            text.as_bytes().to_vec()
        }
    };
    // Corps binaire : une chaîne d'un caractère (0 à 255) par octet.
    let body = match member(vm, "binaryBody")? {
        Value::String(binary) => {
            if matches!(method.as_str(), "GET" | "HEAD") {
                return Ok(Err(format!("a {method} request cannot have a body")));
            }
            binary
                .chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
                .collect()
        }
        _ => body,
    };
    Ok(Ok(Outgoing {
        address,
        method,
        headers,
        body,
        mode,
        credentials,
        redirect,
    }))
}

/// The request that the page sends for `request`, if it may send it.
fn page_request(h: &DomHost, request: Outgoing) -> Result<crate::FetchRequest, String> {
    let url = h
        .url
        .join(&request.address)
        .map_err(|error| format!("invalid address ({error})"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "protocol '{}' is not available to scripts",
            url.scheme()
        ));
    }
    let mut headers = request.headers;
    if request.mode == crate::FetchMode::NoCors {
        // Another origin is not asked: nothing out of the ordinary goes there.
        if !matches!(request.method.as_str(), "GET" | "HEAD" | "POST") {
            return Err(format!(
                "method '{}' is not allowed in 'no-cors' mode",
                request.method
            ));
        }
        headers.retain(|(name, value)| crate::cors::is_safelisted(name, value));
    }
    Ok(crate::FetchRequest {
        id: NEXT_FETCH_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        initiator: h.initiator(),
        url,
        method: request.method,
        headers,
        body: request.body,
        mode: request.mode,
        credentials: request.credentials,
        redirect: request.redirect,
    })
}

fn fetch(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let (promise, resolve, reject) = vm.promise_with_resolvers();
    let request = match outgoing(vm, args)? {
        Ok(request) => request,
        Err(message) => {
            reject_fetch(vm, &reject, &message)?;
            return Ok(promise);
        }
    };
    let Some(h) = host(vm) else {
        return Ok(promise);
    };
    let request = page_request(h, request);
    let refusal = match request {
        Err(message) => Some(message),
        Ok(_) if h.fetches.len() >= MAX_PENDING_FETCHES => {
            Some("too many requests in progress".to_owned())
        }
        Ok(request) => {
            h.fetches.insert(
                request.id,
                PendingFetch {
                    url: request.url.clone(),
                    resolve: resolve.clone(),
                    reject: reject.clone(),
                    script: None,
                    module: None,
                    realm: h.realm,
                    mode: request.mode,
                    credentials: request.credentials,
                },
            );
            h.fetch_queue.push(request);
            None
        }
    };
    match refusal {
        Some(message) => reject_fetch(vm, &reject, &message)?,
        None => {
            // Les fonctions de résolution doivent survivre jusqu'à la réponse.
            vm.add_root(resolve);
            vm.add_root(reject);
        }
    }
    Ok(promise)
}

/// `fetchNow(address, options)`: like `fetch`, but the page waits for the
/// answer, which is returned; throws if there is none. For the synchronous
/// requests of `XMLHttpRequest`, through the embedder's synchronous fetcher.
fn fetch_now(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let answer = match outgoing(vm, args)? {
        Err(message) => Err(message),
        Ok(request) => match host(vm) {
            None => Err("the page is gone".to_owned()),
            Some(h) => page_request(h, request).and_then(|request| {
                let fetcher = h
                    .blocking_fetcher
                    .clone()
                    .ok_or("synchronous requests are not available")?;
                let response = fetcher(&request)?;
                let response = readable(
                    &request.initiator,
                    (request.mode, request.credentials),
                    response,
                )?;
                Ok((request, response))
            }),
        },
    };
    match answer {
        Ok((request, response)) => make_response(vm, &request.url, response),
        Err(message) => Err(vm.error("TypeError", &message)),
    }
}

/// Politique de même origine : ce qu'un script de `document` peut lire de
/// `response`. The embedder has checked each step of the request
/// ([`crate::follow`]); if it says nothing of it, the last one is checked here.
fn readable(
    document: &Url,
    (mode, credentials): (crate::FetchMode, crate::Credentials),
    mut response: crate::FetchResponse,
) -> Result<crate::FetchResponse, String> {
    use crate::{FetchMode, ResponseKind};
    let origin = document.origin();
    let include = credentials == crate::Credentials::Include;
    let own = origin.is_tuple() && origin == response.url.origin();
    if response.kind == ResponseKind::Basic && !own {
        response.kind = match mode {
            FetchMode::NoCors => ResponseKind::Opaque,
            FetchMode::Cors | FetchMode::SameOrigin => {
                crate::origin_allowed(&response.headers, &origin.ascii_serialization(), include)
                    .map_err(|what| {
                        let host = response.url.host_str().unwrap_or("the remote host");
                        format!("response from {host} {what}")
                    })?;
                ResponseKind::Cors
            }
        };
    }
    match response.kind {
        ResponseKind::Basic => {}
        ResponseKind::Cors => {
            response.headers = crate::cors::exposed_headers(response.headers, include);
        }
        ResponseKind::Opaque | ResponseKind::OpaqueRedirect => {
            response.status = 0;
            response.headers.clear();
            response.body.clear();
        }
    }
    Ok(response)
}

fn settle_fetch(vm: &mut Vm, id: u64, result: Result<crate::FetchResponse, String>) {
    let Some(h) = host(vm) else { return };
    let Some(pending) = h.fetches.remove(&id) else {
        // Requête inconnue : réponse destinée à une page déjà remplacée.
        return;
    };
    // What was asked for belongs to the window that asked: a script runs
    // there, the same-origin policy is its own, and the response is built
    // there. In a page with frames of several origins, the current window
    // may be another one.
    let previous = vm.realm();
    vm.set_realm(pending.realm);
    if let Some(script) = pending.script {
        scripts::loaded(vm, script, result);
        vm.set_realm(previous);
        return;
    }
    if let Some(load) = pending.module {
        // LIMIT: only an opaque origin needs the server's permission, see
        // the header of `modules`.
        let opaque = host(vm)
            .filter(|h| h.sandbox.is_opaque())
            .map(|h| h.initiator());
        let checked = result.and_then(|response| {
            if let Some(nowhere) = &opaque {
                return readable(nowhere, (pending.mode, pending.credentials), response);
            }
            Ok(response)
        });
        modules::loaded(vm, load, &pending.url, checked);
        vm.set_realm(previous);
        return;
    }
    let Some(document) = host(vm).map(|h| h.initiator()) else {
        vm.set_realm(previous);
        return;
    };
    vm.remove_root(&pending.resolve);
    vm.remove_root(&pending.reject);
    let checked = result
        .and_then(|response| readable(&document, (pending.mode, pending.credentials), response));
    let outcome = match checked {
        Ok(response) => make_response(vm, &pending.url, response)
            .and_then(|object| vm.call(&pending.resolve, &Value::Undefined, &[object])),
        Err(message) => reject_fetch(vm, &pending.reject, &message).map(|()| Value::Undefined),
    };
    if let Err(thrown) = outcome {
        report(vm, &thrown);
    }
    vm.set_realm(previous);
}

/// Objet `Response` remis au script.
fn make_response(vm: &mut Vm, requested: &Url, response: crate::FetchResponse) -> JsResult {
    use crate::ResponseKind;
    let object = Value::Object(vm.new_object());
    vm.set(
        &object,
        "ok",
        Value::Bool((200..300).contains(&response.status)),
    )?;
    vm.set(&object, "status", Value::Number(f64::from(response.status)))?;
    vm.set(&object, "statusText", Value::string(""))?;
    let opaque = response.kind == ResponseKind::Opaque;
    let mut url = response.url.clone();
    url.set_fragment(None);
    let url = if opaque { "" } else { url.as_str() };
    vm.set(&object, "url", Value::string(url))?;
    vm.set(
        &object,
        "redirected",
        Value::Bool(!opaque && *requested != response.url),
    )?;
    vm.set(
        &object,
        "type",
        Value::string(match response.kind {
            ResponseKind::Basic => "basic",
            ResponseKind::Cors => "cors",
            ResponseKind::Opaque => "opaque",
            ResponseKind::OpaqueRedirect => "opaqueredirect",
        }),
    )?;

    // En-têtes : paires (nom, valeur) à plat dans les données des fonctions.
    let pairs: Vec<Value> = response
        .headers
        .iter()
        .flat_map(|(name, value)| [Value::string(name), Value::string(value)])
        .collect();
    let headers = vm.new_object();
    let get = vm.new_native_data(headers_get, pairs.clone());
    let has = vm.new_native_data(headers_has, pairs.clone());
    let for_each = vm.new_native_data(headers_for_each, pairs);
    vm.define_hidden(headers, "get", get);
    vm.define_hidden(headers, "has", has);
    vm.define_hidden(headers, "forEach", for_each);
    vm.set(&object, "headers", Value::Object(headers))?;

    let text = String::from_utf8_lossy(&response.body);
    let text = Value::string(text.strip_prefix('\u{feff}').unwrap_or(&text));
    let Some(id) = object.as_object() else {
        return Ok(object);
    };
    let text_fn = vm.new_native_data(response_text, vec![text.clone()]);
    let json_fn = vm.new_native_data(response_json, vec![text]);
    vm.define_hidden(id, "text", text_fn);
    vm.define_hidden(id, "json", json_fn);
    // Octets du corps, un caractère par octet (voir `fetch.js`).
    let binary: String = response.body.iter().map(|byte| char::from(*byte)).collect();
    let binary_fn = vm.new_native_data(response_binary, vec![Value::string(&binary)]);
    vm.define_hidden(id, "binary", binary_fn);
    Ok(object)
}

/// Valeurs de l'en-tête `name` parmi les paires `data`, jointes par « , ».
fn header_value(vm: &mut Vm, data: &[Value], name: &Value) -> JsResult<Option<String>> {
    let name = vm.to_string(name)?;
    let values: Vec<&str> = data
        .chunks(2)
        .filter_map(|pair| match pair {
            [Value::String(n), Value::String(v)] if n.eq_ignore_ascii_case(&name) => Some(&**v),
            _ => None,
        })
        .collect();
    Ok((!values.is_empty()).then(|| values.join(", ")))
}

fn headers_get(vm: &mut Vm, data: &[Value], _this: &Value, args: &[Value]) -> JsResult {
    Ok(header_value(vm, data, &arg(args, 0))?.map_or(Value::Null, |v| Value::string(&v)))
}

fn headers_has(vm: &mut Vm, data: &[Value], _this: &Value, args: &[Value]) -> JsResult {
    Ok(Value::Bool(
        header_value(vm, data, &arg(args, 0))?.is_some(),
    ))
}

/// `headers.forEach(rappel)` : `rappel(valeur, nom, headers)` pour chaque en-tête.
fn headers_for_each(vm: &mut Vm, data: &[Value], this: &Value, args: &[Value]) -> JsResult {
    let callback = arg(args, 0);
    let this_arg = arg(args, 1);
    for pair in data.chunks(2) {
        if let [name, value] = pair {
            vm.call(
                &callback,
                &this_arg,
                &[value.clone(), name.clone(), this.clone()],
            )?;
        }
    }
    Ok(Value::Undefined)
}

fn response_binary(_vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    Ok(data.first().cloned().unwrap_or(Value::Undefined))
}

fn response_text(vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    let text = data.first().cloned().unwrap_or(Value::Undefined);
    Ok(vm.promise_resolved(text))
}

fn response_json(vm: &mut Vm, data: &[Value], _this: &Value, _args: &[Value]) -> JsResult {
    let text = data.first().cloned().unwrap_or(Value::Undefined);
    let json = vm.get(&Value::Object(vm.global()), "JSON")?;
    let parse = vm.get(&json, "parse")?;
    Ok(match vm.call(&parse, &json, &[text]) {
        Ok(value) => vm.promise_resolved(value),
        Err(thrown) => vm.promise_rejected(thrown),
    })
}

// ---- Navigation ------------------------------------------------------------------

/// `registerInterface(balise, prototype)` : les éléments HTML de cette
/// balise prendront ce prototype.
fn register_interface(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let tag = vm.to_string(&arg(args, 0))?.to_string();
    let proto = arg(args, 1);
    if let Some(id) = proto.as_object() {
        vm.add_root(proto);
        if let Some(h) = host(vm) {
            h.tag_protos.insert(tag, id);
        }
    }
    Ok(Value::Undefined)
}

/// `locationHref()` : l'adresse courante du document.
fn location_href(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(host(vm).map_or(Value::Undefined, |h| Value::string(h.url.as_str())))
}

/// `navigate(nature, valeur, corps, cible)` : consigne une navigation pour
/// l'embarqueur. `pushState` et `replaceState` changent tout de suite
/// l'adresse du document, qui doit rester dans son origine.
///
/// The window of a frame navigates that frame, not the page, unless
/// `cible` (the `target` of a form) says otherwise.
///
/// A sandboxed document does not navigate what is around it, nor sends
/// its forms (`submit`, `post`), unless its `sandbox` attribute allows it.
///
/// LIMIT: a form that a frame posts to itself is not sent: the frame keeps
/// its document. `history.back()` in a frame is that of the page.
fn navigate(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let kind = vm.to_string(&arg(args, 0))?;
    let value = arg(args, 1);
    let name = match arg(args, 3) {
        Value::Undefined | Value::Null => String::new(),
        name => vm.to_string(&name)?.to_string(),
    };
    let sandbox = host(vm).map_or_else(Default::default, |h| h.sandbox);
    if matches!(&*kind, "submit" | "post") && sandbox.blocks_forms() {
        return Ok(Value::Undefined);
    }
    let Some(target) = frames::navigated_realm(vm, &name) else {
        return Ok(Value::Undefined);
    };
    let in_frame = target != 0;
    let request = match &*kind {
        "stop" => {
            frames::stop(vm, target);
            return Ok(Value::Undefined);
        }
        "reload" if in_frame => {
            if let Some(url) = host(vm).map(|h| h.url.clone()) {
                frames::go(vm, target, url);
            }
            return Ok(Value::Undefined);
        }
        "reload" => crate::Navigation::Reload,
        // The history is that of the page.
        "traverse" if in_frame && sandbox.blocks_top_navigation(false) => {
            return Ok(Value::Undefined);
        }
        "traverse" => {
            let delta = vm.to_number(&value)?;
            #[expect(clippy::cast_possible_truncation, reason = "nombre de pages, borné")]
            let delta = delta.clamp(-1_000.0, 1_000.0) as i32;
            crate::Navigation::Traverse(delta)
        }
        _ => {
            let text = vm.to_string(&value)?;
            let Some(h) = host(vm) else {
                return Ok(Value::Undefined);
            };
            let Ok(url) = h.url.join(&text) else {
                return Err(vm.error("SyntaxError", &format!("invalid address: {text}")));
            };
            match &*kind {
                "pushState" | "replaceState" => {
                    if url.origin() != h.url.origin() {
                        return Err(dom_exception(
                            vm,
                            "SecurityError",
                            "the address must stay within the origin of the document",
                        ));
                    }
                    h.url = url.clone();
                    // The address of a frame is not that of the page.
                    if in_frame {
                        return Ok(Value::Undefined);
                    }
                    crate::Navigation::SameDocument {
                        url,
                        replace: &*kind == "replaceState",
                    }
                }
                "post" if in_frame => return Ok(Value::Undefined),
                "post" => {
                    let body = vm.to_string(&arg(args, 2))?;
                    crate::Navigation::Load {
                        url,
                        replace: false,
                        post: Some(crate::FormPost {
                            content_type: "application/x-www-form-urlencoded".to_owned(),
                            body: body.as_bytes().to_vec(),
                        }),
                    }
                }
                _ if in_frame => {
                    frames::go(vm, target, url);
                    return Ok(Value::Undefined);
                }
                "assign" | "replace" if same_document(&h.url, &url) => {
                    let replace = &*kind == "replace";
                    to_fragment(vm, &url, replace)?;
                    return Ok(Value::Undefined);
                }
                _ => crate::Navigation::Load {
                    url,
                    replace: &*kind == "replace",
                    post: None,
                },
            }
        }
    };
    if let Some(h) = host(vm) {
        h.navigations.push(request);
    }
    Ok(Value::Undefined)
}

/// True if going from `current` to `url` only changes the fragment: the
/// document stays.
pub(crate) fn same_document(current: &Url, url: &Url) -> bool {
    let without = |url: &Url| {
        let mut url = url.clone();
        url.set_fragment(None);
        url
    };
    url.fragment().is_some() && without(current) == without(url)
}

/// Goes to `url`, which [`same_document`] has accepted.
fn to_fragment(vm: &mut Vm, url: &Url, replace: bool) -> JsResult {
    let Some(hooks) = host(vm).and_then(|h| h.hooks.clone()) else {
        return Ok(Value::Undefined);
    };
    let go = vm.get(&hooks, "toFragment")?;
    vm.call(
        &go,
        &hooks,
        &[Value::string(url.as_str()), Value::Bool(replace)],
    )
}

/// The link that a click on `node` follows: the one around it, unless something
/// stands in between that has the click for itself: a box to check, the button
/// of a form, or the label of a field. What does nothing by itself when clicked
/// lets the click through to the link, as in Chromium.
pub(crate) fn clicked_link(doc: &Document, node: NodeId) -> Option<NodeId> {
    let in_form = |node: NodeId| {
        let mut around = doc.ancestors(node);
        around.any(|n| doc.element(n).is_some_and(|e| e.is_html("form")))
    };
    let active = |node: &NodeId| {
        let Some(e) = doc.element(*node) else {
            return false;
        };
        let kind = e.attr("type").unwrap_or_default().to_ascii_lowercase();
        if e.is_html("a") || e.is_html("area") {
            return e.has_attr("href");
        }
        if e.is_html("label") {
            return focus::labeled_control(doc, *node).is_some();
        }
        if doc.is_summary(*node) {
            return true;
        }
        let button = e.is_html("button");
        if e.has_attr("disabled") || !button && !e.is_html("input") {
            return false;
        }
        let sends = match kind.as_str() {
            "checkbox" | "radio" | "file" | "color" if !button => return true,
            "submit" | "reset" => true,
            "image" => !button,
            _ => button && kind != "button",
        };
        e.has_attr("popovertarget") || sends && (e.has_attr("form") || in_form(*node))
    };
    std::iter::once(node)
        .chain(doc.ancestors(node))
        .find(active)
        .filter(|found| doc.element(*found).is_some_and(|e| e.has_attr("href")))
}

/// The link that a click on `node` follows. To be asked before the click: what
/// listens to it may move `node`, and change the address of the link.
fn link_around(vm: &mut Vm, node: NodeId) -> Option<NodeId> {
    clicked_link(&host(vm)?.doc, node)
}

/// Follows `link`, for a click that a script made: the embedder follows those
/// of the user.
fn follow_link(vm: &mut Vm, link: Option<NodeId>) -> JsResult<()> {
    let Some(h) = host(vm) else { return Ok(()) };
    let connected = link.is_some_and(|link| h.doc.is_connected(link));
    let link = link.and_then(|link| h.doc.element(link));
    let Some((link, href)) = link.and_then(|link| Some((link, link.attr("href")?))) else {
        return Ok(());
    };
    // An `<area>` out of the page is no part of an image any more.
    if link.is_html("area") && !connected {
        return Ok(());
    }
    // LIMIT: a file to save is not saved, nor a page opened in another tab.
    let elsewhere = link
        .attr("target")
        .is_some_and(|target| target.eq_ignore_ascii_case("_blank"));
    if link.attr("download").is_some() || elsewhere {
        return Ok(());
    }
    let base = document_base(&h.doc, &h.url);
    let Ok(url) = Url::parse(&base)
        .unwrap_or_else(|_| h.url.clone())
        .join(href)
    else {
        return Ok(());
    };
    if !matches!(url.scheme(), "http" | "https" | "file") {
        return Ok(());
    }
    let target = Value::string(link.attr("target").unwrap_or_default());
    let request = [
        Value::string("assign"),
        Value::string(url.as_str()),
        Value::Undefined,
        target,
    ];
    navigate(vm, &Value::Undefined, &request).map(|_| ())
}

// ---- URL -------------------------------------------------------------------------

/// Composants de `url`, dans l'ordre attendu par le prélude : href, protocol,
/// username, password, host, hostname, port, pathname, search, hash, origin.
fn url_parts(vm: &mut Vm, url: &Url) -> Value {
    use url::quirks;
    let origin = quirks::origin(url);
    let items = [
        quirks::href(url),
        quirks::protocol(url),
        quirks::username(url),
        quirks::password(url),
        quirks::host(url),
        quirks::hostname(url),
        quirks::port(url),
        quirks::pathname(url),
        quirks::search(url),
        quirks::hash(url),
        origin.as_str(),
    ]
    .map(Value::string)
    .to_vec();
    vm.new_array(items)
}

/// `parseUrl(texte, base)` : les composants de l'adresse, ou `null`.
fn parse_url(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let input = vm.to_string(&arg(args, 0))?;
    let parsed = match arg(args, 1) {
        Value::Undefined => Url::parse(&input),
        base => {
            let base = vm.to_string(&base)?;
            Url::parse(&base).and_then(|base| base.join(&input))
        }
    };
    Ok(match parsed {
        Ok(url) => url_parts(vm, &url),
        Err(_) => Value::Null,
    })
}

/// `changeUrl(href, rang, valeur)` : applique le mutateur du composant de
/// rang `rang` (URL Standard §6.1) et rend les nouveaux composants. Une
/// valeur refusée laisse l'adresse telle quelle.
fn change_url(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    use url::quirks;
    let href = vm.to_string(&arg(args, 0))?;
    let rank = vm.to_number(&arg(args, 1))?;
    let value = vm.to_string(&arg(args, 2))?;
    let Ok(mut url) = Url::parse(&href) else {
        return Ok(Value::Null);
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rang choisi par le prélude, entre 1 et 9"
    )]
    let rank = rank as u8;
    // Les mutateurs faillibles signalent un refus, sans autre effet.
    let _refused = match rank {
        1 => quirks::set_protocol(&mut url, &value),
        2 => quirks::set_username(&mut url, &value),
        3 => quirks::set_password(&mut url, &value),
        4 => quirks::set_host(&mut url, &value),
        5 => quirks::set_hostname(&mut url, &value),
        6 => quirks::set_port(&mut url, &value),
        7 => {
            quirks::set_pathname(&mut url, &value);
            Ok(())
        }
        8 => {
            quirks::set_search(&mut url, &value);
            Ok(())
        }
        9 => {
            quirks::set_hash(&mut url, &value);
            Ok(())
        }
        _ => Ok(()),
    };
    Ok(url_parts(vm, &url))
}

// ---- Couverture du DOM -----------------------------------------------------------

/// Voir [`crate::dom_coverage_report`].
pub(crate) fn dom_coverage_report() -> String {
    use std::fmt::Write as _;

    let Ok(url) = Url::parse("https://rutilium.test/") else {
        return String::new();
    };
    let mut doc = rutilium_html::parse_document(
        "<!DOCTYPE html><title>t</title><p id=p class=c style='color: red'>texte<!--c--></p>",
    );
    let mut engine = ScriptEngine::new(&url);

    // Un membre par ligne : interface, nature (c, a, o), nom, statique.
    let mut members = String::new();
    for interface in crate::dom_idl::INTERFACES {
        let name = interface.name;
        for (constant, _) in interface.constants {
            let _ = write!(members, "['{name}','c','{constant}',1],");
        }
        for attribute in interface.attributes {
            let is_static = u8::from(attribute.is_static);
            let _ = write!(members, "['{name}','a','{}',{is_static}],", attribute.name);
        }
        for operation in interface.operations {
            let is_static = u8::from(operation.is_static);
            let _ = write!(members, "['{name}','o','{}',{is_static}],", operation.name);
        }
    }
    // Pour chaque interface, un objet d'essai ; un attribut IDL ne vaut jamais
    // `undefined`, ce qui distingue un attribut servi d'un attribut absent.
    // `style` répond à tout nom de propriété CSS : seul `cssText` y est un
    // attribut IDL réellement servi.
    let probe = format!(
        "(function () {{
           const el = document.getElementById('p'); let ev = null;
           el.addEventListener('click', e => {{ ev = e; }}); el.click();
           const kind = n => n && n.nodeType;
           const xml = document.implementation.createDocument(null, 'racine');
           const samples = {{
             Event: ev, CustomEvent: new CustomEvent('x'), EventTarget: el, Node: el, Element: el, HTMLElement: el, Document: document,
             DocumentType: kind(document.firstChild) === 10 ? document.firstChild : null,
             DocumentFragment: document.createDocumentFragment(), Storage: localStorage,
             CharacterData: el.firstChild, Text: el.firstChild,
             Comment: kind(el.lastChild) === 8 ? el.lastChild : null,
             DOMTokenList: el.classList, CSSStyleDeclaration: el.style,
             NodeList: document.querySelectorAll('p'), HTMLCollection: el.children,
             Range: document.createRange(), AbstractRange: document.createRange(),
             DOMImplementation: document.implementation, XMLDocument: xml,
             ProcessingInstruction: xml.createProcessingInstruction('cible', 'x'),
             CDATASection: xml.createCDATASection('x'),
             NamedNodeMap: el.attributes, Attr: el.getAttributeNode('id'),
           }};
           let out = '';
           for (const [iface, nature, name, isStatic] of [{members}]) {{
             let ok = false;
             try {{
               const target = isStatic ? globalThis[iface] : samples[iface];
               if (target !== null && target !== undefined) {{
                 if (nature === 'c') ok = typeof target[name] === 'number';
                 else if (nature === 'o') ok = typeof target[name] === 'function';
                 else if (iface === 'CSSStyleDeclaration') ok = name === 'cssText';
                 else ok = target[name] !== undefined;
               }}
             }} catch (e) {{}}
             out += ok ? '1' : '0';
           }}
           return out;
         }})()"
    );
    let flags = engine.run(&mut doc, |vm| {
        vm.eval(&probe)
            .map(|value| vm.display(&value))
            .unwrap_or_default()
    });
    let mut flags = flags.chars().map(|c| c == '1');

    let mut rows = String::new();
    let mut missing = String::new();
    let (mut total, mut done) = (0_usize, 0_usize);
    for interface in crate::dom_idl::INTERFACES {
        let mut absent: Vec<&str> = Vec::new();
        let mut count = |names: &mut dyn Iterator<Item = &'static str>| {
            let (mut all, mut ok) = (0_usize, 0_usize);
            for name in names {
                all += 1;
                if flags.next().unwrap_or(false) {
                    ok += 1;
                } else {
                    absent.push(name);
                }
            }
            (ok, all)
        };
        let constants = count(&mut interface.constants.iter().map(|(name, _)| *name));
        let attributes = count(&mut interface.attributes.iter().map(|a| a.name));
        let operations = count(&mut interface.operations.iter().map(|o| o.name));
        total += constants.1 + attributes.1 + operations.1;
        done += constants.0 + attributes.0 + operations.0;
        let cell = |(ok, all): (usize, usize)| {
            if all == 0 {
                "—".to_owned()
            } else {
                format!("{ok} / {all}")
            }
        };
        let _ = writeln!(
            rows,
            "| `{}` | {} | {} | {} | {} |",
            interface.name,
            interface
                .parent
                .map_or("—".to_owned(), |p| format!("`{p}`")),
            cell(constants),
            cell(attributes),
            cell(operations)
        );
        if !absent.is_empty() {
            let _ = writeln!(missing, "- `{}`: {}", interface.name, absent.join(", "));
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "nombres de membres petits devant 2^53"
    )]
    let rate = if total == 0 {
        0.0
    } else {
        done as f64 * 100.0 / total as f64
    };
    format!(
        "# DOM coverage\n\n\
         Members of the interfaces described by Rutilium's Web IDL files (`crates/rutilium-content/idl/`) \
         that scripts actually find, measured by querying a test page. \
         Generated by `cargo run -p rutilium -- --dom-coverage`.\n\n\
         The measure says that a member exists, not that it behaves as the standard requires: \
         that is the role of the Web Platform Tests (see `wpt.md`). Interfaces that Rutilium's \
         IDL does not describe yet (specific HTML elements, `Window`, observers, ranges…) \
         are not counted.\n\n\
         **Total: {done} members available out of {total} ({rate:.1}%).**\n\n\
         | Interface | Inherits from | Constants | Attributes | Operations |\n|---|---|---:|---:|---:|\n{rows}\n\
         ## Missing members\n\n{missing}"
    )
}
