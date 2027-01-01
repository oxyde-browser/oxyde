//! Cadres (`<iframe>`) : chaque cadre a son contexte de navigation — un
//! royaume JavaScript, donc un objet global et des interfaces du DOM à lui,
//! et un document, rangé dans la même arène que celui de la page.
//!
//! Le contexte d'un cadre est créé à la première demande (`contentWindow`,
//! `contentDocument`, chargement de son `src`) : un document vide
//! (`about:blank`) que le chargement remplace ensuite.
//!
//! Frames of another origin (`consent.example.com` in `www.example.com`):
//! their window is only ever handed to other origins as an opaque object,
//! built by the prelude from the number of the browsing context, and
//! messages cross as text (see [`foreign`]). No object of one origin is
//! given to the scripts of another. Which frames are loaded at all is the
//! embedder's decision ([`crate::set_frame_filter`]): by default only those
//! of the page's own origin, and the browser adds those of its site, which
//! the renderer process is locked to anyway.
//!
//! A frame with a `sandbox` attribute has its restrictions
//! ([`crate::Sandbox`]) kept with its realm, from the moment its document
//! is loaded to the end: what the page then does to the attribute counts
//! for the next document, and code that outlives the frame stays bound.
//! Without `allow-same-origin` its origin is opaque, equal to no other:
//! every question about origins goes through [`origin_of`].
//!
//! LIMITES CONNUES : la protection entre origines d'un même processus
//! repose sur ce module et sur le moteur ; un script qui a gardé la fenêtre
//! d'un cadre avant qu'il ne charge un document d'une autre origine garde
//! l'ancienne fenêtre, vide ; un
//! objet transférable (port, tampon) ne passe pas entre origines ; un document XML est analysé comme
//! du HTML ; un cadre retiré du
//! document garde son royaume en mémoire jusqu'à la fin de la page.

use anatase::{JsResult, Value, Vm};
use rutilium_dom::{Document, Namespace, NodeId};

use super::{events, host, install, report, wrap};
use crate::{Sandbox, Url};

/// Nombre maximal de cadres par page.
const MAX_FRAMES: usize = 200;

/// Contexte de navigation d'un cadre.
#[derive(Clone, Copy, Debug)]
pub(super) struct FrameContext {
    /// Royaume du cadre.
    pub(super) realm: usize,
    /// Document du cadre.
    pub(super) document: NodeId,
    /// Royaume du document qui contient le cadre.
    pub(super) parent_realm: usize,
    /// Rank of the frame among those of its parent: `parent[position]` is
    /// its window.
    pub(super) position: usize,
}

fn index(node: NodeId) -> u32 {
    u32::try_from(node.index()).unwrap_or(u32::MAX)
}

/// Royaume auquel appartient le document `document` (0 : celui de la page).
pub(super) fn realm_of_document(vm: &mut Vm, document: NodeId) -> usize {
    host(vm).map_or(0, |h| {
        h.doc_realms.get(&index(document)).copied().unwrap_or(0)
    })
}

/// Vrai si `element` est un `<iframe>` relié à un document doté d'une
/// fenêtre (celui de la page ou celui d'un cadre).
fn can_host(vm: &mut Vm, element: NodeId) -> bool {
    let Some(h) = host(vm) else { return false };
    let doc = &h.doc;
    if !doc.element(element).is_some_and(|e| e.is_html("iframe")) {
        return false;
    }
    let root = doc.ancestors(element).last().unwrap_or(element);
    root == doc.root() || h.frames.values().any(|frame| frame.document == root)
}

/// Document vide d'un cadre neuf : `<html><head></head><body></body></html>`.
pub(super) fn blank_document(doc: &mut Document) -> NodeId {
    let document = doc.create_document();
    let html = doc.create_element("html", Namespace::Html, Vec::new());
    doc.append_child(document, html);
    for name in ["head", "body"] {
        let child = doc.create_element(name, Namespace::Html, Vec::new());
        doc.append_child(html, child);
    }
    document
}

/// Contexte du cadre `element`, créé s'il n'existe pas encore. `None` si
/// l'élément ne peut pas en avoir (il n'est pas dans un document affiché).
pub(super) fn ensure(vm: &mut Vm, element: NodeId) -> Option<FrameContext> {
    let key = index(element);
    if !can_host(vm, element) {
        // Sorti du document : le cadre n'a plus de contexte.
        if let Some(h) = host(vm) {
            h.frames.remove(&key);
        }
        return None;
    }
    if let Some(existing) = host(vm)?.frames.get(&key).copied() {
        return Some(existing);
    }
    if host(vm)?.frames.len() >= MAX_FRAMES {
        return None;
    }
    let parent_document = {
        let doc = &host(vm)?.doc;
        doc.ancestors(element).last().unwrap_or(element)
    };
    let parent_realm = realm_of_document(vm, parent_document);
    let position = host(vm)?
        .frames
        .values()
        .filter(|frame| frame.parent_realm == parent_realm)
        .count();
    let sandbox = sandbox_for(vm, element, parent_realm);
    let context = create(vm, element, parent_realm, position, sandbox)?;
    link(vm, element, context);
    Some(context)
}

