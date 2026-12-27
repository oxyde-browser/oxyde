//! Algorithmes des attributs (DOM Standard §4.9) : validation des noms,
//! « validate and extract », lecture et écriture par nom ou par espace de
//! noms, nœuds `Attr`, `NamedNodeMap`, recherche d'espaces de noms, et les
//! ensembles de jetons de `DOMTokenList` (§7.1).
//!
//! Les primitives de [`crate::attrs`] (`push_attr`, `set_attr_at`…) ne font
//! aucun contrôle ; les fonctions d'ici appliquent ceux du standard et
//! rendent un refus en [`DomError`], que chaque liaison traduit à sa façon.

use std::borrow::Cow;

use crate::{
    Attribute, Document, DomError, DomErrorKind, Namespace, NodeData, NodeId, XML_NS, XMLNS_NS,
};

// ---- Noms -------------------------------------------------------------------------------

/// « Valid attribute local name ».
#[must_use]
pub fn is_valid_attribute_local_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|c| c.is_ascii_whitespace() || matches!(c, '\0' | '/' | '=' | '>'))
}

/// « Valid namespace prefix ».
#[must_use]
pub fn is_valid_namespace_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && !prefix
            .chars()
            .any(|c| c.is_ascii_whitespace() || matches!(c, '\0' | '/' | '>'))
}

/// « Valid element local name ».
#[must_use]
pub fn is_valid_element_local_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {
            !chars.any(|c| c.is_ascii_whitespace() || matches!(c, '\0' | '/' | '>'))
        }
        Some(first) if matches!(first, ':' | '_') || first >= '\u{80}' => chars.all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_') || c >= '\u{80}'
        }),
        _ => false,
    }
}

/// Ce que désigne un nom qualifié à valider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    /// Un nom d'élément.
    Element,
    /// Un nom d'attribut.
    Attribute,
}

/// Nom extrait d'un nom qualifié.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualifiedName {
    /// Espace de noms.
    pub ns: Namespace,
    /// Préfixe d'espace de noms.
    pub prefix: Option<String>,
    /// Nom local.
    pub local: String,
}

fn invalid_name() -> DomError {
    DomError::new(DomErrorKind::InvalidCharacter, "invalid attribute name")
}

fn no_such_attribute() -> DomError {
    DomError::new(
        DomErrorKind::NotFound,
        "the element does not have this attribute",
    )
}

/// Refuse un jeton vide (`SyntaxError`) ou contenant un blanc
/// (`InvalidCharacterError`).
fn validate_tokens(tokens: &[&str]) -> Result<(), DomError> {
    if tokens.iter().any(|t| t.is_empty()) {
        return Err(DomError::new(
            DomErrorKind::Syntax,
            "a token cannot be empty",
        ));
    }
    if tokens
        .iter()
        .any(|t| t.chars().any(|c| c.is_ascii_whitespace()))
    {
        return Err(DomError::new(
            DomErrorKind::InvalidCharacter,
            "a token cannot contain white space",
        ));
    }
    Ok(())
}

impl Document {
    // ---- Nature du document ------------------------------------------------------------

    /// Note si `document` est un document HTML (le cas par défaut) ou un
    /// document XML : dans un document HTML, les noms d'attributs des
    /// éléments HTML se comparent en minuscules.
    pub fn set_html_document(&mut self, document: NodeId, html: bool) {
        if html {
            self.xml_documents.remove(&document);
        } else {
            self.xml_documents.insert(document);
        }
    }

    /// Vrai si `document` est un document HTML.
    #[must_use]
    pub fn is_html_document(&self, document: NodeId) -> bool {
        !self.xml_documents.contains(&document)
    }

    /// Vrai si `element` est un élément HTML d'un document HTML.
    fn is_html_element_in_html_document(&self, element: NodeId) -> bool {
        self.element(element)
            .is_some_and(|e| e.ns == Namespace::Html)
            && self.is_html_document(self.owner(element))
    }

