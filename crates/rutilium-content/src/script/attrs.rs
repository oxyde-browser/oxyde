//! Attributs et espaces de noms (DOM Standard §4.9) : les méthodes
//! d'`Element` sur ses attributs et leurs variantes `…NS`, les nœuds `Attr`,
//! `NamedNodeMap`, `createElementNS`, `getElementsByTagName(NS)` et la
//! recherche d'espaces de noms (`lookupNamespaceURI`…).
//!
//! Les contrôles et les algorithmes du standard sont dans `rutilium_dom` : ce
//! module convertit les arguments, appelle le document, traduit un refus en
//! `DOMException` et tient les enveloppes (`Attr`, `NamedNodeMap`).
//!
//! LIMITES CONNUES : les collections rendues par `getElementsByTagName` sont
//! des instantanés, pas des collections vivantes ; les propriétés nommées
//! d'un `NamedNodeMap` ne s'énumèrent pas.

use anatase::{HostKey, JsResult, Value, Vm};
use rutilium_dom::{Document, DomError, NodeId};

use super::documents::created_by;
use super::dom_ops::offset_arg;
use super::{CLASS_ATTRS, arg, dom_result, host, node_arg, string, this_node, wrap, wrap_opt};

/// Emplacement qui garde l'objet `attributes` d'un élément.
const ATTRIBUTES: &str = "élément.attributs";

// ---- Arguments --------------------------------------------------------------------------

/// Argument `DOMString?` d'espace de noms : `null` et la chaîne vide valent
/// « aucun ».
fn namespace_arg(vm: &mut Vm, value: &Value) -> JsResult<String> {
    Ok(match value {
        Value::Null | Value::Undefined => String::new(),
        other => vm.to_string(other)?.to_string(),
    })
}

/// Élément receveur d'une méthode d'`Element`.
fn this_element(vm: &mut Vm, this: &Value) -> JsResult<NodeId> {
    let node = this_node(vm, this)?;
    if host(vm).is_some_and(|h| h.doc.element(node).is_some()) {
        Ok(node)
    } else {
        Err(vm.error("TypeError", "receiver expected: an element"))
    }
}

/// Applique `operation` au document, note que la page a changé et lève la
/// `DOMException` d'un refus.
fn apply<T>(
    vm: &mut Vm,
    operation: impl FnOnce(&mut Document) -> Result<T, DomError>,
) -> JsResult<T> {
    let Some(h) = host(vm) else {
        return Err(vm.error("TypeError", "document indisponible"));
    };
    let outcome = operation(&mut h.doc);
    if outcome.is_ok() {
        h.dirty = true;
    }
    dom_result(vm, outcome)
}

fn optional_string(value: Option<&str>) -> Value {
    value.map_or(Value::Null, Value::string)
}

// ---- Element : attributs par nom --------------------------------------------------------

pub(super) fn get_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    Ok(optional_string(
        host(vm).and_then(|h| h.doc.get_attribute(element, &name)),
    ))
}

pub(super) fn set_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    if args.len() < 2 {
        return Err(vm.error("TypeError", "setAttribute attend deux arguments"));
    }
    let name = vm.to_string(&arg(args, 0))?;
    let value = vm.to_string(&arg(args, 1))?;
    apply(vm, |doc| doc.set_attribute(element, &name, &value))?;
    Ok(Value::Undefined)
}

pub(super) fn remove_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    if let Some(h) = host(vm)
        && h.doc.remove_attribute(element, &name)
    {
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

pub(super) fn has_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    Ok(Value::Bool(host(vm).is_some_and(|h| {
        h.doc.find_attribute(element, &name).is_some()
    })))
}

pub(super) fn toggle_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let force = args
        .get(1)
        .filter(|v| **v != Value::Undefined)
        .map(Value::truthy);
    let present = apply(vm, |doc| doc.toggle_attribute(element, &name, force))?;
    Ok(Value::Bool(present))
}

pub(super) fn has_attributes(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    Ok(Value::Bool(host(vm).is_some_and(|h| {
        h.doc.element(element).is_some_and(|e| !e.attrs.is_empty())
    })))
}

