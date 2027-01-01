//! Analyseur HTML de Rutilium.
//!
//! Deux étages, comme dans Blink : le [`tokenizer`] (machine à états du
//! standard WHATWG) et le constructeur d'arbre ([`parse_document`]), qui
//! produit un [`rutilium_dom::Document`]. Les documents XML (XHTML, SVG, XML
//! quelconque) passent par [`parse_xml`].
//!
//! ```
//! let doc = rutilium_html::parse_document("<!DOCTYPE html><p>Bonjour <b>Rutilium");
//! let body = doc.find_html_element(doc.root(), "body").expect("body implicite");
//! assert_eq!(doc.text_content(body), "Bonjour Rutilium");
//! ```

pub mod encoding;
mod encoding_legacy;
mod encoding_multibyte;
mod encoding_tables;
mod entities;
pub mod tokenizer;
mod tree_builder;
mod xml;

pub use tree_builder::{parse_document, parse_fragment};
pub use xml::{XmlError, parse_xml};
