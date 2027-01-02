//! Compléments du DOM : opérations de `Node`, `Element`, `CharacterData`,
//! `Text`, `Document` et `DOMTokenList` (DOM Standard, WHATWG).
//!
//! Les algorithmes et les contrôles du standard sont dans `rutilium_dom` : ce
//! module convertit les arguments et traduit un refus en `DOMException`.
//!

use anatase::{JsResult, Value, Vm};
use rutilium_dom::{Document, DomError, NodeId};

use super::{
    arg, dom_result, host, node_arg, node_of, number, string, this_node, wrap, wrap_all, wrap_opt,
};

// ---- Node ----------------------------------------------------------------------------

pub(super) fn has_child_nodes(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    Ok(Value::Bool(
        host(vm).is_some_and(|h| h.doc.node(node).first_child.is_some()),
    ))
}

pub(super) fn is_same_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    Ok(Value::Bool(node_of(vm, &arg(args, 0)) == Some(node)))
}

pub(super) fn get_root_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    // `{ composed: true }` : à travers les arbres fantômes.
    let options = arg(args, 0);
    let composed = match &options {
        Value::Object(_) => vm.get(&options, "composed")?.truthy(),
        _ => false,
    };
    let root = host(vm).map(|h| {
        if composed {
            h.doc.composed_root(node)
        } else {
            h.doc.tree_root(node)
        }
    });
    Ok(wrap_opt(vm, root))
}

// ---- Arbres fantômes (Shadow DOM) : opérations que `components.js` habille ----

/// `attachShadow(hôte, ouvert)` : racine du nouvel arbre fantôme ; `null`
/// si l'hôte en porte déjà un.
pub(super) fn shadow_attach(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let element = node_arg(vm, &arg(args, 0))?;
    let open = arg(args, 1).truthy();
    let root = host(vm).and_then(|h| {
        let root = h.doc.attach_shadow(element, open);
        h.dirty |= root.is_some();
        root
    });
    Ok(wrap_opt(vm, root))
}

/// `shadowRootOf(élément)` : sa racine fantôme, ouverte ou non, ou `null`.
pub(super) fn shadow_root_of(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let root =
        node_of(vm, &arg(args, 0)).and_then(|node| host(vm).and_then(|h| h.doc.shadow_root(node)));
    Ok(wrap_opt(vm, root))
}

/// `shadowGetter(read)`: the getter of `shadowRoot`. An element without a
/// shadow tree, as nearly all are, is answered here; `read` answers for the
/// others.
pub(super) fn shadow_getter(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    Ok(vm.new_native_data(
        |vm, data, this, _| {
            let none = node_of(vm, this)
                .is_some_and(|node| host(vm).is_some_and(|h| h.doc.shadow_root(node).is_none()));
            if none {
                return Ok(Value::Null);
            }
            vm.call(&arg(data, 0), this, &[])
        },
        vec![arg(args, 0)],
    ))
}

/// `setTemplateContent(template, fragment)`: what holds the content of a
/// `<template>`; the element cannot be put into it.
pub(super) fn set_template_content(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let (template, content) = (node_of(vm, &arg(args, 0)), node_of(vm, &arg(args, 1)));
    if let (Some(template), Some(content), Some(h)) = (template, content, host(vm)) {
        h.doc.set_template_content(template, content);
    }
    Ok(Value::Undefined)
}

