//! Arbre DOM de Rutilium.
//!
//! Le document possède tous ses nœuds dans une arène (`Vec<Node>`) ; les liens
//! parent / enfants / frères sont des [`NodeId`]. Ce choix évite les cycles de
//! `Rc<RefCell<_>>`, garde les nœuds contigus en mémoire et rend l'arbre
//! trivialement `Send`.
//!
//! INVARIANT : tout `NodeId` stocké dans un nœud d'un [`Document`] est un index
//! valide de l'arène de ce même document. Les nœuds ne sont jamais retirés de
//! l'arène (seulement détachés de l'arbre), donc un `NodeId` émis par un
//! document reste valide pendant toute la vie de celui-ci.

use std::fmt;
use std::sync::Arc;

use table::{NodeSet, NodeTable};

/// Identifiant d'un nœud dans l'arène de son [`Document`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u32);

impl NodeId {
    /// Index du nœud dans l'arène.
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

mod attr_ops;
mod attrs;
mod changes;
mod details;
mod node_ops;
mod range_ops;
mod ranges;
mod reactions;
mod sweep;
mod table;
mod tree;

pub use attr_ops::{
    NameKind, QualifiedName, is_valid_attribute_local_name, is_valid_element_local_name,
    is_valid_namespace_prefix,
};
pub use attrs::{AttrData, HTML_NS, MATHML_NS, SVG_NS, XML_NS, XMLNS_NS};
pub use changes::{Change, OldValue};
pub use details::Toggled;
pub use node_ops::{
    EventPathStep, POSITION_CONTAINED_BY, POSITION_CONTAINS, POSITION_DISCONNECTED,
    POSITION_FOLLOWING, POSITION_IMPLEMENTATION_SPECIFIC, POSITION_PRECEDING, is_xml_name,
};
pub use range_ops::BoundaryEdge;
pub use ranges::{Boundary, IteratorState, LiveRange};
pub use reactions::{CustomDefinition, LifecycleCallbacks, Reaction};
pub use tree::{DomError, DomErrorKind};

/// État d'élément : boîte de dialogue ouverte par `showModal()` (`:modal`).
pub const STATE_MODAL: u8 = 1;
/// État d'élément : popover affiché (`:popover-open`).
pub const STATE_POPOVER_OPEN: u8 = 2;
/// État d'élément : liste déroulante (`<select>`) déroulée.
pub const STATE_SELECT_OPEN: u8 = 4;
/// The pointer is on the element, or on something inside it (`:hover`).
pub const STATE_HOVER: u8 = 8;
/// The element, or something inside it, is being pressed (`:active`).
pub const STATE_ACTIVE: u8 = 16;
/// The address of the page names the element (`:target`).
pub const STATE_TARGET: u8 = 32;
/// The element has the focus and is to show it (`:focus-visible`).
pub const STATE_FOCUS_VISIBLE: u8 = 64;
/// The states that only act through the selectors that name them.
pub const STYLE_STATES: [u8; 4] = [STATE_HOVER, STATE_ACTIVE, STATE_TARGET, STATE_FOCUS_VISIBLE];

/// Espace de noms d'un élément.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Namespace {
    /// `http://www.w3.org/1999/xhtml`
    Html,
    /// `http://www.w3.org/2000/svg`
    Svg,
    /// `http://www.w3.org/1998/Math/MathML`
    MathMl,
    /// Aucun espace de noms.
    None,
    /// `http://www.w3.org/XML/1998/namespace`
    Xml,
    /// `http://www.w3.org/2000/xmlns/`
    Xmlns,
    /// Autre espace de noms : rang dans la table du document (voir
    /// [`Document::namespace_uri`]).
    Other(u32),
}

/// Un attribut d'élément.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    /// Nom qualifié (en minuscules pour les éléments HTML).
    pub name: String,
    /// Valeur.
    pub value: String,
    /// Espace de noms ; [`Namespace::None`] pour un attribut ordinaire.
    pub ns: Namespace,
    /// Préfixe d'espace de noms, début du nom qualifié.
    pub prefix: Option<String>,
    /// Nœud `Attr` qui désigne cet attribut, si un script en a demandé un.
    pub node: Option<NodeId>,
}

impl Attribute {
    /// Attribut ordinaire, sans espace de noms.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            ns: Namespace::None,
            prefix: None,
            node: None,
        }
    }

    /// Nom local : le nom qualifié sans son préfixe.
    #[must_use]
    pub fn local(&self) -> &str {
        match &self.prefix {
            Some(prefix) => self.name.get(prefix.len() + 1..).unwrap_or(&self.name),
            None => &self.name,
        }
    }
}

/// Données propres à un élément.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementData {
    /// Nom local (`div`, `p`, …).
    pub name: String,
    /// Espace de noms.
    pub ns: Namespace,
    /// Préfixe d'espace de noms (`svg` dans `svg:rect`).
    pub prefix: Option<String>,
    /// Attributs, dans l'ordre du source, sans doublon de nom.
    pub attrs: Vec<Attribute>,
}

impl ElementData {
    /// Valeur de l'attribut `name`, s'il existe.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str())
    }

    /// Vrai si l'attribut `name` est présent.
    #[must_use]
    pub fn has_attr(&self, name: &str) -> bool {
        self.attrs.iter().any(|a| a.name == name)
    }

    /// Valeur de l'attribut `id`.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.attr("id")
    }

    /// Itère sur les classes de l'attribut `class`.
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr("class").unwrap_or("").split_ascii_whitespace()
    }

    /// Nom qualifié : `préfixe:nom`, ou le nom local seul.
    #[must_use]
    pub fn qualified(&self) -> std::borrow::Cow<'_, str> {
        match &self.prefix {
            Some(prefix) => std::borrow::Cow::Owned(format!("{prefix}:{}", self.name)),
            None => std::borrow::Cow::Borrowed(&self.name),
        }
    }

    /// Vrai si l'élément est l'élément HTML `name`.
    #[must_use]
    pub fn is_html(&self, name: &str) -> bool {
        self.ns == Namespace::Html && self.name == name
    }
}

/// Contenu d'un nœud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeData {
    /// Racine du document.
    Document,
    /// `<!DOCTYPE …>`
    Doctype {
        /// Nom du type de document.
        name: String,
        /// Identifiant public.
        public_id: String,
        /// Identifiant système.
        system_id: String,
    },
    /// Element. Shared by the copies of the document: one is made for each
    /// layout that has generated content.
    Element(Arc<ElementData>),
    /// Fragment de document : conteneur détaché dont les enfants prennent la
    /// place quand on l'insère dans un autre nœud.
    Fragment,
    /// Nœud texte.
    Text(String),
    /// Commentaire.
    Comment(String),
    /// Section CDATA (documents XML seulement).
    CData(String),
    /// Instruction de traitement (`<?cible données?>`).
    ProcessingInstruction {
        /// Cible de l'instruction.
        target: String,
        /// Données.
        data: String,
    },
    /// Nœud d'attribut, créé à la demande d'un script.
    Attr(AttrData),
}

/// Un nœud de l'arbre et ses liens.
#[derive(Clone, Debug)]
pub struct Node {
    /// Parent, `None` pour la racine ou un nœud détaché.
    pub parent: Option<NodeId>,
    /// Premier enfant.
    pub first_child: Option<NodeId>,
    /// Dernier enfant.
    pub last_child: Option<NodeId>,
    /// Frère précédent.
    pub prev_sibling: Option<NodeId>,
    /// Frère suivant.
    pub next_sibling: Option<NodeId>,
    /// Document auquel le nœud appartient (« node document ») ; un nœud
    /// document est son propre propriétaire.
    pub owner: NodeId,
    /// Contenu.
    pub data: NodeData,
}

/// Mode de compatibilité du document (déterminé par le DOCTYPE).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum QuirksMode {
    /// Mode standard.
    #[default]
    NoQuirks,
    /// Mode quasi standard.
    LimitedQuirks,
    /// Mode de compatibilité.
    Quirks,
}