/// Creates the browsing context of the frame `element`: a new realm and an
/// empty document, under the restrictions `sandbox`. The windows are not
/// linked to each other yet, see [`link`].
fn create(
    vm: &mut Vm,
    element: NodeId,
    parent_realm: usize,
    position: usize,
    sandbox: Sandbox,
) -> Option<FrameContext> {
    let key = index(element);
    let realm = vm.create_realm()?;
    let document = {
        let h = host(vm)?;
        let document = blank_document(&mut h.doc);
        h.doc_realms.insert(index(document), realm);
        document
    };
    let previous = vm.realm();
    vm.set_realm(realm);
    let installed = (|| -> JsResult<Value> {
        let url = Url::parse("about:blank")
            .map_err(|_| vm.error("TypeError", "invalid frame address"))?;
        install(vm, &url)?;
        if let Some(h) = host(vm) {
            h.document = document;
            h.sandbox = sandbox;
        }
        let global = vm.global();
        let wrapper = wrap(vm, document);
        vm.define_hidden(global, "document", wrapper);
        super::install_accessors(vm);
        Ok(Value::Object(global))
    })();
    vm.set_realm(previous);
    if let Err(thrown) = installed {
        report(vm, &thrown);
        return None;
    }
    let context = FrameContext {
        realm,
        document,
        parent_realm,
        position,
    };
    host(vm)?.frames.insert(key, context);
    Some(context)
}

/// Links the window of the frame `element` to its parent, as each side is
/// allowed to see the other: `parent`, `top` and `frameElement` in the frame,
/// `window[position]` in its parent. To be called again once the address of
/// the frame's document is known, since the origin decides what is exposed.
fn link(vm: &mut Vm, element: NodeId, context: FrameContext) {
    let (Some(global), Some(parent_global)) = (
        vm.realm_global(context.realm),
        vm.realm_global(context.parent_realm),
    ) else {
        return;
    };
    let parent = window_for(vm, context.realm, context.parent_realm);
    let top = window_for(vm, context.realm, 0);
    let same = same_origin_realms(vm, context.realm, context.parent_realm);
    let frame_element = if same {
        let previous = vm.realm();
        vm.set_realm(context.parent_realm);
        let wrapper = wrap(vm, element);
        vm.set_realm(previous);
        wrapper
    } else {
        Value::Null
    };
    vm.define_hidden(global, "parent", parent);
    vm.define_hidden(global, "top", top);
    vm.define_hidden(global, "frameElement", frame_element);
    // `window[position]` is the window of the frame.
    let child = window_for(vm, context.parent_realm, context.realm);
    let _ = vm.set(
        &Value::Object(parent_global),
        &context.position.to_string(),
        child,
    );
}

/// Address of the document of the realm `realm`.
fn realm_url(vm: &mut Vm, realm: usize) -> Option<Url> {
    let h = host(vm)?;
    if realm == h.realm {
        Some(h.url.clone())
    } else {
        h.parked.get(&realm).map(|parked| parked.url.clone())
    }
}

/// Restrictions that the document of the realm `realm` is under.
pub(super) fn sandbox_of(vm: &mut Vm, realm: usize) -> Sandbox {
    host(vm).map_or(Sandbox::default(), |h| {
        if realm == h.realm {
            h.sandbox
        } else {
            h.parked
                .get(&realm)
                .map_or(Sandbox::default(), |parked| parked.sandbox)
        }
    })
}

/// Restrictions that a document loaded now in the frame `element` would be
/// under: those of its `sandbox` attribute, and those of the document that
/// holds it, of the realm `parent_realm`.
fn sandbox_for(vm: &mut Vm, element: NodeId, parent_realm: usize) -> Sandbox {
    let inherited = sandbox_of(vm, parent_realm);
    host(vm).map_or(inherited, |h| {
        Sandbox::of_attribute(h.doc.get_attribute(element, "sandbox")).and(inherited)
    })
}

/// [`sandbox_for`] the frame `element`, wherever it is.
pub(super) fn sandbox_for_element(vm: &mut Vm, element: NodeId) -> Sandbox {
    let document = host(vm).map_or(element, |h| {
        h.doc.ancestors(element).last().unwrap_or(element)
    });
    let parent_realm = realm_of_document(vm, document);
    sandbox_for(vm, element, parent_realm)
}

/// Document that the embedder is asked for.
pub(crate) struct FrameRequest {
    /// The frame that will show it.
    pub(crate) element: NodeId,
    /// Its address.
    pub(crate) url: Url,
    /// Restrictions in force when it is asked for, which it will be under
    /// whatever the page takes off the attribute until it arrives.
    ///
    /// LIMIT: a frame that a script inserts is asked for when the task
    /// ends, not at the insertion.
    pub(crate) sandbox: Sandbox,
}

