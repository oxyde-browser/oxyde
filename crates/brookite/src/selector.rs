//! Sélecteurs CSS (Selectors Level 4, sous-ensemble) : analyse, spécificité, correspondance.
//!
//! Les pseudo-éléments `::before` et `::after` (et leur ancienne écriture
//! à un seul deux-points) sont lus : un tel sélecteur ne désigne aucun
//! élément, mais le contenu généré de ceux que désigne son sujet.
//!
//! LIMITES CONNUES : les autres pseudo-éléments (`::marker`,
//! `::placeholder`, `::selection`, `::first-line`…) écartent la règle ; pas
//! d'espaces de noms.

use rutilium_dom::{Document, ElementData, NodeId};

use crate::syntax::{Token, matching_close, split_top_level, trim};

/// Combinateur reliant un sélecteur composé à celui qui le précède (à sa gauche).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    /// Espace : descendant.
    Descendant,
    /// `>` : enfant.
    Child,
    /// `+` : frère suivant immédiat.
    NextSibling,
    /// `~` : frère suivant.
    SubsequentSibling,
}

/// Opérateur d'un sélecteur d'attribut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrOp {
    /// `[a]`
    Exists,
    /// `[a=v]`
    Equals,
    /// `[a~=v]`
    Includes,
    /// `[a|=v]`
    DashMatch,
    /// `[a^=v]`
    Prefix,
    /// `[a$=v]`
    Suffix,
    /// `[a*=v]`
    Substring,
}

/// Sélecteur d'attribut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrSelector {
    /// Nom de l'attribut (minuscules).
    pub name: String,
    /// Nom tel qu'il est écrit : hors du HTML, la casse compte.
    pub written: String,
    /// `[*|nom]` : l'attribut de ce nom local, quel que soit son espace de
    /// noms.
    pub any_namespace: bool,
    /// Opérateur.
    pub op: AttrOp,
    /// Valeur comparée.
    pub value: String,
    /// Drapeau `i` (insensible à la casse ASCII).
    pub case_insensitive: bool,
}

/// Pseudo-classe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pseudo {
    /// `:root`
    Root,
    /// `:empty`
    Empty,
    /// `:first-child`
    FirstChild,
    /// `:last-child`
    LastChild,
    /// `:only-child`
    OnlyChild,
    /// `:nth-child(an+b)`
    NthChild(i32, i32),
    /// `:nth-last-child(an+b)`
    NthLastChild(i32, i32),
    /// `:first-of-type`
    FirstOfType,
    /// `:last-of-type`
    LastOfType,
    /// `:only-of-type`
    OnlyOfType,
    /// `:nth-of-type(an+b)`
    NthOfType(i32, i32),
    /// `:nth-last-of-type(an+b)`
    NthLastOfType(i32, i32),
    /// `:link` / `:any-link`
    Link,
    /// `:hover`, `:active`, `:target`, `:focus-visible`: one of
    /// [`rutilium_dom::STYLE_STATES`].
    State(u8),
    /// `:focus` : l'élément qui a le focus.
    Focus,
    /// `:focus-within` : l'élément qui a le focus, ou un de ses ancêtres.
    FocusWithin,
    /// `:checked` : case ou bouton radio coché, option choisie.
    Checked,
    /// `:disabled`
    Disabled,
    /// `:enabled`
    Enabled,
    /// `:required`
    Required,
    /// `:placeholder-shown` : champ vide qui montre son texte indicatif.
    PlaceholderShown,
    /// `:optional` : contrôle qui n'est pas requis.
    Optional,
    /// `:read-write` : champ ou zone de texte modifiable.
    ReadWrite,
    /// `:read-only` : tout ce qui n'est pas `:read-write`.
    ReadOnly,
    /// `:scope` : l'élément de référence (celui de `querySelector`), à
    /// défaut la racine.
    Scope,
    /// `:defined` : toujours vrai, faute d'éléments personnalisés.
    Always,
    /// `:modal` : boîte de dialogue ouverte par `showModal()`.
    Modal,
    /// `:popover-open` : popover affiché.
    PopoverOpen,
    /// `:open` : `<dialog>` ou `<details>` ouvert.
    Open,
    /// `:invalid` (`true`) et `:valid` (`false`) : contrôle de formulaire
    /// requis et vide, ou formulaire et `fieldset` qui en contiennent un.
    /// LIMITE : seul `required` est jugé (pas `pattern`, `min`, `type`…).
    Validity(bool),
    /// `:lang(fr, en-GB)` : la langue de l'élément (son attribut `lang` ou
    /// celui de son plus proche ancêtre) commence par l'une des étiquettes.
    Lang(Vec<String>),
    /// `:dir(ltr)` (`false`) ou `:dir(rtl)` (`true`), d'après l'attribut
    /// `dir` de l'élément ou de son plus proche ancêtre. `dir=auto` est lu
    /// comme `ltr`.
    Dir(bool),
    /// `:has(...)` : sélecteurs relatifs, chacun avec son combinateur de tête.
    Has(Vec<(Combinator, Selector)>),
    /// `:not(...)`
    Not(Vec<Selector>),
    /// `:is(...)`
    Is(Vec<Selector>),
    /// `:where(...)` (spécificité nulle)
    Where(Vec<Selector>),
    /// Pseudo-classe d'état connue mais jamais vraie pour l'instant.
    Never,
    /// `:host`, `:host(...)` : l'hôte de l'arbre fantôme d'où vient la
    /// règle, s'il correspond à l'un des sélecteurs (aucun : toujours).
    Host(Vec<Selector>),
    /// `::slotted(...)` : les nœuds distribués dans l'emplacement que
    /// désigne le reste du composé.
    Slotted(Vec<Selector>),
}

/// Rôle particulier de l'élément présenté à un composé.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Special {
    /// Élément ordinaire : `:host` et `::slotted()` ne correspondent pas.
    None,
    /// Hôte vu depuis son arbre fantôme : `:host` peut correspondre.
    Host,
    /// Emplacement d'un sélecteur `::slotted()`, déjà vérifié.
    Slot,
}

/// Pseudo-élément qu'un sélecteur désigne à la place de son sujet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PseudoElement {
    /// `::before`
    Before,
    /// `::after`
    After,
    /// `::placeholder`: the hint of an empty field.
    Placeholder,
}

/// Pseudo-élément nommé `name` (en minuscules), s'il est géré.
fn pseudo_element(name: &str) -> Option<PseudoElement> {
    match name {
        "before" => Some(PseudoElement::Before),
        "after" => Some(PseudoElement::After),
        "placeholder" | "-webkit-input-placeholder" => Some(PseudoElement::Placeholder),
        _ => None,
    }
}

/// Sélecteur composé (`div.a#b[c]:d`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Compound {
    /// Nom d'élément (minuscules), `None` pour `*` ou absent.
    pub tag: Option<String>,
    /// `#id`
    pub id: Option<String>,
    /// `.classe`
    pub classes: Vec<String>,
    /// `[attr]`
    pub attrs: Vec<AttrSelector>,
    /// Pseudo-classes.
    pub pseudos: Vec<Pseudo>,
    /// Pseudo-élément qui termine le composé.
    pub pseudo_element: Option<PseudoElement>,
}

