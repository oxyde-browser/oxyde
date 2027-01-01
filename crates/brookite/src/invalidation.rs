//! Which elements a change of the document can give other rules.
//!
//! [`Dependencies`] is read once from the selectors of the active rules:
//! for each class, identifier or attribute that a selector looks at on an
//! element other than its subject, the *scope* where its subject can be,
//! seen from the element that changes, and what that subject must be
//! ([`KeySet`]). [`stale_elements`] then turns the changes of a document
//! into the elements whose rules must be looked up again.
//!
//! The answer may name too many elements, never too few: whenever a case
//! is not told apart, the wider scope is taken.
//!
//! Shadow trees: what a scope holds includes the shadow trees inside it,
//! since `:host(…)` looks at the host from within. The slot of an element
//! is not followed here: the caller compares it with the one it had.

use std::collections::{HashMap, HashSet};

use rutilium_dom::{Change, Document, ElementData, Namespace, NodeId, OldValue};

use crate::selector::{Combinator, Compound, Pseudo, Selector, SubjectKey};

/// Where the subject of a selector can be, seen from an element that one
/// of its compounds looks at. Each scope holds the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    /// The element itself.
    Element,
    /// The element and its descendants.
    Descendants,
    /// The descendants of its parent: its siblings and their descendants.
    Siblings,
    /// Anywhere (`:has()` looks down and forward).
    Document,
}

/// What the subject of a selector must be.
#[derive(Clone, Debug)]
struct Subject<'a> {
    /// One of these keys (see [`Selector::each_subject_key`]).
    keys: Vec<SubjectKey<'a>>,
    /// Inside an element of this class.
    under: Option<&'a str>,
}

/// What an element must be to be the subject of one of several selectors.
#[derive(Clone, Debug, Default)]
struct KeySet {
    any: bool,
    /// Any element inside an element of one of these classes.
    under: HashSet<Box<str>>,
    root: bool,
    ids: HashSet<Box<str>>,
    classes: HashSet<Box<str>>,
    tags: HashSet<Box<str>>,
    attrs: HashSet<Box<str>>,
}

impl KeySet {
    /// `now`: the class around the subject can be looked for in the
    /// document as it is; otherwise it may be the very thing that went away.
    fn insert(&mut self, subject: &Subject<'_>, now: bool) {
        for key in &subject.keys {
            let (set, name) = match *key {
                SubjectKey::Any => match subject.under.filter(|_| now) {
                    Some(class) => (&mut self.under, class),
                    None => {
                        self.any = true;
                        continue;
                    }
                },
                SubjectKey::Root => {
                    self.root = true;
                    continue;
                }
                SubjectKey::Id(name) => (&mut self.ids, name),
                SubjectKey::Class(name) => (&mut self.classes, name),
                SubjectKey::Tag(name) => (&mut self.tags, name),
                SubjectKey::Attr(name) => (&mut self.attrs, name),
            };
            if !set.contains(name) {
                set.insert(name.into());
            }
        }
    }

    fn is_empty(&self) -> bool {
        !self.any
            && !self.root
            && self.under.is_empty()
            && self.ids.is_empty()
            && self.classes.is_empty()
            && self.tags.is_empty()
            && self.attrs.is_empty()
    }

    fn matches(&self, element: &ElementData, top: bool, around: impl Fn() -> bool) -> bool {
        let named = |set: &HashSet<Box<str>>, name: &str| {
            !set.is_empty()
                && if name.bytes().any(|b| b.is_ascii_uppercase()) {
                    set.contains(name.to_ascii_lowercase().as_str())
                } else {
                    set.contains(name)
                }
        };
        self.any
            || (self.root && top)
            || named(&self.tags, &element.name)
            || (!self.ids.is_empty() && element.id().is_some_and(|id| self.ids.contains(id)))
            || (!self.classes.is_empty() && element.classes().any(|c| self.classes.contains(c)))
            || (!self.attrs.is_empty()
                && element
                    .attrs
                    .iter()
                    .any(|a| named(&self.attrs, a.local()) || named(&self.attrs, &a.name)))
            || around()
    }
}

