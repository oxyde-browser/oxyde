//! Événements du DOM (DOM Standard §2) : `Event`, `CustomEvent`,
//! `EventTarget` et l'algorithme de distribution, avec ses phases de capture,
//! de cible et de bouillonnement.
//!
//! L'état d'un événement vit dans des emplacements internes de son objet
//! JavaScript, que le ramasse-miettes libère avec lui.
//!
//! LIMITES CONNUES : pas d'arbre fantôme (ni reciblage ni `composed`
//! effectif), pas de comportement d'activation, pas d'`AbortSignal` dans les
//! options d'écoute ; un gestionnaire `on<type>` est appelé après les
//! écouteurs de sa cible, quel que soit le moment où il a été posé.

use anatase::{JsResult, NativeFn, ObjId, Value, Vm};
use rutilium_dom::{Document, NodeId};

use super::{arg, host, node_of, report, wrap};

/// Cible d'un écouteur ou d'une distribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// L'objet global.
    Window,
    /// Un nœud du document, par son index.
    Node(u32),
    /// Un objet `EventTarget` créé par un script.
    Object(ObjId),
}

/// Écouteur enregistré par `addEventListener`.
pub(super) struct Listener {
    /// Identité de l'enregistrement, pour savoir s'il a été retiré pendant
    /// une distribution.
    id: u64,
    target: Target,
    kind: String,
    callback: Value,
    capture: bool,
    once: bool,
    /// Écouteur passif : son `preventDefault()` est sans effet.
    passive: bool,
    /// Écouteur de l'hôte : `callback` vaut alors `undefined`.
    native: bool,
    /// Le rappel d'un écouteur de l'hôte ; `None` pendant qu'il s'exécute.
    host: Option<HostListener>,
}

/// Ce qu'un écouteur de l'hôte apprend de l'événement qu'il reçoit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostEvent<'a> {
    /// Type de l'événement (`"click"`…).
    pub kind: &'a str,
    /// Cible de l'événement, si c'est un nœud.
    pub target: Option<NodeId>,
    /// Nœud dont l'écouteur est en train d'être appelé.
    pub current_target: NodeId,
    /// Phase : 1 capture, 2 cible, 3 bouillonnement.
    pub phase: u8,
    /// Vrai si `prevent_default` peut avoir un effet.
    pub cancelable: bool,
    /// Vrai si le navigateur a émis l'événement lui-même (`isTrusted`),
    /// faux s'il vient d'un script de la page ou d'une extension. Lu dans
    /// l'état interne de l'événement : rien de ce qu'un script écrit sur
    /// l'objet ne le change.
    pub is_trusted: bool,
}

/// Réponse d'un écouteur de l'hôte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventReply {
    /// Annule l'action par défaut, comme `preventDefault()`.
    pub prevent_default: bool,
    /// Arrête la propagation après la cible courante, comme `stopPropagation()`.
    pub stop_propagation: bool,
}

/// Écouteur de l'hôte : du code natif (demain, l'export d'une extension
/// Wasm) appelé pendant la distribution, au même rang que les écouteurs des
/// scripts. Il reçoit le document prêté à la tâche.
pub(super) type HostListener = Box<dyn FnMut(&HostEvent<'_>, &mut Document) -> EventReply + Send>;

/// Enregistre un écouteur de l'hôte sur `node` et rend son identité.
pub(super) fn add_host_listener(
    vm: &mut Vm,
    node: NodeId,
    kind: &str,
    capture: bool,
    listener: HostListener,
) -> Option<u64> {
    let h = host(vm)?;
    let id = h.next_listener;
    h.next_listener = h.next_listener.saturating_add(1);
    h.listeners.push(Listener {
        id,
        target: Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX)),
        kind: kind.to_owned(),
        callback: Value::Undefined,
        capture,
        once: false,
        passive: false,
        native: true,
        host: Some(listener),
    });
    Some(id)
}

/// Retire l'écouteur de l'hôte `id`. Renvoie `false` s'il n'existe pas.
pub(super) fn remove_host_listener(vm: &mut Vm, id: u64) -> bool {
    let Some(h) = host(vm) else { return false };
    let before = h.listeners.len();
    h.listeners.retain(|l| !(l.native && l.id == id));
    h.listeners.len() != before
}

/// Appelle l'écouteur de l'hôte `id` pour `event`. Il n'est pas rappelé
/// pendant sa propre exécution (distribution imbriquée) ; ses modifications
/// passent par une file de réactions, comme une opération du DOM.
fn call_host(vm: &mut Vm, event: ObjId, id: u64, kind: &str, item: Target, phase: f64) {
    let Target::Node(index) = item else { return };
    let target = vm.slot(event, TARGET).and_then(|value| node_of(vm, &value));
    let cancelable = flag(vm, event, CANCELABLE);
    let is_trusted = flag(vm, event, TRUSTED);
    let Some(h) = host(vm) else { return };
    let Some(current_target) = h.doc.id_from_index(index as usize) else {
        return;
    };
    let Some(mut listener) = h
        .listeners
        .iter_mut()
        .find(|l| l.id == id)
        .and_then(|l| l.host.take())
    else {
        return;
    };
    let info = HostEvent {
        kind,
        target,
        current_target,
        // Les phases valent 1, 2 ou 3.
        phase: phase as u8,
        cancelable,
        is_trusted,
    };
    let reply = super::reactions::with_queue(vm, |vm| {
        host(vm).map_or_else(EventReply::default, |h| listener(&info, &mut h.doc))
    });
    // L'écouteur reprend sa place, sauf s'il a été retiré entre-temps.
    if let Some(slot) = host(vm).and_then(|h| h.listeners.iter_mut().find(|l| l.id == id)) {
        slot.host = Some(listener);
    }
    if reply.prevent_default {
        cancel(vm, event);
    }
    if reply.stop_propagation {
        set_flag(vm, event, STOP, true);
    }
}