/// Sélecteur complexe. `compounds[0]` est le composé le plus à droite (le
/// sujet) ; chaque composé suivant est relié au précédent par son combinateur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    subject: Compound,
    /// (combinateur vers la gauche, composé à gauche), de droite à gauche.
    ancestors: Vec<(Combinator, Compound)>,
    specificity: u32,
    /// Pseudo-élément désigné, à la place du sujet.
    pseudo_element: Option<PseudoElement>,
    wanted: Wanted,
}

/// The names that a selector asks for, as far as there is room for them;
/// [`ALWAYS`] in the places left over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Of the element.
    own: [NameBit; 4],
    /// Of its parent.
    parent: [NameBit; 2],
    /// Of its ancestors, between them.
    above: [NameBit; 4],
}

impl Wanted {
    /// False if no element with the names `around` it can match the selector,
    /// nor its pseudo-elements. What a shadow tree says of its host and of
    /// what it slots is not read from the tree of the element: not for these.
    pub(crate) fn can_be(&self, around: &Around) -> bool {
        self.parent.iter().all(|bit| around.parent.has(*bit))
            && self.own.iter().all(|bit| around.own.has(*bit))
            && self.above.iter().all(|bit| around.above.has(*bit))
    }
}

/// Place of a name in [`Names`].
type NameBit = u16;

/// A summary of the names (tag, identifier, classes, attributes) that some
/// elements have between them. It can say that a name is there when it is
/// not, never the reverse.
///
/// Most rules of a large page wait for an ancestor that is not there. With
/// the names of all the ancestors at hand, they are put aside without going
/// up the tree.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Names([u64; 8]);

/// What a name of [`Names`] is the name of.
#[derive(Clone, Copy)]
enum NameKind {
    Tag = 1,
    Id,
    Class,
    Attr,
}

impl Names {
    /// No name.
    pub(crate) const NONE: Self = Self([0; 8]);
    /// Any name: nothing is known of these elements.
    pub(crate) const ANY: Self = Self([u64::MAX; 8]);

    /// Place of `name`; for a tag or an attribute, in any case.
    fn bit(kind: NameKind, name: &str) -> NameBit {
        // FNV-1a. A page that looks for names of the same place only loses
        // the time that this saves.
        let fold = matches!(kind, NameKind::Tag | NameKind::Attr);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ kind as u64;
        for byte in name.bytes() {
            let byte = if fold {
                byte.to_ascii_lowercase()
            } else {
                byte
            };
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        NameBit::try_from((hash ^ (hash >> 32)) % 512).unwrap_or(0)
    }

    fn insert(&mut self, bit: NameBit) {
        if let Some(word) = self.0.get_mut(usize::from(bit / 64)) {
            *word |= 1 << (bit % 64);
        }
    }

    fn has(&self, bit: NameBit) -> bool {
        self.0
            .get(usize::from(bit / 64))
            .is_none_or(|word| word & (1 << (bit % 64)) != 0)
    }

    /// The names of these and of `others`.
    pub(crate) fn with(mut self, others: &Self) -> Self {
        for (word, other) in self.0.iter_mut().zip(&others.0) {
            *word |= other;
        }
        self
    }

    /// Adds the names of `el`.
    pub(crate) fn add(&mut self, el: &ElementData) {
        self.insert(Self::bit(NameKind::Tag, &el.name));
        if let Some(id) = el.id() {
            self.insert(Self::bit(NameKind::Id, id));
        }
        for class in el.classes() {
            self.insert(Self::bit(NameKind::Class, class));
        }
        for attr in &el.attrs {
            // A selector names it whole or, with `*|`, by its local name.
            self.insert(Self::bit(NameKind::Attr, &attr.name));
            if attr.local().len() != attr.name.len() {
                self.insert(Self::bit(NameKind::Attr, attr.local()));
            }
        }
    }
}

/// The names around an element: what its rules are sorted by before any is
/// tried.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Around {
    /// Its own.
    pub(crate) own: Names,
    /// Those of its parent element; none if it has none.
    pub(crate) parent: Names,
    /// Those of all its ancestors in its tree.
    pub(crate) above: Names,
}

impl Around {
    /// Nothing is known of these elements.
    pub(crate) const UNKNOWN: Self = Self {
        own: Names::ANY,
        parent: Names::ANY,
        above: Names::ANY,
    };
}

/// Names that `compounds` ask for between them, as many as `N`; [`ALWAYS`] in
/// the places left over. `:host` is left out: it is not in the tree of the
/// element, which has no name of it.
fn names_of<'a, const N: usize>(compounds: impl Iterator<Item = &'a Compound>) -> [NameBit; N] {
    let mut out = [ALWAYS; N];
    let bits = compounds
        .filter(|compound| {
            !compound
                .pseudos
                .iter()
                .any(|p| matches!(p, Pseudo::Host(_)))
        })
        .flat_map(|compound| {
            let id = compound.id.iter().map(|id| Names::bit(NameKind::Id, id));
            let classes = compound.classes.iter();
            let attrs = compound.attrs.iter();
            let tag = compound.tag.iter();
            id.chain(classes.map(|class| Names::bit(NameKind::Class, class)))
                .chain(attrs.map(|attr| Names::bit(NameKind::Attr, &attr.name)))
                .chain(tag.map(|tag| Names::bit(NameKind::Tag, tag)))
        });
    for (slot, bit) in out.iter_mut().zip(bits) {
        *slot = bit;
    }
    out
}

/// Names that `ancestors`, the left of a selector, asks of the ancestors of
/// the element. A sibling is not an ancestor, but what is above it is.
fn names_above(ancestors: &[(Combinator, Compound)]) -> [NameBit; 4] {
    names_of(
        ancestors
            .iter()
            .filter(|(combinator, _)| {
                matches!(combinator, Combinator::Descendant | Combinator::Child)
            })
            .map(|(_, compound)| compound),
    )
}

/// Names that `ancestors` asks of the parent of the element.
fn names_of_parent(ancestors: &[(Combinator, Compound)]) -> [NameBit; 2] {
    names_of(
        ancestors
            .first()
            .filter(|(combinator, _)| *combinator == Combinator::Child)
            .map(|(_, compound)| compound)
            .into_iter(),
    )
}

/// Out of the places of [`Names`]: it counts as there.
const ALWAYS: NameBit = NameBit::MAX;

