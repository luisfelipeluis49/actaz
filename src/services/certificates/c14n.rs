//! Inclusive XML Canonicalization 1.0 (without comments) per W3C REC-xml-c14n-20010315 (#439).

use std::collections::{BTreeMap, BTreeSet};

use roxmltree::{Document, Node, NodeId, NodeType};

use super::error::CertificateError;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// Canonicalizes an element identified by an unnamespaced `Id`/`ID`/`id` (or root when `target_id` is empty).
/// When `enveloped` is true, excludes only a direct-child XMLDSig `<Signature>` whose `<Reference URI>`
/// matches the target's URI, preserving any sibling or deeper `<Signature>` elements.
pub fn canonicalize_element(xml: &str, target_id: &str, enveloped: bool) -> Result<String, CertificateError> {
    let doc = parse_xml_safe(xml)?;
    let target = find_unique_target_element(&doc, target_id)?;
    let exclude = if enveloped {
        let expected_uri = expected_reference_uri(target_id);
        find_direct_signature_for_uri(target, &expected_uri).map(|n| n.id())
    } else {
        None
    };
    Ok(canonicalize_node(target, exclude))
}

/// Canonicalizes a standalone XML fragment (such as `<SignedInfo xmlns="...">...</SignedInfo>`).
pub fn canonicalize_fragment(xml: &str) -> Result<String, CertificateError> {
    canonicalize_element(xml, "", false)
}

/// Parses XML returning only the line/column position on error (never raw XML text or Ids).
pub(crate) fn parse_xml_safe(xml: &str) -> Result<Document<'_>, CertificateError> {
    Document::parse(xml).map_err(|err| {
        let pos = err.pos();
        CertificateError::XmlParseFailed {
            line: pos.row,
            col: pos.col,
        }
    })
}

/// Canonicalizes a single parsed `Node` in its full ancestor document context (inheriting ancestor
/// namespaces and `xml:*` attributes per W3C C14N 1.0 §2.4), optionally excluding `exclude_node`.
pub(crate) fn canonicalize_node(node: Node<'_, '_>, exclude_node: Option<NodeId>) -> String {
    let mut out = String::with_capacity(node.range().len() + 64);
    let empty_ns = BTreeMap::new();
    write_element(node, &empty_ns, true, exclude_node, &mut out);
    out
}

/// Validates `target_id` characters and finds the unique matching element across unnamespaced `Id`/`ID`/`id`.
/// For whole-document signing (`target_id.is_empty()`), refuses processing instructions outside the root element.
pub(crate) fn find_unique_target_element<'a, 'input>(
    doc: &'a Document<'input>,
    target_id: &str,
) -> Result<Node<'a, 'input>, CertificateError> {
    if target_id.is_empty() {
        if doc.root().children().any(|n| n.node_type() == NodeType::PI) {
            return Err(CertificateError::UnsupportedXmlStructure);
        }
        return Ok(doc.root_element());
    }
    validate_xml_id(target_id)?;
    let mut found: Option<Node<'a, 'input>> = None;
    let mut total_matches = 0usize;
    for node in doc.descendants().filter(Node::is_element) {
        if has_conflicting_xml_id(node, target_id) {
            return Err(CertificateError::DuplicateXmlId);
        }
        let count = count_unnamespaced_id_matches(node, target_id);
        if count > 0 {
            total_matches += count;
            if found.is_none() {
                found = Some(node);
            }
        }
    }
    match total_matches {
        0 => Err(CertificateError::XmlElementNotFound),
        1 => Ok(found.expect("single match")),
        _ => Err(CertificateError::DuplicateXmlId),
    }
}

fn has_conflicting_xml_id(node: Node<'_, '_>, target_id: &str) -> bool {
    node.attributes()
        .any(|attr| attr.namespace() == Some(XML_NS) && attr.name() == "id" && attr.value() == target_id)
}

/// Returns any unnamespaced `Id`/`ID`/`id` values declared directly on `node`.
pub(crate) fn unnamespaced_id_values<'a>(node: Node<'a, 'a>) -> Vec<&'a str> {
    node.attributes()
        .filter(|attr| attr.namespace().is_none() && matches!(attr.name(), "Id" | "ID" | "id"))
        .map(|attr| attr.value())
        .collect()
}

pub(crate) fn expected_reference_uri(target_id: &str) -> String {
    if target_id.is_empty() {
        String::new()
    } else {
        format!("#{target_id}")
    }
}

pub(crate) fn is_xmldsig_signature(node: Node<'_, '_>) -> bool {
    node.tag_name().name() == "Signature" && node.tag_name().namespace() == Some(XMLDSIG_NS)
}

/// Returns a direct-child XMLDSig `<Signature>` of `parent` whose `<Reference URI>` equals `expected_uri`.
pub(crate) fn find_direct_signature_for_uri<'a, 'input>(
    parent: Node<'a, 'input>,
    expected_uri: &str,
) -> Option<Node<'a, 'input>> {
    parent
        .children()
        .rfind(|c| c.is_element() && is_xmldsig_signature(*c) && signature_targets_uri(*c, expected_uri))
}

fn signature_targets_uri(sig: Node<'_, '_>, expected_uri: &str) -> bool {
    let Some(signed_info) = sig.children().find(|n| {
        n.is_element() && n.tag_name().name() == "SignedInfo" && n.tag_name().namespace() == Some(XMLDSIG_NS)
    }) else {
        return false;
    };
    signed_info.children().any(|n| {
        n.is_element()
            && n.tag_name().name() == "Reference"
            && n.tag_name().namespace() == Some(XMLDSIG_NS)
            && n.attributes()
                .any(|a| a.namespace().is_none() && a.name() == "URI" && a.value() == expected_uri)
    })
}

fn validate_xml_id(target_id: &str) -> Result<(), CertificateError> {
    let mut chars = target_id.chars();
    let Some(first) = chars.next() else {
        return Ok(());
    };
    let valid_start = first.is_ascii_alphabetic() || first == '_';
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !valid_start || !valid_rest {
        return Err(CertificateError::InvalidXmlId);
    }
    Ok(())
}

fn count_unnamespaced_id_matches(node: Node<'_, '_>, target_id: &str) -> usize {
    node.attributes()
        .filter(|attr| {
            attr.namespace().is_none() && matches!(attr.name(), "Id" | "ID" | "id") && attr.value() == target_id
        })
        .count()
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