/// The subjects that depend on something, by scope.
#[derive(Clone, Debug, Default)]
struct Dependents {
    /// Subjects that are the element looked at. Only kept where that
    /// element is not the one that changes (see [`Dependencies::position`]).
    element: KeySet,
    descendants: KeySet,
    siblings: KeySet,
    document: KeySet,
}

impl Dependents {
    fn add(&mut self, scope: Scope, subject: &Subject<'_>, now: bool) {
        match scope {
            Scope::Element => &mut self.element,
            Scope::Descendants => &mut self.descendants,
            Scope::Siblings => &mut self.siblings,
            Scope::Document => &mut self.document,
        }
        .insert(subject, now);
    }
}

/// The subjects that depend on finding some element in a tree, by a key of
/// that element.
#[derive(Clone, Debug, Default)]
struct Sought {
    any: KeySet,
    ids: HashMap<Box<str>, KeySet>,
    classes: HashMap<Box<str>, KeySet>,
    tags: HashMap<Box<str>, KeySet>,
    attrs: HashMap<Box<str>, KeySet>,
}

impl Sought {
    /// `subject` depends on finding what `selector` selects.
    fn add(&mut self, selector: &Selector, subject: &Subject<'_>) {
        selector.each_subject_key(&mut |key| {
            let (map, name) = match key {
                SubjectKey::Any | SubjectKey::Root => {
                    self.any.insert(subject, true);
                    return;
                }
                SubjectKey::Id(name) => (&mut self.ids, name),
                SubjectKey::Class(name) => (&mut self.classes, name),
                SubjectKey::Tag(name) => (&mut self.tags, name),
                SubjectKey::Attr(name) => (&mut self.attrs, name),
            };
            if !map.contains_key(name) {
                map.insert(name.into(), KeySet::default());
            }
            if let Some(keys) = map.get_mut(name) {
                keys.insert(subject, true);
            }
        });
    }

    /// Calls `f` with the subjects that may have been looking for `element`.
    fn seekers<'a>(&'a self, element: &ElementData, mut f: impl FnMut(&'a KeySet)) {
        let lower = |map: &'a HashMap<Box<str>, KeySet>, name: &str| {
            if map.is_empty() {
                None
            } else if name.bytes().any(|b| b.is_ascii_uppercase()) {
                map.get(name.to_ascii_lowercase().as_str())
            } else {
                map.get(name)
            }
        };
        f(&self.any);
        element
            .id()
            .and_then(|id| self.ids.get(id))
            .into_iter()
            .for_each(&mut f);
        if !self.classes.is_empty() {
            element
                .classes()
                .filter_map(|c| self.classes.get(c))
                .for_each(&mut f);
        }
        lower(&self.tags, &element.name)
            .into_iter()
            .for_each(&mut f);
        if !self.attrs.is_empty() {
            for attr in &element.attrs {
                lower(&self.attrs, attr.local())
                    .into_iter()
                    .for_each(&mut f);
                lower(&self.attrs, &attr.name).into_iter().for_each(&mut f);
            }
        }
    }
}

/// What the rules of a set of style sheets look at in a document.
#[derive(Debug, Default)]
pub(crate) struct Dependencies {
    // An element whose own attributes change is always looked up again:
    // only the scopes past the element itself are kept in these three.
    classes: HashMap<Box<str>, Dependents>,
    ids: HashMap<Box<str>, Dependents>,
    /// By local name, in lower case.
    attrs: HashMap<Box<str>, Dependents>,
    /// Selectors that look at the place of an element among its siblings:
    /// `:first-child`, `+`… The element looked at is a child of the one
    /// whose children change.
    position: Dependents,
    /// Selectors that look at the text or children of an element (`:empty`).
    content: Dependents,
    /// Selectors that look for elements in a tree (`:has()`): the insertion
    /// or the removal of such an element may answer them.
    sought: Sought,
    /// Selectors that look at the focus or the state of an element.
    state: KeySet,
    /// Selectors whose answer hangs on too much to tell (`:invalid` on a
    /// form): any change at all.
    any: KeySet,
}