/// Exigence du sujet d'un sélecteur (voir [`Selector::subject_key`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectKey<'a> {
    /// L'élément porte cet identifiant.
    Id(&'a str),
    /// L'élément porte cette classe.
    Class(&'a str),
    /// L'élément porte ce nom (en minuscules).
    Tag(&'a str),
    /// The element carries this attribute (name in lower case).
    Attr(&'a str),
    /// The element is `:root`: it has no parent element.
    Root,
    /// Aucune exigence simple : tout élément est candidat.
    Any,
}

impl Selector {
    /// Spécificité encodée `(a << 20) | (b << 10) | c`.
    #[must_use]
    pub fn specificity(&self) -> u32 {
        self.specificity
    }

    /// Ce que le sujet du sélecteur exige de l'élément, du plus sélectif au
    /// moins sélectif : sert à ne présenter une règle qu'aux éléments qui
    /// peuvent lui correspondre.
    #[must_use]
    pub fn subject_key(&self) -> SubjectKey<'_> {
        if let Some(id) = &self.subject.id {
            SubjectKey::Id(id)
        } else if let Some(class) = self.subject.classes.first() {
            SubjectKey::Class(class)
        } else if let Some(tag) = &self.subject.tag {
            SubjectKey::Tag(tag)
        } else if let Some(attr) = self.subject.attrs.first() {
            SubjectKey::Attr(&attr.name)
        } else if self
            .subject
            .pseudos
            .iter()
            .any(|p| matches!(p, Pseudo::Root))
        {
            SubjectKey::Root
        } else {
            SubjectKey::Any
        }
    }

    /// Calls `f` with what the subject can be: the element answers one of
    /// these keys at least. One key ([`Selector::subject_key`]), or, when it
    /// says nothing and the subject has an `:is()` or a `:where()`, those of
    /// its arguments: a nested rule (`&:hover`) is written that way.
    pub fn each_subject_key<'a>(&'a self, f: &mut dyn FnMut(SubjectKey<'a>)) {
        let key = self.subject_key();
        let list = self.subject.pseudos.iter().find_map(|p| match p {
            Pseudo::Is(list) | Pseudo::Where(list) => Some(list),
            _ => None,
        });
        match list {
            Some(list) if key == SubjectKey::Any => {
                for selector in list {
                    selector.each_subject_key(f);
                }
            }
            _ => f(key),
        }
    }

    /// The names it asks for.
    pub(crate) fn wanted(&self) -> Wanted {
        self.wanted
    }

    /// True if only the host of a shadow tree can match, from inside it.
    pub(crate) fn is_of_host(&self) -> bool {
        self.subject
            .pseudos
            .iter()
            .any(|p| matches!(p, Pseudo::Host(_)))
    }

    /// True if only what a slot receives can match, from its tree.
    pub(crate) fn is_of_slotted(&self) -> bool {
        self.subject
            .pseudos
            .iter()
            .any(|p| matches!(p, Pseudo::Slotted(_)))
    }

    /// The rightmost compound: what the selected element must be.
    pub(crate) fn subject(&self) -> &Compound {
        &self.subject
    }

    /// The compounds to the left of the subject, from right to left, each
    /// with the combinator that ties it to the one on its right.
    pub(crate) fn ancestors(&self) -> &[(Combinator, Compound)] {
        &self.ancestors
    }

    /// Pseudo-élément que le sélecteur désigne, s'il en désigne un.
    #[must_use]
    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.pseudo_element
    }

    /// Vrai si le sélecteur désigne le pseudo-élément `which` de
    /// l'élément `node`.
    #[must_use]
    pub fn matches_pseudo(&self, doc: &Document, node: NodeId, which: PseudoElement) -> bool {
        self.pseudo_element == Some(which) && self.matches_from(doc, node, None, None)
    }

    /// Vrai si l'élément `node` de `doc` correspond. Un sélecteur de
    /// pseudo-élément ne correspond à aucun élément.
    #[must_use]
    pub fn matches(&self, doc: &Document, node: NodeId) -> bool {
        self.matches_in(doc, node, None)
    }

    /// Comme [`Selector::matches`], avec l'élément de référence que désigne
    /// `:scope` (celui sur lequel `querySelector` est appelé).
    #[must_use]
    pub fn matches_in(&self, doc: &Document, node: NodeId, scope: Option<NodeId>) -> bool {
        self.pseudo_element.is_none() && self.matches_from(doc, node, scope, None)
    }

    /// `anchor` : pour un sélecteur relatif de `:has()`, l'élément auquel
    /// le composé le plus à gauche doit être relié par le combinateur donné.
    fn matches_from(
        &self,
        doc: &Document,
        node: NodeId,
        scope: Option<NodeId>,
        anchor: Option<(Combinator, NodeId)>,
    ) -> bool {
        let Some(el) = doc.element(node) else {
            return false;
        };
        compound_matches(&self.subject, doc, node, el, scope, Special::None)
            && match_ancestors(&self.ancestors, doc, node, scope, anchor)
    }

    /// Vrai si ce sélecteur, issu de l'arbre fantôme de `host`, désigne
    /// l'hôte lui-même : son sujet porte `:host`, et rien ne le précède.
    #[must_use]
    pub fn matches_host(&self, doc: &Document, host: NodeId) -> bool {
        if self.pseudo_element.is_some() {
            return false;
        }
        self.ancestors.is_empty() && host_matches(&self.subject, doc, host, None)
    }

    /// Vrai si ce sélecteur, issu de l'arbre fantôme qui contient `slot`,
    /// désigne par `::slotted()` le nœud `node` distribué dans `slot`.
    #[must_use]
    pub fn matches_slotted(&self, doc: &Document, node: NodeId, slot: NodeId) -> bool {
        if self.pseudo_element.is_some() {
            return false;
        }
        let Some(inner) = self.subject.pseudos.iter().find_map(|p| match p {
            Pseudo::Slotted(list) => Some(list),
            _ => None,
        }) else {
            return false;
        };
        let Some(slot_element) = doc.element(slot) else {
            return false;
        };
        inner.iter().any(|s| s.matches(doc, node))
            && compound_matches(&self.subject, doc, slot, slot_element, None, Special::Slot)
            && match_ancestors(&self.ancestors, doc, slot, None, None)
    }
}

/// Hôte de l'arbre fantôme dont `node` est un enfant de la racine.
fn crossing_host(doc: &Document, node: NodeId) -> Option<NodeId> {
    doc.shadow_host(doc.node(node).parent?)
}

/// Vrai si le composé `c`, lu depuis l'arbre fantôme de `host`, désigne
/// cet hôte : il doit porter `:host`.
fn host_matches(c: &Compound, doc: &Document, host: NodeId, scope: Option<NodeId>) -> bool {
    c.pseudos.iter().any(|p| matches!(p, Pseudo::Host(_)))
        && doc
            .element(host)
            .is_some_and(|el| compound_matches(c, doc, host, el, scope, Special::Host))
}

fn prev_element(doc: &Document, node: NodeId) -> Option<NodeId> {
    let mut cur = doc.node(node).prev_sibling;
    while let Some(n) = cur {
        if doc.element(n).is_some() {
            return Some(n);
        }
        cur = doc.node(n).prev_sibling;
    }
    None
}

fn next_element(doc: &Document, node: NodeId) -> Option<NodeId> {
    let mut cur = doc.node(node).next_sibling;
    while let Some(n) = cur {
        if doc.element(n).is_some() {
            return Some(n);
        }
        cur = doc.node(n).next_sibling;
    }
    None
}

fn parent_element(doc: &Document, node: NodeId) -> Option<NodeId> {
    doc.node(node).parent.filter(|p| doc.element(*p).is_some())
}

fn match_ancestors(
    rest: &[(Combinator, Compound)],
    doc: &Document,
    node: NodeId,
    scope: Option<NodeId>,
    anchor: Option<(Combinator, NodeId)>,
) -> bool {
    let Some(((combinator, compound), tail)) = rest.split_first() else {
        // Tout le sélecteur est lu : reste, pour `:has()`, à rejoindre l'ancre.
        let Some((combinator, anchor)) = anchor else {
            return true;
        };
        return match combinator {
            Combinator::Child => parent_element(doc, node) == Some(anchor),
            Combinator::NextSibling => prev_element(doc, node) == Some(anchor),
            Combinator::Descendant => {
                std::iter::successors(parent_element(doc, node), |n| parent_element(doc, *n))
                    .any(|n| n == anchor)
            }
            Combinator::SubsequentSibling => {
                std::iter::successors(prev_element(doc, node), |n| prev_element(doc, *n))
                    .any(|n| n == anchor)
            }
        };
    };
    let test = |candidate: NodeId| {
        doc.element(candidate)
            .is_some_and(|el| compound_matches(compound, doc, candidate, el, scope, Special::None))
            && match_ancestors(tail, doc, candidate, scope, anchor)
    };
    // Au sommet d'un arbre fantôme, l'ancêtre suivant est l'hôte : seul
    // `:host` le désigne, et rien n'est visible au-dessus de lui.
    let host = |top: NodeId| {
        tail.is_empty()
            && anchor.is_none()
            && crossing_host(doc, top).is_some_and(|host| host_matches(compound, doc, host, scope))
    };
    match combinator {
        Combinator::Child => match parent_element(doc, node) {
            Some(parent) => test(parent),
            None => host(node),
        },
        Combinator::NextSibling => prev_element(doc, node).is_some_and(test),
        Combinator::Descendant => {
            let mut top = node;
            let mut cur = parent_element(doc, node);
            while let Some(c) = cur {
                if test(c) {
                    return true;
                }
                top = c;
                cur = parent_element(doc, c);
            }
            host(top)
        }
        Combinator::SubsequentSibling => {
            let mut cur = prev_element(doc, node);
            while let Some(c) = cur {
                if test(c) {
                    return true;
                }
                cur = prev_element(doc, c);
            }
            false
        }
    }
}

fn attr_matches(sel: &AttrSelector, el: &ElementData) -> bool {
    // Sur un élément HTML, le nom se compare en minuscules ; ailleurs (SVG,
    // MathML, XML), tel qu'il est écrit.
    let html = el.ns == rutilium_dom::Namespace::Html;
    let wanted = if html { &sel.name } else { &sel.written };
    let found = if sel.any_namespace {
        el.attrs
            .iter()
            .find(|attr| attr.local() == wanted.as_str())
            .map(|attr| attr.value.as_str())
    } else {
        el.attr(wanted)
    };
    let Some(actual) = found else {
        return false;
    };
    if sel.op == AttrOp::Exists {
        return true;
    }
    if sel.case_insensitive {
        let (actual, expected) = (actual.to_ascii_lowercase(), sel.value.to_ascii_lowercase());
        value_matches(sel.op, &actual, &expected)
    } else {
        value_matches(sel.op, actual, &sel.value)
    }
}

fn value_matches(op: AttrOp, actual: &str, expected: &str) -> bool {
    match op {
        AttrOp::Exists => true,
        AttrOp::Equals => actual == expected,
        AttrOp::Includes => {
            !expected.is_empty() && actual.split_ascii_whitespace().any(|w| w == expected)
        }
        AttrOp::DashMatch => actual
            .strip_prefix(expected)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
        AttrOp::Prefix => !expected.is_empty() && actual.starts_with(expected),
        AttrOp::Suffix => !expected.is_empty() && actual.ends_with(expected),
        AttrOp::Substring => !expected.is_empty() && actual.contains(expected),
    }
}

fn nth_matches(a: i32, b: i32, index: i32) -> bool {
    // Existe-t-il n >= 0 tel que a*n + b == index ?
    // En i64 : `index - b` ne peut pas déborder même avec un `b` hostile.
    let (a, diff) = (i64::from(a), i64::from(index) - i64::from(b));
    if a == 0 {
        diff == 0
    } else {
        diff % a == 0 && diff / a >= 0
    }
}

/// Rang de `node` parmi ses frères de même nom, compté depuis le début
/// (`from_end` : depuis la fin), à partir de 1.
fn type_index(doc: &Document, node: NodeId, el: &ElementData, from_end: bool) -> i32 {
    let step = |n: &NodeId| {
        if from_end {
            next_element(doc, *n)
        } else {
            prev_element(doc, *n)
        }
    };
    let same = std::iter::successors(step(&node), step)
        .filter(|n| doc.element(*n).is_some_and(|other| other.name == el.name))
        .count();
    i32::try_from(same).unwrap_or(i32::MAX - 1) + 1
}

/// Vrai si un élément relié à `node` par `combinator` correspond à `selector`.
fn has_matches(
    combinator: Combinator,
    selector: &Selector,
    doc: &Document,
    node: NodeId,
    scope: Option<NodeId>,
) -> bool {
    let anchor = Some((combinator, node));
    let test = |candidate: NodeId| selector.matches_from(doc, candidate, scope, anchor);
    match combinator {
        // Le sujet est dans le sous-arbre de l'élément.
        Combinator::Child | Combinator::Descendant => doc.descendants(node).any(test),
        // Le sujet est un frère suivant, ou dans le sous-arbre de l'un d'eux.
        Combinator::NextSibling | Combinator::SubsequentSibling => {
            std::iter::successors(next_element(doc, node), |n| next_element(doc, *n))
                .any(|sibling| test(sibling) || doc.descendants(sibling).any(test))
        }
    }
}

fn compound_matches(
    c: &Compound,
    doc: &Document,
    node: NodeId,
    el: &ElementData,
    scope: Option<NodeId>,
    special: Special,
) -> bool {
    if let Some(tag) = &c.tag
        && !el.name.eq_ignore_ascii_case(tag)
    {
        return false;
    }
    if let Some(id) = &c.id
        && el.id() != Some(id.as_str())
    {
        return false;
    }
    if !c
        .classes
        .iter()
        .all(|class| el.classes().any(|x| x == class))
    {
        return false;
    }
    if !c.attrs.iter().all(|a| attr_matches(a, el)) {
        return false;
    }
    c.pseudos.iter().all(|p| match p {
        Pseudo::Root => parent_element(doc, node).is_none(),
        Pseudo::Empty => !doc
            .children(node)
            .any(|n| doc.element(n).is_some() || doc.text(n).is_some_and(|t| !t.is_empty())),
        Pseudo::FirstChild => prev_element(doc, node).is_none(),
        Pseudo::LastChild => next_element(doc, node).is_none(),
        Pseudo::OnlyChild => prev_element(doc, node).is_none() && next_element(doc, node).is_none(),
        Pseudo::NthChild(a, b) => {
            let index =
                std::iter::successors(prev_element(doc, node), |n| prev_element(doc, *n)).count();
            nth_matches(*a, *b, i32::try_from(index).unwrap_or(i32::MAX - 1) + 1)
        }
        Pseudo::NthLastChild(a, b) => {
            let index =
                std::iter::successors(next_element(doc, node), |n| next_element(doc, *n)).count();
            nth_matches(*a, *b, i32::try_from(index).unwrap_or(i32::MAX - 1) + 1)
        }
        Pseudo::FirstOfType => type_index(doc, node, el, false) == 1,
        Pseudo::LastOfType => type_index(doc, node, el, true) == 1,
        Pseudo::OnlyOfType => {
            type_index(doc, node, el, false) == 1 && type_index(doc, node, el, true) == 1
        }
        Pseudo::NthOfType(a, b) => nth_matches(*a, *b, type_index(doc, node, el, false)),
        Pseudo::NthLastOfType(a, b) => nth_matches(*a, *b, type_index(doc, node, el, true)),
        Pseudo::Link => matches!(el.name.as_str(), "a" | "area") && el.has_attr("href"),
        Pseudo::Focus => doc.focus() == Some(node),
        Pseudo::FocusWithin => doc
            .focus()
            .is_some_and(|focus| focus == node || doc.ancestors(focus).any(|a| a == node)),
        Pseudo::Checked => match el.name.as_str() {
            "input" => el.has_attr("checked"),
            "option" => el.has_attr("selected"),
            _ => false,
        },
        Pseudo::Disabled => is_disabled(doc, node, el),
        Pseudo::State(flag) => doc.has_state(node, *flag),
        Pseudo::Modal => doc.has_state(node, rutilium_dom::STATE_MODAL),
        Pseudo::PopoverOpen => doc.has_state(node, rutilium_dom::STATE_POPOVER_OPEN),
        Pseudo::Open => (el.is_html("dialog") || el.is_html("details")) && el.has_attr("open"),
        Pseudo::Validity(invalid) => match el.name.as_str() {
            _ if el.ns != rutilium_dom::Namespace::Html => false,
            "form" | "fieldset" => {
                let flawed = doc.descendants(node).any(|inner| {
                    doc.element(inner)
                        .is_some_and(|control| misses_value(doc, inner, control))
                });
                flawed == *invalid
            }
            "input" | "select" | "textarea" | "button" => {
                !is_disabled(doc, node, el) && misses_value(doc, node, el) == *invalid
            }
            _ => false,
        },
        Pseudo::Enabled => is_control(el) && !is_disabled(doc, node, el),
        Pseudo::Lang(ranges) => {
            let lang = std::iter::once(node)
                .chain(doc.ancestors(node))
                .find_map(|n| doc.element(n).and_then(|e| e.attr("lang")))
                .map(str::to_ascii_lowercase);
            lang.is_some_and(|lang| {
                ranges.iter().any(|range| {
                    let range = range.to_ascii_lowercase();
                    !range.is_empty()
                        && (lang == range
                            || lang
                                .strip_prefix(range.as_str())
                                .is_some_and(|rest| rest.starts_with('-')))
                })
            })
        }
        Pseudo::Dir(rtl) => {
            let found = std::iter::once(node)
                .chain(doc.ancestors(node))
                .find_map(|n| {
                    let dir = doc.element(n)?.attr("dir")?.to_ascii_lowercase();
                    matches!(dir.as_str(), "ltr" | "rtl").then_some(dir == "rtl")
                })
                .unwrap_or(false);
            found == *rtl
        }
        Pseudo::Required => is_control(el) && el.has_attr("required"),
        Pseudo::PlaceholderShown => {
            matches!(el.name.as_str(), "input" | "textarea")
                && el.has_attr("placeholder")
                && el.attr("value").is_none_or(str::is_empty)
                && !doc
                    .children(node)
                    .any(|n| doc.text(n).is_some_and(|t| !t.is_empty()))
        }
        Pseudo::Optional => is_control(el) && !el.has_attr("required"),
        Pseudo::ReadWrite => is_read_write(el),
        Pseudo::ReadOnly => !is_read_write(el),
        Pseudo::Scope => match scope {
            Some(scope) => scope == node,
            None => parent_element(doc, node).is_none(),
        },
        Pseudo::Always => true,
        Pseudo::Has(list) => list
            .iter()
            .any(|(combinator, s)| has_matches(*combinator, s, doc, node, scope)),
        Pseudo::Not(list) => !list.iter().any(|s| s.matches_in(doc, node, scope)),
        Pseudo::Is(list) | Pseudo::Where(list) => {
            list.iter().any(|s| s.matches_in(doc, node, scope))
        }
        Pseudo::Never => false,
        Pseudo::Host(list) => {
            special == Special::Host
                && (list.is_empty() || list.iter().any(|s| s.matches_in(doc, node, scope)))
        }
        Pseudo::Slotted(_) => special == Special::Slot,
    })
}

/// Vrai pour un champ ou une zone de texte que l'utilisateur peut modifier.
fn is_read_write(el: &rutilium_dom::ElementData) -> bool {
    (matches!(el.name.as_str(), "input" | "textarea")
        && !el.has_attr("readonly")
        && !el.has_attr("disabled"))
        || el.has_attr("contenteditable")
}

/// Vrai pour un contrôle de formulaire, qui peut être désactivé ou requis.
/// Contrôle requis laissé sans valeur (`valueMissing`), vu des attributs.
fn misses_value(doc: &Document, node: NodeId, el: &ElementData) -> bool {
    if el.ns != rutilium_dom::Namespace::Html
        || !el.has_attr("required")
        || is_disabled(doc, node, el)
    {
        return false;
    }
    match el.name.as_str() {
        "input" => {
            if el.has_attr("readonly") {
                return false;
            }
            let kind = el.attr("type").unwrap_or("text").to_ascii_lowercase();
            match kind.as_str() {
                "hidden" | "button" | "submit" | "reset" | "image" | "range" | "color" => false,
                "checkbox" | "radio" => !el.has_attr("checked"),
                _ => el.attr("value").is_none_or(str::is_empty),
            }
        }
        "textarea" => !el.has_attr("readonly") && doc.text_content(node).is_empty(),
        "select" => {
            let options: Vec<NodeId> = doc
                .descendants(node)
                .filter(|n| doc.element(*n).is_some_and(|e| e.is_html("option")))
                .collect();
            // L'option choisie : celle qui porte `selected`, sinon la première.
            let chosen = options
                .iter()
                .find(|n| doc.element(**n).is_some_and(|e| e.has_attr("selected")))
                .or_else(|| options.first());
            chosen.is_none_or(|option| {
                doc.element(*option)
                    .and_then(|e| e.attr("value"))
                    .map_or_else(
                        || doc.text_content(*option).trim().is_empty(),
                        str::is_empty,
                    )
            })
        }
        _ => false,
    }
}

/// Contrôle désactivé : par son attribut `disabled`, ou par un
/// `<fieldset disabled>` qui le contient hors de sa première légende.
fn is_disabled(doc: &Document, node: NodeId, el: &ElementData) -> bool {
    if !is_control(el) {
        return false;
    }
    if el.has_attr("disabled") {
        return true;
    }
    let mut child = node;
    for ancestor in doc.ancestors(node) {
        if doc
            .element(ancestor)
            .is_some_and(|e| e.is_html("fieldset") && e.has_attr("disabled"))
        {
            let legend = doc
                .children(ancestor)
                .find(|c| doc.element(*c).is_some_and(|e| e.is_html("legend")));
            if legend != Some(child) {
                return true;
            }
        }
        child = ancestor;
    }
    false
}

fn is_control(el: &rutilium_dom::ElementData) -> bool {
    matches!(
        el.name.as_str(),
        "input" | "button" | "select" | "textarea" | "fieldset" | "option" | "optgroup"
    )
}

fn compound_specificity(c: &Compound) -> u32 {
    let mut spec = 0u32;
    if c.id.is_some() {
        spec += 1 << 20;
    }
    let class_like = c.classes.len() + c.attrs.len();
    spec += u32::try_from(class_like).unwrap_or(0).min(1023) << 10;
    if c.tag.is_some() {
        spec += 1;
    }
    for p in &c.pseudos {
        spec += match p {
            Pseudo::Where(_) => 0,
            Pseudo::Not(list) | Pseudo::Is(list) => {
                list.iter().map(Selector::specificity).max().unwrap_or(0)
            }
            Pseudo::Has(list) => list.iter().map(|(_, s)| s.specificity()).max().unwrap_or(0),
            _ => 1 << 10,
        };
    }
    spec
}

/// Analyse une liste de sélecteurs séparés par des virgules. `None` si l'un
/// d'eux est invalide ou non pris en charge (la règle entière est alors écartée,
/// comme le veut le standard).
#[must_use]
pub fn parse_selector_list(tokens: &[Token]) -> Option<Vec<Selector>> {
    let parts = split_top_level(tokens, &Token::Comma);
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        out.push(parse_selector(trim(part))?);
    }
    Some(out)
}