/// Document received for a frame.
pub(crate) struct FrameDocument<'a> {
    /// Its address.
    pub(crate) url: &'a Url,
    /// Its tree.
    pub(crate) source: &'a Document,
    /// Its classic scripts.
    pub(crate) scripts: &'a [String],
    /// Its MIME type if it is XML.
    pub(crate) xml: Option<&'static str>,
    /// Restrictions in force when it was asked for.
    pub(crate) sandbox: Sandbox,
}

/// Origin of a document.
enum Origin {
    /// That of this address.
    Address(Url),
    /// That of a sandboxed document, which only the realm of this number
    /// has.
    Opaque(usize),
}

/// Origin of the document of the realm `realm`.
fn origin_of(vm: &mut Vm, realm: usize) -> Option<Origin> {
    if sandbox_of(vm, realm).is_opaque() {
        return Some(Origin::Opaque(realm));
    }
    origin_url(vm, realm).map(Origin::Address)
}

/// Address that gives the realm `realm` its origin: its own, or that of the
/// nearest ancestor with a real address for `about:blank` and `about:srcdoc`
/// documents, which inherit the origin of their creator. For a document
/// that is not sandboxed: ask [`origin_of`].
fn origin_url(vm: &mut Vm, realm: usize) -> Option<Url> {
    let mut current = realm;
    for _ in 0..=MAX_FRAMES {
        let url = realm_url(vm, current)?;
        if url.scheme() != "about" {
            return Some(url);
        }
        let parent = host(vm)?
            .frames
            .values()
            .find(|frame| frame.realm == current)
            .map(|frame| frame.parent_realm);
        match parent {
            Some(parent) if parent != current => current = parent,
            _ => return Some(url),
        }
    }
    None
}

/// True if the documents of the realms `a` and `b` have the same origin.
pub(super) fn same_origin_realms(vm: &mut Vm, a: usize, b: usize) -> bool {
    if a == b {
        return true;
    }
    // The document of a remote frame lives in another process: the empty
    // window that stands for it here is nobody's.
    if remote_realm(vm, a) || remote_realm(vm, b) {
        return false;
    }
    match (origin_of(vm, a), origin_of(vm, b)) {
        (Some(Origin::Address(a)), Some(Origin::Address(b))) => crate::same_origin(&a, &b),
        (Some(Origin::Opaque(a)), Some(Origin::Opaque(b))) => a == b,
        _ => false,
    }
}

/// Serialized origin of the realm `realm`, as `location.origin` and
/// `MessageEvent.origin` give it.
pub(super) fn origin_text(vm: &mut Vm, realm: usize) -> String {
    match origin_of(vm, realm) {
        Some(Origin::Address(url)) => url.origin().ascii_serialization(),
        Some(Origin::Opaque(_)) | None => "null".to_owned(),
    }
}

/// Number that names, in an embedded page, the window that embeds it:
/// a window of another process, known by this number only.
pub(crate) const REMOTE_PARENT: u32 = u32::MAX;