const NONE: f64 = 0.0;
const CAPTURING_PHASE: f64 = 1.0;
const AT_TARGET: f64 = 2.0;
const BUBBLING_PHASE: f64 = 3.0;

// Emplacements internes d'un événement.
const TYPE: &str = "événement.type";
const TARGET: &str = "événement.cible";
const CURRENT: &str = "événement.cible courante";
const PHASE: &str = "événement.phase";
const BUBBLES: &str = "événement.bouillonne";
const CANCELABLE: &str = "événement.annulable";
const COMPOSED: &str = "événement.composé";
const CANCELED: &str = "événement.annulé";
const STOP: &str = "événement.arrêt";
const IN_PASSIVE: &str = "événement.écouteur passif";
const STOP_NOW: &str = "événement.arrêt immédiat";
const DISPATCHING: &str = "événement.en distribution";
const TRUSTED: &str = "événement.de confiance";
const TIME: &str = "événement.instant";
const PATH: &str = "événement.chemin";
const DETAIL: &str = "événement.détail";

fn target_of(vm: &mut Vm, value: &Value) -> Target {
    if let Some(node) = node_of(vm, value) {
        return Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX));
    }
    // La fenêtre de la page est `Target::Window` ; celle d'un cadre est
    // désignée par son objet global.
    let object = match value {
        Value::Object(id) => *id,
        _ => vm.global(),
    };
    if vm.realm_global(0) == Some(object) {
        Target::Window
    } else {
        Target::Object(object)
    }
}

fn target_value(vm: &mut Vm, target: Target) -> Value {
    match target {
        Target::Window => vm.realm_global(0).map_or(Value::Null, Value::Object),
        Target::Object(id) => Value::Object(id),
        Target::Node(index) => match host(vm).and_then(|h| h.doc.id_from_index(index as usize)) {
            Some(node) => wrap(vm, node),
            None => Value::Null,
        },
    }
}

// ---- Écouteurs ---------------------------------------------------------------------------

/// Option booléenne `name` d'un troisième argument d'écoute : un booléen
/// vaut `capture`, un objet porte ses options.
fn listen_option(vm: &mut Vm, options: &Value, name: &str) -> JsResult<bool> {
    match options {
        Value::Object(_) => Ok(vm.get(options, name)?.truthy()),
        other => Ok(name == "capture" && other.truthy()),
    }
}

pub(super) fn add_event_listener(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let kind = vm.to_string(&arg(args, 0))?.to_string();
    let callback = arg(args, 1);
    let options = arg(args, 2);
    let capture = listen_option(vm, &options, "capture")?;
    let once = listen_option(vm, &options, "once")?;
    let passive = match &options {
        Value::Object(_) => match vm.get(&options, "passive")? {
            Value::Undefined => None,
            other => Some(other.truthy()),
        },
        _ => None,
    };
    if callback.as_object().is_none() {
        return Ok(Value::Undefined);
    }
    let target = target_of(vm, this);
    // Par défaut, les écouteurs de défilement tactile posés sur la fenêtre,
    // le document, son élément racine ou son corps sont passifs.
    let passive = passive.unwrap_or_else(|| {
        matches!(
            kind.as_str(),
            "touchstart" | "touchmove" | "wheel" | "mousewheel"
        ) && match target {
            Target::Window => true,
            Target::Node(index) => host(vm).is_some_and(|h| {
                let doc = &h.doc;
                doc.id_from_index(index as usize).is_some_and(|node| {
                    node == doc.root()
                        || doc.node(node).parent == Some(doc.root())
                        || doc.element(node).is_some_and(|e| e.is_html("body"))
                })
            }),
            Target::Object(_) => false,
        }
    });
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    // Un écouteur de molette non passif peut annuler le défilement :
    // l'embarqueur doit alors attendre la page avant de défiler.
    if matches!(kind.as_str(), "wheel" | "mousewheel") {
        h.wheel_listeners = h.wheel_listeners.max(if passive { 1 } else { 2 });
    }
    let exists = h.listeners.iter().any(|l| {
        !l.native
            && l.target == target
            && l.kind == kind
            && l.capture == capture
            && l.callback == callback
    });
    if !exists {
        let id = h.next_listener;
        h.next_listener = h.next_listener.saturating_add(1);
        h.listeners.push(Listener {
            id,
            target,
            kind,
            callback: callback.clone(),
            capture,
            once,
            passive,
            native: false,
            host: None,
        });
        vm.add_root(callback);
    }
    Ok(Value::Undefined)
}