fn parse_selector(tokens: &[Token]) -> Option<Selector> {
    if tokens.is_empty() {
        return None;
    }
    // Lecture de gauche à droite en (combinateur précédent, composé).
    let mut sequence: Vec<(Option<Combinator>, Compound)> = Vec::new();
    let mut i = 0;
    let mut pending: Option<Combinator> = None;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Whitespace => {
                if pending.is_none() && !sequence.is_empty() {
                    pending = Some(Combinator::Descendant);
                }
                i += 1;
            }
            Token::Delim(c @ ('>' | '+' | '~')) => {
                if sequence.is_empty() {
                    return None;
                }
                let combinator = match c {
                    '>' => Combinator::Child,
                    '+' => Combinator::NextSibling,
                    _ => Combinator::SubsequentSibling,
                };
                if matches!(pending, Some(p) if p != Combinator::Descendant) {
                    return None;
                }
                pending = Some(combinator);
                i += 1;
            }
            _ => {
                let (compound, next) = parse_compound(tokens, i)?;
                if !sequence.is_empty() && pending.is_none() {
                    return None;
                }
                sequence.push((pending.take(), compound));
                i = next;
            }
        }
    }
    if matches!(pending, Some(p) if p != Combinator::Descendant) {
        return None;
    }
    let mut specificity = 0u32;
    for (_, c) in &sequence {
        specificity = specificity.saturating_add(compound_specificity(c));
    }
    let (mut combinator, subject) = sequence.pop()?;
    // Un pseudo-élément ne peut que terminer le sélecteur ; il compte
    // comme un nom d'élément.
    if sequence.iter().any(|(_, c)| c.pseudo_element.is_some()) {
        return None;
    }
    let pseudo_element = subject.pseudo_element;
    if pseudo_element.is_some() {
        specificity = specificity.saturating_add(1);
    }
    let mut ancestors = Vec::with_capacity(sequence.len());
    while let Some((prev_combinator, compound)) = sequence.pop() {
        ancestors.push((combinator?, compound));
        combinator = prev_combinator;
    }
    Some(Selector {
        wanted: Wanted {
            own: names_of(std::iter::once(&subject)),
            parent: names_of_parent(&ancestors),
            above: names_above(&ancestors),
        },
        subject,
        ancestors,
        specificity,
        pseudo_element,
    })
}

