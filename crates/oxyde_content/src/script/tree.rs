//! Méthodes de `Node`, `ParentNode` et `ChildNode` qui modifient l'arbre.
//!
//! Les algorithmes du standard (validité avant insertion, « pre-insert »,
//! « replace », « pre-remove », « move ») sont dans `oxyde_dom` : ce module
//! convertit les arguments, appelle le document, traduit un refus en
//! `DOMException` et exécute les scripts que l'insertion relie au document.

use oxyde_dom::{Document, DomError, NodeId};
use oxyde_js::{JsResult, Value, Vm};

use super::{arg, dom_exception, host, node_arg, node_of, this_node};

/// Refus d'une mutation : nom de la `DOMException` et message.
pub(super) type Refusal = (&'static str, &'static str);

/// Le refus du document, sous la forme que les liaisons lèvent.
pub(super) fn refusal(error: DomError) -> Refusal {
    (error.kind.name(), error.message)
}

/// Applique `operation` au document et lève la `DOMException` d'un refus.
fn apply(
    vm: &mut Vm,
    operation: impl FnOnce(&mut Document) -> Result<(), DomError>,
) -> JsResult<()> {
    let Some(h) = host(vm) else { return Ok(()) };
    match operation(&mut h.doc) {
        Ok(()) => {
            h.dirty = true;
            Ok(())
        }
        Err(error) => Err(dom_exception(vm, error.kind.name(), error.message)),
    }
}

/// Comme [`apply`], pour une opération qui met `node` dans `parent` : les
/// scripts que l'insertion relie au document s'exécutent ensuite, dans
/// l'ordre de l'arbre. Ils sont relevés avant, car un fragment se vide en
/// s'insérant.
fn apply_insertion(
    vm: &mut Vm,
    node: NodeId,
    parent: NodeId,
    operation: impl FnOnce(&mut Document) -> Result<(), DomError>,
) -> JsResult<()> {
    let scripts = match host(vm) {
        Some(h) => super::scripts::within(&h.doc, node, parent),
        None => Vec::new(),
    };
    apply(vm, operation)?;
    super::scripts::run_inserted(vm, &scripts);
    Ok(())
}

/// « Pre-insert » : insère `node` dans `parent` avant `child` (à la fin si
/// `None`).
pub(super) fn pre_insert(
    vm: &mut Vm,
    node: NodeId,
    parent: NodeId,
    child: Option<NodeId>,
) -> JsResult<()> {
    apply_insertion(vm, node, parent, |doc| doc.pre_insert(node, parent, child))
}

/// « Replace » : met `node` à la place de `child` dans `parent`.
fn replace(vm: &mut Vm, child: NodeId, node: NodeId, parent: NodeId) -> JsResult<()> {
    apply_insertion(vm, node, parent, |doc| doc.replace(child, node, parent))
}

/// Document auquel appartient `node` (lui-même si c'est un document).
fn document_of(doc: &Document, node: NodeId) -> NodeId {
    if doc.is_document(node) {
        node
    } else {
        doc.owner(node)
    }
}

/// « Convert nodes into a node » : un seul nœud est rendu tel quel, sinon
/// tous sont rangés dans un fragment neuf ; une chaîne devient un texte.
fn convert(vm: &mut Vm, context: NodeId, args: &[Value]) -> JsResult<NodeId> {
    let mut nodes = Vec::with_capacity(args.len());
    for value in args {
        let node = match node_of(vm, value) {
            Some(node) => node,
            None => {
                let text = vm.to_string(value)?;
                let Some(h) = host(vm) else {
                    return Err(vm.error("TypeError", "document indisponible"));
                };
                let owner = document_of(&h.doc, context);
                let node = h.doc.create_text(&text);
                h.doc.set_owner(node, owner);
                node
            }
        };
        nodes.push(node);
    }
    if let [single] = nodes.as_slice() {
        return Ok(*single);
    }
    let Some(h) = host(vm) else {
        return Err(vm.error("TypeError", "document indisponible"));
    };
    let owner = document_of(&h.doc, context);
    let fragment = h.doc.create_fragment();
    h.doc.set_owner(fragment, owner);
    for node in nodes {
        h.doc.append_child(fragment, node);
    }
    Ok(fragment)
}

/// Argument `Node?` obligatoire : absent, c'est une erreur de type.
fn nullable_node(vm: &mut Vm, args: &[Value], index: usize) -> JsResult<Option<NodeId>> {
    match args.get(index) {
        None => Err(vm.error("TypeError", "il manque un argument")),
        Some(Value::Null | Value::Undefined) => Ok(None),
        Some(value) => node_arg(vm, value).map(Some),
    }
}

