//! Inclusive XML Canonicalization 1.0 (without comments) per W3C REC-xml-c14n-20010315 (#439).

use std::collections::{BTreeMap, BTreeSet};

use roxmltree::{Document, Node, NodeId, NodeType};

use super::error::CertificateError;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// Canonicalizes an element identified by `Id` (or the root element when `target_id` is empty).
/// When `enveloped` is true, excludes only a direct-child XMLDSig `<Signature>` of the target,
/// preserving any `<Signature>` inside deeper already-signed child elements.
pub fn canonicalize_element(xml: &str, target_id: &str, enveloped: bool) -> Result<String, CertificateError> {
    let doc = Document::parse(xml).map_err(|err| CertificateError::XmlParseFailed(err.to_string()))?;
    let target = find_unique_target_element(&doc, target_id)?;
    let exclude = if enveloped {
        target
            .children()
            .rfind(|c| c.is_element() && is_xmldsig_signature(*c))
            .map(|c| c.id())
    } else {
        None
    };
    Ok(canonicalize_node(target, exclude))
}

/// Canonicalizes a standalone XML fragment (such as `<SignedInfo xmlns="...">...</SignedInfo>`).
pub fn canonicalize_fragment(xml: &str) -> Result<String, CertificateError> {
    canonicalize_element(xml, "", false)
}

/// Canonicalizes a single parsed `Node` in its full ancestor document context (inheriting ancestor
/// namespaces and `xml:*` attributes per W3C C14N 1.0 §2.4), optionally excluding `exclude_node`.
pub(crate) fn canonicalize_node(node: Node<'_, '_>, exclude_node: Option<NodeId>) -> String {
    let mut out = String::with_capacity(node.range().len() + 64);
    let empty_ns = BTreeMap::new();
    write_element(node, &empty_ns, true, exclude_node, &mut out);
    out
}

/// Validates `target_id` characters and finds the unique matching element across `Id`/`ID`/`id`.
pub(crate) fn find_unique_target_element<'a, 'input>(
    doc: &'a Document<'input>,
    target_id: &str,
) -> Result<Node<'a, 'input>, CertificateError> {
    if target_id.is_empty() {
        return Ok(doc.root_element());
    }
    validate_xml_id(target_id)?;
    let mut matches = doc
        .descendants()
        .filter(|node| node.is_element() && element_has_id(*node, target_id));
    let first = matches
        .next()
        .ok_or_else(|| CertificateError::XmlElementNotFound(target_id.to_owned()))?;
    if matches.next().is_some() {
        return Err(CertificateError::DuplicateXmlId(target_id.to_owned()));
    }
    Ok(first)
}

pub(crate) fn is_xmldsig_signature(node: Node<'_, '_>) -> bool {
    node.tag_name().name() == "Signature" && node.tag_name().namespace() == Some(XMLDSIG_NS)
}

fn validate_xml_id(target_id: &str) -> Result<(), CertificateError> {
    let mut chars = target_id.chars();
    let Some(first) = chars.next() else {
        return Ok(());
    };
    let valid_start = first.is_ascii_alphabetic() || first == '_';
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !valid_start || !valid_rest {
        return Err(CertificateError::InvalidXmlId(target_id.to_owned()));
    }
    Ok(())
}

fn element_has_id(node: Node<'_, '_>, target_id: &str) -> bool {
    node.attribute("Id") == Some(target_id)
        || node.attribute("ID") == Some(target_id)
        || node.attribute("id") == Some(target_id)
}

fn write_element(
    node: Node<'_, '_>,
    parent_ns: &BTreeMap<String, String>,
    is_subtree_root: bool,
    exclude_node: Option<NodeId>,
    out: &mut String,
) {
    if exclude_node == Some(node.id()) {
        return;
    }
    let current_ns = collect_in_scope_namespaces(node);
    let qname = element_qname(node);
    out.push('<');
    out.push_str(qname);
    write_namespace_decls(&current_ns, parent_ns, is_subtree_root, out);
    write_sorted_attributes(node, is_subtree_root, out);
    out.push('>');
    write_children(node, &current_ns, exclude_node, out);
    out.push_str("</");
    out.push_str(qname);
    out.push('>');
}