fn parse_compound(tokens: &[Token], mut i: usize) -> Option<(Compound, usize)> {
    let mut c = Compound::default();
    let start = i;
    // Préfixe d'espace de noms universel : `*|nom` vaut `nom`, `*|*` vaut `*`.
    if let (Some(Token::Delim('*')), Some(Token::Delim('|'))) = (tokens.get(i), tokens.get(i + 1))
        && matches!(tokens.get(i + 2), Some(Token::Ident(_) | Token::Delim('*')))
    {
        i += 2;
    }
    match tokens.get(i) {
        Some(Token::Ident(name)) => {
            c.tag = Some(name.to_ascii_lowercase());
            i += 1;
        }
        Some(Token::Delim('*')) => i += 1,
        _ => {}
    }
    loop {
        match tokens.get(i) {
            Some(Token::Hash(id)) => {
                c.id = Some(id.clone());
                i += 1;
            }
            Some(Token::Delim('.')) => {
                let Some(Token::Ident(class)) = tokens.get(i + 1) else {
                    return None;
                };
                c.classes.push(class.clone());
                i += 2;
            }
            Some(Token::OpenBracket) => {
                let close = matching_close(tokens, i);
                c.attrs.push(parse_attr(trim(tokens.get(i + 1..close)?))?);
                i = close + 1;
            }
            Some(Token::Colon) => match tokens.get(i + 1) {
                Some(Token::Ident(name)) => {
                    let name = name.to_ascii_lowercase();
                    // Ancienne écriture, à un seul deux-points.
                    if let Some(which) = pseudo_element(&name) {
                        c.pseudo_element = Some(which);
                        i += 2;
                        break;
                    }
                    c.pseudos.push(simple_pseudo(&name)?);
                    i += 2;
                }
                Some(Token::Function(name)) => {
                    let close = matching_close(tokens, i + 1);
                    let args = trim(tokens.get(i + 2..close)?);
                    c.pseudos.push(functional_pseudo(name, args)?);
                    i = close + 1;
                }
                // `::before`, `::after` et `::slotted(...)` : les seuls
                // pseudo-éléments pris en charge.
                Some(Token::Colon) => {
                    if let Some(Token::Ident(name)) = tokens.get(i + 2) {
                        c.pseudo_element = Some(pseudo_element(&name.to_ascii_lowercase())?);
                        i += 3;
                        break;
                    }
                    let Some(Token::Function(name)) = tokens.get(i + 2) else {
                        return None;
                    };
                    if !name.eq_ignore_ascii_case("slotted") {
                        return None;
                    }
                    let close = matching_close(tokens, i + 2);
                    let args = trim(tokens.get(i + 3..close)?);
                    c.pseudos.push(Pseudo::Slotted(parse_selector_list(args)?));
                    i = close + 1;
                }
                // Autre `::pseudo-élément` : non pris en charge.
                _ => return None,
            },
            _ => break,
        }
    }
    // Most hold one name, and room for four.
    c.classes.shrink_to_fit();
    c.attrs.shrink_to_fit();
    c.pseudos.shrink_to_fit();
    if i == start { None } else { Some((c, i)) }
}

