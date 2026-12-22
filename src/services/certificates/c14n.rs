//! Inclusive XML Canonicalization 1.0 (without comments) per W3C REC-xml-c14n-20010315 (#439).

use std::collections::BTreeMap;

use roxmltree::{Document, Node, NodeType};

use super::error::CertificateError;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// Canonicalizes an element identified by `Id` (or the root element when `target_id` is empty).
/// When `enveloped` is true, any XMLDSig `<Signature>` subtree is excluded before canonicalization.
pub fn canonicalize_element(xml: &str, target_id: &str, enveloped: bool) -> Result<String, CertificateError> {
    let doc = Document::parse(xml).map_err(|err| CertificateError::XmlParseFailed(err.to_string()))?;
    let target = find_target_element(&doc, target_id)?;
    let mut out = String::with_capacity(xml.len());
    let empty_ns = BTreeMap::new();
    write_element(target, &empty_ns, true, enveloped, &mut out);
    Ok(out)
}

/// Canonicalizes a standalone XML fragment (such as `<SignedInfo xmlns="...">...</SignedInfo>`).
pub fn canonicalize_fragment(xml: &str) -> Result<String, CertificateError> {
    canonicalize_element(xml, "", false)
}

fn find_target_element<'a, 'input>(
    doc: &'a Document<'input>,
    target_id: &str,
) -> Result<Node<'a, 'input>, CertificateError> {
    if target_id.is_empty() {
        return Ok(doc.root_element());
    }
    doc.descendants()
        .find(|node| node.is_element() && element_has_id(*node, target_id))
        .ok_or_else(|| CertificateError::XmlElementNotFound(target_id.to_owned()))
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
    enveloped: bool,
    out: &mut String,
) {
    if enveloped && is_xmldsig_signature(node) {
        return;
    }
    let current_ns = collect_in_scope_namespaces(node);
    let qname = element_qname(node);
    out.push('<');
    out.push_str(&qname);
    write_namespace_decls(&current_ns, parent_ns, is_subtree_root, out);
    write_sorted_attributes(node, out);
    out.push('>');
    write_children(node, &current_ns, enveloped, out);
    out.push_str("</");
    out.push_str(&qname);
    out.push('>');
}

fn write_children(node: Node<'_, '_>, current_ns: &BTreeMap<String, String>, enveloped: bool, out: &mut String) {
    for child in node.children() {
        match child.node_type() {
            NodeType::Element => write_element(child, current_ns, false, enveloped, out),
            NodeType::Text => write_escaped_text(child.text().unwrap_or_default(), out),
            NodeType::PI => write_pi(child, out),
            NodeType::Root | NodeType::Comment => {}
        }
    }
}

fn is_xmldsig_signature(node: Node<'_, '_>) -> bool {
    node.tag_name().name() == "Signature" && node.tag_name().namespace() == Some(XMLDSIG_NS)
}

fn element_qname(node: Node<'_, '_>) -> String {
    let local = node.tag_name().name();
    match node.tag_name().namespace().and_then(|uri| node.lookup_prefix(uri)) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}:{local}"),
        _ => local.to_owned(),
    }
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

fn write_sorted_attributes(node: Node<'_, '_>, out: &mut String) {
    let mut attrs: Vec<_> = node.attributes().collect();
    attrs.sort_by(|a, b| {
        let key_a = (a.namespace().unwrap_or(""), a.name());
        let key_b = (b.namespace().unwrap_or(""), b.name());
        key_a.cmp(&key_b)
    });
    for attr in attrs {
        out.push(' ');
        if let Some(prefix) = attr.namespace().and_then(|uri| attr_prefix(node, uri)) {
            out.push_str(prefix);
            out.push(':');
        }
        out.push_str(attr.name());
        out.push_str("=\"");
        write_escaped_attr(attr.value(), out);
        out.push('"');
    }
}

fn attr_prefix<'a>(node: Node<'a, '_>, uri: &str) -> Option<&'a str> {
    if uri == XML_NS {
        return Some("xml");
    }
    node.lookup_prefix(uri).filter(|p| !p.is_empty())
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