impl Dependencies {
    /// Records what `selector` looks at.
    pub(crate) fn add(&mut self, selector: &Selector) {
        let mut keys = Vec::new();
        selector.each_subject_key(&mut |key| keys.push(key));
        // The left side of a `>` or of a space is around the subject.
        let under = selector
            .ancestors()
            .iter()
            .filter(|(combinator, _)| {
                matches!(combinator, Combinator::Descendant | Combinator::Child)
            })
            // The host is around its shadow tree without being in it.
            .filter(|(_, compound)| {
                !compound
                    .pseudos
                    .iter()
                    .any(|p| matches!(p, Pseudo::Host(_)))
            })
            .find_map(|(_, compound)| compound.classes.first());
        let subject = Subject {
            keys,
            under: under.map(String::as_str),
        };
        self.selector(selector, Scope::Element, &subject);
    }

    /// `scope`: where `subject`, whose style is at stake, can be, seen from the
    /// subject of `selector` (another one when `selector` is an argument).
    fn selector(&mut self, selector: &Selector, scope: Scope, subject: &Subject<'_>) {
        let mut scope = scope;
        let slotted;
        let mut subject = subject;
        if let Some(inner) = selector.subject().pseudos.iter().find_map(|p| match p {
            Pseudo::Slotted(inner) => Some(inner),
            _ => None,
        }) {
            // The subject is the slotted element, which `inner` describes;
            // the rest is about the slot, in another tree.
            slotted = Subject {
                keys: vec![SubjectKey::Any],
                under: None,
            };
            subject = &slotted;
            for selector in inner {
                self.selector(selector, scope, subject);
            }
            scope = Scope::Document;
        }
        self.compound(selector.subject(), scope, subject);
        for (combinator, compound) in selector.ancestors() {
            match combinator {
                Combinator::Descendant | Combinator::Child => {
                    scope = scope.max(Scope::Descendants);
                }
                Combinator::NextSibling | Combinator::SubsequentSibling => {
                    // The sibling on the left can come and go.
                    self.position.add(scope, subject, true);
                    scope = scope.max(Scope::Siblings);
                }
            }
            self.compound(compound, scope, subject);
        }
    }

    fn attr(&mut self, name: &str, scope: Scope, subject: &Subject<'_>) {
        // `ns:name` is looked for by its local name.
        let local = name.rsplit(':').next().unwrap_or(name);
        add_named(&mut self.attrs, local, scope, subject);
    }

    fn compound(&mut self, compound: &Compound, scope: Scope, subject: &Subject<'_>) {
        if let Some(id) = &compound.id {
            add_named(&mut self.ids, id, scope, subject);
        }
        for class in &compound.classes {
            add_named(&mut self.classes, class, scope, subject);
        }
        for attr in &compound.attrs {
            self.attr(&attr.name, scope, subject);
        }
        for pseudo in &compound.pseudos {
            self.pseudo(pseudo, scope, subject);
        }
    }