pub(super) fn remove_event_listener(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let kind = vm.to_string(&arg(args, 0))?.to_string();
    let callback = arg(args, 1);
    let capture = listen_option(vm, &arg(args, 2), "capture")?;
    let target = target_of(vm, this);
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    let before = h.listeners.len();
    h.listeners.retain(|l| {
        l.native
            || !(l.target == target
                && l.kind == kind
                && l.capture == capture
                && l.callback == callback)
    });
    if h.listeners.len() != before {
        vm.remove_root(&callback);
    }
    Ok(Value::Undefined)
}

/// Nœuds que désigne un écouteur de l'hôte : celui qui l'a posé peut encore
/// leur distribuer un événement.
pub(super) fn host_listener_nodes(listeners: &[Listener]) -> impl Iterator<Item = u32> + '_ {
    listeners.iter().filter_map(|l| match l.target {
        Target::Node(index) if l.native => Some(index),
        _ => None,
    })
}

/// Retire les écouteurs des nœuds libérés `freed` et rend leurs rappels au
/// ramasse-miettes : plus rien ne peut leur distribuer d'événement.
pub(super) fn forget_nodes(vm: &mut Vm, freed: &std::collections::HashSet<u32>) {
    let Some(h) = host(vm) else { return };
    let mut callbacks = Vec::new();
    h.listeners.retain(|l| match l.target {
        Target::Node(index) if freed.contains(&index) => {
            if !l.native {
                callbacks.push(l.callback.clone());
            }
            false
        }
        _ => true,
    });
    for callback in callbacks {
        vm.remove_root(&callback);
    }
}

// ---- Objet Event ---------------------------------------------------------------------------

fn flag(vm: &Vm, event: ObjId, name: &'static str) -> bool {
    vm.slot(event, name).is_some_and(|v| v.truthy())
}

fn set_flag(vm: &mut Vm, event: ObjId, name: &'static str, value: bool) {
    vm.set_slot(event, name, Value::Bool(value));
}

/// L'événement désigné par `value` : un objet créé par `new Event(…)` ou par
/// le navigateur.
fn event_of(vm: &mut Vm, value: &Value) -> JsResult<ObjId> {
    match value.as_object().filter(|id| vm.slot(*id, TYPE).is_some()) {
        Some(id) => Ok(id),
        None => Err(vm.error("TypeError", "an Event object is expected")),
    }
}

/// Crée un événement de type `kind`. `interface` : `Event` ou `CustomEvent`.
fn new_event(
    vm: &mut Vm,
    interface: &'static str,
    kind: &str,
    bubbles: bool,
    cancelable: bool,
    trusted: bool,
) -> ObjId {
    let event = vm.new_object();
    let (proto, elapsed) = match host(vm) {
        Some(h) => (h.protos.get(interface).copied(), h.elapsed_ms()),
        None => (None, 0.0),
    };
    if let Some(proto) = proto {
        // Objet neuf et ordinaire : son prototype se change toujours.
        let _ = vm.set_prototype(event, Some(proto));
    }
    vm.set_slot(event, TYPE, Value::string(kind));
    vm.set_slot(event, TARGET, Value::Null);
    vm.set_slot(event, CURRENT, Value::Null);
    vm.set_slot(event, PHASE, Value::Number(NONE));
    vm.set_slot(event, TIME, Value::Number(super::coarsen(elapsed)));
    for (name, value) in [
        (BUBBLES, bubbles),
        (CANCELABLE, cancelable),
        (COMPOSED, false),
        (CANCELED, false),
        (STOP, false),
        (STOP_NOW, false),
        (DISPATCHING, false),
        (TRUSTED, trusted),
    ] {
        set_flag(vm, event, name, value);
    }
    event
}

/// Membre booléen `name` d'un dictionnaire d'initialisation.
fn init_flag(vm: &mut Vm, init: &Value, name: &str) -> JsResult<bool> {
    if init.as_object().is_none() {
        return Ok(false);
    }
    Ok(vm.get(init, name)?.truthy())
}

fn construct_event(vm: &mut Vm, interface: &'static str, args: &[Value]) -> JsResult<ObjId> {
    if !vm.is_constructing() {
        return Err(vm.error(
            "TypeError",
            &format!("{interface} must be called with 'new'"),
        ));
    }
    if args.is_empty() {
        return Err(vm.error(
            "TypeError",
            &format!("{interface}: the event type is required"),
        ));
    }
    let kind = vm.to_string(&arg(args, 0))?;
    let init = arg(args, 1);
    if !init.is_nullish() && init.as_object().is_none() {
        return Err(vm.error(
            "TypeError",
            &format!("{interface}: the second argument must be an object"),
        ));
    }
    let bubbles = init_flag(vm, &init, "bubbles")?;
    let cancelable = init_flag(vm, &init, "cancelable")?;
    let composed = init_flag(vm, &init, "composed")?;
    let event = new_event(vm, interface, &kind, bubbles, cancelable, false);
    set_flag(vm, event, COMPOSED, composed);
    Ok(event)
}

pub(super) fn event_ctor(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    Ok(Value::Object(construct_event(vm, "Event", args)?))
}

