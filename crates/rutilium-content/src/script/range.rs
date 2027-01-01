//! `Range` (DOM Standard §5.5) : plages vivantes sur l'arbre.
//!
//! Les frontières et les algorithmes du standard — comparaison de points,
//! extraction, copie, suppression, insertion — sont dans `rutilium_dom` : ce
//! module convertit les arguments, appelle le document et traduit un refus
//! en `DOMException`.
//!
//! LIMITES CONNUES : une plage n'est jamais libérée avant la fin de la page ;
//! `getBoundingClientRect` et `getClientRects` ne sont pas servis (ils
//! dépendent de la mise en page).

use std::cmp::Ordering;

use anatase::{JsResult, Value, Vm};
use rutilium_dom::{Boundary, BoundaryEdge, Document, DomError, LiveRange};

use super::dom_ops::offset_arg;
use super::{CLASS_RANGE, arg, dom_exception, host, node_arg, string, wrap};

// ---- Accès à la plage d'un objet --------------------------------------------------------

/// Enveloppe JavaScript de la plage `id`.
fn wrap_range(vm: &mut Vm, id: usize) -> Value {
    let Some(proto) = host(vm).and_then(|h| h.protos.get("Range").copied()) else {
        return Value::Null;
    };
    Value::Object(vm.new_host_object(proto, CLASS_RANGE, id as u64))
}

/// Crée une plage réduite au point `point`.
fn new_range(vm: &mut Vm, start: Boundary, end: Boundary) -> JsResult {
    match host(vm).and_then(|h| h.doc.add_range(start, end)) {
        Some(id) => Ok(wrap_range(vm, id)),
        None => Err(vm.error("RangeError", "too many ranges created by this page")),
    }
}

/// Identifiant et frontières de la plage désignée par `value`.
fn range_of(vm: &mut Vm, value: &Value) -> JsResult<(usize, LiveRange)> {
    let found = vm
        .host_data(value)
        .filter(|(class, _)| *class == CLASS_RANGE)
        .and_then(|(_, data)| usize::try_from(data).ok())
        .and_then(|id| Some((id, host(vm)?.doc.range(id)?)));
    match found {
        Some(found) => Ok(found),
        None => Err(vm.error("TypeError", "receiver expected: a Range")),
    }
}

/// Applique `operation` au document et lève la `DOMException` d'un refus.
fn apply<T>(
    vm: &mut Vm,
    operation: impl FnOnce(&mut Document) -> Result<T, DomError>,
) -> JsResult<T> {
    let Some(h) = host(vm) else {
        return Err(vm.error("TypeError", "document indisponible"));
    };
    let outcome = operation(&mut h.doc);
    h.dirty = true;
    match outcome {
        Ok(value) => Ok(value),
        Err(error) => Err(dom_exception(vm, error.kind.name(), error.message)),
    }
}

fn need(vm: &mut Vm, args: &[Value], count: usize) -> JsResult<()> {
    if args.len() < count {
        return Err(vm.error("TypeError", "an argument is missing"));
    }
    Ok(())
}

fn offset(vm: &mut Vm, value: &Value) -> JsResult<u32> {
    Ok(u32::try_from(offset_arg(vm, value)?).unwrap_or(u32::MAX))
}

// ---- Création et attributs ---------------------------------------------------------------

pub(super) fn range_ctor(vm: &mut Vm, _this: &Value, _args: &[Value]) -> JsResult {
    if !vm.is_constructing() {
        return Err(vm.error("TypeError", "Range must be called with 'new'"));
    }
    let document = host(vm).map_or_else(|| Document::new().root(), |h| h.document);
    new_range(vm, (document, 0), (document, 0))
}

pub(super) fn create_range(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let document = super::this_node(vm, this)?;
    new_range(vm, (document, 0), (document, 0))
}

/// Attribut `key` de la plage `data`, pour l'objet hôte.
pub(super) fn property(vm: &mut Vm, data: u64, key: &str) -> Option<JsResult> {
    let id = usize::try_from(data).ok()?;
    let h = host(vm)?;
    let range = h.doc.range(id)?;
    let doc = &h.doc;
    let number = |n: u32| Ok(Value::Number(f64::from(n)));
    Some(match key {
        "startContainer" => return Some(Ok(wrap(vm, range.start.0))),
        "endContainer" => return Some(Ok(wrap(vm, range.end.0))),
        "startOffset" => number(range.start.1),
        "endOffset" => number(range.end.1),
        "collapsed" => Ok(Value::Bool(range.start == range.end)),
        "commonAncestorContainer" => {
            let container = doc.range_common_ancestor(id)?;
            return Some(Ok(wrap(vm, container)));
        }
        _ => return None,
    })
}

// ---- Déplacement des frontières -----------------------------------------------------------

fn set_point(vm: &mut Vm, this: &Value, args: &[Value], edge: BoundaryEdge) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    need(vm, args, 2)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let at = offset(vm, &arg(args, 1))?;
    apply(vm, |doc| doc.range_set_boundary(id, node, at, edge))?;
    Ok(Value::Undefined)
}

pub(super) fn set_start(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_point(vm, this, args, BoundaryEdge::Start)
}

pub(super) fn set_end(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_point(vm, this, args, BoundaryEdge::End)
}