/// Un document et l'arène de ses nœuds.
#[derive(Clone, Debug)]
pub struct Document {
    nodes: Vec<Node>,
    /// Mode de compatibilité.
    pub quirks_mode: QuirksMode,
    /// Journal des modifications, tenu seulement quand des observateurs de
    /// mutation l'ont demandé (voir [`Document::record_mutations`]). Chaque
    /// modification est accompagnée du nœud touché et de ses ancêtres à cet
    /// instant : un nœud détaché ensuite reste attribué à son ancien arbre.
    mutations: Option<Vec<(Mutation, Vec<NodeId>)>>,
    /// Groupe de chaque entrée du journal (0 : hors groupe), en parallèle.
    groups: Vec<u32>,
    /// Groupe en cours (0 : aucun) et dernier numéro attribué.
    group: u32,
    last_group: u32,
    /// Plages vivantes (`Range`) créées par les scripts.
    ranges: Vec<LiveRange>,
    /// Itérateurs (`NodeIterator`) créés par les scripts.
    iterators: Vec<IteratorState>,
    /// Adresses des espaces de noms [`Namespace::Other`].
    namespaces: Vec<String>,
    /// Documents XML de l'arène ; tout autre document est un document HTML.
    xml_documents: std::collections::HashSet<NodeId>,
    /// Éléments personnalisés et files de réactions.
    custom: reactions::CustomElements,
    /// See [`Document::take_toggled`].
    toggled: Vec<details::Toggled>,
    /// Texte des feuilles de style qu'un script a modifiées par le CSSOM
    /// (`insertRule`…), par élément `<style>` : le texte de l'élément au
    /// moment de la modification, et le CSS qui le remplace.
    sheet_texts: NodeTable<(String, String)>,
    /// Number of the sheet that scripts hold for a `<style>` or `<link>`
    /// element: see [`Document::sheet_number`].
    sheet_numbers: NodeTable<u64>,
    last_sheet: u64,
    /// Compteur de modifications (voir [`Document::version`]).
    version: u64,
    /// How many steps of `version` came from a change of a `data-*` or
    /// `aria-*` attribute, which alters rendering only when a style sheet
    /// names that attribute.
    quiet_changes: u64,
    /// Those attributes, each with the version its last change gave the
    /// document. Bounded to [`MAX_QUIET_NAMES`] names: the one changed
    /// longest ago leaves when room is needed.
    quiet_names: Vec<(String, u64)>,
    /// Version of the latest change whose name was dropped from
    /// `quiet_names`: what changed at or before it is no longer known.
    quiet_floor: u64,
    /// The latest changes (see [`Document::changes_since`]).
    changes: changes::ChangeLog,
    /// Élément qui a le focus, s'il y en a un.
    focus: Option<NodeId>,
    /// Position du curseur dans la valeur du champ de texte qui a le focus,
    /// en octets.
    caret: usize,
    /// Autre bout de la sélection dans cette valeur, en octets ; égal à
    /// `caret` quand rien n'est sélectionné.
    anchor: usize,
    /// Racine de l'arbre fantôme de chaque élément hôte.
    shadow_roots: NodeTable<NodeId>,
    /// Hôte de chaque racine fantôme, et si elle est ouverte (`mode: "open"`).
    /// INVARIANT : l'inverse exact de `shadow_roots`.
    shadow_hosts: NodeTable<(NodeId, bool)>,
    /// The `<template>` of each fragment that holds the content of one.
    template_hosts: NodeTable<NodeId>,
    /// États d'élément que le style voit (`:modal`, `:popover-open`) :
    /// voir [`STATE_MODAL`] et [`STATE_POPOVER_OPEN`].
    states: NodeTable<u8>,
    /// Nœuds libérés (voir [`Document::free_detached`]) : leur emplacement
    /// ne porte plus qu'une coquille vide.
    freed: NodeSet,
    /// Nœuds retenus de l'extérieur, par détenteur (voir
    /// [`Document::hold_nodes`]).
    holds: std::collections::HashMap<u64, Vec<NodeId>>,
}

/// Modification du document, consignée pour les observateurs de mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mutation {
    /// L'attribut `name` de `target` a changé ; `old` est son ancienne valeur.
    Attribute {
        /// Élément modifié.
        target: NodeId,
        /// Nom local de l'attribut.
        name: String,
        /// Espace de noms de l'attribut.
        ns: Namespace,
        /// Valeur précédente, `None` si l'attribut n'existait pas.
        old: Option<String>,
    },
    /// Le texte de `target` (nœud texte ou commentaire) a changé.
    Text {
        /// Nœud modifié.
        target: NodeId,
        /// Texte précédent.
        old: String,
    },
    /// Les enfants de `parent` ont changé : `added` ont été insérés et
    /// `removed` retirés, entre `previous` et `next`. Les changements d'une
    /// même opération (voir [`Document::begin_group`]) sont réunis.
    Children {
        /// Parent dont la liste d'enfants a changé.
        parent: NodeId,
        /// Nœuds insérés, dans l'ordre.
        added: Vec<NodeId>,
        /// Nœuds retirés, dans l'ordre.
        removed: Vec<NodeId>,
        /// Frère qui précède la zone modifiée.
        previous: Option<NodeId>,
        /// Frère qui suit la zone modifiée.
        next: Option<NodeId>,
    },
}

/// Nombre maximal de modifications gardées dans le journal entre deux relevés.
const MAX_MUTATIONS: usize = 100_000;