fn parse_attr(tokens: &[Token]) -> Option<AttrSelector> {
    // Préfixe d'espace de noms : `*|nom` (tous), `|nom` (aucun).
    let (any_namespace, tokens) = match tokens {
        [Token::Delim('*'), Token::Delim('|'), rest @ ..] => (true, rest),
        [Token::Delim('|'), rest @ ..] => (false, rest),
        _ => (false, tokens),
    };
    let Some(Token::Ident(written)) = tokens.first() else {
        return None;
    };
    let written = written.clone();
    let name = written.to_ascii_lowercase();
    let rest = trim(&tokens[1..]);
    if rest.is_empty() {
        return Some(AttrSelector {
            name,
            written,
            any_namespace,
            op: AttrOp::Exists,
            value: String::new(),
            case_insensitive: false,
        });
    }
    let (op, used) = match rest {
        [Token::Delim('='), ..] => (AttrOp::Equals, 1),
        [Token::Delim(c), Token::Delim('='), ..] => (
            match c {
                '~' => AttrOp::Includes,
                '|' => AttrOp::DashMatch,
                '^' => AttrOp::Prefix,
                '$' => AttrOp::Suffix,
                '*' => AttrOp::Substring,
                _ => return None,
            },
            2,
        ),
        _ => return None,
    };
    let rest = trim(&rest[used..]);
    let value = match rest.first()? {
        Token::Ident(v) | Token::Str(v) => v.clone(),
        _ => return None,
    };
    let case_insensitive = match trim(&rest[1..]) {
        [] => false,
        [Token::Ident(flag)] if flag.eq_ignore_ascii_case("i") => true,
        [Token::Ident(flag)] if flag.eq_ignore_ascii_case("s") => false,
        _ => return None,
    };
    Some(AttrSelector {
        name,
        written,
        any_namespace,
        op,
        value,
        case_insensitive,
    })
}