/// Address of the document that the frame `element` shows in another
/// process, if it does: an address that the embedder does not let this
/// page hold ([`crate::frame_allowed`]).
pub(crate) fn remote_address(
    doc: &rutilium_dom::Document,
    element: NodeId,
    base: &Url,
    page: &Url,
) -> Option<Url> {
    let el = doc.element(element).filter(|el| el.is_html("iframe"))?;
    if el.has_attr("srcdoc") {
        return None;
    }
    let url = base.join(el.attr("src")?.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https") && !crate::frame_allowed(&url, page)).then_some(url)
}

/// True if the browsing context whose window is the global of `realm` is a
/// frame whose document is shown by another process.
fn remote_realm(vm: &mut Vm, realm: usize) -> bool {
    if realm == 0 {
        return false;
    }
    let Some((key, parent)) = host(vm).and_then(|h| {
        h.frames
            .iter()
            .find(|(_, frame)| frame.realm == realm)
            .map(|(key, frame)| (*key, frame.parent_realm))
    }) else {
        return false;
    };
    let Some(base) = realm_url(vm, parent) else {
        return false;
    };
    let Some(h) = host(vm) else { return false };
    let page = h.parked.get(&0).map_or(&h.url, |parked| &parked.url);
    h.doc
        .id_from_index(key as usize)
        .is_some_and(|element| remote_address(&h.doc, element, &base, page).is_some())
}

/// The opaque object that stands, in the realm `viewer`, for the window of
/// the browsing context `context`.
fn opaque_for(vm: &mut Vm, viewer: usize, context: u32) -> Value {
    let Some(hooks) = hooks_of(vm, viewer) else {
        return Value::Null;
    };
    let Ok(opaque) = vm.get(&hooks, "opaque") else {
        return Value::Null;
    };
    vm.call(
        &opaque,
        &Value::Undefined,
        &[Value::Number(f64::from(context))],
    )
    .unwrap_or(Value::Null)
}

/// Makes the page an embedded one: its `parent` and `top` are the window
/// of another process, which it can only send messages to.
pub(super) fn embed(vm: &mut Vm) {
    if let Some(h) = host(vm) {
        h.embedded = true;
    }
    let Some(global) = vm.realm_global(0) else {
        return;
    };
    let previous = vm.realm();
    vm.set_realm(0);
    let parent = opaque_for(vm, 0, REMOTE_PARENT);
    vm.define_hidden(global, "parent", parent.clone());
    vm.define_hidden(global, "top", parent);
    vm.set_realm(previous);
}

/// A message sent to a window of another process is queued for the
/// embedder, which carries it there.
fn post_remote(vm: &mut Vm, window: crate::RemoteWindow, args: &[Value]) -> JsResult {
    let (Value::String(text), Value::String(wanted)) = (super::arg(args, 2), super::arg(args, 3))
    else {
        return Ok(Value::Undefined);
    };
    let viewer = vm.realm();
    let origin = origin_text(vm, viewer);
    if let Some(h) = host(vm)
        && h.remote_messages.len() < MAX_REMOTE_MESSAGES
    {
        h.remote_messages.push(crate::RemoteMessage {
            window,
            text: text.to_string(),
            target_origin: wanted.to_string(),
            origin,
        });
    }
    Ok(Value::Undefined)
}

/// Messages kept for the embedder at most: past that, they are dropped.
const MAX_REMOTE_MESSAGES: usize = 1024;

/// Delivers, to this page, a message that a window of another process
/// sent: `source` is that window, as this page knows it. The message goes
/// to the window that embeds the frame (the page for a message of the
/// embedder), which sees its source as an opaque window.
pub(super) fn deliver_remote(
    vm: &mut Vm,
    source: crate::RemoteWindow,
    text: &str,
    target_origin: &str,
    origin: &str,
) {
    let (context, target) = match source {
        crate::RemoteWindow::Parent => {
            if !host(vm).is_some_and(|h| h.embedded) {
                return;
            }
            (REMOTE_PARENT, 0)
        }
        crate::RemoteWindow::Frame(context) => {
            let Some(realm) = realm_of_context(vm, context).filter(|_| context != 0) else {
                return;
            };
            if !remote_realm(vm, realm) {
                return;
            }
            let parent = host(vm)
                .and_then(|h| h.frames.values().find(|frame| frame.realm == realm))
                .map_or(0, |frame| frame.parent_realm);
            (context, parent)
        }
    };
    let receive = hooks_of(vm, target).and_then(|hooks| vm.get(&hooks, "receiveText").ok());
    let Some(receive) = receive else { return };
    let previous = vm.realm();
    vm.set_realm(target);
    let _ = vm.call(
        &receive,
        &Value::Undefined,
        &[
            Value::string(text),
            Value::string(target_origin),
            Value::Number(f64::from(context)),
            Value::string(origin),
        ],
    );
    vm.set_realm(previous);
}

/// True if the document `document` has the origin of the page: what the
/// embedder keeps for the page alone (its cookies) is then its own too.
pub(super) fn shares_page_origin(vm: &mut Vm, document: NodeId) -> bool {
    let realm = realm_of_document(vm, document);
    // A page that is itself a sandboxed frame of another process has an
    // origin of its own: what the embedder keeps is not for it.
    !sandbox_of(vm, 0).is_opaque() && same_origin_realms(vm, realm, 0)
}

/// True if the window of the realm `realm` is `ancestor` or one of its
/// descendants in the tree of frames.
fn descends_from(vm: &mut Vm, realm: usize, ancestor: usize) -> bool {
    let mut current = realm;
    for _ in 0..=MAX_FRAMES {
        if current == ancestor {
            return true;
        }
        let parent = host(vm).and_then(|h| {
            h.frames
                .values()
                .find(|frame| frame.realm == current)
                .map(|frame| frame.parent_realm)
        });
        match parent {
            Some(parent) if parent != current => current = parent,
            _ => return false,
        }
    }
    false
}

/// Number of the browsing context whose current window is the global of
/// `realm`: 0 for the page, the rank of the `<iframe>` element plus one for
/// a frame. Scripts of another origin only ever hold this number, never the
/// window itself. `None` for a realm that is no longer (or was never) the
/// window of a browsing context: a worker, a frame that has since loaded
/// another document.
fn context_of_realm(vm: &mut Vm, realm: usize) -> Option<u32> {
    if realm == 0 {
        return Some(0);
    }
    host(vm)?
        .frames
        .iter()
        .find(|(_, frame)| frame.realm == realm)
        .map(|(key, _)| key.saturating_add(1))
}

/// Realm of the current window of the browsing context `context`.
fn realm_of_context(vm: &mut Vm, context: u32) -> Option<usize> {
    if context == 0 {
        return Some(0);
    }
    host(vm)?
        .frames
        .get(&(context - 1))
        .map(|frame| frame.realm)
}

/// Prelude hooks of the realm `realm`.
fn hooks_of(vm: &mut Vm, realm: usize) -> Option<Value> {
    let h = host(vm)?;
    if realm == h.realm {
        h.hooks.clone()
    } else {
        h.parked.get(&realm).and_then(|parked| parked.hooks.clone())
    }
}

/// The window of the realm `target`, as scripts of the realm `viewer` may
/// hold it: the window itself for the same origin, an opaque object
/// otherwise (`postMessage`, `parent`, `top`, `frames`, `closed`, `length`,
/// navigation, and nothing else). `null` if `target` is not a window.
pub(super) fn window_for(vm: &mut Vm, viewer: usize, target: usize) -> Value {
    if same_origin_realms(vm, viewer, target) {
        return vm.realm_global(target).map_or(Value::Null, Value::Object);
    }
    let Some(context) = context_of_realm(vm, target) else {
        return Value::Null;
    };
    opaque_for(vm, viewer, context)
}

/// `foreign(op, …)`: what the prelude may do with a window of another
/// origin, named by the number of its browsing context. No object of that
/// window ever comes back: only strings, numbers and windows as the calling
/// realm may see them.
///
/// - `"origin"`: serialized origin of the calling realm;
/// - `"view", context`: the window of `context` as seen from here;
/// - `"parent" | "top", context`: its parent or top window, as seen from here;
/// - `"count", context`: number of frames of that window;
/// - `"child", context, rank`: its frame of that rank, or `undefined`;
/// - `"post", context, text, wanted`: delivers a message packed as text;
///   returns `undefined`, or `"Name\nmessage"` for the exception to throw;
/// - `"navigate", context, url`: navigates that browsing context, if it is
///   the page or a descendant of the calling window.
pub(super) fn foreign(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let op = vm.to_string(&super::arg(args, 0))?;
    let viewer = vm.realm();
    if &*op == "origin" {
        return Ok(Value::string(&origin_text(vm, viewer)));
    }
    let number = vm.to_number(&super::arg(args, 1))?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked just above: a small non-negative integer"
    )]
    let context = if number >= 0.0 && number <= f64::from(u32::MAX) && number.fract() == 0.0 {
        number as u32
    } else {
        return Ok(Value::Undefined);
    };
    // The window that embeds this page, in another process: it takes
    // messages, and is its own parent and top as far as this page knows.
    if context == REMOTE_PARENT {
        if !host(vm).is_some_and(|h| h.embedded) {
            return Ok(Value::Undefined);
        }
        return match &*op {
            "view" | "top" | "parent" => Ok(opaque_for(vm, viewer, REMOTE_PARENT)),
            "count" => Ok(Value::Number(0.0)),
            "post" => post_remote(vm, crate::RemoteWindow::Parent, args),
            _ => Ok(Value::Undefined),
        };
    }
    let Some(target) = realm_of_context(vm, context) else {
        return Ok(Value::Undefined);
    };
    // A frame whose document is in another process: nothing of it is here
    // but its place in the tree.
    if remote_realm(vm, target) {
        match &*op {
            "count" => return Ok(Value::Number(0.0)),
            "child" => return Ok(Value::Undefined),
            "post" => return post_remote(vm, crate::RemoteWindow::Frame(context), args),
            _ => {}
        }
    }
    match &*op {
        "view" => Ok(window_for(vm, viewer, target)),
        "top" => Ok(window_for(vm, viewer, 0)),
        "parent" => {
            let parent = host(vm)
                .and_then(|h| h.frames.values().find(|frame| frame.realm == target))
                .map_or(target, |frame| frame.parent_realm);
            Ok(window_for(vm, viewer, parent))
        }
        "count" => {
            let count = host(vm).map_or(0, |h| {
                h.frames
                    .values()
                    .filter(|frame| frame.parent_realm == target)
                    .count()
            });
            Ok(Value::Number(f64::from(
                u32::try_from(count).unwrap_or(u32::MAX),
            )))
        }
        "child" => {
            let rank = vm.to_number(&super::arg(args, 2))?;
            let child = host(vm).and_then(|h| {
                h.frames
                    .values()
                    .find(|frame| {
                        frame.parent_realm == target
                            && u32::try_from(frame.position).is_ok_and(|p| f64::from(p) == rank)
                    })
                    .map(|frame| frame.realm)
            });
            Ok(child.map_or(Value::Undefined, |child| window_for(vm, viewer, child)))
        }
        "post" => {
            let text = super::arg(args, 2);
            let wanted = super::arg(args, 3);
            let (Value::String(_), Value::String(_)) = (&text, &wanted) else {
                return Ok(Value::Undefined);
            };
            let Some(source) = context_of_realm(vm, viewer) else {
                return Ok(Value::Undefined);
            };
            // The number of a frame that has become remote names the
            // document of the other process: a document left behind here
            // must not speak under it.
            if remote_realm(vm, viewer) {
                return Ok(Value::Undefined);
            }
            let origin = Value::string(&origin_text(vm, viewer));
            let receive = hooks_of(vm, target).and_then(|hooks| vm.get(&hooks, "receiveText").ok());
            let Some(receive) = receive else {
                return Ok(Value::Undefined);
            };
            let source = Value::Number(f64::from(source));
            // Whatever the other window throws is its own object: only a
            // string may come back.
            Ok(
                match vm.call(&receive, &Value::Undefined, &[text, wanted, source, origin]) {
                    Ok(Value::String(failure)) => Value::String(failure),
                    Ok(_) => Value::Undefined,
                    Err(_) => Value::string("DataCloneError\nthe message could not be delivered"),
                },
            )
        }
        "navigate" => {
            let text = vm.to_string(&super::arg(args, 2))?;
            let Ok(url) = Url::parse(&text) else {
                return Ok(Value::Undefined);
            };
            if !matches!(url.scheme(), "http" | "https") {
                return Ok(Value::Undefined);
            }
            // A window may navigate the page and its own descendants, not
            // the frames of others.
            if context != 0 && !descends_from(vm, target, viewer) {
                return Ok(Value::Undefined);
            }
            if context == 0 && sandbox_of(vm, viewer).blocks_top_navigation(false) {
                return Ok(Value::Undefined);
            }
            let Some(h) = host(vm) else {
                return Ok(Value::Undefined);
            };
            if context == 0 {
                h.navigations.push(crate::Navigation::Load {
                    url,
                    replace: false,
                    post: None,
                });
            } else if let Some(element) = h.doc.id_from_index((context - 1) as usize) {
                let page = h.parked.get(&0).map_or(&h.url, |parked| &parked.url);
                if crate::frame_allowed(&url, page) {
                    request(vm, element, url);
                }
            }
            Ok(Value::Undefined)
        }
        _ => Ok(Value::Undefined),
    }
}