pub(super) fn custom_event_ctor(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let event = construct_event(vm, "CustomEvent", args)?;
    let init = arg(args, 1);
    let detail = if init.as_object().is_some() {
        match vm.get(&init, "detail")? {
            Value::Undefined => Value::Null,
            other => other,
        }
    } else {
        Value::Null
    };
    vm.set_slot(event, DETAIL, detail);
    Ok(Value::Object(event))
}

/// `new EventTarget()` : un objet ordinaire qui hérite de `EventTarget.prototype`.
pub(super) fn event_target_ctor(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    if !vm.is_constructing() {
        return Err(vm.error("TypeError", "EventTarget must be called with 'new'"));
    }
    let object = vm.new_object();
    if let Some(proto) = host(vm).and_then(|h| h.protos.get("EventTarget").copied()) {
        let _ = vm.set_prototype(object, Some(proto));
    }
    Ok(Value::Object(object))
}

// ---- Attributs et méthodes d'Event -----------------------------------------------------------

/// Fabrique l'accesseur d'un attribut rangé tel quel dans un emplacement.
macro_rules! slot_getter {
    ($name:ident, $slot:expr) => {
        fn $name(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
            let event = event_of(vm, this)?;
            Ok(vm.slot(event, $slot).unwrap_or(Value::Undefined))
        }
    };
}

slot_getter!(get_type, TYPE);
slot_getter!(get_target, TARGET);
slot_getter!(get_current_target, CURRENT);
slot_getter!(get_event_phase, PHASE);
slot_getter!(get_bubbles, BUBBLES);
slot_getter!(get_cancelable, CANCELABLE);
slot_getter!(get_composed, COMPOSED);
slot_getter!(get_default_prevented, CANCELED);
slot_getter!(get_is_trusted, TRUSTED);
slot_getter!(get_time_stamp, TIME);
slot_getter!(get_cancel_bubble, STOP);

fn get_detail(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    Ok(vm.slot(event, DETAIL).unwrap_or(Value::Null))
}

fn get_return_value(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    Ok(Value::Bool(!flag(vm, event, CANCELED)))
}

/// Annule l'événement, s'il est annulable.
fn cancel(vm: &mut Vm, event: ObjId) {
    if flag(vm, event, CANCELABLE) && !flag(vm, event, IN_PASSIVE) {
        set_flag(vm, event, CANCELED, true);
    }
}

fn set_return_value(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    if !arg(args, 0).truthy() {
        cancel(vm, event);
    }
    Ok(Value::Undefined)
}

fn set_cancel_bubble(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    if arg(args, 0).truthy() {
        set_flag(vm, event, STOP, true);
    }
    Ok(Value::Undefined)
}

pub(super) fn prevent_default(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    cancel(vm, event);
    Ok(Value::Undefined)
}

pub(super) fn stop_propagation(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    set_flag(vm, event, STOP, true);
    Ok(Value::Undefined)
}

pub(super) fn stop_immediate_propagation(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    set_flag(vm, event, STOP, true);
    set_flag(vm, event, STOP_NOW, true);
    Ok(Value::Undefined)
}

/// `composedPath()` : les cibles que l'événement parcourt, pendant sa
/// distribution ; un tableau vide en dehors.
pub(super) fn composed_path(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    let path = vm.slot(event, PATH).unwrap_or(Value::Undefined);
    if !flag(vm, event, DISPATCHING) || path.as_object().is_none() {
        return Ok(vm.new_array(Vec::new()));
    }
    // Une copie : le script ne doit pas modifier le chemin en cours.
    let length = vm.get(&path, "length")?;
    let count = vm.to_number(&length)?;
    let mut items = Vec::new();
    let mut index = 0.0;
    while index < count {
        items.push(vm.get(&path, &index.to_string())?);
        index += 1.0;
    }
    Ok(vm.new_array(items))
}

/// `initEvent(type, bubbles, cancelable)` : sans effet pendant la distribution.
pub(super) fn init_event(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    if args.is_empty() {
        return Err(vm.error("TypeError", "initEvent: the type is required"));
    }
    let kind = vm.to_string(&arg(args, 0))?;
    if flag(vm, event, DISPATCHING) {
        return Ok(Value::Undefined);
    }
    vm.set_slot(event, TYPE, Value::String(kind));
    vm.set_slot(event, TARGET, Value::Null);
    set_flag(vm, event, BUBBLES, arg(args, 1).truthy());
    set_flag(vm, event, CANCELABLE, arg(args, 2).truthy());
    for name in [CANCELED, STOP, STOP_NOW, TRUSTED] {
        set_flag(vm, event, name, false);
    }
    Ok(Value::Undefined)
}

pub(super) fn init_custom_event(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, this)?;
    let dispatching = flag(vm, event, DISPATCHING);
    init_event(vm, this, args)?;
    if !dispatching {
        let detail = match arg(args, 3) {
            Value::Undefined => Value::Null,
            other => other,
        };
        vm.set_slot(event, DETAIL, detail);
    }
    Ok(Value::Undefined)
}

