//! Réactions des éléments personnalisés (HTML Standard, « custom element
//! reactions ») : le document (`rutilium_dom`) met les réactions en file à
//! chaque mutation ; ce module ouvre une file autour de chaque opération
//! du DOM, puis exécute ce qu'elle contient en appelant `components.js`,
//! qui tient les définitions et les constructeurs.
//!
//! Voir `docs/architecture/dom-reentrance.md` : le document n'est jamais
//! tenu pendant qu'un rappel de la page s'exécute.
//!
//! LIMITES CONNUES : une réaction ne s'exécute que dans la fenêtre dont le
//! registre porte sa définition ; celle d'un élément d'un cadre modifié
//! depuis une autre fenêtre est perdue.

use anatase::{JsResult, Value, Vm};
use rutilium_dom::{LifecycleCallbacks, NodeId, Reaction};

use super::{arg, host, node_arg, report, wrap};

/// `defineCustomElement(nom, attributsObservés, rappels)` : enregistre la définition
/// dans le registre du document de la fenêtre courante.
pub(super) fn define(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let name = vm.to_string(&arg(args, 0))?;
    let list = arg(args, 1);
    let length = vm.get(&list, "length")?;
    let length = vm.to_number(&length)?;
    let mut observed = Vec::new();
    let mut index = 0u32;
    while f64::from(index) < length {
        let item = vm.get(&list, &index.to_string())?;
        observed.push(vm.to_string(&item)?.to_string());
        index += 1;
    }
    // Rappels de cycle de vie que le prototype possède, par leur nom.
    let names = arg(args, 2);
    let count = vm.get(&names, "length")?;
    let count = vm.to_number(&count)?;
    let mut callbacks = LifecycleCallbacks::default();
    let mut index = 0u32;
    while f64::from(index) < count {
        let item = vm.get(&names, &index.to_string())?;
        match &*vm.to_string(&item)? {
            "connectedCallback" => callbacks.connected = true,
            "disconnectedCallback" => callbacks.disconnected = true,
            "connectedMoveCallback" => callbacks.connected_move = true,
            "adoptedCallback" => callbacks.adopted = true,
            "attributeChangedCallback" => callbacks.attribute_changed = true,
            _ => {}
        }
        index += 1;
    }
    if let Some(h) = host(vm) {
        let observed: Vec<&str> = observed.iter().map(String::as_str).collect();
        let document = h.document;
        h.doc
            .define_custom_element(document, &name, &observed, callbacks);
    }
    Ok(Value::Undefined)
}

/// `markCustomElement(élément)` : l'élément est désormais personnalisé ;
/// ses mutations mettent des réactions en file.
pub(super) fn mark(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let element = node_arg(vm, &arg(args, 0))?;
    if let Some(h) = host(vm)
        && let Some(definition) = h.doc.custom_definition_for(element)
    {
        h.doc.set_custom_element(element, definition);
    }
    Ok(Value::Undefined)
}

/// `setReactionHandler(fonction)` : la fonction de `components.js` qui
/// exécute une réaction dans cette fenêtre.
pub(super) fn set_handler(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let handler = arg(args, 0);
    vm.add_root(handler.clone());
    if let Some(h) = host(vm) {
        h.reaction_handler = Some(handler);
    }
    Ok(Value::Undefined)
}

/// Exécute `operation` comme une opération `[CEReactions]` : une file est
/// ouverte pour elle, puis ses réactions s'exécutent avant le retour.
pub(super) fn with_queue<T>(vm: &mut Vm, operation: impl FnOnce(&mut Vm) -> T) -> T {
    let active = host(vm).is_some_and(|h| {
        let active = h.doc.has_custom_definitions();
        if active {
            h.doc.push_reaction_queue();
        }
        active
    });
    let result = operation(vm);
    if active {
        // Le document prêté peut avoir changé de main pendant l'opération :
        // la file ouverte est celle du document courant ou n'est plus.
        let elements = host(vm)
            .map(|h| h.doc.pop_reaction_queue())
            .unwrap_or_default();
        run(vm, elements);
    }
    result
}

/// Point de contrôle des micro-tâches : exécute la file de secours, où
/// vont les réactions nées hors de toute opération.
pub(super) fn run_backup(vm: &mut Vm) {
    let elements = match host(vm) {
        Some(h) if h.doc.has_backup_reactions() => h.doc.take_backup_reactions(),
        _ => return,
    };
    run(vm, elements);
}

fn optional(value: Option<String>) -> Value {
    value.map_or(Value::Null, |text| Value::string(&text))
}

/// Vide la file de réactions de chaque élément d'`elements`, dans l'ordre :
/// toutes les réactions d'un élément, y compris celles que ses rappels lui
/// ajoutent, passent avant celles du suivant. Le document a déjà rendu la
/// main.
fn run(vm: &mut Vm, elements: Vec<NodeId>) {
    for element in elements {
        while let Some(reaction) = host(vm).and_then(|h| h.doc.next_reaction(element)) {
            run_one(vm, element, reaction);
            if vm.was_interrupted() {
                return;
            }
        }
    }
}

/// Exécute une réaction d'`element`.
fn run_one(vm: &mut Vm, element: NodeId, reaction: Reaction) {
    {
        let Some(h) = host(vm) else { return };
        // Seulement dans la fenêtre dont le registre porte la définition.
        let definition = match &reaction {
            Reaction::Upgrade(definition) => Some(*definition),
            _ => h.doc.custom_definition_of(element),
        };
        let here = definition
            .and_then(|d| h.doc.custom_definition_document(d))
            .is_some_and(|document| document == h.document);
        let Some(handler) = h.reaction_handler.clone().filter(|_| here) else {
            return;
        };
        let namespace =
            |h: &super::DomHost, ns| optional(h.doc.namespace_uri(ns).map(str::to_owned));
        let (kind, details) = match reaction {
            Reaction::Upgrade(_) => ("upgrade", Vec::new()),
            Reaction::Connected => ("connected", Vec::new()),
            Reaction::Disconnected => ("disconnected", Vec::new()),
            Reaction::Moved => ("moved", Vec::new()),
            Reaction::Adopted { old, new } => ("adopted", vec![wrap(vm, old), wrap(vm, new)]),
            Reaction::AttributeChanged {
                local,
                old,
                new,
                ns,
            } => {
                let ns = namespace(h, ns);
                (
                    "attribute",
                    vec![Value::string(&local), optional(old), optional(new), ns],
                )
            }
        };
        let mut arguments = vec![wrap(vm, element), Value::string(kind)];
        arguments.extend(details);
        if let Err(thrown) = vm.call(&handler, &Value::Undefined, &arguments) {
            report(vm, &thrown);
        }
    }
}