/// Empreinte de la source d'un `<iframe>` : son `srcdoc`, son `src`, ou
/// rien. Tant qu'elle ne change pas, le cadre n'est pas rechargé.
pub(crate) fn fingerprint(srcdoc: Option<&str>, src: Option<&str>) -> String {
    match (srcdoc, src.map(str::trim).filter(|s| !s.is_empty())) {
        (Some(srcdoc), _) => format!("srcdoc:{srcdoc}"),
        (None, Some(src)) => format!("src:{src}"),
        (None, None) => "blank".to_owned(),
    }
}

/// Scripts classiques en ligne du document `doc`.
fn inline_scripts(doc: &Document) -> Vec<String> {
    doc.descendants(doc.root())
        .filter(|n| {
            doc.element(*n).is_some_and(|e| {
                e.is_html("script")
                    && !e.has_attr("src")
                    && e.attr("type").is_none_or(|t| {
                        let t = t.trim().to_ascii_lowercase();
                        t.is_empty() || t.contains("javascript") || t.contains("ecmascript")
                    })
            })
        })
        .map(|n| doc.text_content(n))
        .collect()
}

/// Whether `url`, fragment aside, is the address of the document of
/// `realm` or of one of the documents that hold it, up to the page.
fn surrounds(h: &super::DomHost, realm: usize, url: &Url) -> bool {
    let same = |other: &Url| {
        let (mut a, mut b) = (url.clone(), other.clone());
        a.set_fragment(None);
        b.set_fragment(None);
        a == b
    };
    let mut current = realm;
    for _ in 0..=MAX_FRAMES {
        let address = match h.parked.get(&current) {
            Some(parked) if current != h.realm => &parked.url,
            _ => &h.url,
        };
        if same(address) {
            return true;
        }
        let parent = h
            .frames
            .values()
            .find(|frame| frame.realm == current)
            .map(|frame| frame.parent_realm);
        match parent {
            Some(parent) if parent != current => current = parent,
            _ => return false,
        }
    }
    false
}