/// Attributs d'`Event` et de `CustomEvent` : nom, lecture, écriture éventuelle.
type Accessor = (&'static str, NativeFn, Option<NativeFn>);

const EVENT_ATTRIBUTES: &[Accessor] = &[
    ("type", get_type, None),
    ("target", get_target, None),
    ("srcElement", get_target, None),
    ("currentTarget", get_current_target, None),
    ("eventPhase", get_event_phase, None),
    ("bubbles", get_bubbles, None),
    ("cancelable", get_cancelable, None),
    ("composed", get_composed, None),
    ("defaultPrevented", get_default_prevented, None),
    ("isTrusted", get_is_trusted, None),
    ("timeStamp", get_time_stamp, None),
    ("cancelBubble", get_cancel_bubble, Some(set_cancel_bubble)),
    ("returnValue", get_return_value, Some(set_return_value)),
];

const CUSTOM_EVENT_ATTRIBUTES: &[Accessor] = &[("detail", get_detail, None)];

/// Installe les accesseurs des attributs sur les prototypes d'`Event` et de
/// `CustomEvent`.
pub(super) fn install_attributes(vm: &mut Vm) -> JsResult<()> {
    let global = Value::Object(vm.global());
    let object = vm.get(&global, "Object")?;
    let define = vm.get(&object, "defineProperty")?;
    for (interface, attributes) in [
        ("Event", EVENT_ATTRIBUTES),
        ("CustomEvent", CUSTOM_EVENT_ATTRIBUTES),
    ] {
        let Some(proto) = host(vm).and_then(|h| h.protos.get(interface).copied()) else {
            continue;
        };
        for (name, getter, setter) in attributes {
            let descriptor = Value::Object(vm.new_object());
            let get = Value::Object(vm.new_function(&format!("get {name}"), 0, *getter));
            vm.set(&descriptor, "get", get)?;
            if let Some(setter) = setter {
                let set = Value::Object(vm.new_function(&format!("set {name}"), 1, *setter));
                vm.set(&descriptor, "set", set)?;
            }
            vm.set(&descriptor, "enumerable", Value::Bool(true))?;
            vm.set(&descriptor, "configurable", Value::Bool(true))?;
            vm.call(
                &define,
                &object,
                &[Value::Object(proto), Value::string(name), descriptor],
            )?;
        }
    }
    Ok(())
}

/// Gestionnaire écrit dans un attribut (`<p onclick="…">`), compilé à la
/// demande en fonction de paramètre `event`. Pour une fenêtre, c'est
/// l'attribut de l'élément `<body>` de son document (`<body onload="…">`).
fn attribute_handler(vm: &mut Vm, item: Target, kind: &str) -> Option<Value> {
    let name = format!("on{kind}");
    // Un objet cible n'a de gestionnaire en attribut que s'il est la
    // fenêtre d'un cadre.
    let frame_realm = match item {
        Target::Object(id) => {
            let realms: Vec<usize> = host(vm)?.frames.values().map(|f| f.realm).collect();
            Some(
                realms
                    .into_iter()
                    .find(|realm| vm.realm_global(*realm) == Some(id))?,
            )
        }
        _ => None,
    };
    let (source, realm) = {
        let h = host(vm)?;
        let doc = &h.doc;
        let node = match item {
            Target::Node(index) => doc.id_from_index(index as usize)?,
            Target::Window => doc.find_html_element(doc.root(), "body")?,
            Target::Object(_) => {
                // Fenêtre d'un cadre : le corps de son document.
                let frame = h.frames.values().find(|f| Some(f.realm) == frame_realm)?;
                doc.find_html_element(frame.document, "body")?
            }
        };
        let source = doc.element(node)?.attr(&name)?.to_owned();
        let owner = if doc.is_document(node) {
            node
        } else {
            doc.owner(node)
        };
        let realm = u32::try_from(owner.index())
            .ok()
            .and_then(|i| h.doc_realms.get(&i))
            .copied()
            .unwrap_or(0);
        (source, realm)
    };
    // A sandboxed document without `allow-scripts` has no such handler.
    if super::frames::sandbox_of(vm, realm).blocks_scripts() {
        return None;
    }
    let global = Value::Object(vm.realm_global(realm)?);
    let function = vm.get(&global, "Function").ok()?;
    match vm.construct(
        &function,
        &[Value::string("event"), Value::string(&source)],
        &function,
    ) {
        Ok(handler) => Some(handler),
        Err(thrown) => {
            report(vm, &thrown);
            None
        }
    }
}

// ---- Distribution ------------------------------------------------------------------------------

/// Événements dont le gestionnaire `on…` de `<body>` est celui de la fenêtre.
const WINDOW_HANDLERS: [&str; 22] = [
    "blur",
    "error",
    "focus",
    "load",
    "resize",
    "scroll",
    "afterprint",
    "beforeprint",
    "beforeunload",
    "hashchange",
    "languagechange",
    "message",
    "messageerror",
    "offline",
    "online",
    "pagehide",
    "pageshow",
    "popstate",
    "rejectionhandled",
    "storage",
    "unhandledrejection",
    "unload",
];

/// Appelle les écouteurs de `item` pour la phase en cours. Renvoie `false`
/// si la propagation doit s'arrêter là.
/// Ancien nom, préfixé, d'un type d'événement d'animation ou de transition.
fn legacy_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "animationend" => "webkitAnimationEnd",
        "animationiteration" => "webkitAnimationIteration",
        "animationstart" => "webkitAnimationStart",
        "transitionend" => "webkitTransitionEnd",
        _ => return None,
    })
}