/// Most `data-*` and `aria-*` attribute names whose latest change is
/// remembered at a time.
const MAX_QUIET_NAMES: usize = 64;

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// Crée un document vide (seulement le nœud racine).
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: vec![Node {
                parent: None,
                first_child: None,
                last_child: None,
                prev_sibling: None,
                next_sibling: None,
                owner: NodeId(0),
                data: NodeData::Document,
            }],
            quirks_mode: QuirksMode::NoQuirks,
            mutations: None,
            groups: Vec::new(),
            group: 0,
            last_group: 0,
            ranges: Vec::new(),
            iterators: Vec::new(),
            namespaces: Vec::new(),
            xml_documents: std::collections::HashSet::new(),
            custom: reactions::CustomElements::default(),
            toggled: Vec::new(),
            sheet_texts: NodeTable::default(),
            sheet_numbers: NodeTable::default(),
            last_sheet: 0,
            version: 0,
            quiet_changes: 0,
            quiet_names: Vec::new(),
            quiet_floor: 0,
            changes: changes::ChangeLog::default(),
            focus: None,
            caret: 0,
            anchor: 0,
            shadow_roots: NodeTable::default(),
            shadow_hosts: NodeTable::default(),
            template_hosts: NodeTable::default(),
            states: NodeTable::default(),
            freed: NodeSet::default(),
            holds: std::collections::HashMap::new(),
        }
    }

    /// Nœud racine du document.
    #[must_use]
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// Identifiant du nœud d'index `index` dans l'arène, s'il existe et
    /// n'a pas été libéré.
    #[must_use]
    pub fn id_from_index(&self, index: usize) -> Option<NodeId> {
        (index < self.nodes.len())
            .then(|| u32::try_from(index).ok().map(NodeId))
            .flatten()
            .filter(|id| !self.freed.contains(id))
    }

    /// Nombre de nœuds dans l'arène (attachés ou non).
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Toujours faux : un document contient au moins sa racine.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Accès à un nœud.
    ///
    /// # Panics
    /// Si `id` provient d'un autre document plus grand (violation de l'invariant du module).
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.index()]
    }

    /// Données d'élément du nœud, si c'en est un.
    #[must_use]
    pub fn element(&self, id: NodeId) -> Option<&ElementData> {
        match &self.node(id).data {
            NodeData::Element(e) => Some(e),
            _ => None,
        }
    }

    /// Données d'élément modifiables.
    pub fn element_mut(&mut self, id: NodeId) -> Option<&mut ElementData> {
        match &mut self.node_mut(id).data {
            NodeData::Element(e) => Some(Arc::make_mut(e)),
            _ => None,
        }
    }

    /// Texte du nœud, si c'est un nœud texte.
    #[must_use]
    pub fn text(&self, id: NodeId) -> Option<&str> {
        match &self.node(id).data {
            NodeData::Text(t) => Some(t),
            _ => None,
        }
    }

    fn push(&mut self, data: NodeData) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("moins de 2^32 nœuds par document"));
        self.nodes.push(Node {
            parent: None,
            first_child: None,
            last_child: None,
            prev_sibling: None,
            next_sibling: None,
            owner: NodeId(0),
            data,
        });
        self.details_after_creation(id);
        id
    }

    /// Crée un document supplémentaire, vide et détaché, dans la même arène
    /// (`document.implementation.createHTMLDocument()`, `new Document()`).
    pub fn create_document(&mut self) -> NodeId {
        let id = self.push(NodeData::Document);
        self.node_mut(id).owner = id;
        id
    }

    /// Document auquel `id` appartient ; un document se rend lui-même.
    #[must_use]
    pub fn owner(&self, id: NodeId) -> NodeId {
        self.node(id).owner
    }

    /// Vrai si `id` est un nœud document.
    #[must_use]
    pub fn is_document(&self, id: NodeId) -> bool {
        matches!(self.node(id).data, NodeData::Document)
    }

    /// Fait de `owner` le document de `id` et de tout son sous-arbre
    /// (« adopt »). Sans effet sur un nœud document.
    pub fn set_owner(&mut self, id: NodeId, owner: NodeId) {
        if self.is_document(id) || self.node(id).owner == owner {
            return;
        }
        let mut moved: Vec<NodeId> = std::iter::once(id).chain(self.descendants(id)).collect();
        let handles: Vec<NodeId> = moved
            .iter()
            .filter_map(|n| self.element(*n))
            .flat_map(|e| e.attrs.iter().filter_map(|a| a.node))
            .collect();
        let previous = self.node(id).owner;
        self.reactions_after_adoption(&moved, previous, owner);
        moved.extend(handles);
        for node in moved {
            self.node_mut(node).owner = owner;
        }
    }

    /// Copie le nœud `id` — avec son sous-arbre si `deep` — dans le document
    /// `owner` ; renvoie la copie, détachée. Les copies ne sont pas
    /// consignées au journal des mutations.
    pub fn clone_subtree(&mut self, id: NodeId, deep: bool, owner: NodeId) -> NodeId {
        let journal = self.mutations.take();
        let root = self.push(self.copied_data(id));
        if self.is_document(root) {
            self.node_mut(root).owner = root;
        } else {
            self.node_mut(root).owner = owner;
        }
        let inner = if self.is_document(root) { root } else { owner };
        if deep {
            // Parcours itératif : (nœud source, parent de la copie).
            let mut pending: Vec<(NodeId, NodeId)> = self.children(id).map(|c| (c, root)).collect();
            pending.reverse();
            while let Some((src, parent)) = pending.pop() {
                let copy = self.push(self.copied_data(src));
                self.node_mut(copy).owner = inner;
                self.append_child(parent, copy);
                let before = pending.len();
                pending.extend(self.children(src).map(|c| (c, copy)));
                pending[before..].reverse();
            }
        }
        self.mutations = journal;
        self.reactions_after_copy(root);
        root
    }

    /// Contenu d'une copie de `id` : les attributs perdent leur nœud `Attr`,
    /// et un nœud d'attribut copié est détaché, avec sa valeur du moment.
    fn copied_data(&self, id: NodeId) -> NodeData {
        let mut data = self.node(id).data.clone();
        match &mut data {
            NodeData::Element(element) => {
                for attribute in &mut Arc::make_mut(element).attrs {
                    attribute.node = None;
                }
            }
            NodeData::Attr(attr) => {
                attr.value = self.attr_value(id).unwrap_or("").to_owned();
                attr.element = None;
            }
            _ => {}
        }
        data
    }

    /// Vrai si le journal tient des modifications pas encore relevées.
    #[must_use]
    pub fn has_mutations(&self) -> bool {
        self.mutations.as_ref().is_some_and(|log| !log.is_empty())
    }

    /// Tient (ou cesse de tenir) le journal des modifications.
    pub fn record_mutations(&mut self, enabled: bool) {
        if enabled {
            self.mutations.get_or_insert_with(Vec::new);
        } else {
            self.mutations = None;
        }
    }

    /// Rend les modifications consignées depuis le dernier relevé, chacune
    /// avec le nœud touché suivi de ses ancêtres au moment où elle a eu lieu.
    pub fn take_mutations(&mut self) -> Vec<(Mutation, Vec<NodeId>)> {
        self.groups.clear();
        self.mutations
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Ouvre un groupe : jusqu'à [`Document::end_group`], les insertions et
    /// retraits d'enfants d'un même parent forment une seule entrée du
    /// journal (un seul `MutationRecord`). Sans effet si un groupe est déjà
    /// ouvert ; renvoie `true` si c'est cet appel qui l'a ouvert.
    pub fn begin_group(&mut self) -> bool {
        if self.group != 0 {
            return false;
        }
        self.last_group = self.last_group.wrapping_add(1).max(1);
        self.group = self.last_group;
        true
    }

    /// Ferme le groupe ouvert par [`Document::begin_group`].
    pub fn end_group(&mut self) {
        self.group = 0;
    }

    /// Élément qui a le focus (`document.activeElement`, quand ce n'est pas
    /// `<body>`).
    #[must_use]
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    /// Donne le focus à `node`, ou le retire ; le curseur va à `caret`. Le
    /// style dépend du focus (`:focus`) : la version du document avance.
    pub fn set_focus(&mut self, node: Option<NodeId>, caret: usize) {
        self.set_field_selection(node, caret, caret);
    }

    /// Donne le focus à `node` et y sélectionne le texte compris entre
    /// `anchor` et `caret`, où se tient le curseur.
    pub fn set_field_selection(&mut self, node: Option<NodeId>, anchor: usize, caret: usize) {
        if self.focus != node || self.caret != caret || self.anchor != anchor {
            let before = std::mem::replace(&mut self.focus, node);
            self.caret = caret;
            self.anchor = anchor;
            for node in before
                .filter(|old| Some(*old) != node)
                .into_iter()
                .chain(node)
            {
                self.note(Change::State(node));
            }
        }
    }

    /// Autre bout de la sélection dans la valeur du champ qui a le focus,
    /// en octets ; égal à [`Document::caret`] quand rien n'est sélectionné.
    #[must_use]
    pub fn selection_anchor(&self) -> usize {
        self.anchor
    }

    /// Position du curseur dans la valeur du champ qui a le focus, en
    /// octets ; à ramener sur une frontière de caractère avant usage.
    #[must_use]
    pub fn caret(&self) -> usize {
        self.caret
    }

    // ---- Arbres fantômes (Shadow DOM) ------------------------------------------------------

    /// Attache un arbre fantôme à l'élément `host` et renvoie sa racine, un
    /// fragment qui n'est l'enfant de personne : `ancestors` et `descendants`
    /// ne passent pas d'un arbre à l'autre. `None` si `host` n'est pas un
    /// élément ou porte déjà un arbre fantôme.
    pub fn attach_shadow(&mut self, host: NodeId, open: bool) -> Option<NodeId> {
        if self.element(host).is_none() || self.shadow_roots.contains_key(&host) {
            return None;
        }
        let root = self.create_fragment();
        self.shadow_roots.insert(host, root);
        self.shadow_hosts.insert(root, (host, open));
        self.note(Change::Shadow(host));
        Some(root)
    }

    /// Arbres fantômes déclaratifs (HTML Standard §4.12.3) : chaque
    /// `<template shadowrootmode="open|closed">`, enfant d'un élément sans
    /// arbre fantôme, lui en donne un, y verse son contenu et disparaît.
    /// À appeler une fois, sur un document tout juste analysé. Renvoie le
    /// nombre d'arbres attachés.
    pub fn adopt_declarative_shadow_roots(&mut self) -> usize {
        let mut attached = 0;
        let mut pending = vec![self.root()];
        while let Some(scope) = pending.pop() {
            let templates: Vec<(NodeId, bool)> = self
                .descendants(scope)
                .filter_map(|node| {
                    let element = self.element(node).filter(|e| e.is_html("template"))?;
                    match element.attr("shadowrootmode")? {
                        "open" => Some((node, true)),
                        "closed" => Some((node, false)),
                        _ => None,
                    }
                })
                .collect();
            for (template, open) in templates {
                let Some(parent) = self.node(template).parent else {
                    continue;
                };
                // Un seul arbre par hôte : un second gabarit reste un gabarit.
                let Some(shadow) = self.attach_shadow(parent, open) else {
                    continue;
                };
                let children: Vec<NodeId> = self.children(template).collect();
                for child in children {
                    self.append_child(shadow, child);
                }
                self.detach(template);
                attached += 1;
                pending.push(shadow);
            }
        }
        attached
    }

    /// Racine de l'arbre fantôme de l'élément `host`, s'il en porte un.
    #[must_use]
    pub fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.shadow_roots.get(&host).copied()
    }

    /// Hôte de la racine fantôme `root` ; `None` si `root` n'en est pas une.
    #[must_use]
    pub fn shadow_host(&self, root: NodeId) -> Option<NodeId> {
        self.shadow_hosts.get(&root).map(|(host, _)| *host)
    }

    /// Vrai si la racine fantôme `root` est ouverte aux scripts.
    #[must_use]
    pub fn shadow_is_open(&self, root: NodeId) -> bool {
        self.shadow_hosts.get(&root).is_some_and(|(_, open)| *open)
    }

    /// Pose (`on`) ou retire l'état `flag` de l'élément `node`. Le style
    /// en dépend : la version du document avance.
    pub fn set_state(&mut self, node: NodeId, flag: u8, on: bool) {
        let current = self.states.get(&node).copied().unwrap_or(0);
        let next = if on { current | flag } else { current & !flag };
        if next == current {
            return;
        }
        if next == 0 {
            self.states.remove(&node);
        } else {
            self.states.insert(node, next);
        }
        self.note(if STYLE_STATES.contains(&flag) {
            Change::StyleState(node, flag)
        } else {
            Change::State(node)
        });
    }

    /// Moves the version on for `change`.
    fn note(&mut self, change: Change) {
        self.version = self.version.wrapping_add(1);
        if self.changes.wants(self.version) {
            self.changes.push(self.version, change);
        }
    }

    /// Vrai si l'élément `node` porte l'état `flag`.
    #[must_use]
    pub fn has_state(&self, node: NodeId, flag: u8) -> bool {
        self.states
            .get(&node)
            .is_some_and(|state| state & flag != 0)
    }

    /// The states of the element `node`, one bit each.
    #[must_use]
    pub fn states(&self, node: NodeId) -> u8 {
        self.states.get(&node).copied().unwrap_or(0)
    }

    /// Vrai si le document porte au moins un arbre fantôme.
    #[must_use]
    pub fn has_shadow_roots(&self) -> bool {
        !self.shadow_roots.is_empty()
    }

    /// Racines fantômes du document, dans l'ordre de leur création.
    #[must_use]
    pub fn shadow_root_list(&self) -> Vec<NodeId> {
        let mut roots: Vec<NodeId> = self.shadow_hosts.keys().copied().collect();
        roots.sort_by_key(|root| root.index());
        roots
    }

    /// Racine de l'arbre qui contient `node` : son plus lointain ancêtre
    /// (le document, une racine fantôme, ou le sommet d'un arbre détaché).
    #[must_use]
    pub fn tree_root(&self, node: NodeId) -> NodeId {
        self.ancestors(node).last().unwrap_or(node)
    }

    /// Racine fantôme de l'arbre qui contient `node`, s'il est dans un
    /// arbre fantôme.
    #[must_use]
    pub fn containing_shadow_root(&self, node: NodeId) -> Option<NodeId> {
        let root = self.tree_root(node);
        self.shadow_hosts.contains_key(&root).then_some(root)
    }

    /// Racine de `node` à travers les arbres fantômes : celle de l'arbre
    /// de l'hôte, tant que l'arbre courant est un arbre fantôme.
    #[must_use]
    pub fn composed_root(&self, node: NodeId) -> NodeId {
        let mut root = self.tree_root(node);
        // Borne : un hôte glissé dans son propre arbre fantôme ne fait pas
        // tourner sans fin.
        for _ in 0..=self.shadow_hosts.len() {
            match self.shadow_host(root) {
                Some(host) => root = self.tree_root(host),
                None => break,
            }
        }
        root
    }

    /// Vrai si `node` est relié au document, à travers les arbres fantômes.
    #[must_use]
    pub fn is_connected(&self, node: NodeId) -> bool {
        self.composed_root(node) == self.root()
    }

    /// Emplacement (`<slot>`) de l'arbre fantôme de son parent où `node`
    /// est distribué : le premier, dans l'ordre de l'arbre, dont le nom est
    /// celui que demande `node` (attribut `slot` ; vide pour un texte).
    ///
    /// LIMITE : la recherche parcourt l'arbre fantôme à chaque appel.
    #[must_use]
    pub fn assigned_slot(&self, node: NodeId) -> Option<NodeId> {
        let host = self.node(node).parent?;
        let root = self.shadow_root(host)?;
        if self.element(node).is_none() && self.text(node).is_none() {
            return None;
        }
        let wanted = self
            .element(node)
            .and_then(|e| e.attr("slot"))
            .unwrap_or("");
        self.first_slot(root, wanted)
    }

    /// First slot called `name` in the shadow tree of root `root`.
    fn first_slot(&self, root: NodeId, name: &str) -> Option<NodeId> {
        self.descendants(root).find(|n| {
            self.element(*n)
                .is_some_and(|e| e.is_html("slot") && e.attr("name").unwrap_or("") == name)
        })
    }

    /// A copy of the document to lay out: the nodes keep their indexes, but
    /// those that stand in no displayed tree are left empty, and nothing is
    /// kept of what only scripts see (ranges, observers, custom elements).
    /// A page that lives long has many more of those nodes than others.
    #[must_use]
    pub fn displayed_copy(&self) -> Self {
        let mut nodes: Vec<Node> = self
            .nodes
            .iter()
            .map(|node| Node {
                data: NodeData::Comment(String::new()),
                ..*node
            })
            .collect();
        let trees = std::iter::once(self.root()).chain(self.shadow_hosts.keys().copied());
        for root in trees {
            for node in std::iter::once(root).chain(self.descendants(root)) {
                if let Some(copy) = nodes.get_mut(node.index()) {
                    copy.data = self.node(node).data.clone();
                }
            }
        }
        Self {
            nodes,
            quirks_mode: self.quirks_mode,
            namespaces: self.namespaces.clone(),
            xml_documents: self.xml_documents.clone(),
            focus: self.focus,
            caret: self.caret,
            anchor: self.anchor,
            shadow_roots: self.shadow_roots.clone(),
            shadow_hosts: self.shadow_hosts.clone(),
            template_hosts: self.template_hosts.clone(),
            states: self.states.clone(),
            version: self.version,
            changes: self.changes.clone(),
            ..Self::new()
        }
    }

    /// Nœuds distribués dans l'emplacement `slot`, dans l'ordre des enfants
    /// de l'hôte ; vide si `slot` n'est pas un `<slot>` d'un arbre fantôme.
    #[must_use]
    pub fn assigned_nodes(&self, slot: NodeId) -> Vec<NodeId> {
        let Some(element) = self.element(slot).filter(|e| e.is_html("slot")) else {
            return Vec::new();
        };
        let Some(root) = self.containing_shadow_root(slot) else {
            return Vec::new();
        };
        let Some(host) = self.shadow_host(root) else {
            return Vec::new();
        };
        let name = element.attr("name").unwrap_or("");
        let asks = |n: &NodeId| match self.element(*n) {
            Some(e) => e.attr("slot").unwrap_or("") == name,
            None => self.text(*n).is_some() && name.is_empty(),
        };
        let assigned: Vec<NodeId> = self.children(host).filter(asks).collect();
        // Of several slots of that name, the first one takes them all.
        if assigned.is_empty() || self.first_slot(root, name) != Some(slot) {
            return Vec::new();
        }
        assigned
    }

    /// Enfants de `node` dans l'arbre aplati, celui que l'on affiche : ceux
    /// de sa racine fantôme pour un hôte, les nœuds distribués pour un
    /// emplacement qui en reçoit (sinon son contenu de repli), ses enfants
    /// sinon.
    #[must_use]
    pub fn flat_children(&self, node: NodeId) -> Vec<NodeId> {
        if let Some(root) = self.shadow_root(node) {
            return self.children(root).collect();
        }
        if !self.shadow_roots.is_empty() {
            let assigned = self.assigned_nodes(node);
            if !assigned.is_empty() {
                return assigned;
            }
        }
        self.children(node).collect()
    }

    /// Parent de `node` dans l'arbre aplati : l'hôte pour un enfant de
    /// racine fantôme, l'emplacement pour un enfant d'hôte qui y est
    /// distribué (`None` s'il ne l'est nulle part : il n'est pas affiché),
    /// son parent sinon.
    #[must_use]
    pub fn flat_parent(&self, node: NodeId) -> Option<NodeId> {
        let parent = self.node(node).parent?;
        if let Some(host) = self.shadow_host(parent) {
            return Some(host);
        }
        if self.shadow_roots.contains_key(&parent) {
            return self.assigned_slot(node);
        }
        Some(parent)
    }

    /// Descendants de `root` dans l'arbre aplati, en ordre préfixe, `root`
    /// exclu.
    #[must_use]
    pub fn flat_descendants(&self, root: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        // Parcours itératif : la profondeur d'un document n'est pas bornée.
        let mut stack: Vec<NodeId> = self.flat_children(root);
        stack.reverse();
        while let Some(node) = stack.pop() {
            found.push(node);
            // Borne : un arbre mal formé ne fait pas tourner sans fin.
            if found.len() > self.len() {
                break;
            }
            let mut children = self.flat_children(node);
            children.reverse();
            stack.extend(children);
        }
        found
    }

    /// Compteur qui avance à chaque modification de l'arbre, d'un attribut
    /// ou d'un texte : deux lectures à la même version voient le même
    /// document.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Counter that moves with every change except those of `data-*` and
    /// `aria-*` attributes: with [`Document::quiet_attributes_since`], it
    /// tells whether styles computed at an earlier version still hold.
    #[must_use]
    pub fn render_version(&self) -> u64 {
        self.version.wrapping_sub(self.quiet_changes)
    }

    /// The `data-*` and `aria-*` attributes changed after the document was
    /// at `version`, on any element; `None` if `version` is too old for
    /// them to be known still.
    pub fn quiet_attributes_since(&self, version: u64) -> Option<impl Iterator<Item = &str>> {
        (version >= self.quiet_floor).then(|| {
            self.quiet_names
                .iter()
                .filter(move |(_, at)| *at > version)
                .map(|(name, _)| name.as_str())
        })
    }

    /// Records that the attribute `name` is about to be logged as changed:
    /// to call right before [`Document::log`].
    pub(crate) fn note_attribute(&mut self, name: &str) {
        if !(name.starts_with("data-") || name.starts_with("aria-")) {
            return;
        }
        let next = self.version.wrapping_add(1);
        if let Some(entry) = self.quiet_names.iter_mut().find(|(n, _)| n == name) {
            entry.1 = next;
        } else {
            if self.quiet_names.len() >= MAX_QUIET_NAMES
                && let Some(oldest) =
                    (0..self.quiet_names.len()).min_by_key(|i| self.quiet_names[*i].1)
            {
                let (_, at) = self.quiet_names.swap_remove(oldest);
                self.quiet_floor = self.quiet_floor.max(at);
            }
            self.quiet_names.push((name.to_owned(), next));
        }
        self.quiet_changes = self.quiet_changes.wrapping_add(1);
    }

    fn log(&mut self, mutation: impl FnOnce() -> Mutation) {
        self.version = self.version.wrapping_add(1);
        let recorded = self.changes.wants(self.version);
        let observed = self
            .mutations
            .as_ref()
            .is_some_and(|log| log.len() < MAX_MUTATIONS);
        if !recorded && !observed {
            return;
        }
        let mutation = mutation();
        if !observed {
            self.changes.push_mutation(self.version, mutation);
            return;
        }
        if recorded {
            self.changes.push_mutation(self.version, mutation.clone());
        }
        let target = match &mutation {
            Mutation::Attribute { target, .. } | Mutation::Text { target, .. } => *target,
            Mutation::Children { parent, .. } => *parent,
        };
        // Dans un groupe, les changements d'enfants d'un même parent fusionnent.
        if self.group != 0
            && let Mutation::Children {
                parent,
                added,
                removed,
                next,
                ..
            } = &mutation
            && let Some(log) = &mut self.mutations
        {
            for (index, (entry, _)) in log.iter_mut().enumerate().rev() {
                if self.groups.get(index).copied() != Some(self.group) {
                    break;
                }
                if let Mutation::Children {
                    parent: p,
                    added: a,
                    removed: r,
                    next: n,
                    ..
                } = entry
                    && p == parent
                {
                    a.extend(added.iter().copied());
                    r.extend(removed.iter().copied());
                    *n = *next;
                    return;
                }
            }
        }
        let path: Vec<NodeId> = std::iter::once(target)
            .chain(self.ancestors(target))
            .collect();
        if let Some(log) = &mut self.mutations {
            log.push((mutation, path));
            self.groups.push(self.group);
        }
    }

    /// Remplace le texte d'un nœud texte ou commentaire ; sans effet sur les autres nœuds.
    pub fn set_text(&mut self, id: NodeId, text: &str) {
        if let NodeData::Text(t)
        | NodeData::Comment(t)
        | NodeData::CData(t)
        | NodeData::ProcessingInstruction { data: t, .. } = &mut self.node_mut(id).data
        {
            let old = std::mem::replace(t, text.to_owned());
            self.log(|| Mutation::Text { target: id, old });
        }
    }

    /// Fixe l'attribut `name` de l'élément `id` (créé s'il n'existe pas).
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) {
        if let Some(element) = self.element_mut(id) {
            let old = match element.attrs.iter_mut().find(|a| a.name == name) {
                Some(attr) => Some(std::mem::replace(&mut attr.value, value.to_owned())),
                None => {
                    element.attrs.push(Attribute::new(name, value));
                    None
                }
            };
            self.reactions_after_attribute(id, name, Namespace::None, old.as_deref(), Some(value));
            self.note_attribute(name);
            self.log(|| Mutation::Attribute {
                target: id,
                name: name.to_owned(),
                ns: Namespace::None,
                old,
            });
        }
    }

    /// Retire l'attribut `name` de l'élément `id`.
    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        if let Some(index) = self.attr_index(id, name) {
            self.remove_attr_at(id, index);
        }
    }

    /// Détache tous les enfants de `id`.
    pub fn remove_children(&mut self, id: NodeId) {
        while let Some(child) = self.node(id).first_child {
            self.detach(child);
        }
    }

    /// Vrai si `ancestor` est `node` ou l'un de ses ancêtres.
    #[must_use]
    pub fn contains(&self, ancestor: NodeId, node: NodeId) -> bool {
        ancestor == node || self.ancestors(node).any(|a| a == ancestor)
    }

    /// True if `ancestor` is a « host-including inclusive ancestor » of
    /// `node` (DOM Standard §4.2.1): itself or one of its ancestors, going
    /// from a shadow root to its host and from the content of a `<template>`
    /// to that element. A node put under one of those would hold itself.
    #[must_use]
    pub fn contains_across_hosts(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut node = node;
        // Each step leaves a tree that has a host; there are no more trees
        // than that, unless they already go round.
        for _ in 0..=self.shadow_hosts.len() + self.template_hosts.len() {
            let mut root = node;
            loop {
                if root == ancestor {
                    return true;
                }
                match self.node(root).parent {
                    Some(parent) => root = parent,
                    None => break,
                }
            }
            let host = self.shadow_host(root);
            match host.or_else(|| self.template_hosts.get(&root).copied()) {
                Some(host) => node = host,
                None => return false,
            }
        }
        true
    }

    /// Notes that the fragment `content` is that of the element `template`.
    pub fn set_template_content(&mut self, template: NodeId, content: NodeId) {
        self.template_hosts.insert(content, template);
    }

    /// Copie dans ce document le sous-arbre `node` du document `source` ;
    /// renvoie la racine de la copie, détachée.
    pub fn import(&mut self, source: &Document, node: NodeId) -> NodeId {
        // Parcours itératif : (nœud source, parent de la copie).
        let data = self.imported_data(source, node);
        let root = self.push(data);
        let mut pending: Vec<(NodeId, NodeId)> = source.children(node).map(|c| (c, root)).collect();
        pending.reverse();
        while let Some((src, parent)) = pending.pop() {
            let data = self.imported_data(source, src);
            let copy = self.push(data);
            self.append_child(parent, copy);
            let before = pending.len();
            pending.extend(source.children(src).map(|c| (c, copy)));
            pending[before..].reverse();
        }
        root
    }

    /// Copy of the tree of `root`, a document node of this arena, as a
    /// document of its own, with what its rendering depends on besides the
    /// nodes: the sheets that scripts changed through the CSSOM and the
    /// shadow trees. Comes with the node each node of the copy was made from,
    /// by index in the copy.
    #[must_use]
    pub fn copy_of_document(&self, root: NodeId) -> (Self, Vec<Option<NodeId>>) {
        let mut copy = Self::new();
        let mut origins = vec![(copy.root(), root)];
        let mut pending: Vec<(NodeId, NodeId)> = Vec::new();
        let open = |parent: NodeId, into: NodeId, pending: &mut Vec<(NodeId, NodeId)>| {
            let before = pending.len();
            pending.extend(self.children(parent).map(|child| (child, into)));
            pending[before..].reverse();
        };
        open(root, copy.root(), &mut pending);
        while let Some((source, parent)) = pending.pop() {
            let data = copy.imported_data(self, source);
            let node = copy.push(data);
            copy.append_child(parent, node);
            origins.push((node, source));
            if let Some(states) = self.states.get(&source) {
                copy.states.insert(node, *states);
            }
            if let Some((text, css)) = self.sheet_texts.get(&source) {
                copy.sheet_texts.insert(node, (text.clone(), css.clone()));
            }
            if let Some(shadow) = self.shadow_root(source)
                && let Some(into) = copy.attach_shadow(node, self.shadow_is_open(shadow))
            {
                origins.push((into, shadow));
                open(shadow, into, &mut pending);
            }
            open(source, node, &mut pending);
        }
        let mut origin = vec![None; copy.len()];
        for (node, source) in origins {
            if let Some(slot) = origin.get_mut(node.index()) {
                *slot = Some(source);
            }
        }
        (copy, origin)
    }

    /// Contenu du nœud `node` de `source`, prêt à entrer dans ce document :
    /// les espaces de noms propres à `source` sont traduits dans la table
    /// de ce document, et les nœuds `Attr` de `source` oubliés.
    fn imported_data(&mut self, source: &Document, node: NodeId) -> NodeData {
        let mut data = source.node(node).data.clone();
        if let NodeData::Element(element) = &mut data {
            let element = Arc::make_mut(element);
            element.ns = self.imported_namespace(source, element.ns);
            for attr in &mut element.attrs {
                attr.ns = self.imported_namespace(source, attr.ns);
                attr.node = None;
            }
        }
        data
    }

    /// Espace de noms `ns` de `source`, dans la table de ce document.
    fn imported_namespace(&mut self, source: &Document, ns: Namespace) -> Namespace {
        match ns {
            Namespace::Other(_) => match source.namespace_uri(ns) {
                Some(uri) => self.namespace(uri),
                None => Namespace::None,
            },
            known => known,
        }
    }

    /// Crée un élément détaché.
    pub fn create_element(&mut self, name: &str, ns: Namespace, attrs: Vec<Attribute>) -> NodeId {
        self.push(NodeData::Element(Arc::new(ElementData {
            name: name.to_owned(),
            ns,
            prefix: None,
            attrs,
        })))
    }

    /// Crée un nœud texte détaché.
    pub fn create_text(&mut self, text: &str) -> NodeId {
        self.push(NodeData::Text(text.to_owned()))
    }

    /// Crée un fragment de document vide.
    pub fn create_fragment(&mut self) -> NodeId {
        self.push(NodeData::Fragment)
    }

    /// Crée un commentaire détaché.
    pub fn create_comment(&mut self, text: &str) -> NodeId {
        self.push(NodeData::Comment(text.to_owned()))
    }

    /// Crée une section CDATA détachée.
    pub fn create_cdata(&mut self, text: &str) -> NodeId {
        self.push(NodeData::CData(text.to_owned()))
    }

    /// Crée une instruction de traitement détachée.
    pub fn create_processing_instruction(&mut self, target: &str, data: &str) -> NodeId {
        self.push(NodeData::ProcessingInstruction {
            target: target.to_owned(),
            data: data.to_owned(),
        })
    }

    /// Données du nœud s'il en porte (texte, commentaire, section CDATA,
    /// instruction de traitement).
    #[must_use]
    pub fn character_data(&self, id: NodeId) -> Option<&str> {
        match &self.node(id).data {
            NodeData::Text(t)
            | NodeData::Comment(t)
            | NodeData::CData(t)
            | NodeData::ProcessingInstruction { data: t, .. } => Some(t),
            _ => None,
        }
    }

    /// Crée un nœud DOCTYPE détaché.
    pub fn create_doctype(&mut self, name: &str, public_id: &str, system_id: &str) -> NodeId {
        self.push(NodeData::Doctype {
            name: name.to_owned(),
            public_id: public_id.to_owned(),
            system_id: system_id.to_owned(),
        })
    }

    /// Détache `child` de son parent (sans effet s'il est déjà détaché).
    pub fn detach(&mut self, child: NodeId) {
        let (parent, prev, next) = {
            let n = self.node(child);
            (n.parent, n.prev_sibling, n.next_sibling)
        };
        let Some(parent) = parent else { return };
        self.reactions_before_removal(child);
        self.ranges_before_removal(child, parent);
        self.iterators_before_removal(child);
        self.sheets_before_removal(child);
        self.log(|| Mutation::Children {
            parent,
            added: Vec::new(),
            removed: vec![child],
            previous: prev,
            next,
        });
        match prev {
            Some(p) => self.node_mut(p).next_sibling = next,
            None => self.node_mut(parent).first_child = next,
        }
        match next {
            Some(n) => self.node_mut(n).prev_sibling = prev,
            None => self.node_mut(parent).last_child = prev,
        }
        let n = self.node_mut(child);
        n.parent = None;
        n.prev_sibling = None;
        n.next_sibling = None;
    }

    /// Ajoute `child` comme dernier enfant de `parent` (en le détachant d'abord).
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.insert_before(parent, child, None);
    }

    /// Insère `child` dans `parent` avant `reference` (à la fin si `None`).
    ///
    /// `reference`, s'il est fourni, doit être un enfant de `parent` ; sinon
    /// l'insertion se fait à la fin.
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        if child == parent || reference == Some(child) {
            return;
        }
        // Un fragment ne s'insère pas : ses enfants prennent sa place.
        if matches!(self.node(child).data, NodeData::Fragment) {
            let children: Vec<NodeId> = self.children(child).collect();
            for moved in children {
                self.insert_before(parent, moved, reference);
            }
            return;
        }
        self.detach(child);
        let reference = reference.filter(|r| self.node(*r).parent == Some(parent));
        match reference {
            None => {
                let last = self.node(parent).last_child;
                self.node_mut(child).prev_sibling = last;
                match last {
                    Some(l) => self.node_mut(l).next_sibling = Some(child),
                    None => self.node_mut(parent).first_child = Some(child),
                }
                self.node_mut(parent).last_child = Some(child);
            }
            Some(r) => {
                let prev = self.node(r).prev_sibling;
                {
                    let c = self.node_mut(child);
                    c.prev_sibling = prev;
                    c.next_sibling = Some(r);
                }
                self.node_mut(r).prev_sibling = Some(child);
                match prev {
                    Some(p) => self.node_mut(p).next_sibling = Some(child),
                    None => self.node_mut(parent).first_child = Some(child),
                }
            }
        }
        self.node_mut(child).parent = Some(parent);
        let owner = if self.is_document(parent) {
            parent
        } else {
            self.node(parent).owner
        };
        self.set_owner(child, owner);
        self.reactions_after_insertion(child);
        self.ranges_after_insertion(child, parent);
        let (previous, next) = {
            let inserted = self.node(child);
            (inserted.prev_sibling, inserted.next_sibling)
        };
        self.log(|| Mutation::Children {
            parent,
            added: vec![child],
            removed: Vec::new(),
            previous,
            next,
        });
    }

    /// Ajoute du texte dans `parent` avant `reference`, en fusionnant avec le
    /// nœud texte adjacent s'il existe (comportement de l'analyseur HTML).
    pub fn insert_text(&mut self, parent: NodeId, reference: Option<NodeId>, text: &str) {
        if text.is_empty() {
            return;
        }
        let adjacent = match reference.filter(|r| self.node(*r).parent == Some(parent)) {
            Some(r) => self.node(r).prev_sibling,
            None => self.node(parent).last_child,
        };
        if let Some(adj) = adjacent
            && let NodeData::Text(existing) = &mut self.node_mut(adj).data
        {
            let old = existing.clone();
            existing.push_str(text);
            self.log(|| Mutation::Text { target: adj, old });
            return;
        }
        let node = self.create_text(text);
        self.insert_before(parent, node, reference);
    }

    /// Déplace tous les enfants de `from` à la fin de `to`.
    pub fn reparent_children(&mut self, from: NodeId, to: NodeId) {
        while let Some(child) = self.node(from).first_child {
            self.append_child(to, child);
        }
    }

    /// Itère sur les enfants directs de `id`.
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.node(id).first_child, |c| self.node(*c).next_sibling)
    }

    /// Itère sur les ancêtres de `id`, du parent vers la racine.
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.node(id).parent, |p| self.node(*p).parent)
    }

    /// Itère sur les descendants de `id` en ordre du document (préfixe), `id` exclu.
    pub fn descendants(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut next = self.node(id).first_child;
        std::iter::from_fn(move || {
            let current = next?;
            next = self.node(current).first_child.or_else(|| {
                let mut n = current;
                loop {
                    if n == id {
                        return None;
                    }
                    if let Some(s) = self.node(n).next_sibling {
                        return Some(s);
                    }
                    n = self.node(n).parent?;
                }
            });
            Some(current)
        })
    }

    /// Premier élément descendant de `id` portant le nom HTML `name`.
    #[must_use]
    pub fn find_html_element(&self, id: NodeId, name: &str) -> Option<NodeId> {
        self.descendants(id)
            .find(|n| self.element(*n).is_some_and(|e| e.is_html(name)))
    }

    /// Remplace, pour le style, le texte de l'élément `<style>` `node` par
    /// `css` : c'est ce que fait un script qui modifie la feuille par le
    /// CSSOM sans toucher au texte. `None` rend la main au texte. Le
    /// remplacement tombe de lui-même dès que le texte de l'élément change.
    pub fn set_sheet_text(&mut self, node: NodeId, css: Option<&str>) {
        // Le style change sans mutation de l'arbre : les calculs gardés
        // d'après la version du document sont périmés.
        self.note(Change::State(node));
        match css {
            Some(css) => {
                let source = self.text_content(node);
                self.sheet_texts.insert(node, (source, css.to_owned()));
            }
            None => {
                self.sheet_texts.remove(&node);
            }
        }
    }

    /// Number of the sheet of the `<style>` or `<link>` element `node`. It
    /// changes when the element has a new sheet, free of what scripts did to
    /// the former one: once taken out of its tree, and for a link, once it
    /// names another sheet or is turned off.
    pub fn sheet_number(&mut self, node: NodeId) -> u64 {
        *self.sheet_numbers.entry(node).or_insert_with(|| {
            self.last_sheet += 1;
            self.last_sheet
        })
    }

    fn forget_sheet(&mut self, node: NodeId) {
        self.sheet_numbers.remove(&node);
        self.sheet_texts.remove(&node);
    }

    fn sheets_before_removal(&mut self, removed: NodeId) {
        let alone = self.node(removed).first_child.is_none();
        if self.sheet_numbers.is_empty() || alone && !self.sheet_numbers.contains_key(&removed) {
            return;
        }
        let gone: Vec<NodeId> = self
            .sheet_numbers
            .keys()
            .copied()
            .filter(|node| *node == removed || self.ancestors(*node).any(|up| up == removed))
            .collect();
        for node in gone {
            self.forget_sheet(node);
        }
    }

    pub(crate) fn sheets_after_attribute(&mut self, node: NodeId, name: &str) {
        if matches!(name, "href" | "rel" | "disabled")
            && self.element(node).is_some_and(|el| el.is_html("link"))
        {
            self.forget_sheet(node);
        }
    }

    /// Le CSS de la feuille de l'élément `<style>` `node` : son texte, ou
    /// ce qu'un script en a fait par le CSSOM.
    #[must_use]
    pub fn sheet_text(&self, node: NodeId) -> String {
        let text = self.text_content(node);
        match self.sheet_texts.get(&node) {
            Some((source, css)) if *source == text => css.clone(),
            _ => text,
        }
    }

    /// Concatène le texte de tous les descendants de `id`.
    #[must_use]
    pub fn text_content(&self, id: NodeId) -> String {
        let text = |n: NodeId| match &self.node(n).data {
            NodeData::Text(t) | NodeData::CData(t) => Some(t.as_str()),
            _ => None,
        };
        let mut out = String::new();
        if let Some(t) = text(id) {
            out.push_str(t);
        }
        for n in self.descendants(id) {
            if let Some(t) = text(n) {
                out.push_str(t);
            }
        }
        out
    }

    /// Sérialise le sous-arbre au format des tests html5lib (`| <html>` …).
    #[must_use]
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for child in self.children(self.root()) {
            self.dump_node(child, 0, &mut out);
        }
        out
    }

    fn dump_node(&self, id: NodeId, depth: usize, out: &mut String) {
        use fmt::Write as _;
        let indent = "  ".repeat(depth);
        // `write!` vers une `String` ne peut pas échouer.
        let _ = match &self.node(id).data {
            NodeData::Document => Ok(()),
            NodeData::CData(t) => writeln!(out, "| {indent}<![CDATA[{t}]]>"),
            NodeData::ProcessingInstruction { target, data } => {
                writeln!(out, "| {indent}<?{target} {data}>")
            }
            NodeData::Doctype {
                name,
                public_id,
                system_id,
            } => {
                if public_id.is_empty() && system_id.is_empty() {
                    writeln!(out, "| {indent}<!DOCTYPE {name}>")
                } else {
                    writeln!(
                        out,
                        "| {indent}<!DOCTYPE {name} \"{public_id}\" \"{system_id}\">"
                    )
                }
            }
            NodeData::Element(e) => {
                let prefix = match e.ns {
                    Namespace::Html => "",
                    Namespace::Svg => "svg ",
                    Namespace::MathMl => "math ",
                    Namespace::None | Namespace::Xml | Namespace::Xmlns | Namespace::Other(_) => "",
                };
                let mut r = writeln!(out, "| {indent}<{prefix}{}>", e.name);
                let mut attrs: Vec<&Attribute> = e.attrs.iter().collect();
                attrs.sort_by(|a, b| a.name.cmp(&b.name));
                for a in attrs {
                    r = r.and_then(|()| writeln!(out, "| {indent}  {}=\"{}\"", a.name, a.value));
                }
                r
            }
            NodeData::Text(t) => writeln!(out, "| {indent}\"{t}\""),
            NodeData::Comment(c) => writeln!(out, "| {indent}<!-- {c} -->"),
            NodeData::Fragment => writeln!(out, "| {indent}#document-fragment"),
            NodeData::Attr(_) => Ok(()),
        };
        for child in self.children(id) {
            self.dump_node(child, depth + 1, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_attribute_changes_are_known_until_their_names_are_dropped() {
        let mut doc = Document::new();
        let node = doc.create_element("div", Namespace::Html, Vec::new());
        let (start, render) = (doc.version(), doc.render_version());
        doc.set_attr(node, "data-a", "1");
        doc.set_attr(node, "aria-label", "x");
        assert_eq!(doc.render_version(), render, "neither moves it");
        let names: Vec<_> = doc.quiet_attributes_since(start).expect("known").collect();
        assert_eq!(names, ["data-a", "aria-label"]);
        let later = doc.version();
        doc.set_attr(node, "class", "c");
        assert_ne!(doc.render_version(), render, "any other attribute does");
        // More names than are remembered: the oldest go, and with them
        // what is known of the versions before their last change.
        for i in 0..MAX_QUIET_NAMES {
            doc.set_attr(node, &format!("data-n{i}"), "1");
        }
        assert!(doc.quiet_attributes_since(start).is_none());
        let recent = doc.version();
        doc.set_attr(node, "data-a", "2");
        let names: Vec<_> = doc.quiet_attributes_since(recent).expect("known").collect();
        assert_eq!(names, ["data-a"]);
        assert!(doc.quiet_attributes_since(later).is_none());
    }

    #[test]
    fn a_document_copy_keeps_script_sheets_and_shadow_trees() {
        let mut doc = Document::new();
        let root = doc.root();
        let style = doc.create_element("style", Namespace::Html, Vec::new());
        let host = doc.create_element("div", Namespace::Html, Vec::new());
        doc.append_child(root, style);
        doc.append_child(root, host);
        doc.set_sheet_text(style, Some("a { top: 0 }"));
        let shadow = doc.attach_shadow(host, true).expect("shadow root");
        let inside = doc.create_text("inside");
        doc.append_child(shadow, inside);

        let (copy, origin) = doc.copy_of_document(root);
        let nodes: Vec<NodeId> = copy.children(copy.root()).collect();
        assert_eq!(copy.sheet_text(nodes[0]), "a { top: 0 }");
        let shadow_copy = copy.shadow_root(nodes[1]).expect("shadow copied");
        assert!(copy.shadow_is_open(shadow_copy));
        assert_eq!(copy.text_content(shadow_copy), "inside");
        let text = copy.children(shadow_copy).next().expect("text");
        assert_eq!(origin[nodes[1].index()], Some(host));
        assert_eq!(origin[text.index()], Some(inside));
    }

    #[test]
    fn a_sheet_text_replaces_the_element_text_until_it_changes() {
        let mut doc = Document::new();
        let style = doc.create_element("style", Namespace::Html, Vec::new());
        let text = doc.create_text("a { top: 0 }");
        doc.append_child(doc.root(), style);
        doc.append_child(style, text);
        assert_eq!(doc.sheet_text(style), "a { top: 0 }");
        let before = doc.version();
        doc.set_sheet_text(style, Some("b { top: 1px }"));
        assert_ne!(doc.version(), before);
        assert_eq!(doc.sheet_text(style), "b { top: 1px }");
        // Le texte de l'élément, lui, n'a pas bougé.
        assert_eq!(doc.text_content(style), "a { top: 0 }");
        // Le texte change : la feuille repart de lui.
        doc.set_text_content(style, "c { top: 2px }");
        assert_eq!(doc.sheet_text(style), "c { top: 2px }");
        doc.set_sheet_text(style, Some(""));
        assert_eq!(doc.sheet_text(style), "");
        doc.set_sheet_text(style, None);
        assert_eq!(doc.sheet_text(style), "c { top: 2px }");
    }

    fn el(doc: &mut Document, name: &str) -> NodeId {
        doc.create_element(name, Namespace::Html, Vec::new())
    }

    #[test]
    fn append_insert_detach() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        let c = el(&mut doc, "c");
        doc.append_child(root, a);
        doc.append_child(root, c);
        doc.insert_before(root, b, Some(c));
        assert_eq!(doc.children(root).collect::<Vec<_>>(), vec![a, b, c]);
        doc.detach(b);
        assert_eq!(doc.children(root).collect::<Vec<_>>(), vec![a, c]);
        assert_eq!(doc.node(b).parent, None);
        doc.detach(a);
        doc.detach(c);
        assert_eq!(doc.node(root).first_child, None);
        assert_eq!(doc.node(root).last_child, None);
    }

    #[test]
    fn text_merging_and_content() {
        let mut doc = Document::new();
        let root = doc.root();
        let p = el(&mut doc, "p");
        doc.append_child(root, p);
        doc.insert_text(p, None, "bon");
        doc.insert_text(p, None, "jour");
        assert_eq!(doc.children(p).count(), 1);
        assert_eq!(doc.text_content(root), "bonjour");
    }

    #[test]
    fn descendants_preorder() {
        let mut doc = Document::new();
        let root = doc.root();
        let a = el(&mut doc, "a");
        let b = el(&mut doc, "b");
        let c = el(&mut doc, "c");
        let d = el(&mut doc, "d");
        doc.append_child(root, a);
        doc.append_child(a, b);
        doc.append_child(b, c);
        doc.append_child(root, d);
        assert_eq!(doc.descendants(root).collect::<Vec<_>>(), vec![a, b, c, d]);
        assert_eq!(doc.descendants(a).collect::<Vec<_>>(), vec![b, c]);
        assert_eq!(doc.ancestors(c).collect::<Vec<_>>(), vec![b, a, root]);
    }

    #[test]
    fn the_first_slot_of_a_name_takes_its_nodes() {
        let mut doc = Document::new();
        let root = doc.root();
        let host = el(&mut doc, "div");
        doc.append_child(root, host);
        let shadow = doc.attach_shadow(host, true).expect("a host");
        let slots: Vec<NodeId> = ["", "n", "n", "none"]
            .into_iter()
            .map(|name| {
                let slot = el(&mut doc, "slot");
                doc.set_attr(slot, "name", name);
                doc.append_child(shadow, slot);
                slot
            })
            .collect();
        let text = doc.create_text("t");
        let (plain, named) = (el(&mut doc, "p"), el(&mut doc, "p"));
        doc.set_attr(named, "slot", "n");
        let comment = doc.create_comment("c");
        for child in [named, text, comment, plain] {
            doc.append_child(host, child);
        }
        let assigned = |at: usize| doc.assigned_nodes(slots[at]);
        assert_eq!(assigned(0), vec![text, plain]);
        assert_eq!(assigned(1), vec![named]);
        assert!(assigned(2).is_empty() && assigned(3).is_empty());
        assert!(doc.assigned_nodes(plain).is_empty());
        assert_eq!(doc.assigned_slot(comment), None);

        // The copy to lay out has the same displayed tree, and nothing of
        // what stands out of it.
        let aside = doc.create_text("aside");
        let copy = doc.displayed_copy();
        assert_eq!(copy.len(), doc.len());
        assert_eq!(copy.flat_descendants(root), doc.flat_descendants(root));
        assert_eq!(copy.text(text), Some("t"));
        assert_eq!(copy.element(named), doc.element(named));
        assert_eq!(copy.text(aside), None);
    }

    #[test]
    fn declarative_shadow_roots_are_attached() {
        let mut doc = Document::new();
        let root = doc.root();
        let host = doc.create_element("div", Namespace::Html, Vec::new());
        doc.append_child(root, host);
        let template = doc.create_element(
            "template",
            Namespace::Html,
            vec![Attribute::new("shadowrootmode", "closed")],
        );
        doc.append_child(host, template);
        let inner = doc.create_element("span", Namespace::Html, Vec::new());
        doc.append_child(template, inner);
        // Un second gabarit sur le même hôte reste en place.
        let second = doc.create_element(
            "template",
            Namespace::Html,
            vec![Attribute::new("shadowrootmode", "open")],
        );
        doc.append_child(host, second);
        assert_eq!(doc.adopt_declarative_shadow_roots(), 1);
        let shadow = doc.shadow_root(host).expect("arbre fantôme");
        assert!(!doc.shadow_is_open(shadow));
        assert_eq!(doc.children(shadow).collect::<Vec<_>>(), vec![inner]);
        assert_eq!(doc.children(host).collect::<Vec<_>>(), vec![second]);
    }

    /// Règle d'architecture (`docs/architecture/dom-reentrance.md`, 3.1) :
    /// le core ne dépend d'aucun moteur, donc aucune de ses fonctions ne
    /// peut appeler du code de la page ou d'une extension.
    #[test]
    fn core_has_no_dependency() {
        let manifest = include_str!("../Cargo.toml");
        assert!(
            !manifest
                .lines()
                .any(|line| line.trim_start().starts_with("[dependencies")
                    || line.trim_start().starts_with("[target")),
            "rutilium_dom ne doit dépendre d'aucun crate : voir docs/architecture/dom-reentrance.md"
        );
    }
}