    /// Nom qualifié tel que `element` le compare : en minuscules ASCII pour
    /// un élément HTML d'un document HTML.
    #[must_use]
    pub fn adjusted_attr_name<'a>(&self, element: NodeId, name: &'a str) -> Cow<'a, str> {
        if self.is_html_element_in_html_document(element)
            && name.bytes().any(|b| b.is_ascii_uppercase())
        {
            Cow::Owned(name.to_ascii_lowercase())
        } else {
            Cow::Borrowed(name)
        }
    }

    /// Espace de noms d'adresse `uri`, s'il est connu du document : à la
    /// différence de [`Document::namespace`], n'enregistre rien.
    #[must_use]
    pub fn find_namespace(&self, uri: &str) -> Option<Namespace> {
        Some(match uri {
            "" => Namespace::None,
            crate::HTML_NS => Namespace::Html,
            crate::SVG_NS => Namespace::Svg,
            crate::MATHML_NS => Namespace::MathMl,
            XML_NS => Namespace::Xml,
            XMLNS_NS => Namespace::Xmlns,
            other => {
                let index = self.namespaces.iter().position(|n| n == other)?;
                Namespace::Other(u32::try_from(index).ok()?)
            }
        })
    }

    /// « Validate and extract » un espace de noms et un nom qualifié.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si le nom n'est pas valide, `NamespaceError`
    /// si le préfixe ne s'accorde pas avec l'espace de noms.
    pub fn validate_and_extract(
        &mut self,
        namespace: &str,
        qualified: &str,
        kind: NameKind,
    ) -> Result<QualifiedName, DomError> {
        let (prefix, local) = match qualified.split_once(':') {
            Some((prefix, local)) => (Some(prefix), local),
            None => (None, qualified),
        };
        let valid = prefix.is_none_or(is_valid_namespace_prefix)
            && match kind {
                NameKind::Element => is_valid_element_local_name(local),
                NameKind::Attribute => is_valid_attribute_local_name(local),
            };
        if !valid {
            return Err(DomError::new(
                DomErrorKind::InvalidCharacter,
                "invalid qualified name",
            ));
        }
        let misplaced = (prefix.is_some() && namespace.is_empty())
            || (prefix == Some("xml") && namespace != XML_NS)
            || ((qualified == "xmlns" || prefix == Some("xmlns")) && namespace != XMLNS_NS)
            || (namespace == XMLNS_NS && qualified != "xmlns" && prefix != Some("xmlns"));
        if misplaced {
            return Err(DomError::new(
                DomErrorKind::Namespace,
                "the prefix does not agree with the namespace",
            ));
        }
        Ok(QualifiedName {
            ns: self.namespace(namespace),
            prefix: prefix.map(str::to_owned),
            local: local.to_owned(),
        })
    }

    // ---- Attributs par nom qualifié ----------------------------------------------------

    /// Rang de l'attribut de `element` que désigne le nom qualifié `name`,
    /// ajusté à la casse que l'élément compare.
    #[must_use]
    pub fn find_attribute(&self, element: NodeId, name: &str) -> Option<usize> {
        self.attr_index(element, &self.adjusted_attr_name(element, name))
    }

    /// Rang de l'attribut de `element` d'espace de noms `namespace` (la
    /// chaîne vide : aucun) et de nom local `local`.
    #[must_use]
    pub fn find_attribute_ns(
        &self,
        element: NodeId,
        namespace: &str,
        local: &str,
    ) -> Option<usize> {
        let ns = self.find_namespace(namespace)?;
        self.attr_index_ns(element, ns, local)
    }

    /// Valeur de l'attribut de rang `index`.
    #[must_use]
    pub fn attribute_value_at(&self, element: NodeId, index: usize) -> Option<&str> {
        Some(self.element(element)?.attrs.get(index)?.value.as_str())
    }

    /// `getAttribute(name)`.
    #[must_use]
    pub fn get_attribute(&self, element: NodeId, name: &str) -> Option<&str> {
        self.attribute_value_at(element, self.find_attribute(element, name)?)
    }

    /// `setAttribute(name, value)`.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `name` n'est pas un nom d'attribut valide.
    pub fn set_attribute(
        &mut self,
        element: NodeId,
        name: &str,
        value: &str,
    ) -> Result<(), DomError> {
        if !is_valid_attribute_local_name(name) {
            return Err(invalid_name());
        }
        let name = self.adjusted_attr_name(element, name).into_owned();
        match self.attr_index(element, &name) {
            Some(index) => self.set_attr_at(element, index, value),
            None => self.push_attr(element, Attribute::new(name, value)),
        }
        Ok(())
    }

    /// `removeAttribute(name)` ; vrai si un attribut a été retiré.
    pub fn remove_attribute(&mut self, element: NodeId, name: &str) -> bool {
        match self.find_attribute(element, name) {
            Some(index) => self.remove_attr_at(element, index).is_some(),
            None => false,
        }
    }

    /// `toggleAttribute(name, force)` ; rend vrai si l'attribut est présent
    /// à la fin.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `name` n'est pas un nom d'attribut valide.
    pub fn toggle_attribute(
        &mut self,
        element: NodeId,
        name: &str,
        force: Option<bool>,
    ) -> Result<bool, DomError> {
        if !is_valid_attribute_local_name(name) {
            return Err(invalid_name());
        }
        let name = self.adjusted_attr_name(element, name).into_owned();
        let present = self.attr_index(element, &name);
        let wanted = force.unwrap_or(present.is_none());
        match (present, wanted) {
            (None, true) => self.push_attr(element, Attribute::new(name, "")),
            (Some(index), false) => {
                self.remove_attr_at(element, index);
            }
            _ => {}
        }
        Ok(wanted)
    }

    // ---- Attributs par espace de noms --------------------------------------------------

    /// `getAttributeNS(namespace, local)`.
    #[must_use]
    pub fn get_attribute_ns(&self, element: NodeId, namespace: &str, local: &str) -> Option<&str> {
        self.attribute_value_at(element, self.find_attribute_ns(element, namespace, local)?)
    }

    /// `setAttributeNS(namespace, qualified, value)`.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::validate_and_extract`].
    pub fn set_attribute_ns(
        &mut self,
        element: NodeId,
        namespace: &str,
        qualified: &str,
        value: &str,
    ) -> Result<(), DomError> {
        let name = self.validate_and_extract(namespace, qualified, NameKind::Attribute)?;
        match self.attr_index_ns(element, name.ns, &name.local) {
            Some(index) => self.set_attr_at(element, index, value),
            None => self.push_attr(
                element,
                Attribute {
                    name: qualified.to_owned(),
                    value: value.to_owned(),
                    ns: name.ns,
                    prefix: name.prefix,
                    node: None,
                },
            ),
        }
        Ok(())
    }

    /// `removeAttributeNS(namespace, local)` ; vrai si un attribut a été
    /// retiré.
    pub fn remove_attribute_ns(&mut self, element: NodeId, namespace: &str, local: &str) -> bool {
        match self.find_attribute_ns(element, namespace, local) {
            Some(index) => self.remove_attr_at(element, index).is_some(),
            None => false,
        }
    }

    // ---- Nœuds Attr --------------------------------------------------------------------

    /// `createAttribute(name)` dans `document` : le nom passe en minuscules
    /// dans un document HTML.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `name` n'est pas un nom d'attribut valide.
    pub fn create_attribute(&mut self, document: NodeId, name: &str) -> Result<NodeId, DomError> {
        if !is_valid_attribute_local_name(name) {
            return Err(invalid_name());
        }
        let local = if self.is_html_document(document) {
            Cow::Owned(name.to_ascii_lowercase())
        } else {
            Cow::Borrowed(name)
        };
        Ok(self.create_attr(&local, Namespace::None, None))
    }

    /// `createAttributeNS(namespace, qualified)`.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::validate_and_extract`].
    pub fn create_attribute_ns(
        &mut self,
        namespace: &str,
        qualified: &str,
    ) -> Result<NodeId, DomError> {
        let name = self.validate_and_extract(namespace, qualified, NameKind::Attribute)?;
        Ok(self.create_attr(&name.local, name.ns, name.prefix.as_deref()))
    }

    /// `createElement(name)` : un élément détaché de nom local `name`, déjà
    /// mis à la casse du document, dans l'espace de noms `ns`.
    ///
    /// # Errors
    ///
    /// `InvalidCharacterError` si `name` n'est pas un nom d'élément valide.
    pub fn create_element_checked(
        &mut self,
        name: &str,
        ns: Namespace,
    ) -> Result<NodeId, DomError> {
        if !is_valid_element_local_name(name) {
            return Err(DomError::new(
                DomErrorKind::InvalidCharacter,
                "invalid element name",
            ));
        }
        Ok(self.create_element(name, ns, Vec::new()))
    }

    /// `createElementNS(namespace, qualified)` : un élément détaché.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::validate_and_extract`].
    pub fn create_element_qualified(
        &mut self,
        namespace: &str,
        qualified: &str,
    ) -> Result<NodeId, DomError> {
        let name = self.validate_and_extract(namespace, qualified, NameKind::Element)?;
        Ok(self.create_element_ns(&name.local, name.ns, name.prefix.as_deref()))
    }

    /// « Set an attribute » : fait porter le nœud `attr` par `element`.
    /// Rend le nœud qu'il remplace, s'il y en avait un (`attr` lui-même
    /// s'il était déjà en place).
    ///
    /// # Errors
    ///
    /// `InUseAttributeError` si `attr` est porté par un autre élément.
    pub fn set_attribute_node(
        &mut self,
        element: NodeId,
        attr: NodeId,
    ) -> Result<Option<NodeId>, DomError> {
        let Some(data) = self.attr_data(attr).cloned() else {
            return Ok(None);
        };
        if data.element.is_some_and(|owner| owner != element) {
            return Err(DomError::new(
                DomErrorKind::InUseAttribute,
                "this attribute already belongs to another element",
            ));
        }
        let existing = self.attr_index_ns(element, data.ns, &data.local);
        let old = existing.and_then(|index| self.attr_node(element, index));
        if old == Some(attr) {
            return Ok(old);
        }
        self.attach_attr(element, attr, existing);
        Ok(old)
    }

    /// `removeAttributeNode(attr)`.
    ///
    /// # Errors
    ///
    /// `NotFoundError` si `element` ne porte pas `attr`.
    pub fn remove_attribute_node(&mut self, element: NodeId, attr: NodeId) -> Result<(), DomError> {
        let index = self
            .element(element)
            .and_then(|e| e.attrs.iter().position(|a| a.node == Some(attr)));
        let Some(index) = index else {
            return Err(DomError::new(
                DomErrorKind::NotFound,
                "this attribute does not belong to the element",
            ));
        };
        self.remove_attr_at(element, index);
        Ok(())
    }

    /// Retire l'attribut de rang `index` et rend son nœud `Attr`.
    fn take_attribute(
        &mut self,
        element: NodeId,
        index: Option<usize>,
    ) -> Result<NodeId, DomError> {
        let index = index.ok_or_else(no_such_attribute)?;
        let node = self
            .attr_node(element, index)
            .ok_or_else(no_such_attribute)?;
        self.remove_attr_at(element, index);
        Ok(node)
    }

    /// `NamedNodeMap.removeNamedItem(name)` : retire l'attribut et rend son
    /// nœud.
    ///
    /// # Errors
    ///
    /// `NotFoundError` si l'élément n'a pas cet attribut.
    pub fn remove_named_item(&mut self, element: NodeId, name: &str) -> Result<NodeId, DomError> {
        let index = self.find_attribute(element, name);
        self.take_attribute(element, index)
    }

    /// `NamedNodeMap.removeNamedItemNS(namespace, local)`.
    ///
    /// # Errors
    ///
    /// `NotFoundError` si l'élément n'a pas cet attribut.
    pub fn remove_named_item_ns(
        &mut self,
        element: NodeId,
        namespace: &str,
        local: &str,
    ) -> Result<NodeId, DomError> {
        let index = self.find_attribute_ns(element, namespace, local);
        self.take_attribute(element, index)
    }

    // ---- Recherche d'espaces de noms ---------------------------------------------------

    /// Élément d'où part la recherche d'un espace de noms pour `node`.
    fn namespace_lookup_start(&self, node: NodeId) -> Option<NodeId> {
        match &self.node(node).data {
            NodeData::Element(_) => Some(node),
            NodeData::Document => self.children(node).find(|c| self.element(*c).is_some()),
            NodeData::Doctype { .. } | NodeData::Fragment => None,
            NodeData::Attr(attr) => attr.element,
            _ => self.parent_element(node),
        }
    }

    fn parent_element(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)
            .parent
            .filter(|parent| self.element(*parent).is_some())
    }

    /// « Locate a namespace » vu de `element` : adresse de l'espace de noms
    /// que `prefix` désigne, ou de l'espace par défaut si `prefix` est `None`.
    fn locate_namespace(&self, element: NodeId, prefix: Option<&str>) -> Option<&str> {
        match prefix {
            Some("xml") => return Some(XML_NS),
            Some("xmlns") => return Some(XMLNS_NS),
            _ => {}
        }
        let mut current = Some(element);
        while let Some(node) = current {
            let data = self.element(node)?;
            if data.ns != Namespace::None && data.prefix.as_deref() == prefix {
                return self.namespace_uri(data.ns);
            }
            let declared = data.attrs.iter().find(|a| {
                a.ns == Namespace::Xmlns
                    && match prefix {
                        Some(prefix) => a.prefix.as_deref() == Some("xmlns") && a.local() == prefix,
                        None => a.prefix.is_none() && a.local() == "xmlns",
                    }
            });
            if let Some(attribute) = declared {
                return (!attribute.value.is_empty()).then_some(attribute.value.as_str());
            }
            current = self.parent_element(node);
        }
        None
    }

    /// `lookupNamespaceURI(prefix)` ; `None` désigne l'espace par défaut.
    #[must_use]
    pub fn lookup_namespace_uri(&self, node: NodeId, prefix: Option<&str>) -> Option<&str> {
        let start = self.namespace_lookup_start(node)?;
        self.locate_namespace(start, prefix)
    }

    /// `isDefaultNamespace(namespace)` ; la chaîne vide vaut « aucun ».
    #[must_use]
    pub fn is_default_namespace(&self, node: NodeId, namespace: &str) -> bool {
        self.lookup_namespace_uri(node, None).unwrap_or("") == namespace
    }

    /// `lookupPrefix(namespace)`.
    #[must_use]
    pub fn lookup_prefix(&self, node: NodeId, namespace: &str) -> Option<&str> {
        if namespace.is_empty() {
            return None;
        }
        let mut current = self.namespace_lookup_start(node);
        while let Some(element) = current {
            let data = self.element(element)?;
            if self.namespace_uri(data.ns) == Some(namespace)
                && let Some(prefix) = &data.prefix
            {
                return Some(prefix);
            }
            let declared = data
                .attrs
                .iter()
                .find(|a| a.prefix.as_deref() == Some("xmlns") && a.value == namespace);
            if let Some(attribute) = declared {
                return Some(attribute.local());
            }
            current = self.parent_element(element);
        }
        None
    }

    // ---- Ensembles de jetons (DOMTokenList) --------------------------------------------

    /// Jetons de l'attribut `attr` de `element` : séparés par des blancs
    /// ASCII, dans l'ordre, sans doublon.
    #[must_use]
    pub fn token_set(&self, element: NodeId, attr: &str) -> Vec<&str> {
        let mut tokens: Vec<&str> = Vec::new();
        let value = self.element(element).and_then(|e| e.attr(attr));
        for token in value.unwrap_or("").split_ascii_whitespace() {
            if !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        tokens
    }

    /// « Update steps » : écrit l'ensemble dans l'attribut, sauf s'il est
    /// vide et que l'attribut n'existe pas.
    fn write_token_set(&mut self, element: NodeId, attr: &str, tokens: &[String]) {
        let absent = self.element(element).is_none_or(|e| !e.has_attr(attr));
        if absent && tokens.is_empty() {
            return;
        }
        self.set_attr(element, attr, &tokens.join(" "));
    }

    fn owned_token_set(&self, element: NodeId, attr: &str) -> Vec<String> {
        self.token_set(element, attr)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// `DOMTokenList.add(tokens…)`.
    ///
    /// # Errors
    ///
    /// `SyntaxError` pour un jeton vide, `InvalidCharacterError` pour un
    /// jeton qui contient un blanc.
    pub fn token_set_add(
        &mut self,
        element: NodeId,
        attr: &str,
        added: &[&str],
    ) -> Result<(), DomError> {
        validate_tokens(added)?;
        let mut tokens = self.owned_token_set(element, attr);
        for token in added {
            if !tokens.iter().any(|t| t == token) {
                tokens.push((*token).to_owned());
            }
        }
        self.write_token_set(element, attr, &tokens);
        Ok(())
    }

    /// `DOMTokenList.remove(tokens…)`.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::token_set_add`].
    pub fn token_set_remove(
        &mut self,
        element: NodeId,
        attr: &str,
        removed: &[&str],
    ) -> Result<(), DomError> {
        validate_tokens(removed)?;
        let mut tokens = self.owned_token_set(element, attr);
        tokens.retain(|t| !removed.contains(&t.as_str()));
        self.write_token_set(element, attr, &tokens);
        Ok(())
    }

    /// `DOMTokenList.toggle(token, force)` ; rend vrai si le jeton est
    /// présent à la fin.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::token_set_add`].
    pub fn token_set_toggle(
        &mut self,
        element: NodeId,
        attr: &str,
        token: &str,
        force: Option<bool>,
    ) -> Result<bool, DomError> {
        validate_tokens(&[token])?;
        let mut tokens = self.owned_token_set(element, attr);
        let present = tokens.iter().any(|t| t == token);
        match (present, force) {
            (true, None | Some(false)) => {
                tokens.retain(|t| t != token);
                self.write_token_set(element, attr, &tokens);
                Ok(false)
            }
            (false, None | Some(true)) => {
                tokens.push(token.to_owned());
                self.write_token_set(element, attr, &tokens);
                Ok(true)
            }
            (present, _) => Ok(present),
        }
    }

    /// `DOMTokenList.replace(old, new)` ; rend faux si `old` est absent.
    ///
    /// # Errors
    ///
    /// Celles de [`Document::token_set_add`].
    pub fn token_set_replace(
        &mut self,
        element: NodeId,
        attr: &str,
        old: &str,
        new: &str,
    ) -> Result<bool, DomError> {
        validate_tokens(&[old, new])?;
        let mut tokens = self.owned_token_set(element, attr);
        if !tokens.iter().any(|t| t == old) {
            return Ok(false);
        }
        // Le premier des deux jetons prend la nouvelle valeur, l'autre disparaît.
        if let Some(first) = tokens.iter().position(|t| t == old || t == new) {
            new.clone_into(&mut tokens[first]);
            let mut index = 0;
            tokens.retain(|t| {
                let keep = index == first || (t != old && t != new);
                index += 1;
                keep
            });
        }
        self.write_token_set(element, attr, &tokens);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_element(doc: &mut Document) -> NodeId {
        doc.create_element("div", Namespace::Html, Vec::new())
    }

    #[test]
    fn names_are_validated_and_lowercased_on_html_elements() {
        let mut doc = Document::new();
        let div = html_element(&mut doc);
        assert_eq!(
            doc.set_attribute(div, "a=b", "x").map_err(|e| e.kind),
            Err(DomErrorKind::InvalidCharacter)
        );
        assert_eq!(doc.set_attribute(div, "DATA-X", "1"), Ok(()));
        assert_eq!(doc.get_attribute(div, "data-x"), Some("1"));
        assert_eq!(doc.get_attribute(div, "Data-X"), Some("1"));
        assert!(doc.remove_attribute(div, "DATA-x"));
        assert!(!doc.remove_attribute(div, "data-x"));
    }

    #[test]
    fn xml_documents_keep_the_case() {
        let mut doc = Document::new();
        let xml = doc.create_document();
        doc.set_html_document(xml, false);
        let div = html_element(&mut doc);
        doc.set_owner(div, xml);
        assert_eq!(doc.set_attribute(div, "Data", "1"), Ok(()));
        assert_eq!(doc.get_attribute(div, "data"), None);
        assert_eq!(doc.get_attribute(div, "Data"), Some("1"));
        let attr = doc
            .create_attribute(xml, "Mixed")
            .map(|a| doc.attr_data(a).map(|d| d.local.clone()));
        assert_eq!(attr, Ok(Some("Mixed".to_owned())));
    }

    #[test]
    fn toggle_follows_force() {
        let mut doc = Document::new();
        let div = html_element(&mut doc);
        assert_eq!(doc.toggle_attribute(div, "hidden", None), Ok(true));
        assert_eq!(doc.toggle_attribute(div, "hidden", Some(true)), Ok(true));
        assert_eq!(doc.toggle_attribute(div, "hidden", None), Ok(false));
        assert_eq!(doc.toggle_attribute(div, "hidden", Some(false)), Ok(false));
        assert_eq!(doc.get_attribute(div, "hidden"), None);
    }

    #[test]
    fn validate_and_extract_checks_prefix_against_namespace() {
        let mut doc = Document::new();
        let kind = |r: Result<QualifiedName, DomError>| r.map_err(|e| e.kind);
        assert_eq!(
            kind(doc.validate_and_extract("", "a:b", NameKind::Attribute)),
            Err(DomErrorKind::Namespace)
        );
        assert_eq!(
            kind(doc.validate_and_extract("urn:x", "xml:b", NameKind::Attribute)),
            Err(DomErrorKind::Namespace)
        );
        assert_eq!(
            kind(doc.validate_and_extract(XMLNS_NS, "a", NameKind::Attribute)),
            Err(DomErrorKind::Namespace)
        );
        assert_eq!(
            kind(doc.validate_and_extract("urn:x", "1a", NameKind::Element)),
            Err(DomErrorKind::InvalidCharacter)
        );
        let name = doc.validate_and_extract("urn:x", "p:local", NameKind::Element);
        assert_eq!(
            name.map(|n| (n.prefix, n.local)),
            Ok((Some("p".to_owned()), "local".to_owned()))
        );
    }

    #[test]
    fn namespaced_attributes_are_found_by_namespace_and_local_name() {
        let mut doc = Document::new();
        let div = html_element(&mut doc);
        assert_eq!(doc.set_attribute_ns(div, "urn:x", "p:a", "1"), Ok(()));
        assert_eq!(doc.set_attribute_ns(div, "urn:x", "q:a", "2"), Ok(()));
        assert_eq!(doc.get_attribute_ns(div, "urn:x", "a"), Some("2"));
        assert_eq!(doc.get_attribute_ns(div, "urn:unknown", "a"), None);
        assert_eq!(doc.get_attribute(div, "p:a"), Some("2"));
        assert!(doc.remove_attribute_ns(div, "urn:x", "a"));
        assert_eq!(doc.get_attribute_ns(div, "urn:x", "a"), None);
    }

    #[test]
    fn attr_nodes_move_only_when_free() {
        let mut doc = Document::new();
        let root = doc.root();
        let (a, b) = (html_element(&mut doc), html_element(&mut doc));
        let Ok(attr) = doc.create_attribute(root, "title") else {
            panic!("nom valide refusé");
        };
        doc.set_attr_value(attr, "x");
        assert_eq!(doc.set_attribute_node(a, attr), Ok(None));
        assert_eq!(doc.set_attribute_node(a, attr), Ok(Some(attr)));
        assert_eq!(
            doc.set_attribute_node(b, attr).map_err(|e| e.kind),
            Err(DomErrorKind::InUseAttribute)
        );
        assert_eq!(
            doc.remove_attribute_node(b, attr).map_err(|e| e.kind),
            Err(DomErrorKind::NotFound)
        );
        assert_eq!(doc.remove_named_item(a, "TITLE"), Ok(attr));
        assert_eq!(doc.attr_value(attr), Some("x"));
        assert_eq!(
            doc.remove_named_item(a, "title").map_err(|e| e.kind),
            Err(DomErrorKind::NotFound)
        );
    }

    #[test]
    fn namespaces_are_looked_up_through_ancestors() {
        let mut doc = Document::new();
        let root = doc.root();
        let outer = html_element(&mut doc);
        let inner = html_element(&mut doc);
        doc.append_child(root, outer);
        doc.append_child(outer, inner);
        assert_eq!(
            doc.set_attribute_ns(outer, XMLNS_NS, "xmlns:p", "urn:p"),
            Ok(())
        );
        assert_eq!(doc.lookup_namespace_uri(inner, Some("p")), Some("urn:p"));
        assert_eq!(doc.lookup_namespace_uri(inner, Some("xml")), Some(XML_NS));
        assert_eq!(doc.lookup_prefix(inner, "urn:p"), Some("p"));
        assert_eq!(doc.lookup_prefix(inner, ""), None);
        assert!(doc.is_default_namespace(inner, crate::HTML_NS));
        assert!(!doc.is_default_namespace(inner, "urn:p"));
    }

    #[test]
    fn token_sets_are_ordered_and_validated() {
        let mut doc = Document::new();
        let div = html_element(&mut doc);
        assert_eq!(
            doc.token_set_add(div, "class", &[""]).map_err(|e| e.kind),
            Err(DomErrorKind::Syntax)
        );
        assert_eq!(
            doc.token_set_add(div, "class", &["a b"])
                .map_err(|e| e.kind),
            Err(DomErrorKind::InvalidCharacter)
        );
        // Un retrait sur un attribut absent ne le crée pas.
        assert_eq!(doc.token_set_remove(div, "class", &["a"]), Ok(()));
        assert_eq!(doc.get_attribute(div, "class"), None);
        assert_eq!(doc.token_set_add(div, "class", &["a", "b", "a"]), Ok(()));
        assert_eq!(doc.get_attribute(div, "class"), Some("a b"));
        assert_eq!(doc.token_set_toggle(div, "class", "c", None), Ok(true));
        assert_eq!(
            doc.token_set_toggle(div, "class", "c", Some(true)),
            Ok(true)
        );
        assert_eq!(doc.token_set_toggle(div, "class", "a", None), Ok(false));
        assert_eq!(doc.token_set(div, "class"), vec!["b", "c"]);
        assert_eq!(doc.token_set_replace(div, "class", "x", "y"), Ok(false));
        assert_eq!(doc.token_set_replace(div, "class", "c", "b"), Ok(true));
        assert_eq!(doc.get_attribute(div, "class"), Some("b"));
    }
}