    fn pseudo(&mut self, pseudo: &Pseudo, scope: Scope, subject: &Subject<'_>) {
        // The state also comes from an ancestor of the element.
        let inherited = scope.max(Scope::Descendants);
        match pseudo {
            // These never change while the element stays where it is.
            Pseudo::Root | Pseudo::Scope | Pseudo::Always | Pseudo::Never => {}
            Pseudo::Empty => self.content.add(scope, subject, true),
            Pseudo::FirstChild
            | Pseudo::LastChild
            | Pseudo::OnlyChild
            | Pseudo::NthChild(..)
            | Pseudo::NthLastChild(..)
            | Pseudo::FirstOfType
            | Pseudo::LastOfType
            | Pseudo::OnlyOfType
            | Pseudo::NthOfType(..)
            | Pseudo::NthLastOfType(..) => self.position.add(scope, subject, true),
            Pseudo::Link => self.attr("href", scope, subject),
            Pseudo::Focus | Pseudo::FocusWithin | Pseudo::Modal | Pseudo::PopoverOpen => {
                self.state.insert(subject, true);
            }
            Pseudo::Checked => {
                self.attr("checked", scope, subject);
                self.attr("selected", scope, subject);
            }
            Pseudo::Disabled | Pseudo::Enabled => {
                // From a `<fieldset>`, except in its first `<legend>`.
                self.attr("disabled", inherited, subject);
                self.position.add(inherited, subject, true);
            }
            Pseudo::Required | Pseudo::Optional => self.attr("required", scope, subject),
            Pseudo::PlaceholderShown => {
                self.attr("placeholder", scope, subject);
                self.attr("value", scope, subject);
                self.content.add(scope, subject, true);
            }
            Pseudo::ReadWrite | Pseudo::ReadOnly => {
                self.attr("readonly", scope, subject);
                self.attr("disabled", scope, subject);
                self.attr("contenteditable", scope, subject);
            }
            Pseudo::Open => self.attr("open", scope, subject),
            Pseudo::Validity(_) => self.any.insert(subject, true),
            Pseudo::Lang(_) => self.attr("lang", inherited, subject),
            Pseudo::Dir(_) => self.attr("dir", inherited, subject),
            Pseudo::Has(list) => {
                for (combinator, selector) in list {
                    if matches!(
                        combinator,
                        Combinator::NextSibling | Combinator::SubsequentSibling
                    ) {
                        // What stands between the two can come and go.
                        self.position.add(Scope::Document, subject, true);
                    }
                    self.sought.add(selector, subject);
                    self.selector(selector, Scope::Document, subject);
                }
            }
            // Read with the whole selector.
            Pseudo::Slotted(_) => {}
            Pseudo::Not(list) | Pseudo::Is(list) | Pseudo::Where(list) | Pseudo::Host(list) => {
                for selector in list {
                    self.selector(selector, scope, subject);
                }
            }
        }
    }
}

fn add_named(
    map: &mut HashMap<Box<str>, Dependents>,
    name: &str,
    scope: Scope,
    subject: &Subject<'_>,
) {
    if scope == Scope::Element {
        return;
    }
    if let Some(known) = map.get_mut(name) {
        known.add(scope, subject, false);
    } else {
        map.entry(name.into())
            .or_default()
            .add(scope, subject, false);
    }
}

/// The elements to look up again, by node index.
pub(crate) struct Stale {
    nodes: Vec<bool>,
}

impl Stale {
    pub(crate) fn contains(&self, node: NodeId) -> bool {
        self.nodes.get(node.index()).copied().unwrap_or(true)
    }

    pub(crate) fn insert(&mut self, node: NodeId) {
        if let Some(slot) = self.nodes.get_mut(node.index()) {
            *slot = true;
        }
    }
}

/// An area of the document where the subjects of some selectors are.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Area {
    Node(NodeId),
    Children(NodeId),
    Descendants(NodeId),
}

/// Areas to go through, each with its subjects, without repetition.
#[derive(Default)]
struct Areas<'a> {
    seen: HashSet<(Area, *const KeySet)>,
    list: Vec<(Area, &'a KeySet)>,
}

impl<'a> Areas<'a> {
    fn push(&mut self, area: Area, keys: &'a KeySet) {
        if !keys.is_empty() && self.seen.insert((area, std::ptr::from_ref(keys))) {
            self.list.push((area, keys));
        }
    }

