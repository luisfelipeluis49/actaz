//! Enveloped XMLDSig signing with Inclusive C14N 1.0 (#439, ADR 0086).
//!
//! Produces prefix-free `<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">` blocks with
//! `EndCertOnly` `<X509Certificate>` matching the Sistema Nacional NFS-e (avoiding error `E1228`)
//! and municipal web service manuals.

use base64::Engine;
use roxmltree::Document;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use super::c14n::{canonicalize_element, canonicalize_fragment};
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

/// Signs `xml` with an Enveloped XMLDSig targeting the element whose `Id` matches `target_id`
/// (or the root element when `target_id` is empty).
///
/// Inserts `<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">...</Signature>` immediately
/// after the signed element (or right before the root closing tag when `target_id` is empty).
pub fn sign_xml_enveloped(
    cert: &LoadedA1Certificate,
    xml: &str,
    target_id: &str,
    algorithm: XmlSignatureAlgorithm,
) -> Result<String, CertificateError> {
    let canonical_target = canonicalize_element(xml, target_id, true)?;
    let digest_b64 = compute_digest_b64(canonical_target.as_bytes(), algorithm);
    let signed_info_with_ns = build_signed_info(target_id, &digest_b64, algorithm, true);
    let canonical_signed_info = canonicalize_fragment(&signed_info_with_ns)?;
    let signature_bytes = sign_bytes(cert, canonical_signed_info.as_bytes(), algorithm)?;
    let signature_b64 = base64::engine::general_purpose::STANDARD.encode(signature_bytes);
    let cert_b64 = base64::engine::general_purpose::STANDARD.encode(&cert.info().leaf_der);
    let signed_info_inner = build_signed_info(target_id, &digest_b64, algorithm, false);
    let signature_block = format!(
        "<Signature xmlns=\"{XMLDSIG_NS}\">{signed_info_inner}<SignatureValue>{signature_b64}</SignatureValue><KeyInfo><X509Data><X509Certificate>{cert_b64}</X509Certificate></X509Data></KeyInfo></Signature>"
    );
    insert_signature_block(xml, target_id, &signature_block)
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

fn build_signed_info(
    target_id: &str,
    digest_b64: &str,
    algorithm: XmlSignatureAlgorithm,
    include_xmlns: bool,
) -> String {
    let open = if include_xmlns {
        format!("<SignedInfo xmlns=\"{XMLDSIG_NS}\">")
    } else {
        "<SignedInfo>".to_owned()
    };
    let reference_uri = if target_id.is_empty() {
        String::new()
    } else {
        format!("#{target_id}")
    };
    let sig_uri = algorithm.signature_method_uri();
    let dig_uri = algorithm.digest_method_uri();
    format!(
        "{open}<CanonicalizationMethod Algorithm=\"{C14N_URI}\"></CanonicalizationMethod>\
<SignatureMethod Algorithm=\"{sig_uri}\"></SignatureMethod>\
<Reference URI=\"{reference_uri}\"><Transforms>\
<Transform Algorithm=\"{ENVELOPED_URI}\"></Transform>\
<Transform Algorithm=\"{C14N_URI}\"></Transform>\
</Transforms><DigestMethod Algorithm=\"{dig_uri}\"></DigestMethod>\
<DigestValue>{digest_b64}</DigestValue></Reference></SignedInfo>"
    )
}

fn insert_signature_block(xml: &str, target_id: &str, signature_block: &str) -> Result<String, CertificateError> {
    let doc = Document::parse(xml).map_err(|err| CertificateError::XmlParseFailed(err.to_string()))?;
    let insertion_offset = if target_id.is_empty() {
        root_closing_tag_offset(xml, doc.root_element().range().end)?
    } else {
        let target = doc
            .descendants()
            .find(|node| {
                node.is_element()
                    && (node.attribute("Id") == Some(target_id)
                        || node.attribute("ID") == Some(target_id)
                        || node.attribute("id") == Some(target_id))
            })
            .ok_or_else(|| CertificateError::XmlElementNotFound(target_id.to_owned()))?;
        if target == doc.root_element() {
            root_closing_tag_offset(xml, target.range().end)?
        } else {
            target.range().end
        }
    };
    let mut out = String::with_capacity(xml.len() + signature_block.len());
    out.push_str(&xml[..insertion_offset]);
    out.push_str(signature_block);
    out.push_str(&xml[insertion_offset..]);
    Ok(out)
}

fn root_closing_tag_offset(xml: &str, end: usize) -> Result<usize, CertificateError> {
    xml[..end]
        .rfind("</")
        .ok_or_else(|| CertificateError::XmlParseFailed("root element has no closing tag".to_owned()))
}
