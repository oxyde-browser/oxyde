//! `DOMTokenList` (DOM Standard §7.1) : un ensemble ordonné de jetons,
//! reflet d'un attribut. Sert `classList`, `relList` (`link`, `a`, `area`,
//! `form`) et `sandbox` (`iframe`).
//!
//! Les contrôles des jetons et les opérations sur l'ensemble sont dans
//! `rutilium_dom` : ce module convertit les arguments et tient l'enveloppe.
//! La donnée de l'objet hôte porte le rang de l'élément dans ses 32 bits
//! bas et le rang de l'attribut dans [`LISTS`] au-dessus.
//!
//! LIMITES CONNUES : `part`, `htmlFor` de `output` et les autres listes de
//! jetons ne sont pas servies.

use anatase::{JsResult, Value, Vm};
use rutilium_dom::{Document, DomError, NodeId};

use super::dom_ops::offset_arg;
use super::{CLASS_LIST, arg, dom_result, host, number, string, wrap};

/// Une liste de jetons servie : attribut reflété, emplacement qui garde
/// l'objet sur l'enveloppe de l'élément, jetons pris en charge (`None` :
/// la liste n'en définit pas et `supports` lève).
struct List {
    attribute: &'static str,
    slot: &'static str,
    supported: Option<&'static [&'static str]>,
}

const LISTS: [List; 3] = [
    List {
        attribute: "class",
        slot: "élément.classList",
        supported: None,
    },
    List {
        attribute: "rel",
        slot: "élément.relList",
        supported: Some(&[
            "alternate",
            "dns-prefetch",
            "icon",
            "manifest",
            "modulepreload",
            "noopener",
            "noreferrer",
            "opener",
            "preconnect",
            "preload",
            "stylesheet",
        ]),
    },
    List {
        attribute: "sandbox",
        slot: "élément.sandbox",
        supported: Some(&[
            "allow-forms",
            "allow-modals",
            "allow-popups",
            "allow-same-origin",
            "allow-scripts",
            "allow-top-navigation",
            "allow-top-navigation-by-user-activation",
        ]),
    },
];

/// Rang de `classList`, `relList` et `sandbox` dans [`LISTS`].
pub(super) const CLASS: usize = 0;
pub(super) const REL: usize = 1;
pub(super) const SANDBOX: usize = 2;

/// Jetons de l'attribut, dans l'ordre, sans doublon.
fn tokens_of<'a>(doc: &'a Document, node: NodeId, attribute: &str) -> Vec<&'a str> {
    doc.token_set(node, attribute)
}

/// Élément et liste désignés par la donnée d'un objet hôte.
fn decode(doc: &Document, data: u64) -> Option<(NodeId, &'static List)> {
    let node = doc.id_from_index(usize::try_from(data & 0xFFFF_FFFF).ok()?)?;
    let list = LISTS.get(usize::try_from(data >> 32).ok()?)?;
    Some((node, list))
}

fn this_list(vm: &mut Vm, this: &Value) -> JsResult<(NodeId, &'static List)> {
    let found = vm
        .host_data(this)
        .filter(|(class, _)| *class == CLASS_LIST)
        .and_then(|(_, data)| decode(&host(vm)?.doc, data));
    match found {
        Some(found) => Ok(found),
        None => Err(vm.error("TypeError", "receiver expected: a DOMTokenList")),
    }
}