    /// The subjects `dependents`, seen from the element `node`.
    fn around(&mut self, doc: &Document, node: NodeId, dependents: &'a Dependents) {
        self.push(Area::Node(node), &dependents.element);
        self.push(Area::Node(node), &dependents.descendants);
        self.push(Area::Descendants(node), &dependents.descendants);
        let parent = doc.node(node).parent.unwrap_or_else(|| doc.root());
        self.push(Area::Descendants(parent), &dependents.siblings);
        self.push(Area::Descendants(doc.root()), &dependents.document);
    }
}

/// Calls `f` on the nodes inside `node`, shadow trees included, until it
/// answers `None`.
fn each_inside(
    doc: &Document,
    node: NodeId,
    mut f: impl FnMut(NodeId) -> Option<()>,
) -> Option<()> {
    if !doc.has_shadow_roots() {
        return doc.descendants(node).try_for_each(f);
    }
    let mut roots = vec![node];
    roots.extend(doc.shadow_root(node));
    while let Some(root) = roots.pop() {
        for inner in doc.descendants(root) {
            roots.extend(doc.shadow_root(inner));
            f(inner)?;
        }
    }
    Some(())
}

/// The classes or the words of `value`.
fn words(value: Option<&str>) -> HashSet<&str> {
    value
        .into_iter()
        .flat_map(str::split_ascii_whitespace)
        .collect()
}