/// `setElementState(élément, nom, actif)` : pose ou retire l'état `modal`
/// ou `popover-open`, que le style lit (`:modal`, `:popover-open`).
pub(super) fn set_element_state(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let node = node_of(vm, &arg(args, 0));
    let name = vm.to_string(&arg(args, 1))?;
    let on = arg(args, 2).truthy();
    let flag = match &*name {
        "modal" => rutilium_dom::STATE_MODAL,
        "popover-open" => rutilium_dom::STATE_POPOVER_OPEN,
        "select-open" => rutilium_dom::STATE_SELECT_OPEN,
        _ => 0,
    };
    if let (Some(node), Some(h)) = (node, host(vm))
        && flag != 0
    {
        h.doc.set_state(node, flag, on);
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

/// `setSheetText(élément, css)` : le CSS que le style lit pour cet élément
/// `<style>` à la place de son texte, quand un script a modifié sa feuille
/// par le CSSOM ; `null` rend la main au texte.
pub(super) fn set_sheet_text(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let node = node_of(vm, &arg(args, 0));
    let css = match arg(args, 1) {
        Value::Null | Value::Undefined => None,
        other => Some(vm.to_string(&other)?),
    };
    if let (Some(node), Some(h)) = (node, host(vm)) {
        h.doc.set_sheet_text(node, css.as_deref());
        h.dirty = true;
    }
    Ok(Value::Undefined)
}

/// `sheetNumber(element)`: see [`rutilium_dom::Document::sheet_number`].
pub(super) fn sheet_number(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let node = node_of(vm, &arg(args, 0));
    let number = match (node, host(vm)) {
        (Some(node), Some(h)) => h.doc.sheet_number(node),
        _ => 0,
    };
    #[expect(clippy::cast_precision_loss, reason = "a count of sheets")]
    Ok(Value::Number(number as f64))
}

/// `shadowRootList()` : les racines fantômes du document, chacune suivie
/// de `true` si elle est ouverte aux scripts : `[racine, ouverte, …]`.
pub(super) fn shadow_root_list(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    let roots: Vec<(NodeId, bool)> = host(vm)
        .map(|h| {
            h.doc
                .shadow_root_list()
                .into_iter()
                .map(|root| (root, h.doc.shadow_is_open(root)))
                .collect()
        })
        .unwrap_or_default();
    let mut items = Vec::with_capacity(roots.len() * 2);
    for (root, open) in roots {
        items.push(wrap(vm, root));
        items.push(Value::Bool(open));
    }
    Ok(vm.new_array(items))
}

/// `shadowHostOf(nœud)` : l'hôte dont `nœud` est la racine fantôme, ou `null`.
pub(super) fn shadow_host_of(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let element =
        node_of(vm, &arg(args, 0)).and_then(|node| host(vm).and_then(|h| h.doc.shadow_host(node)));
    Ok(wrap_opt(vm, element))
}

/// `assignedSlotOf(nœud)` : l'emplacement où il est distribué, ou `null`.
pub(super) fn assigned_slot_of(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let slot = node_of(vm, &arg(args, 0))
        .and_then(|node| host(vm).and_then(|h| h.doc.assigned_slot(node)));
    Ok(wrap_opt(vm, slot))
}

/// `assignedNodesOf(emplacement)` : tableau des nœuds qui y sont distribués.
pub(super) fn assigned_nodes_of(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let nodes = node_of(vm, &arg(args, 0))
        .and_then(|node| host(vm).map(|h| h.doc.assigned_nodes(node)))
        .unwrap_or_default();
    let values: Vec<Value> = nodes.into_iter().map(|node| wrap(vm, node)).collect();
    Ok(vm.new_array(values))
}

/// Fusionne les nœuds texte voisins du sous-arbre et retire ceux qui sont vides.
pub(super) fn normalize(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    h.doc.normalize(node);
    h.dirty = true;
    Ok(Value::Undefined)
}

pub(super) fn is_equal_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let Some(other) = node_of(vm, &arg(args, 0)) else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(
        host(vm).is_some_and(|h| h.doc.is_equal_node(node, other)),
    ))
}

pub(super) fn compare_document_position(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let other = node_arg(vm, &arg(args, 0))?;
    let position = host(vm).map_or(0, |h| h.doc.compare_document_position(node, other));
    Ok(number(usize::from(position)))
}

// ---- insertAdjacent… ---------------------------------------------------------------------