fn write_children(
    node: Node<'_, '_>,
    current_ns: &BTreeMap<String, String>,
    exclude_node: Option<NodeId>,
    out: &mut String,
) {
    for child in node.children() {
        match child.node_type() {
            NodeType::Element => write_element(child, current_ns, false, exclude_node, out),
            NodeType::Text => write_escaped_text(child.text().unwrap_or_default(), out),
            NodeType::PI => write_pi(child, out),
            NodeType::Root | NodeType::Comment => {}
        }
    }
}

/// Extracts the exact original QName from the source XML so duplicate prefixes bound to one URI
/// retain their original prefix without relying on `lookup_prefix`.
fn element_qname<'input>(node: Node<'_, 'input>) -> &'input str {
    let raw = &node.document().input_text()[node.range()];
    let after_lt = raw.strip_prefix('<').unwrap_or(raw);
    let end = after_lt
        .find([' ', '\t', '\r', '\n', '/', '>'])
        .unwrap_or(after_lt.len());
    &after_lt[..end]
}

fn collect_in_scope_namespaces(node: Node<'_, '_>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for ns in node.namespaces() {
        let prefix = ns.name().unwrap_or_default();
        if prefix == "xml" || ns.uri() == XML_NS {
            continue;
        }
        map.entry(prefix.to_owned()).or_insert_with(|| ns.uri().to_owned());
    }
    map
}

fn write_namespace_decls(
    current: &BTreeMap<String, String>,
    parent: &BTreeMap<String, String>,
    is_subtree_root: bool,
    out: &mut String,
) {
    let parent_default = parent.get("").map(String::as_str).unwrap_or("");
    let current_default = current.get("").map(String::as_str).unwrap_or("");
    if (is_subtree_root && !current_default.is_empty()) || (!is_subtree_root && current_default != parent_default) {
        out.push_str(" xmlns=\"");
        write_escaped_attr(current_default, out);
        out.push('"');
    }
    for (prefix, uri) in current {
        if prefix.is_empty() {
            continue;
        }
        let unchanged = !is_subtree_root && parent.get(prefix).map(String::as_str) == Some(uri.as_str());
        if !unchanged && !uri.is_empty() {
            out.push_str(" xmlns:");
            out.push_str(prefix);
            out.push_str("=\"");
            write_escaped_attr(uri, out);
            out.push('"');
        }
    }
}

fn write_sorted_attributes(node: Node<'_, '_>, is_subtree_root: bool, out: &mut String) {
    let input = node.document().input_text();
    let mut entries: Vec<(&str, &str, String, &str)> = Vec::new();
    let mut seen_xml_attrs: BTreeSet<&str> = BTreeSet::new();
    for attr in node.attributes() {
        let ns = attr.namespace().unwrap_or("");
        if ns == XML_NS {
            seen_xml_attrs.insert(attr.name());
        }
        entries.push((ns, attr.name(), input[attr.range_qname()].to_owned(), attr.value()));
    }
    if is_subtree_root {
        collect_inherited_xml_attrs(node, &mut seen_xml_attrs, &mut entries);
    }
    entries.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    for (_, _, qname, value) in entries {
        out.push(' ');
        out.push_str(&qname);
        out.push_str("=\"");
        write_escaped_attr(value, out);
        out.push('"');
    }
}

fn collect_inherited_xml_attrs<'a>(
    node: Node<'a, 'a>,
    seen: &mut BTreeSet<&'a str>,
    entries: &mut Vec<(&'a str, &'a str, String, &'a str)>,
) {
    for ancestor in node.ancestors().skip(1) {
        if !ancestor.is_element() {
            continue;
        }
        for attr in ancestor.attributes() {
            if attr.namespace() == Some(XML_NS) && seen.insert(attr.name()) {
                entries.push((XML_NS, attr.name(), format!("xml:{}", attr.name()), attr.value()));
            }
        }
    }
}

fn write_escaped_text(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            other => out.push(other),
        }
    }
}

fn write_escaped_attr(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            other => out.push(other),
        }
    }
}

fn write_pi(node: Node<'_, '_>, out: &mut String) {
    let Some(pi) = node.pi() else { return };
    out.push_str("<?");
    out.push_str(pi.target);
    if let Some(val) = pi.value {
        out.push(' ');
        out.push_str(val);
    }
    out.push_str("?>");
}