/// Realm of the window that a navigation asked in the current realm moves,
/// given the `target` of the form or link: that of the window itself, or
/// that of its parent or of the page for `_parent` and `_top`. `None` if
/// the window is sandboxed and may not navigate that one: a frame around
/// it never, the page only with `allow-top-navigation`.
///
/// LIMIT: another name stands for the window itself.
pub(super) fn navigated_realm(vm: &mut Vm, target: &str) -> Option<usize> {
    let realm = vm.realm();
    let target = if target.eq_ignore_ascii_case("_top") {
        0
    } else if target.eq_ignore_ascii_case("_parent") {
        host(vm)
            .and_then(|h| h.frames.values().find(|frame| frame.realm == realm))
            .map_or(realm, |frame| frame.parent_realm)
    } else {
        realm
    };
    let sandbox = sandbox_of(vm, realm);
    let allowed = target == realm
        || !sandbox.restricts()
        || (target == 0 && !sandbox.blocks_top_navigation(false));
    allowed.then_some(target)
}

/// Navigates the frame whose window is that of `realm` to `url`: the frame
/// alone changes document, the page stays.
///
/// LIMIT: a frame does not go to an address that the page may not hold, see
/// [`crate::set_frame_filter`], and its history is not kept.
pub(super) fn go(vm: &mut Vm, realm: usize, url: Url) {
    let Some(current) = realm_url(vm, realm) else {
        return;
    };
    // Only a local document may ask for another one, whatever page holds it.
    let local =
        matches!(origin_of(vm, realm), Some(Origin::Address(url)) if url.scheme() == "file");
    let Some(h) = host(vm) else { return };
    let Some((key, parent)) = h
        .frames
        .iter()
        .find(|(_, frame)| frame.realm == realm)
        .map(|(key, frame)| (*key, frame.parent_realm))
    else {
        return;
    };
    // A change of fragment alone keeps the document.
    if url.fragment().is_some() {
        let (mut a, mut b) = (url.clone(), current.clone());
        a.set_fragment(None);
        b.set_fragment(None);
        if a == b {
            if realm == h.realm {
                h.url = url;
            } else if let Some(parked) = h.parked.get_mut(&realm) {
                parked.url = url;
            }
            return;
        }
    }
    let page = h.parked.get(&0).map_or(&h.url, |parked| &parked.url);
    let readable = matches!(url.scheme(), "http" | "https") || (url.scheme() == "file" && local);
    if !readable || !crate::frame_allowed(&url, page) || surrounds(h, parent, &url) {
        return;
    }
    if let Some(element) = h.doc.id_from_index(key as usize) {
        request(vm, element, url);
    }
}