fn invoke(vm: &mut Vm, event: ObjId, item: Target, kind: &str, phase: f64, capture: bool) -> bool {
    if flag(vm, event, STOP) {
        return false;
    }
    let current = target_value(vm, item);
    vm.set_slot(event, CURRENT, current.clone());
    vm.set_slot(event, PHASE, Value::Number(phase));
    // Copie de la liste : un écouteur peut en ajouter ou en retirer.
    let mut calls: Vec<(Option<u64>, Value, bool, bool)> = host(vm)
        .map(|h| {
            h.listeners
                .iter()
                .filter(|l| l.target == item && l.kind == kind && l.capture == capture)
                .map(|l| (Some(l.id), l.callback.clone(), l.once, l.passive))
                .collect()
        })
        .unwrap_or_default();
    // Sur `<body>`, `onload` et ses pareils sont les gestionnaires de la
    // fenêtre : ils ne répondent pas aux événements qui visent le corps.
    let reflected = WINDOW_HANDLERS.contains(&kind)
        && matches!(item, Target::Node(index) if host(vm).is_some_and(|h| {
            h.doc
                .id_from_index(index as usize)
                .and_then(|node| h.doc.element(node))
                .is_some_and(|e| e.is_html("body"))
        }));
    // Gestionnaire posé par affectation : `element.onclick = …`.
    if !capture
        && !reflected
        && let Ok(handler) = vm.get(&current, &format!("on{kind}"))
        && handler.as_object().is_some()
    {
        // An event handler is a function: any other object is kept by the
        // property and never called, `handleEvent` or not.
        if vm.type_of(&handler) == "function" {
            calls.push((None, handler, false, false));
        }
    } else if !capture && let Some(handler) = attribute_handler(vm, item, kind) {
        calls.push((None, handler, false, false));
    }
    // Personne n'attend ce type sur cette cible : un événement du
    // navigateur est alors proposé sous son ancien nom préfixé.
    if calls.is_empty()
        && flag(vm, event, TRUSTED)
        && let Some(legacy) = legacy_type(kind)
        && !host(vm).is_some_and(|h| {
            h.listeners
                .iter()
                .any(|l| l.target == item && l.kind == kind)
        })
    {
        vm.set_slot(event, TYPE, Value::string(legacy));
        let go_on = invoke(vm, event, item, legacy, phase, capture);
        vm.set_slot(event, TYPE, Value::string(kind));
        return go_on;
    }
    let event_value = Value::Object(event);
    for (id, callback, once, passive) in calls {
        if let Some(id) = id {
            // Retiré par un écouteur précédent : il n'est plus appelé.
            let still_there = host(vm).is_some_and(|h| h.listeners.iter().any(|l| l.id == id));
            if !still_there {
                continue;
            }
            if once {
                if let Some(h) = host(vm) {
                    h.listeners.retain(|l| l.id != id);
                }
                vm.remove_root(&callback);
            }
        }
        if let Some(id) = id
            && host(vm).is_some_and(|h| h.listeners.iter().any(|l| l.id == id && l.native))
        {
            call_host(vm, event, id, kind, item, phase);
            if vm.was_interrupted() || flag(vm, event, STOP_NOW) {
                return false;
            }
            continue;
        }
        set_flag(vm, event, IN_PASSIVE, passive);
        // `window.event` désigne l'événement le temps de l'écouteur, tant
        // que la page ne l'a pas remplacé par sa propre valeur.
        let global = vm.global();
        let outer = vm
            .get(&Value::Object(global), "event")
            .unwrap_or(Value::Undefined);
        let installed = host(vm).and_then(|h| h.window_event);
        let ours = match (&outer, installed) {
            (Value::Undefined, None) => true,
            (Value::Object(current), Some(known)) => *current == known,
            _ => false,
        };
        // Un écouteur posé dans un arbre fantôme ne voit pas l'événement
        // par `window.event`.
        let in_shadow = matches!(item, Target::Node(index) if host(vm).is_some_and(|h| {
            h.doc
                .id_from_index(index as usize)
                .is_some_and(|node| h.doc.containing_shadow_root(node).is_some())
        }));
        let ours = ours && !in_shadow;
        if ours {
            vm.define_hidden(global, "event", event_value.clone());
            if let Some(h) = host(vm) {
                h.window_event = Some(event);
            }
        }
        // `window.onerror` reçoit (message, fichier, ligne, colonne, erreur)
        // et annule l'événement en rendant `true`.
        let window_error = id.is_none()
            && kind == "error"
            && item == Target::Window
            && matches!(vm.get(&event_value, "colno"), Ok(Value::Number(_)));
        // Une fonction, ou un objet muni d'une méthode `handleEvent`.
        let outcome = if window_error {
            let details: Vec<Value> = ["message", "filename", "lineno", "colno", "error"]
                .iter()
                .map(|name| vm.get(&event_value, name).unwrap_or(Value::Undefined))
                .collect();
            vm.call(&callback, &current, &details)
        } else {
            match vm.get(&callback, "handleEvent") {
                Ok(method) if vm.type_of(&callback) != "function" => {
                    vm.call(&method, &callback, std::slice::from_ref(&event_value))
                }
                Ok(_) => vm.call(&callback, &current, std::slice::from_ref(&event_value)),
                Err(thrown) => Err(thrown),
            }
        };
        // Un gestionnaire en attribut annule l'événement en rendant `false`
        // (`true` pour `window.onerror`).
        if id.is_none() && matches!(outcome, Ok(Value::Bool(answer)) if answer == window_error) {
            cancel(vm, event);
        }
        set_flag(vm, event, IN_PASSIVE, false);
        // L'écouteur a pu remplacer `window.event` : sa valeur reste.
        let untouched = matches!(
            vm.get(&Value::Object(global), "event"),
            Ok(Value::Object(current)) if current == event
        );
        if ours && untouched {
            vm.define_hidden(global, "event", outer);
            if let Some(h) = host(vm) {
                h.window_event = installed;
            }
        }
        if let Err(thrown) = outcome {
            report(vm, &thrown);
        }
        if vm.was_interrupted() || flag(vm, event, STOP_NOW) {
            return false;
        }
    }
    !flag(vm, event, STOP)
}