fn simple_pseudo(name: &str) -> Option<Pseudo> {
    Some(match name {
        "root" => Pseudo::Root,
        "empty" => Pseudo::Empty,
        "first-child" => Pseudo::FirstChild,
        "last-child" => Pseudo::LastChild,
        "only-child" => Pseudo::OnlyChild,
        "first-of-type" => Pseudo::FirstOfType,
        "last-of-type" => Pseudo::LastOfType,
        "only-of-type" => Pseudo::OnlyOfType,
        "optional" => Pseudo::Optional,
        "read-write" => Pseudo::ReadWrite,
        "read-only" => Pseudo::ReadOnly,
        "scope" => Pseudo::Scope,
        "defined" => Pseudo::Always,
        "host" => Pseudo::Host(Vec::new()),
        "link" | "any-link" => Pseudo::Link,
        "focus" => Pseudo::Focus,
        "focus-visible" => Pseudo::State(rutilium_dom::STATE_FOCUS_VISIBLE),
        "hover" => Pseudo::State(rutilium_dom::STATE_HOVER),
        "active" => Pseudo::State(rutilium_dom::STATE_ACTIVE),
        "target" => Pseudo::State(rutilium_dom::STATE_TARGET),
        "focus-within" => Pseudo::FocusWithin,
        "checked" => Pseudo::Checked,
        "disabled" => Pseudo::Disabled,
        "enabled" => Pseudo::Enabled,
        "required" => Pseudo::Required,
        "placeholder-shown" => Pseudo::PlaceholderShown,
        "modal" => Pseudo::Modal,
        "popover-open" => Pseudo::PopoverOpen,
        "open" => Pseudo::Open,
        "invalid" => Pseudo::Validity(true),
        "valid" => Pseudo::Validity(false),
        "visited" | "indeterminate" | "fullscreen" => Pseudo::Never,
        _ => return None,
    })
}