/// The elements of `doc` that may match other rules, or carry other
/// declarations of their own, than when it was at `version`. `known` tells
/// whether an element had a style at that time. `None` if it is not
/// known, or not worth telling: every element is then to look up again.
/// `len`: number of nodes of the document at `version`.
pub(crate) fn stale_elements(
    doc: &Document,
    version: u64,
    dependencies: &Dependencies,
    len: usize,
    known: impl Fn(NodeId) -> bool,
) -> Option<Stale> {
    let mut stale = Stale {
        nodes: vec![false; doc.len()],
    };
    let mut areas = Areas::default();
    let mut moved: Vec<NodeId> = Vec::new();
    // Attributes already compared: the first change of each one holds the
    // value it had at `version`.
    let mut compared: HashSet<(NodeId, Namespace, &str)> = HashSet::new();
    let cells = KeySet {
        tags: ["td", "th"].into_iter().map(Box::from).collect(),
        ..KeySet::default()
    };
    let everywhere = Area::Descendants(doc.root());
    let mut changed = false;
    // A node outside the tree at that time is either still outside, or in a
    // subtree inserted since: only the insertion counts.
    // With shadow trees, an element of the tree can be without a style: a
    // child of a host that no slot takes.
    let present = |node: NodeId| {
        node == doc.root() || known(node) || (doc.has_shadow_roots() && node.index() < len)
    };
    for change in doc.changes_since(version)? {
        match change {
            Change::Attribute {
                node,
                name,
                ns,
                old,
            } => {
                if !present(*node) || !compared.insert((*node, *ns, name.as_str())) {
                    continue;
                }
                let Some(element) = doc.element(*node) else {
                    continue;
                };
                // An attribute of a namespace is not looked for by its
                // local name alone: it counts as changed.
                let now = element.attr(name);
                let plain = *ns == Namespace::None;
                let same = match old {
                    OldValue::Absent => now.is_none(),
                    OldValue::Known(value) => now == Some(value.as_str()),
                    OldValue::Unknown => false,
                };
                if plain && same {
                    continue;
                }
                changed = true;
                stale.insert(*node);
                let lower = name.to_ascii_lowercase();
                let local = lower.rsplit(':').next().unwrap_or(&lower);
                if let Some(dependents) = dependencies.attrs.get(local) {
                    areas.around(doc, *node, dependents);
                }
                let named = match name.as_str() {
                    "class" => Some(&dependencies.classes),
                    "id" => Some(&dependencies.ids),
                    _ => None,
                };
                if let Some(named) = named.filter(|named| !named.is_empty()) {
                    match old {
                        // Whatever it was: every name counts.
                        OldValue::Unknown => return None,
                        OldValue::Absent | OldValue::Known(_) => {
                            let before = match old {
                                OldValue::Known(value) => Some(value.as_str()),
                                _ => None,
                            };
                            let (before, after): (HashSet<&str>, HashSet<&str>) = if name == "class"
                            {
                                (words(before), words(now))
                            } else {
                                (before.into_iter().collect(), now.into_iter().collect())
                            };
                            for word in before.symmetric_difference(&after) {
                                if let Some(dependents) = named.get(*word) {
                                    areas.around(doc, *node, dependents);
                                }
                            }
                        }
                    }
                }
                // The cells of a table take their padding from it.
                if element.name == "table" {
                    areas.push(Area::Descendants(*node), &cells);
                }
            }
            Change::Text(node) => {
                let Some(parent) = doc.node(*node).parent.filter(|p| present(*p)) else {
                    continue;
                };
                changed = true;
                areas.around(doc, parent, &dependencies.content);
            }
            Change::Children {
                parent,
                added,
                removed,
            } => {
                moved.extend(added);
                moved.extend(removed);
                if !present(*parent) {
                    continue;
                }
                changed = true;
                areas.around(doc, *parent, &dependencies.content);
                let position = &dependencies.position;
                areas.push(Area::Children(*parent), &position.element);
                areas.push(Area::Descendants(*parent), &position.descendants);
                areas.push(Area::Descendants(*parent), &position.siblings);
                areas.push(everywhere, &position.document);
            }
            Change::State => {
                changed = true;
                areas.push(everywhere, &dependencies.state);
            }
        }
    }
    if changed {
        areas.push(everywhere, &dependencies.any);
    }

    // Past a few times the size of the document, looking for what to look
    // up costs as much as looking everything up.
    let mut budget = doc.len().saturating_mul(8).max(1024);
    let mut seen: HashSet<NodeId> = HashSet::new();
    let mut visited: HashSet<NodeId> = HashSet::new();
    let mut visit = |node: NodeId| {
        budget = budget.checked_sub(1)?;
        if seen.insert(node) {
            stale.insert(node);
            if let Some(element) = doc.element(node) {
                dependencies
                    .sought
                    .seekers(element, |keys| areas.push(everywhere, keys));
            }
            // `:focus-within` sees the focus come and go with its element.
            if doc.focus() == Some(node) {
                areas.push(everywhere, &dependencies.state);
            }
        }
        Some(())
    };
    for node in moved {
        // Already visited: with all that is inside it.
        if !visited.insert(node) {
            continue;
        }
        visit(node)?;
        each_inside(doc, node, &mut visit)?;
    }
    // The classes that elements carry, looked up once if need be.
    let mut classes: Option<HashSet<&str>> = None;
    for (area, keys) in areas.list {
        let under = !keys.under.is_empty() && {
            let classes = classes.get_or_insert_with(|| {
                (0..doc.len())
                    .filter_map(|i| doc.element(doc.id_from_index(i)?))
                    .flat_map(ElementData::classes)
                    .collect()
            });
            keys.under.iter().any(|class| classes.contains(&**class))
        };
        let mut test = |node: NodeId, stale: &mut Stale| -> Option<()> {
            budget = budget.checked_sub(1)?;
            if !stale.contains(node)
                && let Some(element) = doc.element(node)
            {
                let top = doc
                    .node(node)
                    .parent
                    .is_none_or(|p| doc.element(p).is_none());
                let around = || {
                    under
                        && doc
                            .ancestors(node)
                            .filter_map(|a| doc.element(a))
                            .any(|a| a.classes().any(|c| keys.under.contains(c)))
                };
                if keys.matches(element, top, around) {
                    stale.insert(node);
                }
            }
            Some(())
        };
        match area {
            Area::Node(node) => test(node, &mut stale)?,
            Area::Children(node) => {
                for child in doc.children(node) {
                    test(child, &mut stale)?;
                }
            }
            Area::Descendants(node) => {
                each_inside(doc, node, |inner| test(inner, &mut stale))?;
            }
        }
    }
    Some(stale)
}