/// Distribue `event` sur `target` (DOM Standard §2.9). Renvoie `true` si
/// l'événement a été annulé par `preventDefault()`.
fn fire(vm: &mut Vm, target: Target, event: ObjId) -> bool {
    // The listeners may drop every other path to it between two of them.
    vm.add_root(Value::Object(event));
    let canceled = propagate(vm, target, event);
    vm.remove_root(&Value::Object(event));
    canceled
}

/// What [`fire`] does, `event` being kept in memory.
fn propagate(vm: &mut Vm, target: Target, event: ObjId) -> bool {
    let kind = match vm.slot(event, TYPE) {
        Some(Value::String(kind)) => kind.to_string(),
        _ => String::new(),
    };
    // Chemin de propagation : la cible, ses ancêtres, puis la fenêtre.
    // Chaque étape porte la cible qu'elle voit : hors d'un arbre fantôme,
    // c'est l'hôte de cet arbre (reciblage).
    let composed = flag(vm, event, COMPOSED);
    let mut path = vec![(target, target)];
    let mut frame_realm = None;
    if let Target::Node(index) = target
        && let Some(h) = host(vm)
        && let Some(node) = h.doc.id_from_index(index as usize)
    {
        let doc = &h.doc;
        let as_target = |n: NodeId| Target::Node(u32::try_from(n.index()).unwrap_or(u32::MAX));
        // Le chemin entre les nœuds et le reciblage sont l'affaire du core.
        let steps = doc.event_path(node, composed);
        path.extend(
            steps
                .iter()
                .skip(1)
                .map(|step| (as_target(step.node), as_target(step.target))),
        );
        let (current, seen) = steps
            .last()
            .map_or((node, node), |step| (step.node, step.target));
        let connected = current == doc.root();
        frame_realm = h
            .frames
            .values()
            .find(|frame| frame.document == current)
            .map(|frame| frame.realm);
        // The `load` of an image, a script or a frame stops at the document
        // (DOM Standard, a document's « get the parent »): a page that waits
        // for the window's would take each of them for it.
        if connected && kind != "load" {
            path.push((Target::Window, as_target(seen)));
        }
    }
    // Un événement né dans un cadre remonte jusqu'à la fenêtre du cadre.
    if kind != "load"
        && let Some(window) = frame_realm.and_then(|realm| vm.realm_global(realm))
    {
        let seen = path.last().map_or(target, |(_, seen)| *seen);
        path.push((Target::Object(window), seen));
    }
    let target_object = target_value(vm, target);
    vm.set_slot(event, TARGET, target_object);
    let mut path_values = Vec::with_capacity(path.len());
    for (item, _) in &path {
        path_values.push(target_value(vm, *item));
    }
    let path_array = vm.new_array(path_values);
    vm.set_slot(event, PATH, path_array);
    set_flag(vm, event, DISPATCHING, true);

    // Capture : de la fenêtre vers la cible.
    let mut running = true;
    for (item, seen) in path.iter().rev() {
        let phase = if item == seen {
            AT_TARGET
        } else {
            CAPTURING_PHASE
        };
        let seen = target_value(vm, *seen);
        vm.set_slot(event, TARGET, seen);
        if !invoke(vm, event, *item, &kind, phase, true) {
            running = false;
            break;
        }
    }
    // Cible, puis bouillonnement vers la fenêtre.
    if running {
        let bubbles = flag(vm, event, BUBBLES);
        for (item, seen) in &path {
            let phase = if item == seen {
                AT_TARGET
            } else if bubbles {
                BUBBLING_PHASE
            } else {
                // Un hôte plus haut reste une cible, même sans bouillonnement.
                continue;
            };
            let seen = target_value(vm, *seen);
            vm.set_slot(event, TARGET, seen);
            if !invoke(vm, event, *item, &kind, phase, false) {
                break;
            }
        }
    }
    vm.set_slot(event, PHASE, Value::Number(NONE));
    vm.set_slot(event, CURRENT, Value::Null);
    vm.set_slot(event, PATH, Value::Undefined);
    for name in [DISPATCHING, STOP, STOP_NOW] {
        set_flag(vm, event, name, false);
    }
    flag(vm, event, CANCELED)
}