pub(super) fn get_attribute_names(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let names: Vec<Value> = host(vm)
        .and_then(|h| h.doc.element(element))
        .map(|e| e.attrs.iter().map(|a| Value::string(&a.name)).collect())
        .unwrap_or_default();
    Ok(vm.new_array(names))
}

// ---- Element : attributs par espace de noms ----------------------------------------------

/// Espace de noms et nom local : arguments 0 et 1.
fn ns_args(vm: &mut Vm, args: &[Value]) -> JsResult<(String, String)> {
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    let local = vm.to_string(&arg(args, 1))?.to_string();
    Ok((namespace, local))
}

/// Rang de l'attribut désigné par (`namespace`, `local`) : arguments 0 et 1.
fn index_ns(vm: &mut Vm, element: NodeId, args: &[Value]) -> JsResult<Option<usize>> {
    let (namespace, local) = ns_args(vm, args)?;
    Ok(host(vm).and_then(|h| h.doc.find_attribute_ns(element, &namespace, &local)))
}

pub(super) fn get_attribute_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let (namespace, local) = ns_args(vm, args)?;
    Ok(optional_string(host(vm).and_then(|h| {
        h.doc.get_attribute_ns(element, &namespace, &local)
    })))
}

pub(super) fn has_attribute_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    Ok(Value::Bool(index_ns(vm, element, args)?.is_some()))
}

pub(super) fn set_attribute_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    if args.len() < 3 {
        return Err(vm.error("TypeError", "setAttributeNS attend trois arguments"));
    }
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    let qualified = vm.to_string(&arg(args, 1))?;
    let value = vm.to_string(&arg(args, 2))?;
    apply(vm, |doc| {
        doc.set_attribute_ns(element, &namespace, &qualified, &value)
    })?;
    Ok(Value::Undefined)
}

pub(super) fn remove_attribute_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let (namespace, local) = ns_args(vm, args)?;
    if let Some(h) = host(vm)
        && h.doc.remove_attribute_ns(element, &namespace, &local)
    {
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

// ---- Nœuds Attr ---------------------------------------------------------------------------

fn wrap_attr(vm: &mut Vm, element: NodeId, index: Option<usize>) -> Value {
    let node = index.and_then(|i| host(vm)?.doc.attr_node(element, i));
    wrap_opt(vm, node)
}

/// Nœud d'attribut passé en argument.
fn attr_arg(vm: &mut Vm, value: &Value) -> JsResult<NodeId> {
    let node = node_arg(vm, value)?;
    if host(vm).is_some_and(|h| h.doc.attr_data(node).is_some()) {
        Ok(node)
    } else {
        Err(vm.error("TypeError", "an Attr node is expected as an argument"))
    }
}

pub(super) fn get_attribute_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let index = host(vm).and_then(|h| h.doc.find_attribute(element, &name));
    Ok(wrap_attr(vm, element, index))
}

pub(super) fn get_attribute_node_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let index = index_ns(vm, element, args)?;
    Ok(wrap_attr(vm, element, index))
}

/// « Set an attribute » : fait porter `attr` par `element` ; rend l'ancien
/// nœud remplacé, ou `null`.
fn set_attr_node(vm: &mut Vm, element: NodeId, attr: NodeId) -> JsResult {
    let old = apply(vm, |doc| doc.set_attribute_node(element, attr))?;
    Ok(wrap_opt(vm, old))
}

pub(super) fn set_attribute_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let attr = attr_arg(vm, &arg(args, 0))?;
    set_attr_node(vm, element, attr)
}

pub(super) fn remove_attribute_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_element(vm, this)?;
    let attr = attr_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.remove_attribute_node(element, attr))?;
    Ok(arg(args, 0))
}

pub(super) fn create_attribute(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let document = this_node(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let created = host(vm).map(|h| h.doc.create_attribute(document, &name));
    let node = created.map(|outcome| dom_result(vm, outcome)).transpose()?;
    Ok(created_by(vm, this, node))
}

pub(super) fn create_attribute_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    this_node(vm, this)?;
    if args.len() < 2 {
        return Err(vm.error("TypeError", "createAttributeNS attend deux arguments"));
    }
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    let qualified = vm.to_string(&arg(args, 1))?;
    let created = host(vm).map(|h| h.doc.create_attribute_ns(&namespace, &qualified));
    let node = created.map(|outcome| dom_result(vm, outcome)).transpose()?;
    Ok(created_by(vm, this, node))
}