// ---- Node ------------------------------------------------------------------------------

pub(super) fn append_child(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    pre_insert(vm, node, parent, None)?;
    Ok(arg(args, 0))
}

pub(super) fn insert_before(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let child = nullable_node(vm, args, 1)?;
    pre_insert(vm, node, parent, child)?;
    Ok(arg(args, 0))
}

pub(super) fn replace_child(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let child = node_arg(vm, &arg(args, 1))?;
    replace(vm, child, node, parent)?;
    Ok(arg(args, 1))
}

pub(super) fn remove_child(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let child = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.pre_remove(child, parent))?;
    Ok(arg(args, 0))
}

/// `moveBefore(node, child)` (DOM Standard, « move ») : déplace `node` dans
/// ce parent sans le faire quitter le document.
pub(super) fn move_before(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let child = nullable_node(vm, args, 1)?;
    // Un déplacement n'exécute aucun script : le nœud ne quitte pas l'arbre.
    apply(vm, |doc| doc.move_before(node, parent, child))?;
    Ok(Value::Undefined)
}

// ---- ChildNode et ParentNode -----------------------------------------------------------

pub(super) fn remove(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    if let Some(h) = host(vm) {
        h.doc.detach(node);
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

pub(super) fn append(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = convert(vm, parent, args)?;
    pre_insert(vm, node, parent, None)?;
    Ok(Value::Undefined)
}

pub(super) fn prepend(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = convert(vm, parent, args)?;
    let first = host(vm).and_then(|h| h.doc.node(parent).first_child);
    pre_insert(vm, node, parent, first)?;
    Ok(Value::Undefined)
}

pub(super) fn replace_children(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let parent = this_node(vm, this)?;
    let node = convert(vm, parent, args)?;
    apply_insertion(vm, node, parent, |doc| {
        doc.ensure_pre_insertion_validity(node, parent, None, false)?;
        doc.replace_all(Some(node), parent);
        Ok(())
    })?;
    Ok(Value::Undefined)
}

/// Premier frère de `node` dans le sens `forward` qui n'est pas un argument.
fn viable_sibling(vm: &mut Vm, node: NodeId, args: &[Value], forward: bool) -> Option<NodeId> {
    let moved: Vec<NodeId> = args.iter().filter_map(|v| node_of(vm, v)).collect();
    let doc = &host(vm)?.doc;
    let step = |n: NodeId| {
        if forward {
            doc.node(n).next_sibling
        } else {
            doc.node(n).prev_sibling
        }
    };
    std::iter::successors(step(node), |n| step(*n)).find(|n| !moved.contains(n))
}

pub(super) fn before(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let Some(parent) = host(vm).and_then(|h| h.doc.node(node).parent) else {
        return Ok(Value::Undefined);
    };
    let previous = viable_sibling(vm, node, args, false);
    let inserted = convert(vm, parent, args)?;
    // Repère : après le frère précédent qui ne bouge pas.
    let reference = match previous {
        Some(previous) => host(vm).and_then(|h| h.doc.node(previous).next_sibling),
        None => host(vm).and_then(|h| h.doc.node(parent).first_child),
    };
    pre_insert(vm, inserted, parent, reference)?;
    Ok(Value::Undefined)
}

pub(super) fn after(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let Some(parent) = host(vm).and_then(|h| h.doc.node(node).parent) else {
        return Ok(Value::Undefined);
    };
    let next = viable_sibling(vm, node, args, true);
    let inserted = convert(vm, parent, args)?;
    pre_insert(vm, inserted, parent, next)?;
    Ok(Value::Undefined)
}

pub(super) fn replace_with(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let Some(parent) = host(vm).and_then(|h| h.doc.node(node).parent) else {
        return Ok(Value::Undefined);
    };
    let next = viable_sibling(vm, node, args, true);
    let inserted = convert(vm, parent, args)?;
    // La conversion a pu sortir `node` de son parent (il était un argument).
    let still_child = host(vm).is_some_and(|h| h.doc.node(node).parent == Some(parent));
    if still_child {
        replace(vm, node, inserted, parent)?;
    } else {
        pre_insert(vm, inserted, parent, next)?;
    }
    Ok(Value::Undefined)
}

/// Insère chacun des `nodes` dans `parent` avant `reference`.
pub(super) fn insert_all(
    vm: &mut Vm,
    parent: NodeId,
    nodes: &[NodeId],
    reference: Option<NodeId>,
) -> JsResult<()> {
    for node in nodes {
        pre_insert(vm, *node, parent, reference)?;
    }
    Ok(())
}