/// `setStartBefore`, `setStartAfter`, `setEndBefore`, `setEndAfter`.
fn set_beside(
    vm: &mut Vm,
    this: &Value,
    args: &[Value],
    edge: BoundaryEdge,
    after: bool,
) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.range_set_beside(id, node, edge, after))?;
    Ok(Value::Undefined)
}

pub(super) fn set_start_before(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_beside(vm, this, args, BoundaryEdge::Start, false)
}

pub(super) fn set_start_after(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_beside(vm, this, args, BoundaryEdge::Start, true)
}

pub(super) fn set_end_before(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_beside(vm, this, args, BoundaryEdge::End, false)
}

pub(super) fn set_end_after(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    set_beside(vm, this, args, BoundaryEdge::End, true)
}

pub(super) fn collapse(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let to_start = arg(args, 0).truthy();
    if let Some(h) = host(vm) {
        h.doc.range_collapse(id, to_start);
    }
    Ok(Value::Undefined)
}

pub(super) fn select_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.range_select_node(id, node))?;
    Ok(Value::Undefined)
}

pub(super) fn select_node_contents(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.range_select_node_contents(id, node))?;
    Ok(Value::Undefined)
}

// ---- Comparaisons -------------------------------------------------------------------------

fn ordering(order: Ordering) -> JsResult {
    Ok(Value::Number(match order {
        Ordering::Less => -1.0,
        Ordering::Equal => 0.0,
        Ordering::Greater => 1.0,
    }))
}

pub(super) fn compare_boundary_points(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    need(vm, args, 2)?;
    // `unsigned short` : la valeur est ramenée dans [0, 65535].
    let how = offset(vm, &arg(args, 0))? % 65_536;
    let (source, _) = range_of(vm, &arg(args, 1))?;
    let order = apply(vm, |doc| doc.range_compare_boundary_points(id, how, source))?;
    ordering(order)
}

pub(super) fn is_point_in_range(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    need(vm, args, 2)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let at = offset(vm, &arg(args, 1))?;
    let inside = apply(vm, |doc| doc.range_is_point_in(id, node, at))?;
    Ok(Value::Bool(inside))
}

pub(super) fn compare_point(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    need(vm, args, 2)?;
    let node = node_arg(vm, &arg(args, 0))?;
    let at = offset(vm, &arg(args, 1))?;
    let order = apply(vm, |doc| doc.range_compare_point(id, node, at))?;
    ordering(order)
}

pub(super) fn intersects_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    Ok(Value::Bool(
        host(vm).is_some_and(|h| h.doc.range_intersects_node(id, node)),
    ))
}

// ---- Contenu ------------------------------------------------------------------------------

pub(super) fn extract_contents(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let fragment = apply(vm, |doc| doc.range_extract_contents(id))?;
    Ok(wrap(vm, fragment))
}

pub(super) fn clone_contents(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let fragment = apply(vm, |doc| doc.range_clone_contents(id))?;
    Ok(wrap(vm, fragment))
}

/// `createContextualFragment`: the nodes that `string` describes, in a
/// fragment of the document. Its scripts run once inserted, unlike those
/// of `innerHTML`. The markup is read as the content of the element that
/// the range starts in, or of a `<body>` if that is `<html>` or nothing.
pub(super) fn create_contextual_fragment(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (_, range) = range_of(vm, this)?;
    if args.is_empty() {
        return Err(vm.error(
            "TypeError",
            "createContextualFragment: 1 argument(s) expected",
        ));
    }
    let markup = vm.to_string(&arg(args, 0))?;
    let fragment = apply(vm, |doc| {
        let start = range.start.0;
        let context = std::iter::once(start)
            .chain(doc.ancestors(start))
            .find(|node| doc.element(*node).is_some())
            .filter(|node| !doc.element(*node).is_some_and(|e| e.is_html("html")));
        let (source, root) = super::parse_markup(doc, context.unwrap_or(doc.root()), &markup);
        let fragment = doc.create_fragment();
        doc.replace_children_with_copies(fragment, &source, root);
        // The nodes belong to the document of the range: one that a script
        // made to hold markup stays apart from the page.
        let document = doc.owner(range.start.0);
        doc.adopt_node(document, fragment)?;
        Ok(fragment)
    })?;
    Ok(wrap(vm, fragment))
}

pub(super) fn delete_contents(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (id, range) = range_of(vm, this)?;
    if range.start == range.end {
        return Ok(Value::Undefined);
    }
    apply(vm, |doc| {
        doc.range_delete_contents(id);
        Ok(())
    })?;
    Ok(Value::Undefined)
}

pub(super) fn insert_node(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let node = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.range_insert_node(id, node))?;
    Ok(Value::Undefined)
}

pub(super) fn surround_contents(vm: &mut Vm, this: &Value, args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let new_parent = node_arg(vm, &arg(args, 0))?;
    apply(vm, |doc| doc.range_surround_contents(id, new_parent))?;
    Ok(Value::Undefined)
}

pub(super) fn clone_range(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (_, range) = range_of(vm, this)?;
    new_range(vm, range.start, range.end)
}

/// `detach()` : sans effet, gardé par compatibilité.
pub(super) fn detach(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    range_of(vm, this)?;
    Ok(Value::Undefined)
}

pub(super) fn to_string(vm: &mut Vm, this: &Value, _args: &[Value]) -> JsResult {
    let (id, _) = range_of(vm, this)?;
    let text = host(vm).map(|h| h.doc.range_text(id)).unwrap_or_default();
    string(&text)
}