fn strings(vm: &mut Vm, args: &[Value]) -> JsResult<Vec<String>> {
    let mut out = Vec::with_capacity(args.len());
    for value in args {
        out.push(vm.to_string(value)?.to_string());
    }
    Ok(out)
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

/// Liste de jetons `which` de l'élément : toujours le même objet pour un
/// élément.
pub(super) fn token_list(vm: &mut Vm, element: NodeId, which: usize) -> Value {
    let Some(list) = LISTS.get(which) else {
        return Value::Null;
    };
    let wrapper = wrap(vm, element);
    let Some(wrapper_id) = wrapper.as_object() else {
        return Value::Null;
    };
    if let Some(existing) = vm.slot(wrapper_id, list.slot) {
        return existing;
    }
    let Some(proto) = host(vm).map(|h| h.class_list_proto) else {
        return Value::Null;
    };
    let index = u64::try_from(element.index()).unwrap_or(u64::MAX) & 0xFFFF_FFFF;
    let data = index | (u64::try_from(which).unwrap_or(0) << 32);
    let object = Value::Object(vm.new_host_object(proto, CLASS_LIST, data));
    vm.set_slot(wrapper_id, list.slot, object.clone());
    object
}

pub(super) fn add(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let added = strings(vm, args)?;
    let added: Vec<&str> = added.iter().map(String::as_str).collect();
    apply(vm, |doc| doc.token_set_add(node, list.attribute, &added))?;
    Ok(Value::Undefined)
}

pub(super) fn remove(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let removed = strings(vm, args)?;
    let removed: Vec<&str> = removed.iter().map(String::as_str).collect();
    apply(vm, |doc| {
        doc.token_set_remove(node, list.attribute, &removed)
    })?;
    Ok(Value::Undefined)
}

pub(super) fn toggle(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let token = vm.to_string(&arg(args, 0))?;
    let force = args
        .get(1)
        .filter(|v| **v != Value::Undefined)
        .map(Value::truthy);
    let present = apply(vm, |doc| {
        doc.token_set_toggle(node, list.attribute, &token, force)
    })?;
    Ok(Value::Bool(present))
}

pub(super) fn replace(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let old = vm.to_string(&arg(args, 0))?;
    let new = vm.to_string(&arg(args, 1))?;
    let replaced = apply(vm, |doc| {
        doc.token_set_replace(node, list.attribute, &old, &new)
    })?;
    Ok(Value::Bool(replaced))
}

pub(super) fn contains(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let token = vm.to_string(&arg(args, 0))?;
    Ok(Value::Bool(host(vm).is_some_and(|h| {
        tokens_of(&h.doc, node, list.attribute)
            .iter()
            .any(|t| **t == *token)
    })))
}

pub(super) fn item(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let index = offset_arg(vm, &arg(args, 0))?;
    let token = host(vm).and_then(|h| {
        tokens_of(&h.doc, node, list.attribute)
            .get(index)
            .map(|t| (*t).to_owned())
    });
    Ok(token.map_or(Value::Null, |t| Value::string(&t)))
}

/// `supports(token)` : vrai pour un jeton que le navigateur connaît ;
/// lève quand la liste n'en définit pas (`classList`).
pub(super) fn supports(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (_, list) = this_list(vm, this)?;
    let Some(supported) = list.supported else {
        return Err(vm.error("TypeError", "this list has no supported tokens to check"));
    };
    let token = vm.to_string(&arg(args, 0))?.to_ascii_lowercase();
    Ok(Value::Bool(supported.contains(&token.as_str())))
}

pub(super) fn to_string(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (node, list) = this_list(vm, this)?;
    let value = host(vm)
        .and_then(|h| h.doc.element(node)?.attr(list.attribute).map(str::to_owned))
        .unwrap_or_default();
    string(&value)
}

/// Propriété `key` de la liste de l'élément `data` : `length`, `value` ou
/// un rang.
pub(super) fn property(vm: &mut Vm, data: u64, key: &str) -> Option<JsResult> {
    let h = host(vm)?;
    let (node, list) = decode(&h.doc, data)?;
    match key {
        "length" => Some(Ok(number(tokens_of(&h.doc, node, list.attribute).len()))),
        "value" => Some(string(
            h.doc
                .element(node)
                .and_then(|e| e.attr(list.attribute))
                .unwrap_or(""),
        )),
        _ => {
            let index = key.parse::<usize>().ok()?;
            let token = tokens_of(&h.doc, node, list.attribute)
                .get(index)
                .copied()?;
            Some(string(token))
        }
    }
}

/// Écriture de `value` : l'attribut prend la chaîne telle quelle.
pub(super) fn set_property(
    vm: &mut Vm,
    data: u64,
    key: &str,
    value: &Value,
) -> Option<JsResult<()>> {
    if key != "value" {
        return None;
    }
    let text = match vm.to_string(value) {
        Ok(text) => text,
        Err(thrown) => return Some(Err(thrown)),
    };
    let h = host(vm)?;
    let (node, list) = decode(&h.doc, data)?;
    h.doc.set_attr(node, list.attribute, &text);
    h.dirty = true;
    Some(Ok(()))
}

/// Clés propres de la liste : ses rangs.
pub(super) fn keys(vm: &mut Vm, data: u64) -> Vec<String> {
    let count = host(vm)
        .and_then(|h| {
            let (node, list) = decode(&h.doc, data)?;
            Some(tokens_of(&h.doc, node, list.attribute).len())
        })
        .unwrap_or(0);
    (0..count).map(|index| index.to_string()).collect()
}