/// Asks the embedder for the document at `url`, for the frame `element`.
fn request(vm: &mut Vm, element: NodeId, url: Url) {
    let sandbox = sandbox_for_element(vm, element);
    if let Some(h) = host(vm) {
        h.frame_requests.push(FrameRequest {
            element,
            url,
            sandbox,
        });
    }
}

/// `window.stop()` in the frame whose window is that of `realm`: the
/// document it was about to go to is not asked for.
///
/// LIMIT: a document already asked for replaces the current one.
pub(super) fn stop(vm: &mut Vm, realm: usize) {
    let Some(h) = host(vm) else { return };
    let key = h
        .frames
        .iter()
        .find(|(_, frame)| frame.realm == realm)
        .map(|(key, _)| *key);
    if let Some(key) = key {
        h.frame_requests
            .retain(|request| index(request.element) != key);
    }
}

/// Relève les `<iframe>` des documents affichés : un cadre neuf ou dont la
/// source a changé prend son contenu — tout de suite pour `srcdoc` et pour
/// un cadre vide, par une demande à l'embarqueur pour `src`. Renvoie `true`
/// si des scripts ont pu s'exécuter.
pub(super) fn scan(vm: &mut Vm) -> bool {
    let Some(h) = host(vm) else { return false };
    let version = h.doc.version();
    if h.frames_scanned == Some(version) {
        return false;
    }
    h.frames_scanned = Some(version);
    let doc = &h.doc;
    let mut documents = vec![doc.root()];
    documents.extend(h.frames.values().map(|frame| frame.document));
    let mut found: Vec<(NodeId, String)> = Vec::new();
    for document in documents {
        for node in doc.descendants(document) {
            if let Some(element) = doc.element(node)
                && element.is_html("iframe")
            {
                found.push((
                    node,
                    fingerprint(element.attr("srcdoc"), element.attr("src")),
                ));
            }
        }
    }
    let mut ran = false;
    for (element, print) in found {
        let key = index(element);
        let Some(h) = host(vm) else { return ran };
        let first = !h.frame_sources.contains_key(&key);
        if h.frame_sources.get(&key) == Some(&print) {
            continue;
        }
        h.frame_sources.insert(key, print.clone());
        if let Some(srcdoc) = print.strip_prefix("srcdoc:") {
            let parsed = rutilium_html::parse_document(srcdoc);
            let scripts = inline_scripts(&parsed);
            if let Ok(url) = Url::parse("about:srcdoc") {
                let sandbox = sandbox_for_element(vm, element);
                let received = FrameDocument {
                    url: &url,
                    source: &parsed,
                    scripts: &scripts,
                    xml: None,
                    sandbox,
                };
                load(vm, element, &received);
                ran = true;
            }
            continue;
        }
        let target = print.strip_prefix("src:").and_then(|src| {
            let h = host(vm)?;
            // L'adresse se résout par rapport au document qui porte le cadre.
            let document = h.doc.ancestors(element).last().unwrap_or(element);
            let realm = h.doc_realms.get(&index(document)).copied().unwrap_or(0);
            let base = match h.parked.get(&realm) {
                Some(parked) if realm != h.realm => &parked.url,
                _ => &h.url,
            };
            let page = h.parked.get(&0).map_or(&h.url, |parked| &parked.url);
            base.join(src)
                .or_else(|_| page.join(src))
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https" | "file"))
                .filter(|url| crate::frame_allowed(url, page))
                // A document that holds a frame at its own address, or at
                // that of a document around it, would be loaded without end.
                .filter(|url| !surrounds(h, realm, url))
        });
        // A frame whose address has become remote loses the window it had
        // here: the document it held, if any, is no longer the frame's, and
        // an empty window stands in until the other process shows its own.
        if target.is_none() && !first {
            let stale = host(vm)
                .and_then(|h| h.frames.get(&key).copied())
                .filter(|context| remote_realm(vm, context.realm));
            if let Some(old) = stale {
                if let Some(h) = host(vm) {
                    h.frames.remove(&key);
                }
                let sandbox = sandbox_for(vm, element, old.parent_realm);
                if let Some(fresh) = create(vm, element, old.parent_realm, old.position, sandbox) {
                    link(vm, element, fresh);
                }
            }
        }
        match target {
            Some(url) => {
                request(vm, element, url);
            }
            // Cadre vide : son document `about:blank` est prêt aussitôt.
            None if first && ensure(vm, element).is_some() => {
                events::dispatch_simple(vm, element, "load", false);
                ran = true;
            }
            None => {}
        }
    }
    ran
}