/// `EventTarget.prototype.dispatchEvent(event)`.
pub(super) fn dispatch_event(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, &arg(args, 0))?;
    if flag(vm, event, DISPATCHING) {
        return Err(super::dom_exception(
            vm,
            "InvalidStateError",
            "the event is already being dispatched",
        ));
    }
    set_flag(vm, event, TRUSTED, false);
    let target = target_of(vm, this);
    // A click built by a script activates its target like `click()` does.
    let node = match target {
        Target::Node(index) if super::is_activation_event(vm, &arg(args, 0), this) => {
            host(vm).and_then(|h| h.doc.id_from_index(index as usize))
        }
        _ => None,
    };
    // A click that does not bubble never reaches the link around its target.
    let bubbles = flag(vm, event, BUBBLES);
    let link = node
        .and_then(|node| super::link_around(vm, node))
        .filter(|link| bubbles || node == Some(*link));
    let canceled = match node {
        Some(node) => super::with_activation(vm, node, false, |vm| fire(vm, target, event)),
        None => fire(vm, target, event),
    };
    if !canceled {
        super::follow_link(vm, link)?;
    }
    Ok(Value::Bool(!canceled))
}

/// Vrai si un écouteur non passif attend les événements `kind` : eux seuls
/// peuvent annuler un défilement tactile.
pub(super) fn has_active_listener(vm: &mut Vm, kind: &str) -> bool {
    host(vm).is_some_and(|h| h.listeners.iter().any(|l| l.kind == kind && !l.passive))
}

/// `fireTrusted(cible, événement)` du prélude : distribue `événement` sur
/// `cible` comme un événement du navigateur (`isTrusted`).
pub(super) fn dispatch_trusted(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let event = event_of(vm, &arg(args, 1))?;
    set_flag(vm, event, TRUSTED, true);
    let target = target_of(vm, &arg(args, 0));
    let canceled = fire(vm, target, event);
    Ok(Value::Bool(!canceled))
}

/// Distribue sur `node` un événement du navigateur de type `kind`, non
/// annulable.
/// Comme [`dispatch_simple`], pour un événement qui traverse les arbres
/// fantômes (`focus`, `input`…).
pub(super) fn dispatch_composed(vm: &mut Vm, node: NodeId, kind: &str, bubbles: bool) {
    let event = new_event(vm, "Event", kind, bubbles, false, true);
    set_flag(vm, event, COMPOSED, true);
    let target = Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX));
    fire(vm, target, event);
}

pub(super) fn dispatch_simple(vm: &mut Vm, node: NodeId, kind: &str, bubbles: bool) {
    let event = new_event(vm, "Event", kind, bubbles, false, true);
    let target = Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX));
    fire(vm, target, event);
}

/// Distribue l'événement `event`, construit par le prélude, sur `target`
/// (la fenêtre si `None`) ; `trusted` : comme un événement du navigateur
/// (`isTrusted`) ou non. Renvoie `true` si `preventDefault()` a été appelé.
pub(super) fn fire_built(
    vm: &mut Vm,
    target: Option<NodeId>,
    event: &Value,
    trusted: bool,
) -> bool {
    let Value::Object(event) = event else {
        return false;
    };
    let event = *event;
    set_flag(vm, event, TRUSTED, trusted);
    let target = match target {
        Some(node) => Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX)),
        None => target_of(vm, &Value::Undefined),
    };
    fire(vm, target, event)
}

/// Distribue sur `node` un événement émis par l'hôte : il n'est pas « de
/// confiance », comme celui qu'un script passe à `dispatchEvent`. Renvoie
/// `true` si l'événement a été annulé.
pub(super) fn dispatch_from_host(
    vm: &mut Vm,
    node: NodeId,
    kind: &str,
    bubbles: bool,
    cancelable: bool,
) -> bool {
    let event = new_event(vm, "Event", kind, bubbles, cancelable, false);
    let target = Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX));
    fire(vm, target, event)
}

/// Tells the listeners of `node` that the document moved on in its
/// loading: a browser event that neither bubbles nor can be cancelled.
pub(super) fn dispatch_progress(vm: &mut Vm, node: NodeId, kind: &str) {
    let event = new_event(vm, "Event", kind, false, false, true);
    let target = Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX));
    fire(vm, target, event);
}

/// Distribue un événement du navigateur, de type `kind`, sur `target` (la
/// fenêtre si `None`). Renvoie `true` si `preventDefault()` a été appelé.
pub(super) fn dispatch(vm: &mut Vm, target: Option<NodeId>, kind: &str) -> bool {
    let event = new_event(vm, "Event", kind, true, true, true);
    let target = match target {
        Some(node) => Target::Node(u32::try_from(node.index()).unwrap_or(u32::MAX)),
        // La fenêtre du royaume courant.
        None => target_of(vm, &Value::Undefined),
    };
    fire(vm, target, event)
}
