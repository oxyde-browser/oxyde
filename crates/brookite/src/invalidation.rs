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

use rutilium_dom::{Change, Document, ElementData, Namespace, NodeId, OldValue, STYLE_STATES};

use crate::selector::{Combinator, Compound, Pseudo, Selector, SubjectKey};

/// Where the subject of a selector can be, seen from an element that one
/// of its compounds looks at. Each scope holds the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope<'a> {
    /// The element itself.
    Element,
    /// The element and its descendants.
    Descendants,
    /// The descendants of its parent: its siblings and their descendants.
    Siblings,
    /// The elements that hold it, as `:has()` looks down: those that
    /// `holder` describes, or what is inside them when `inside` is true.
    Held { holder: Holder<'a>, inside: bool },
    /// Anywhere (`:has()` also looks forward).
    Document,
}

impl Scope<'_> {
    /// The scope that holds both.
    fn max(self, other: Self) -> Self {
        let rank = |scope: Self| match scope {
            Self::Element => 0,
            Self::Descendants => 1,
            Self::Siblings => 2,
            Self::Held { .. } => 3,
            Self::Document => 4,
        };
        match (rank(self), rank(other)) {
            (0, _) => other,
            (_, 0) => self,
            // Around the elements that hold it, there can be anything.
            (3, _) | (_, 3) if self != other => Self::Document,
            (a, b) if a < b => other,
            _ => self,
        }
    }
}

/// A condition on an element that carries `:has()`, met before as well as
/// after the change: only the rest of its compound is read here, and what
/// changes on the element itself is told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder<'a> {
    Any,
    Id(&'a str),
    Class(&'a str),
    Tag(&'a str),
}

impl<'a> Holder<'a> {
    fn of(compound: &'a Compound) -> Self {
        if let Some(id) = &compound.id {
            Self::Id(id)
        } else if let Some(class) = compound.classes.first() {
            Self::Class(class)
        } else if let Some(tag) = &compound.tag {
            Self::Tag(tag)
        } else {
            Self::Any
        }
    }
}

/// Something for each of the elements that a [`Holder`] may describe.
#[derive(Clone, Debug, Default)]
struct ByHolder<T> {
    any: T,
    ids: HashMap<Box<str>, T>,
    classes: HashMap<Box<str>, T>,
    tags: HashMap<Box<str>, T>,
}

impl<T: Default> ByHolder<T> {
    fn entry(&mut self, holder: Holder<'_>) -> &mut T {
        let (map, name) = match holder {
            Holder::Any => return &mut self.any,
            Holder::Id(name) => (&mut self.ids, name),
            Holder::Class(name) => (&mut self.classes, name),
            Holder::Tag(name) => (&mut self.tags, name),
        };
        map.entry(name.into()).or_default()
    }

    /// Calls `f` with what concerns `holder`.
    fn each<'a>(&'a self, holder: &ElementData, mut f: impl FnMut(&'a T)) {
        f(&self.any);
        let mut named = |map: &'a HashMap<Box<str>, T>, name: &str| {
            map.get(name).into_iter().for_each(&mut f);
        };
        if let Some(id) = holder.id() {
            named(&self.ids, id);
        }
        if !self.classes.is_empty() {
            holder
                .classes()
                .for_each(|class| named(&self.classes, class));
        }
        if !self.tags.is_empty() {
            named(&self.tags, &holder.name.to_ascii_lowercase());
        }
    }
}

/// Subjects that are, or are inside, an element that holds the one looked
/// at, by what that holder must be.
type Held = ByHolder<Inside>;

/// Subjects that are the holder, and subjects inside it.
#[derive(Clone, Debug, Default)]
struct Inside {
    holder: KeySet,
    inside: KeySet,
}

impl Held {
    fn insert(&mut self, holder: Holder<'_>, inside: bool, subject: &Subject<'_>, now: bool) {
        let keys = self.entry(holder);
        if inside {
            keys.inside.insert(subject, now);
        } else {
            keys.holder.insert(subject, now);
        }
    }

    fn is_empty(&self) -> bool {
        self.any.holder.is_empty()
            && self.any.inside.is_empty()
            && self.ids.is_empty()
            && self.classes.is_empty()
            && self.tags.is_empty()
    }
}

/// What the subject of a selector must be.
#[derive(Clone, Debug)]
struct Subject<'a> {
    /// One of these keys (see [`Selector::each_subject_key`]).
    keys: Vec<SubjectKey<'a>>,
    /// Inside an element of this class.
    under: Option<&'a str>,
}