/// `contentWindow` ou `contentDocument` du cadre `element`.
pub(super) fn property(vm: &mut Vm, element: NodeId, key: &str) -> JsResult {
    let Some(context) = ensure(vm, element) else {
        return Ok(Value::Null);
    };
    let viewer = vm.realm();
    Ok(if key == "contentDocument" {
        // The document of another origin is out of reach.
        if same_origin_realms(vm, viewer, context.realm) {
            wrap(vm, context.document)
        } else {
            Value::Null
        }
    } else {
        window_for(vm, viewer, context.realm)
    })
}

/// Charge dans le cadre `element` le document `received` :
/// son arbre remplace le document vide, ses scripts s'exécutent dans le
/// royaume du cadre, puis `load` est distribué à sa fenêtre et à l'élément.
pub(super) fn load(vm: &mut Vm, element: NodeId, received: &FrameDocument) {
    let FrameDocument {
        url,
        source,
        scripts,
        xml,
        sandbox,
    } = *received;
    let Some(mut context) = ensure(vm, element) else {
        return;
    };
    // A document of another origin than the one the window held gets a new
    // window and a new document: what scripts kept of the old ones must not
    // reach it.
    let inherits = url.scheme() == "about";
    // The restrictions in force when the document was asked for hold
    // whatever the page took off since. Those it added hold too, more than
    // the standard asks: an address set again with its own value does not
    // make a new request here, which would be under them.
    let sandbox = sandbox.and(sandbox_for(vm, element, context.parent_realm));
    let crosses = if sandbox != sandbox_of(vm, context.realm) {
        true
    } else if sandbox.is_opaque() {
        // Every document has an opaque origin of its own. The empty one a
        // frame starts with has run nothing, and nobody reached it.
        realm_url(vm, context.realm).is_none_or(|current| current.as_str() != "about:blank")
    } else {
        match (origin_url(vm, context.realm), inherits) {
            (_, true) => !same_origin_realms(vm, context.realm, context.parent_realm),
            (Some(current), false) => !crate::same_origin(&current, url),
            (None, false) => true,
        }
    };
    if crosses {
        if let Some(h) = host(vm) {
            h.frames.remove(&index(element));
        }
        let Some(fresh) = create(vm, element, context.parent_realm, context.position, sandbox)
        else {
            return;
        };
        context = fresh;
    }
    super::documents::set_windowed_kind(vm, context.document, xml);
    if let Some(h) = host(vm) {
        h.doc.remove_children(context.document);
        let children: Vec<NodeId> = source.children(source.root()).collect();
        for child in children {
            let copy = h.doc.import(source, child);
            h.doc.append_child(context.document, copy);
        }
        h.dirty = true;
    }
    let previous = vm.realm();
    vm.set_realm(context.realm);
    if let Some(h) = host(vm) {
        h.url = url.clone();
    }
    vm.set_realm(previous);
    // The address decides the origin, hence what each window sees of the
    // other.
    link(vm, element, context);
    vm.set_realm(context.realm);
    let scripts = if sandbox.blocks_scripts() {
        &[]
    } else {
        scripts
    };
    for script in scripts {
        if let Err(thrown) = vm.eval_script(script) {
            report(vm, &thrown);
        }
        super::tasks::checkpoint(vm);
    }
    events::dispatch(vm, Some(context.document), "DOMContentLoaded");
    events::dispatch(vm, None, "load");
    vm.set_realm(previous);
    events::dispatch_simple(vm, element, "load", false);
}