/// Insère `nodes` à la position `position` relative à `element`. Renvoie
/// `false` si la position exige un parent que l'élément n'a pas.
fn insert_adjacent(
    vm: &mut Vm,
    element: NodeId,
    position: &str,
    nodes: &[NodeId],
) -> JsResult<bool> {
    let Some(point) = host(vm).map(|h| h.doc.adjacent_insertion_point(element, position)) else {
        return Ok(false);
    };
    match dom_result(vm, point)? {
        Some((parent, before)) => {
            super::tree::insert_all(vm, parent, nodes, before)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

pub(super) fn insert_adjacent_element(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_node(vm, this)?;
    let position = vm.to_string(&arg(args, 0))?;
    let node = node_arg(vm, &arg(args, 1))?;
    Ok(if insert_adjacent(vm, element, &position, &[node])? {
        arg(args, 1)
    } else {
        Value::Null
    })
}

pub(super) fn insert_adjacent_text(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_node(vm, this)?;
    let position = vm.to_string(&arg(args, 0))?;
    let text = vm.to_string(&arg(args, 1))?;
    let Some(node) = host(vm).map(|h| h.doc.create_text(&text)) else {
        return Ok(Value::Undefined);
    };
    insert_adjacent(vm, element, &position, &[node])?;
    Ok(Value::Undefined)
}

pub(super) fn insert_adjacent_html(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let element = this_node(vm, this)?;
    let position = vm.to_string(&arg(args, 0))?;
    let html = vm.to_string(&arg(args, 1))?;
    let Some(h) = host(vm) else {
        return Ok(Value::Undefined);
    };
    // The markup is read as the content of the element it ends up in, or of
    // a `<body>` if that is `<html>`.
    let context = h
        .doc
        .adjacent_insertion_point(element, &position)
        .ok()
        .flatten()
        .map(|(parent, _)| parent)
        .filter(|parent| !h.doc.element(*parent).is_some_and(|e| e.is_html("html")))
        .unwrap_or_else(|| h.doc.root());
    let (fragment, root) = super::parse_markup(&h.doc, context, &html);
    let children: Vec<NodeId> = fragment.children(root).collect();
    let nodes: Vec<NodeId> = children
        .into_iter()
        .map(|child| h.doc.import(&fragment, child))
        .collect();
    super::scripts::note_read(h, &nodes);
    insert_adjacent(vm, element, &position, &nodes)?;
    Ok(Value::Undefined)
}

// ---- CharacterData et Text ---------------------------------------------------------------

/// Position entière d'un argument (`unsigned long`).
pub(super) fn offset_arg(vm: &mut Vm, value: &Value) -> JsResult<usize> {
    let n = vm.to_number(value)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ramené dans [0, 2^32 - 1]"
    )]
    Ok(if n.is_finite() {
        n.trunc().rem_euclid(4_294_967_296.0) as usize
    } else {
        0
    })
}

fn narrow(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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
    h.dirty = true;
    let outcome = operation(&mut h.doc);
    dom_result(vm, outcome)
}

/// Refuse un appel à `name` qui reçoit moins de `count` arguments.
fn require(vm: &mut Vm, args: &[Value], count: usize, name: &str) -> JsResult<()> {
    if args.len() < count {
        return Err(vm.error(
            "TypeError",
            &format!("{name}: {count} argument(s) expected"),
        ));
    }
    Ok(())
}

pub(super) fn substring_data(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    require(vm, args, 2, "substringData")?;
    let offset = narrow(offset_arg(vm, &arg(args, 0))?);
    let count = narrow(offset_arg(vm, &arg(args, 1))?);
    let Some(text) = host(vm).map(|h| h.doc.substring_character_data(node, offset, count)) else {
        return string("");
    };
    string(&dom_result(vm, text)?)
}

pub(super) fn append_data(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    require(vm, args, 1, "appendData")?;
    let data = vm.to_string(&arg(args, 0))?;
    apply(vm, |doc| doc.append_character_data(node, &data))?;
    Ok(Value::Undefined)
}

pub(super) fn insert_data(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    require(vm, args, 2, "insertData")?;
    let offset = narrow(offset_arg(vm, &arg(args, 0))?);
    let data = vm.to_string(&arg(args, 1))?;
    apply(vm, |doc| doc.replace_character_data(node, offset, 0, &data))?;
    Ok(Value::Undefined)
}

pub(super) fn delete_data(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    require(vm, args, 2, "deleteData")?;
    let offset = narrow(offset_arg(vm, &arg(args, 0))?);
    let count = narrow(offset_arg(vm, &arg(args, 1))?);
    apply(vm, |doc| {
        doc.replace_character_data(node, offset, count, "")
    })?;
    Ok(Value::Undefined)
}

pub(super) fn replace_data(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    require(vm, args, 3, "replaceData")?;
    let offset = narrow(offset_arg(vm, &arg(args, 0))?);
    let count = narrow(offset_arg(vm, &arg(args, 1))?);
    let data = vm.to_string(&arg(args, 2))?;
    apply(vm, |doc| {
        doc.replace_character_data(node, offset, count, &data)
    })?;
    Ok(Value::Undefined)
}

pub(super) fn split_text(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let node = this_node(vm, this)?;
    let offset = narrow(offset_arg(vm, &arg(args, 0))?);
    let new = apply(vm, |doc| doc.split_text_at(node, offset))?;
    Ok(wrap(vm, new))
}

// ---- Document ------------------------------------------------------------------------------

pub(super) fn get_elements_by_name(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let scope = this_node(vm, this)?;
    let name = vm.to_string(&arg(args, 0))?;
    let found: Vec<NodeId> = host(vm)
        .map(|h| {
            let doc = &h.doc;
            doc.descendants(scope)
                .filter(|n| {
                    doc.element(*n)
                        .is_some_and(|e| e.attr("name") == Some(&*name))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(wrap_all(vm, found))
}

pub(super) fn has_focus(_vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    Ok(Value::Bool(true))
}

// ---- DOMTokenList ----------------------------------------------------------------------------
