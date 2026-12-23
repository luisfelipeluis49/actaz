//! Enveloped XMLDSig signing with Inclusive C14N 1.0 (#439, ADR 0086).
//!
//! Produces prefix-free `<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">` blocks with
//! `EndCertOnly` `<X509Certificate>` matching the Sistema Nacional NFS-e (avoiding error `E1228`)
//! and municipal web service manuals (including São Paulo SOAP requests with root `xmlns:xsi`/`xmlns:xsd`).

use base64::Engine;
use roxmltree::{Document, Node};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use super::c14n::{
    canonicalize_node, expected_reference_uri, find_direct_signature_for_uri, find_unique_target_element,
    parse_xml_safe, unnamespaced_id_values,
};
use super::error::CertificateError;
use super::pfx::LoadedA1Certificate;

const C14N_URI: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const ENVELOPED_URI: &str = "http://www.w3.org/2000/09/xmldsig#enveloped-signature";
const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";

/// Supported XMLDSig signature + digest pairs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XmlSignatureAlgorithm {
    /// RSA-SHA256 + SHA-256 (default for Sistema Nacional NFS-e / ICP-Brasil).
    #[default]
    RsaSha256,
    /// RSA-SHA1 + SHA-1 (for legacy municipal specs such as São Paulo NFS-e v3.4.2).
    RsaSha1,
}

impl XmlSignatureAlgorithm {
    pub const fn signature_method_uri(self) -> &'static str {
        match self {
            Self::RsaSha256 => "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256",
            Self::RsaSha1 => "http://www.w3.org/2000/09/xmldsig#rsa-sha1",
        }
    }

    pub const fn digest_method_uri(self) -> &'static str {
        match self {
            Self::RsaSha256 => "http://www.w3.org/2001/04/xmlenc#sha256",
            Self::RsaSha1 => "http://www.w3.org/2000/09/xmldsig#sha1",
        }
    }
}

/// Signs `xml` with an Enveloped XMLDSig targeting the unique element whose unnamespaced
/// `Id`/`ID`/`id` matches `target_id` (or the root element when `target_id` is empty).
///
/// Canonicalizes `<SignedInfo>` inside the full ancestor context at the insertion point so
/// inherited namespaces (`xmlns:xsi`, `xmlns:xsd`, etc.) and `xml:*` attributes match inclusive
/// W3C C14N 1.0 verifiers. Already-signed sibling or child elements are preserved.
pub fn sign_xml_enveloped(
    cert: &LoadedA1Certificate,
    xml: &str,
    target_id: &str,
    algorithm: XmlSignatureAlgorithm,
) -> Result<String, CertificateError> {
    let doc = parse_xml_safe(xml)?;
    let target = find_unique_target_element(&doc, target_id)?;
    let expected_uri = expected_reference_uri(target_id);
    let insertion_offset = resolve_insertion_offset(xml, &doc, target, &expected_uri)?;
    let canonical_target = canonicalize_node(target, None);
    let digest_b64 = compute_digest_b64(canonical_target.as_bytes(), algorithm);
    let signed_info_inner = build_signed_info(&expected_uri, &digest_b64, algorithm);
    let canonical_signed_info = canonicalize_signed_info_in_context(xml, insertion_offset, &signed_info_inner)?;
    let signature_bytes = sign_bytes(cert, canonical_signed_info.as_bytes(), algorithm)?;
    let signature_b64 = base64::engine::general_purpose::STANDARD.encode(signature_bytes);
    let cert_b64 = base64::engine::general_purpose::STANDARD.encode(&cert.info().leaf_der);
    let signature_block = format!(
        "<Signature xmlns=\"{XMLDSIG_NS}\">{signed_info_inner}<SignatureValue>{signature_b64}</SignatureValue><KeyInfo><X509Data><X509Certificate>{cert_b64}</X509Certificate></X509Data></KeyInfo></Signature>"
    );
    Ok(splice_at(xml, insertion_offset, &signature_block))
}