/// Attribut `key` du nœud d'attribut `node`, pour l'objet hôte.
pub(super) fn property(vm: &mut Vm, node: NodeId, key: &str) -> Option<JsResult> {
    let h = host(vm)?;
    let data = h.doc.attr_data(node)?;
    let text = |value: Option<&str>| Ok(value.map_or(Value::Null, Value::string));
    Some(match key {
        "name" | "nodeName" => string(&data.qualified()),
        "localName" => string(&data.local),
        "prefix" => text(data.prefix.as_deref()),
        "namespaceURI" => text(h.doc.namespace_uri(data.ns)),
        "value" | "nodeValue" | "textContent" => string(h.doc.attr_value(node).unwrap_or("")),
        "specified" => Ok(Value::Bool(true)),
        "ownerElement" => {
            let element = data.element;
            return Some(Ok(wrap_opt(vm, element)));
        }
        _ => return None,
    })
}

// ---- NamedNodeMap -------------------------------------------------------------------------

/// `element.attributes` : toujours le même objet pour un élément.
pub(super) fn named_node_map(vm: &mut Vm, element: NodeId) -> Value {
    let wrapper = wrap(vm, element);
    let Some(wrapper_id) = wrapper.as_object() else {
        return Value::Null;
    };
    if let Some(existing) = vm.slot(wrapper_id, ATTRIBUTES) {
        return existing;
    }
    let Some(proto) = host(vm).and_then(|h| h.protos.get("NamedNodeMap").copied()) else {
        return Value::Null;
    };
    let index = u64::try_from(element.index()).unwrap_or(u64::MAX);
    let map = Value::Object(vm.new_host_object(proto, CLASS_ATTRS, index));
    vm.set_slot(wrapper_id, ATTRIBUTES, map.clone());
    map
}

/// Élément d'un objet `NamedNodeMap`.
fn map_element(vm: &mut Vm, this: &Value) -> JsResult<NodeId> {
    let element = vm
        .host_data(this)
        .filter(|(class, _)| *class == CLASS_ATTRS)
        .and_then(|(_, data)| host(vm)?.doc.id_from_index(usize::try_from(data).ok()?));
    match element {
        Some(element) => Ok(element),
        None => Err(vm.error("TypeError", "receiver expected: a NamedNodeMap")),
    }
}

/// Propriété `key` d'un `NamedNodeMap` : `length`, un rang, ou un nom.
pub(super) fn map_property(vm: &mut Vm, data: u64, key: &str) -> Option<JsResult> {
    let element = host(vm)?.doc.id_from_index(usize::try_from(data).ok()?)?;
    if key == "length" {
        let count = host(vm)?.doc.element(element)?.attrs.len();
        return Some(Ok(super::number(count)));
    }
    if let Some(index) = anatase::value::array_index(key) {
        let present = host(vm)?.doc.element(element)?.attrs.len() > index;
        return present.then(|| Ok(wrap_attr(vm, element, Some(index))));
    }
    // Les méthodes du prototype ne sont jamais masquées par un attribut.
    if matches!(
        key,
        "item"
            | "getNamedItem"
            | "getNamedItemNS"
            | "setNamedItem"
            | "setNamedItemNS"
            | "removeNamedItem"
            | "removeNamedItemNS"
            | "constructor"
            | "toString"
            | "valueOf"
    ) {
        return None;
    }
    let index = host(vm)?.doc.find_attribute(element, key)?;
    Some(Ok(wrap_attr(vm, element, Some(index))))
}