/// A set of names that takes next to no room when it is empty, as most are:
/// there are twenty and more of them for each name of the sheets.
#[derive(Clone, Debug, Default)]
#[expect(
    clippy::box_collection,
    reason = "a set takes six words even when it is empty"
)]
struct Names(Option<Box<HashSet<Box<str>>>>);

impl Names {
    fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn contains(&self, name: &str) -> bool {
        self.0.as_ref().is_some_and(|names| names.contains(name))
    }

    fn iter(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .flat_map(|names| names.iter())
            .map(|name| &**name)
    }

    fn insert(&mut self, name: &str) {
        if !self.contains(name) {
            self.0.get_or_insert_default().insert(name.into());
        }
    }
}

/// What an element must be to be the subject of one of several selectors.
#[derive(Clone, Debug, Default)]
struct KeySet {
    any: bool,
    /// Any element inside an element of one of these classes.
    under: Names,
    root: bool,
    ids: Names,
    classes: Names,
    tags: Names,
    attrs: Names,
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
            set.insert(name);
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
        let named = |set: &Names, name: &str| {
            !set.is_empty()
                && if name.bytes().any(|b| b.is_ascii_uppercase()) {
                    set.contains(&name.to_ascii_lowercase())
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
    held: Held,
    document: KeySet,
}

impl Dependents {
    fn add(&mut self, scope: Scope<'_>, subject: &Subject<'_>, now: bool) {
        match scope {
            Scope::Held { holder, inside } => {
                self.held.insert(holder, inside, subject, now);
                return;
            }
            Scope::Element => &mut self.element,
            Scope::Descendants => &mut self.descendants,
            Scope::Siblings => &mut self.siblings,
            Scope::Document => &mut self.document,
        }
        .insert(subject, now);
    }
}

/// Who looks for some element in a tree.
#[derive(Clone, Debug, Default)]
struct Seekers {
    held: Held,
    document: KeySet,
}

impl Seekers {
    fn add(&mut self, scope: Scope<'_>, subject: &Subject<'_>) {
        match scope {
            Scope::Held { holder, inside } => self.held.insert(holder, inside, subject, true),
            _ => self.document.insert(subject, true),
        }
    }
}

/// The subjects that depend on finding some element in a tree, by a key of
/// that element.
#[derive(Clone, Debug, Default)]
struct Sought {
    any: Seekers,
    ids: HashMap<Box<str>, Seekers>,
    classes: HashMap<Box<str>, Seekers>,
    tags: HashMap<Box<str>, Seekers>,
    attrs: HashMap<Box<str>, Seekers>,
}

impl Sought {
    /// `subject` depends on finding what `selector` selects.
    fn add(&mut self, selector: &Selector, scope: Scope<'_>, subject: &Subject<'_>) {
        selector.each_subject_key(&mut |key| {
            let (map, name) = match key {
                SubjectKey::Any | SubjectKey::Root => {
                    self.any.add(scope, subject);
                    return;
                }
                SubjectKey::Id(name) => (&mut self.ids, name),
                SubjectKey::Class(name) => (&mut self.classes, name),
                SubjectKey::Tag(name) => (&mut self.tags, name),
                SubjectKey::Attr(name) => (&mut self.attrs, name),
            };
            if !map.contains_key(name) {
                map.insert(name.into(), Seekers::default());
            }
            if let Some(keys) = map.get_mut(name) {
                keys.add(scope, subject);
            }
        });
    }

    /// Calls `f` with every subject that looks for something.
    fn every<'a>(&'a self, mut f: impl FnMut(&'a Seekers)) {
        f(&self.any);
        for map in [&self.ids, &self.classes, &self.tags, &self.attrs] {
            map.values().for_each(&mut f);
        }
    }

    /// Calls `f` with the subjects that may have been looking for `element`.
    fn seekers<'a>(&'a self, element: &ElementData, mut f: impl FnMut(&'a Seekers)) {
        let lower = |map: &'a HashMap<Box<str>, Seekers>, name: &str| {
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

/// Selectors that look at the place of an element among its siblings. The
/// element looked at is a child of the one whose children change.
#[derive(Debug, Default)]
struct Places {
    /// Any child: `:nth-last-child()`…
    any: Dependents,
    /// A child that follows the change: `:nth-child()`, `+`…
    following: Dependents,
    /// A child that is, or was, at one end: `:first-child`, `:last-child`…
    ends: Dependents,
    /// Any child of a `<fieldset>`, whose first `<legend>` stands apart.
    fieldset: Dependents,
}

/// Which children of an element have another place once some come or go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Placed {
    Any,
    Following,
    Ends,
}

impl Places {
    fn add(&mut self, placed: Placed, scope: Scope<'_>, subject: &Subject<'_>) {
        // The siblings of a child that follows are, for a selector, further
        // on; those of a child at one end can be anywhere.
        let dependents = match (placed, scope) {
            (Placed::Following, Scope::Element | Scope::Descendants | Scope::Siblings) => {
                &mut self.following
            }
            (Placed::Ends, Scope::Element | Scope::Descendants) => &mut self.ends,
            _ => &mut self.any,
        };
        dependents.add(scope, subject, true);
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
    /// Selectors that look at the place of an element among its siblings.
    places: Places,
    /// Selectors that look at the text or children of an element (`:empty`).
    content: Dependents,
    /// Selectors that look for elements in a tree (`:has()`): the insertion
    /// or the removal of such an element may answer them.
    sought: Sought,
    /// Selectors that look at the focus or the state of an element.
    state: Dependents,
    /// Selectors that look at one of [`STYLE_STATES`], in that order, by
    /// what else they ask of the element that has it: the pointer goes in
    /// and out of elements all the time.
    style_states: [ByHolder<Dependents>; STYLE_STATES.len()],
    /// Selectors whose answer hangs on too much to tell (`:invalid` on a
    /// form): any change at all.
    any: KeySet,
    /// The selector being read is an argument of `:host()`: its subject
    /// holds nothing of the tree of the rule.
    hosted: bool,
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
    fn selector(&mut self, selector: &Selector, scope: Scope<'_>, subject: &Subject<'_>) {
        self.selector_on(selector, scope, subject, Holder::Any);
    }

    /// `outer`: what is also known of the subject of `selector`, which is
    /// an argument of `:is()` or the like.
    fn selector_on(
        &mut self,
        selector: &Selector,
        scope: Scope<'_>,
        subject: &Subject<'_>,
        outer: Holder<'_>,
    ) {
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
        self.compound(selector.subject(), scope, subject, outer);
        for (combinator, compound) in selector.ancestors() {
            match combinator {
                Combinator::Descendant | Combinator::Child => {
                    scope = scope.max(Scope::Descendants);
                }
                Combinator::NextSibling | Combinator::SubsequentSibling => {
                    // The sibling on the left can come and go.
                    self.places.add(Placed::Following, scope, subject);
                    scope = scope.max(Scope::Siblings);
                }
            }
            self.compound(compound, scope, subject, Holder::Any);
        }
    }

    fn attr(&mut self, name: &str, scope: Scope<'_>, subject: &Subject<'_>) {
        // `ns:name` is looked for by its local name.
        let local = name.rsplit(':').next().unwrap_or(name);
        add_named(&mut self.attrs, local, scope, subject);
    }

    fn compound(
        &mut self,
        compound: &Compound,
        scope: Scope<'_>,
        subject: &Subject<'_>,
        outer: Holder<'_>,
    ) {
        if let Some(id) = &compound.id {
            add_named(&mut self.ids, id, scope, subject);
        }
        for class in &compound.classes {
            add_named(&mut self.classes, class, scope, subject);
        }
        for attr in &compound.attrs {
            self.attr(&attr.name, scope, subject);
        }
        let holder = match Holder::of(compound) {
            Holder::Any => outer,
            holder => holder,
        };
        for pseudo in &compound.pseudos {
            self.pseudo(pseudo, scope, subject, holder);
        }
    }

    fn pseudo(
        &mut self,
        pseudo: &Pseudo,
        scope: Scope<'_>,
        subject: &Subject<'_>,
        holder: Holder<'_>,
    ) {
        // The state also comes from an ancestor of the element.
        let inherited = scope.max(Scope::Descendants);
        match pseudo {
            // These never change while the element stays where it is.
            Pseudo::Root | Pseudo::Scope | Pseudo::Always | Pseudo::Never => {}
            Pseudo::Empty => self.content.add(scope, subject, true),
            Pseudo::FirstChild | Pseudo::LastChild | Pseudo::OnlyChild => {
                self.places.add(Placed::Ends, scope, subject);
            }
            Pseudo::NthChild(..) | Pseudo::FirstOfType | Pseudo::NthOfType(..) => {
                self.places.add(Placed::Following, scope, subject);
            }
            Pseudo::NthLastChild(..)
            | Pseudo::LastOfType
            | Pseudo::OnlyOfType
            | Pseudo::NthLastOfType(..) => self.places.add(Placed::Any, scope, subject),
            Pseudo::Link => self.attr("href", scope, subject),
            Pseudo::Focus | Pseudo::Modal | Pseudo::PopoverOpen => {
                self.state.add(scope, subject, true);
            }
            Pseudo::State(flag) => {
                if let Some(at) = STYLE_STATES.iter().position(|state| state == flag) {
                    self.style_states[at]
                        .entry(holder)
                        .add(scope, subject, true);
                }
            }
            Pseudo::FocusWithin => {
                // The element that has the focus, or one that holds it.
                self.state.add(scope, subject, true);
                let holds = match inside_of(scope).filter(|_| !self.hosted) {
                    Some(inside) => Scope::Held { holder, inside },
                    None => Scope::Document,
                };
                self.state.add(holds, subject, true);
            }
            Pseudo::Checked => {
                self.attr("checked", scope, subject);
                self.attr("selected", scope, subject);
            }
            Pseudo::Disabled | Pseudo::Enabled => {
                // From a `<fieldset>`, except in its first `<legend>`.
                self.attr("disabled", inherited, subject);
                self.places.fieldset.add(inherited, subject, true);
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
                let inside = inside_of(scope);
                for (combinator, selector) in list {
                    let down = match combinator {
                        Combinator::Descendant | Combinator::Child => true,
                        Combinator::NextSibling | Combinator::SubsequentSibling => {
                            // What stands between the two can come and go.
                            self.places.add(Placed::Any, Scope::Document, subject);
                            false
                        }
                    };
                    let scope = match inside {
                        Some(inside) if down && !self.hosted && is_simple(selector) => {
                            Scope::Held { holder, inside }
                        }
                        _ => Scope::Document,
                    };
                    self.sought.add(selector, scope, subject);
                    self.selector(selector, scope, subject);
                }
            }
            // Read with the whole selector.
            Pseudo::Slotted(_) => {}
            Pseudo::Not(list) | Pseudo::Is(list) | Pseudo::Where(list) => {
                for selector in list {
                    self.selector_on(selector, scope, subject, holder);
                }
            }
            Pseudo::Host(list) => {
                let hosted = std::mem::replace(&mut self.hosted, true);
                for selector in list {
                    self.selector(selector, scope, subject);
                }
                self.hosted = hosted;
            }
        }
    }
}

/// Seen from an element at `scope` of the subject, whether the subject is
/// inside it; `None` if it can be elsewhere.
fn inside_of(scope: Scope<'_>) -> Option<bool> {
    match scope {
        Scope::Element => Some(false),
        Scope::Descendants => Some(true),
        _ => None,
    }
}

/// Whether `selector`, sought by `:has()`, only looks at the element it
/// selects, its children and its place among its siblings.
fn is_simple(selector: &Selector) -> bool {
    selector.ancestors().is_empty()
        && selector
            .subject()
            .pseudos
            .iter()
            .all(|pseudo| match pseudo {
                Pseudo::Not(list) | Pseudo::Is(list) | Pseudo::Where(list) => {
                    list.iter().all(is_simple)
                }
                Pseudo::Has(_) | Pseudo::Host(_) | Pseudo::Slotted(_) => false,
                _ => true,
            })
}

fn add_named(
    map: &mut HashMap<Box<str>, Dependents>,
    name: &str,
    scope: Scope<'_>,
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

    /// The elements to look up again.
    pub(crate) fn nodes<'a>(&'a self, doc: &'a Document) -> impl Iterator<Item = NodeId> + 'a {
        let marked = self.nodes.iter().enumerate().filter(|(_, stale)| **stale);
        marked.filter_map(|(index, _)| doc.id_from_index(index))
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
    /// The node and the siblings that follow it.
    Following(NodeId),
    /// The same, and what is inside them.
    InsideFollowing(NodeId),
}

/// Areas to go through, each with its subjects, without repetition.
#[derive(Default)]
struct Areas<'a> {
    seen: HashSet<(Area, *const KeySet)>,
    list: Vec<(Area, &'a KeySet)>,
    seen_held: HashSet<*const Held>,
    held: Vec<&'a Held>,
}

impl<'a> Areas<'a> {
    fn push(&mut self, area: Area, keys: &'a KeySet) {
        if !keys.is_empty() && self.seen.insert((area, std::ptr::from_ref(keys))) {
            self.list.push((area, keys));
        }
    }

    /// The subjects `held`, seen from any element that changed. Where the
    /// element was does not matter: see [`holders`].
    fn hold(&mut self, held: &'a Held) {
        if !held.is_empty() && self.seen_held.insert(std::ptr::from_ref(held)) {
            self.held.push(held);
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
        self.hold(&dependents.held);
    }

    /// The subjects `dependents`, seen from any child of `parent`.
    fn among(&mut self, doc: &Document, parent: NodeId, dependents: &'a Dependents) {
        self.push(Area::Children(parent), &dependents.element);
        self.push(Area::Descendants(parent), &dependents.descendants);
        self.push(Area::Descendants(parent), &dependents.siblings);
        self.push(Area::Descendants(doc.root()), &dependents.document);
        self.hold(&dependents.held);
    }

    /// The subjects `places`, once the children of `parent` went through
    /// `moves`.
    fn placed(
        &mut self,
        doc: &Document,
        parent: NodeId,
        moves: &Moves,
        gone: &HashSet<NodeId>,
        places: &'a Places,
    ) {
        self.among(doc, parent, &places.any);
        if doc.element(parent).is_some_and(|e| e.is_html("fieldset")) {
            self.among(doc, parent, &places.fieldset);
        }
        let children = || doc.children(parent).filter(|c| doc.element(*c).is_some());
        // A child that has not moved is still in the same order with the
        // others that have not.
        let first = if moves.before.iter().any(|next| gone.contains(next)) {
            children().next()
        } else {
            doc.children(parent)
                .skip_while(|c| !moves.added.contains(c) && !moves.before.contains(c))
                .find(|c| doc.element(*c).is_some())
        };
        let following = &places.following;
        if let Some(first) = first {
            self.push(Area::Following(first), &following.element);
            self.push(Area::InsideFollowing(first), &following.descendants);
            self.push(Area::InsideFollowing(first), &following.siblings);
        }
        // Those at the ends now, and those that were: the last of the ones
        // that have not moved, unless it was one that moved.
        let still = || children().filter(|c| !moves.added.contains(c));
        let ends = [
            children().next(),
            children().last(),
            still().next(),
            still().last(),
        ];
        for end in ends.into_iter().flatten() {
            self.push(Area::Node(end), &places.ends.element);
            self.push(Area::Node(end), &places.ends.descendants);
            self.push(Area::Descendants(end), &places.ends.descendants);
        }
    }
}

/// The elements that came among the children of an element, or left them.
#[derive(Default)]
struct Moves {
    added: HashSet<NodeId>,
    /// What followed the ones that left.
    before: HashSet<NodeId>,
}

/// Tells the nodes that may have been in the tree at some time from those
/// that have always been out of it: fragments, templates…
struct Presence {
    /// For a node removed since, the parents it left.
    left: HashMap<NodeId, Vec<NodeId>>,
    /// Nodes known to have always been out.
    out: HashSet<NodeId>,
}

impl Presence {
    fn since(doc: &Document, version: u64) -> Option<Self> {
        let mut left: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        for change in doc.changes_since(version)? {
            if let Change::Children {
                parent, removed, ..
            } = change
            {
                for node in removed {
                    left.entry(*node).or_default().push(*parent);
                }
            }
        }
        Some(Self {
            left,
            out: HashSet::new(),
        })
    }

    /// Whether `node` is or may have been in the tree. A node out of it
    /// left it with one of those that hold it now, or with itself: one of
    /// them was removed from a parent that was in the tree.
    fn is_possible(
        &mut self,
        doc: &Document,
        node: NodeId,
        known: impl Fn(NodeId) -> bool,
    ) -> bool {
        let mut seen = HashSet::new();
        let mut list = vec![node];
        while let Some(node) = list.pop() {
            if self.out.contains(&node) || !seen.insert(node) {
                continue;
            }
            if node == doc.root() || known(node) {
                return true;
            }
            list.extend(doc.node(node).parent.or_else(|| doc.shadow_host(node)));
            list.extend(self.left.get(&node).into_iter().flatten());
        }
        self.out.extend(seen);
        false
    }
}

/// The elements that hold, or held at `version`, something that changed
/// since: what holds now each node that changed or lost or received
/// children. An element that holds a node no longer either lost it, or lost
/// something that held it.
fn holders(doc: &Document, version: u64) -> Option<Vec<NodeId>> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for change in doc.changes_since(version)? {
        let mut next = match change {
            Change::Attribute { node, .. } | Change::Text(node) => Some(*node),
            Change::Children { parent, .. } => Some(*parent),
            Change::State(node) | Change::StyleState(node, _) | Change::Shadow(node) => Some(*node),
        };
        while let Some(node) = next.filter(|node| seen.insert(*node)) {
            if doc.element(node).is_some() {
                found.push(node);
            }
            next = doc.node(node).parent;
        }
    }
    Some(found)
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
pub(crate) fn stale_elements<'a>(
    doc: &'a Document,
    version: u64,
    dependencies: &'a Dependencies,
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
        tags: Names(Some(Box::new(["td", "th"].map(Box::from).into()))),
        ..KeySet::default()
    };
    let everywhere = Area::Descendants(doc.root());
    let mut changed = false;
    // A node outside the tree at that time is either still outside, or in a
    // subtree inserted since: only the insertion counts.
    // With shadow trees, an element of the tree can be without a style: a
    // child of a host that no slot takes.
    let mut presence = None;
    let mut present = |node: NodeId| -> Option<bool> {
        if node == doc.root() || known(node) {
            return Some(true);
        }
        if !doc.has_shadow_roots() || node.index() >= len {
            return Some(false);
        }
        if presence.is_none() {
            presence = Some(Presence::since(doc, version)?);
        }
        Some(presence.as_mut()?.is_possible(doc, node, &known))
    };
    // Children that came or went, by parent, and all those that left one.
    let mut moves: HashMap<NodeId, Moves> = HashMap::new();
    let mut gone: HashSet<NodeId> = HashSet::new();
    for change in doc.changes_since(version)? {
        match change {
            Change::Attribute {
                node,
                name,
                ns,
                old,
            } => {
                if !present(*node)? || !compared.insert((*node, *ns, name.as_str())) {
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
                let Some(parent) = doc.node(*node).parent else {
                    continue;
                };
                if !present(parent)? {
                    continue;
                }
                changed = true;
                areas.around(doc, parent, &dependencies.content);
            }
            Change::Children {
                parent,
                added,
                removed,
                next,
            } => {
                gone.extend(removed);
                // What moves between two places out of the tree is told by
                // the change that brings it in, or that took it out.
                if !present(*parent)? {
                    continue;
                }
                moved.extend(added);
                moved.extend(removed);
                changed = true;
                areas.around(doc, *parent, &dependencies.content);
                // A text has no place among the elements.
                let counts = |node: &NodeId| doc.element(*node).is_some() || doc.is_freed(*node);
                let elements = added.iter().filter(|node| counts(node));
                let left = removed.iter().any(counts);
                if left || added.iter().any(counts) {
                    let moves = moves.entry(*parent).or_default();
                    moves.added.extend(elements);
                    if left {
                        moves.before.extend(next);
                    }
                }
            }
            Change::State(node) => {
                changed = true;
                areas.around(doc, *node, &dependencies.state);
            }
            Change::StyleState(node, flag) => {
                let at = STYLE_STATES.iter().position(|state| state == flag);
                if let (Some(at), Some(element)) = (at, doc.element(*node)) {
                    dependencies.style_states[at]
                        .each(element, |dependents| areas.around(doc, *node, dependents));
                }
            }
            // Its own rules come from one more tree; what its children
            // become is told by their slot.
            Change::Shadow(host) => {
                changed = true;
                stale.insert(*host);
            }
        }
    }
    for (parent, moves) in &moves {
        areas.placed(doc, *parent, moves, &gone, &dependencies.places);
    }
    if changed {
        areas.push(everywhere, &dependencies.any);
    }

    // Past many times the size of the document, looking for what to look up
    // costs as much as looking everything up. Comparing an element with what
    // an area looks for takes some 300 times less than computing its style.
    let mut budget = doc.len().saturating_mul(64).max(1024);
    let mut seen: HashSet<NodeId> = HashSet::new();
    let mut visited: HashSet<NodeId> = HashSet::new();
    let mut visit = |node: NodeId| {
        budget = budget.checked_sub(1)?;
        if seen.insert(node) {
            stale.insert(node);
            let found = |seekers: &'a Seekers| {
                areas.push(everywhere, &seekers.document);
                areas.hold(&seekers.held);
            };
            if doc.is_freed(node) {
                // What it was is forgotten: anyone may have looked for it.
                dependencies.sought.every(found);
            } else if let Some(element) = doc.element(node) {
                dependencies.sought.seekers(element, found);
            }
            // `:focus-within` sees the focus come and go with its element.
            if doc.focus() == Some(node) {
                areas.around(doc, node, &dependencies.state);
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
    let Areas { mut list, held, .. } = areas;
    if !held.is_empty() {
        for holder in holders(doc, version)? {
            budget = budget.checked_sub(held.len())?;
            let Some(element) = doc.element(holder) else {
                continue;
            };
            for held in &held {
                held.each(element, |keys| {
                    if !keys.holder.is_empty() {
                        list.push((Area::Node(holder), &keys.holder));
                    }
                    if !keys.inside.is_empty() {
                        list.push((Area::Descendants(holder), &keys.inside));
                    }
                });
            }
        }
    }
    for (area, keys) in list {
        let under = !keys.under.is_empty() && {
            let classes = classes.get_or_insert_with(|| {
                (0..doc.len())
                    .filter_map(|i| doc.element(doc.id_from_index(i)?))
                    .flat_map(ElementData::classes)
                    .collect()
            });
            keys.under.iter().any(|class| classes.contains(class))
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
            Area::Following(node) | Area::InsideFollowing(node) => {
                let siblings = std::iter::successors(Some(node), |n| doc.node(*n).next_sibling);
                for sibling in siblings {
                    test(sibling, &mut stale)?;
                    if matches!(area, Area::InsideFollowing(_)) {
                        each_inside(doc, sibling, |inner| test(inner, &mut stale))?;
                    }
                }
            }
        }
    }
    Some(stale)
}