fn canonicalize_signed_info_in_context(
    xml: &str,
    insertion_offset: usize,
    signed_info_inner: &str,
) -> Result<String, CertificateError> {
    let probe_sig = format!("<Signature xmlns=\"{XMLDSIG_NS}\">{signed_info_inner}</Signature>");
    let probe_xml = splice_at(xml, insertion_offset, &probe_sig);
    let probe_end = insertion_offset + probe_sig.len();
    let probe_doc = parse_xml_safe(&probe_xml)?;
    let signed_info_node = probe_doc
        .descendants()
        .find(|n| {
            n.is_element()
                && n.range().start >= insertion_offset
                && n.range().end <= probe_end
                && n.tag_name().name() == "SignedInfo"
                && n.tag_name().namespace() == Some(XMLDSIG_NS)
        })
        .ok_or(CertificateError::UnsupportedXmlStructure)?;
    Ok(canonicalize_node(signed_info_node, None))
}

fn resolve_insertion_offset(
    xml: &str,
    doc: &Document<'_>,
    target: Node<'_, '_>,
    expected_uri: &str,
) -> Result<usize, CertificateError> {
    if target == doc.root_element() {
        if root_already_signed(target, expected_uri) {
            return Err(CertificateError::AlreadySigned);
        }
        return root_closing_tag_offset(xml, target.range().end);
    }
    if let Some(parent) = target.parent_element()
        && find_direct_signature_for_uri(parent, expected_uri).is_some()
    {
        return Err(CertificateError::AlreadySigned);
    }
    Ok(target.range().end)
}

fn root_already_signed(root: Node<'_, '_>, expected_uri: &str) -> bool {
    if find_direct_signature_for_uri(root, expected_uri).is_some() || find_direct_signature_for_uri(root, "").is_some()
    {
        return true;
    }
    if expected_uri.is_empty() {
        return unnamespaced_id_values(root)
            .into_iter()
            .any(|id| find_direct_signature_for_uri(root, &format!("#{id}")).is_some());
    }
    false
}

fn compute_digest_b64(bytes: &[u8], algorithm: XmlSignatureAlgorithm) -> String {
    let engine = base64::engine::general_purpose::STANDARD;
    match algorithm {
        XmlSignatureAlgorithm::RsaSha256 => engine.encode(Sha256::digest(bytes)),
        XmlSignatureAlgorithm::RsaSha1 => engine.encode(Sha1::digest(bytes)),
    }
}

fn sign_bytes(
    cert: &LoadedA1Certificate,
    bytes: &[u8],
    algorithm: XmlSignatureAlgorithm,
) -> Result<Vec<u8>, CertificateError> {
    match algorithm {
        XmlSignatureAlgorithm::RsaSha256 => cert.sign_rsa_sha256(bytes),
        XmlSignatureAlgorithm::RsaSha1 => cert.sign_rsa_sha1(bytes),
    }
}

fn build_signed_info(reference_uri: &str, digest_b64: &str, algorithm: XmlSignatureAlgorithm) -> String {
    let sig_uri = algorithm.signature_method_uri();
    let dig_uri = algorithm.digest_method_uri();
    format!(
        "<SignedInfo><CanonicalizationMethod Algorithm=\"{C14N_URI}\"></CanonicalizationMethod>\
<SignatureMethod Algorithm=\"{sig_uri}\"></SignatureMethod>\
<Reference URI=\"{reference_uri}\"><Transforms>\
<Transform Algorithm=\"{ENVELOPED_URI}\"></Transform>\
<Transform Algorithm=\"{C14N_URI}\"></Transform>\
</Transforms><DigestMethod Algorithm=\"{dig_uri}\"></DigestMethod>\
<DigestValue>{digest_b64}</DigestValue></Reference></SignedInfo>"
    )
}

fn splice_at(xml: &str, offset: usize, snippet: &str) -> String {
    let mut out = String::with_capacity(xml.len() + snippet.len());
    out.push_str(&xml[..offset]);
    out.push_str(snippet);
    out.push_str(&xml[offset..]);
    out
}

fn root_closing_tag_offset(xml: &str, end: usize) -> Result<usize, CertificateError> {
    xml[..end].rfind("</").ok_or(CertificateError::UnsupportedXmlStructure)
}