/// Clés propres d'une `NamedNodeMap` : les rangs de ses attributs, puis
/// leurs noms qualifiés, sans doublon. Sur un élément HTML d'un document
/// HTML, un nom qui porte une majuscule n'est pas servi.
pub(super) fn map_keys(vm: &mut Vm, data: u64) -> Vec<String> {
    let Some(element) = host(vm).and_then(|h| {
        h.doc
            .id_from_index(usize::try_from(data).unwrap_or(usize::MAX))
    }) else {
        return Vec::new();
    };
    let names: Vec<String> = host(vm)
        .and_then(|h| h.doc.element(element))
        .map(|e| e.attrs.iter().map(|attr| attr.name.clone()).collect())
        .unwrap_or_default();
    let mut keys: Vec<String> = (0..names.len()).map(|index| index.to_string()).collect();
    for name in names {
        let served = host(vm).is_some_and(|h| h.doc.adjusted_attr_name(element, &name) == name);
        if served && !keys.contains(&name) {
            keys.push(name);
        }
    }
    keys
}

/// Statut de la clé `key` d'une `NamedNodeMap` : rangs, longueur et noms
/// d'attributs sont tenus par l'hôte.
pub(super) fn map_policy(vm: &mut Vm, data: u64, key: &str) -> HostKey {
    let count = host(vm)
        .and_then(|h| {
            let element = h.doc.id_from_index(usize::try_from(data).ok()?)?;
            Some(h.doc.element(element)?.attrs.len())
        })
        .unwrap_or(0);
    if let Some(index) = anatase::value::array_index(key) {
        return if index < count {
            HostKey::Fixed { enumerable: true }
        } else {
            HostKey::Reserved
        };
    }
    if key == "length" || map_keys(vm, data).iter().any(|own| own == key) {
        HostKey::Fixed { enumerable: false }
    } else {
        HostKey::Ordinary
    }
}

pub(super) fn map_item(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let index = offset_arg(vm, &arg(args, 0))?;
    let present = host(vm).is_some_and(|h| {
        h.doc
            .element(element)
            .is_some_and(|e| e.attrs.len() > index)
    });
    Ok(wrap_attr(vm, element, present.then_some(index)))
}

pub(super) fn map_get(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let index = host(vm).and_then(|h| h.doc.find_attribute(element, &name));
    Ok(wrap_attr(vm, element, index))
}

pub(super) fn map_get_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let index = index_ns(vm, element, args)?;
    Ok(wrap_attr(vm, element, index))
}

pub(super) fn map_set(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let attr = attr_arg(vm, &arg(args, 0))?;
    set_attr_node(vm, element, attr)
}

pub(super) fn map_remove(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let removed = apply(vm, |doc| doc.remove_named_item(element, &name))?;
    Ok(wrap(vm, removed))
}

pub(super) fn map_remove_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = map_element(vm, this)?;
    let (namespace, local) = ns_args(vm, args)?;
    let removed = apply(vm, |doc| {
        doc.remove_named_item_ns(element, &namespace, &local)
    })?;
    Ok(wrap(vm, removed))
}

// ---- Éléments par nom ---------------------------------------------------------------------

pub(super) fn create_element_ns(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    if args.len() < 2 {
        return Err(vm.error("TypeError", "createElementNS attend deux arguments"));
    }
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    let qualified = vm.to_string(&arg(args, 1))?;
    let created = host(vm).map(|h| h.doc.create_element_qualified(&namespace, &qualified));
    let node = created.map(|outcome| dom_result(vm, outcome)).transpose()?;
    Ok(created_by(vm, this, node))
}

// ---- Recherche d'espaces de noms ----------------------------------------------------------

pub(super) fn lookup_namespace_uri(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let prefix = namespace_arg(vm, &arg(args, 0))?;
    let prefix = (!prefix.is_empty()).then_some(prefix);
    Ok(optional_string(host(vm).and_then(|h| {
        h.doc.lookup_namespace_uri(node, prefix.as_deref())
    })))
}

pub(super) fn is_default_namespace(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    Ok(Value::Bool(host(vm).is_some_and(|h| {
        h.doc.is_default_namespace(node, &namespace)
    })))
}

pub(super) fn lookup_prefix(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let namespace = namespace_arg(vm, &arg(args, 0))?;
    Ok(optional_string(
        host(vm).and_then(|h| h.doc.lookup_prefix(node, &namespace)),
    ))
}