fn functional_pseudo(name: &str, args: &[Token]) -> Option<Pseudo> {
    Some(match name {
        "not" => Pseudo::Not(parse_selector_list(args)?),
        "lang" => {
            let ranges: Vec<String> = split_top_level(args, &Token::Comma)
                .into_iter()
                .map(|part| match trim(part) {
                    [Token::Ident(range) | Token::Str(range)] => Some(range.clone()),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            if ranges.is_empty() {
                return None;
            }
            Pseudo::Lang(ranges)
        }
        "dir" => match args {
            [Token::Ident(dir)] if dir.eq_ignore_ascii_case("ltr") => Pseudo::Dir(false),
            [Token::Ident(dir)] if dir.eq_ignore_ascii_case("rtl") => Pseudo::Dir(true),
            [Token::Ident(_)] => Pseudo::Never,
            _ => return None,
        },
        "is" | "matches" | "-webkit-any" => Pseudo::Is(parse_selector_list(args)?),
        "where" => Pseudo::Where(parse_selector_list(args)?),
        "nth-child" => {
            let (a, b) = parse_nth(args)?;
            Pseudo::NthChild(a, b)
        }
        "nth-last-child" => {
            let (a, b) = parse_nth(args)?;
            Pseudo::NthLastChild(a, b)
        }
        "nth-of-type" => {
            let (a, b) = parse_nth(args)?;
            Pseudo::NthOfType(a, b)
        }
        "nth-last-of-type" => {
            let (a, b) = parse_nth(args)?;
            Pseudo::NthLastOfType(a, b)
        }
        "has" => Pseudo::Has(parse_relative_list(args)?),
        "host" => Pseudo::Host(parse_selector_list(args)?),
        _ => return None,
    })
}

/// Analyse les sélecteurs relatifs de `:has()` : chacun peut commencer par
/// un combinateur (`> img`, `+ p`) ; à défaut, c'est un descendant.
fn parse_relative_list(tokens: &[Token]) -> Option<Vec<(Combinator, Selector)>> {
    let parts = split_top_level(tokens, &Token::Comma);
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let part = trim(part);
        let (combinator, rest) = match part.split_first() {
            Some((Token::Delim('>'), rest)) => (Combinator::Child, rest),
            Some((Token::Delim('+'), rest)) => (Combinator::NextSibling, rest),
            Some((Token::Delim('~'), rest)) => (Combinator::SubsequentSibling, rest),
            _ => (Combinator::Descendant, part),
        };
        out.push((combinator, parse_selector(trim(rest))?));
    }
    Some(out)
}

/// Analyse la micro-syntaxe `an+b`.
fn parse_nth(tokens: &[Token]) -> Option<(i32, i32)> {
    let mut text = String::new();
    for t in tokens {
        match t {
            Token::Whitespace => {}
            Token::Ident(s) => text.push_str(&s.to_ascii_lowercase()),
            Token::Number(v) => text.push_str(&format!("{v:+}")),
            Token::Dimension(v, unit) => text.push_str(&format!("{v:+}{unit}")),
            Token::Delim(c @ ('+' | '-')) => text.push(*c),
            _ => return None,
        }
    }
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let signed_int = |s: &str, empty_value: i32| -> Option<i32> {
        let mut negative = false;
        let mut digits = s;
        while let Some(rest) = digits.strip_prefix(['+', '-']) {
            if digits.starts_with('-') {
                negative = !negative;
            }
            digits = rest;
        }
        let value = if digits.is_empty() {
            empty_value
        } else {
            digits.parse::<i32>().ok()?
        };
        Some(if negative {
            value.checked_neg()?
        } else {
            value
        })
    };
    match text.split_once('n') {
        Some((a, b)) => Some((signed_int(a, 1)?, signed_int(b, 0)?)),
        None if text.is_empty() => None,
        None => Some((0, signed_int(&text, 0)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokenize;

    fn sel(s: &str) -> Option<Vec<Selector>> {
        parse_selector_list(&tokenize(s))
    }

    fn first_match(html: &str, selector: &str) -> Vec<String> {
        let doc = rutilium_html::parse_document(html);
        let list = sel(selector).expect("sélecteur valide");
        doc.descendants(doc.root())
            .filter(|n| list.iter().any(|s| s.matches(&doc, *n)))
            .filter_map(|n| {
                let e = doc.element(n)?;
                Some(format!(
                    "{}{}",
                    e.name,
                    e.id().map(|i| format!("#{i}")).unwrap_or_default()
                ))
            })
            .collect()
    }

    #[test]
    fn type_and_relational_pseudo_classes() {
        let html =
            "<div id=d><p id=a></p><span id=s></span><p id=b><img id=i></p><p id=c></p></div>";
        assert_eq!(first_match(html, "p:first-of-type"), ["p#a"]);
        assert_eq!(first_match(html, "p:last-of-type"), ["p#c"]);
        assert_eq!(first_match(html, "div > :only-of-type"), ["span#s"]);
        assert_eq!(first_match(html, "p:nth-of-type(2)"), ["p#b"]);
        assert_eq!(first_match(html, "p:nth-last-of-type(odd)"), ["p#a", "p#c"]);
        assert_eq!(first_match(html, "p:has(img)"), ["p#b"]);
        assert_eq!(first_match(html, ":has(> img)"), ["p#b"]);
        assert_eq!(first_match(html, "p:has(+ span)"), ["p#a"]);
        assert_eq!(first_match(html, "p:has(~ p img)"), ["p#a"]);
        assert_eq!(first_match(html, "p:not(:has(img)):has(~ span)"), ["p#a"]);
        assert_eq!(first_match(html, "div:has(> span, > b)"), ["div#d"]);
        assert_eq!(first_match(html, ":scope > body > div"), ["div#d"]);
        // Avec un élément de référence, `:scope` ne désigne que lui.
        let doc = rutilium_html::parse_document(html);
        let list = sel(":scope > p").expect("valide");
        let div = doc
            .descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|e| e.id() == Some("d")))
            .expect("div");
        let found = doc
            .descendants(div)
            .filter(|n| list.iter().any(|s| s.matches_in(&doc, *n, Some(div))))
            .count();
        assert_eq!(found, 3);
        assert_eq!(first_match(html, ":scope > p"), Vec::<String>::new());
    }

    #[test]
    fn specificity() {
        let spec = |s: &str| sel(s).expect("valide")[0].specificity();
        assert_eq!(spec("*"), 0);
        assert_eq!(spec("li"), 1);
        assert_eq!(spec("ul li"), 2);
        assert_eq!(spec("ul ol+li"), 3);
        assert_eq!(spec("h1 + *[rel=up]"), (1 << 10) + 1);
        assert_eq!(spec("li.red.level"), (2 << 10) + 1);
        assert_eq!(spec("#x34y"), 1 << 20);
        assert_eq!(spec("#s12:not(foo)"), (1 << 20) + 1);
        assert_eq!(spec(":where(#a) b"), 1);
    }

    #[test]
    fn invalid_selectors_are_rejected() {
        for s in [
            "",
            "a >",
            "> a",
            "a,,b",
            "a::marker",
            "a::before b",
            "a::before::after",
            "a:unknown",
            ".",
            "[=x]",
            "a > > b",
        ] {
            assert!(sel(s).is_none(), "{s:?} devrait être rejeté");
        }
    }

    #[test]
    fn matching() {
        let html = "<div id=a class='x y'><p id=b>1</p><p id=c lang=fr-CA>2</p><span id=d></span></div><p id=e>";
        assert_eq!(first_match(html, "div p"), ["p#b", "p#c"]);
        assert_eq!(first_match(html, "body > p"), ["p#e"]);
        assert_eq!(first_match(html, ".x.y > :first-child"), ["p#b"]);
        assert_eq!(first_match(html, "p + p"), ["p#c"]);
        assert_eq!(first_match(html, "p ~ span, [lang|=fr]"), ["p#c", "span#d"]);
        assert_eq!(first_match(html, "div :nth-child(2n+1)"), ["p#b", "span#d"]);
        assert_eq!(
            first_match(html, "div > :nth-of-type(1)"),
            first_match(html, "div > :first-of-type")
        );
        assert_eq!(
            first_match(html, "div :nth-last-child(-n+2)"),
            ["p#c", "span#d"]
        );
        assert_eq!(first_match(html, "p:not(#b, #e)"), ["p#c"]);
        assert_eq!(first_match(html, "span:empty, :root"), ["html", "span#d"]);
        assert_eq!(first_match(html, "p:hover"), Vec::<String>::new());
    }

    /// A rule put aside for the names of an element, of its parent or of its
    /// ancestors must be one that does not match it.
    #[test]
    fn names_around_never_put_a_match_aside() {
        const PARTS: [&str; 21] = [
            "div",
            "LI",
            "svg",
            "foreignObject",
            ".a",
            ".B",
            "#i",
            "[data-X]",
            "[*|href]",
            "[xlink\\:href]",
            "[class~=a]",
            "*",
            ":is(.a, .c)",
            ":not(.a)",
            ":host",
            ":host(.h)",
            "section:host",
            ":first-child",
            "p.c",
            ".a.c#i[title]",
            "span.a.c[title][data-x]#i",
        ];
        const PAGE: &str = "<div class='a c' id=i title=t data-x><ul><li class=a><p class=c>x</p>
            <span class='a c' title data-x id=i><b>y</b><i class=B>z</i></span></li><li><p>w</p></li></ul>
            <svg xlink:href=u data-X><g class=a><foreignObject><p class='a B'>v</p></foreignObject></g></svg>
            <section class=h><p class=a><b>s</b></p><div class=a><p><slot></slot></p></div>
            <p class=c>t</p></section></div>";
        let mut doc = rutilium_html::parse_document(PAGE);
        // The last two children of the section make its shadow tree.
        let host = doc
            .descendants(doc.root())
            .find(|n| doc.element(*n).is_some_and(|el| el.name == "section"))
            .expect("a section");
        let inner: Vec<NodeId> = doc.children(host).skip(1).collect();
        let shadow = doc.attach_shadow(host, true).expect("no shadow tree yet");
        for node in inner {
            doc.append_child(shadow, node);
        }
        let own = |node: Option<NodeId>| {
            let mut names = Names::NONE;
            if let Some(el) = node.and_then(|node| doc.element(node)) {
                names.add(el);
            }
            names
        };
        let mut names: Vec<(NodeId, Around)> = Vec::new();
        for root in std::iter::once(doc.root()).chain(doc.shadow_root_list()) {
            for node in doc.descendants(root).filter(|n| doc.element(*n).is_some()) {
                let mut above = Names::NONE;
                let parents =
                    std::iter::successors(parent_element(&doc, node), |n| parent_element(&doc, *n));
                parents
                    .filter_map(|n| doc.element(n))
                    .for_each(|el| above.add(el));
                let around = Around {
                    own: own(Some(node)),
                    parent: own(parent_element(&doc, node)),
                    above,
                };
                names.push((node, around));
            }
        }
        let (mut matched, mut aside, mut hosts) = (0, 0, 0);
        for first in PARTS {
            for second in PARTS {
                for third in PARTS {
                    for (one, two) in [(" ", " "), (" > ", " "), (" ", " + "), (" ~ ", " > ")] {
                        let text = format!("{first}{one}{second}{two}{third}");
                        let Some(list) = sel(&text) else {
                            continue;
                        };
                        for (node, around) in &names {
                            let matches = list[0].matches(&doc, *node);
                            let possible = list[0].wanted().can_be(around);
                            assert!(possible || !matches, "{text} on {node:?}");
                            matched += u32::from(matches);
                            hosts += u32::from(matches && first == "section:host");
                            aside += u32::from(!possible);
                        }
                    }
                }
            }
        }
        assert!(matched > 1000 && hosts > 0, "{matched} {hosts}");
        assert!(aside > 100_000, "{aside}");
    }

    #[test]
    fn nth_syntax() {
        let nth = |s: &str| parse_nth(&tokenize(s));
        assert_eq!(nth("odd"), Some((2, 1)));
        assert_eq!(nth("3"), Some((0, 3)));
        assert_eq!(nth("n"), Some((1, 0)));
        assert_eq!(nth("-n + 3"), Some((-1, 3)));
        assert_eq!(nth("2n - 1"), Some((2, -1)));
        assert_eq!(nth("2n-1"), Some((2, -1)));
        assert_eq!(nth("x"), None);
    }
}
