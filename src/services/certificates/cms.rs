//! Detached PKCS#7 / CMS `SignedData` (RFC 5652, SHA-256 + RSA-PKCS1v15) over raw bytes (#439, #436).

use const_oid::ObjectIdentifier;
use der::Encode;
use der::asn1::{OctetStringRef, UtcTime};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::error::CertificateError;
use super::icp_brasil::extract_issuer_and_serial_der;
use super::pfx::LoadedA1Certificate;

const OID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const OID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const OID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const OID_SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const OID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const OID_MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const OID_SIGNING_TIME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.5");

const TAG_SEQUENCE: u8 = 0x30;
const TAG_SET: u8 = 0x31;
const TAG_CONTEXT_0_CONSTRUCTED: u8 = 0xA0;

/// Creates a DER-encoded detached PKCS#7 / CMS `SignedData` signature over `content`
/// using `laravel::now()` as the signing time.
pub fn sign_cms_detached(cert: &LoadedA1Certificate, content: &[u8]) -> Result<Vec<u8>, CertificateError> {
    sign_cms_detached_at(cert, content, laravel::now().timestamp())
}

/// Creates a DER-encoded detached PKCS#7 / CMS `SignedData` signature over `content`
/// with an explicit `signing_time`.
pub fn sign_cms_detached_at(
    cert: &LoadedA1Certificate,
    content: &[u8],
    signing_time: Timestamp,
) -> Result<Vec<u8>, CertificateError> {
    let digest = Sha256::digest(content);
    let signed_attrs_inner = build_sorted_signed_attrs(&digest, signing_time)?;
    let attrs_as_set = der_wrap(TAG_SET, &signed_attrs_inner);
    let signature_bytes = cert.sign_rsa_sha256(&attrs_as_set)?;

    let signer_info = build_signer_info(cert, &signed_attrs_inner, &signature_bytes)?;
    let signed_data = build_signed_data(cert, &signer_info)?;
    wrap_content_info(&signed_data)
}

fn build_sorted_signed_attrs(digest: &[u8], signing_time: Timestamp) -> Result<Vec<u8>, CertificateError> {
    let ct_attr = build_attribute(OID_CONTENT_TYPE, &encode_oid(OID_DATA)?)?;
    let time_der = encode_signing_time(signing_time)?;
    let time_attr = build_attribute(OID_SIGNING_TIME, &time_der)?;
    let digest_der = OctetStringRef::new(digest)
        .map_err(|_| CertificateError::SigningFailed)?
        .to_der()
        .map_err(|_| CertificateError::SigningFailed)?;
    let digest_attr = build_attribute(OID_MESSAGE_DIGEST, &digest_der)?;

    let mut attrs = [ct_attr, time_attr, digest_attr];
    // X.690 §11.6: DER SET OF elements MUST be sorted in ascending lexicographic byte order.
    attrs.sort();
    let mut joined = Vec::new();
    for attr in attrs {
        joined.extend_from_slice(&attr);
    }
    Ok(joined)
}

fn build_attribute(oid: ObjectIdentifier, value_der: &[u8]) -> Result<Vec<u8>, CertificateError> {
    let mut body = encode_oid(oid)?;
    body.extend_from_slice(&der_wrap(TAG_SET, value_der));
    Ok(der_wrap(TAG_SEQUENCE, &body))
}

fn encode_signing_time(signing_time: Timestamp) -> Result<Vec<u8>, CertificateError> {
    let secs = u64::try_from(signing_time.as_second()).map_err(|_| CertificateError::SigningFailed)?;
    let utc = UtcTime::from_unix_duration(std::time::Duration::from_secs(secs))
        .map_err(|_| CertificateError::SigningFailed)?;
    utc.to_der().map_err(|_| CertificateError::SigningFailed)
}

fn build_signer_info(
    cert: &LoadedA1Certificate,
    signed_attrs_inner: &[u8],
    signature_bytes: &[u8],
) -> Result<Vec<u8>, CertificateError> {
    let (issuer_der, serial_der) = extract_issuer_and_serial_der(&cert.info().leaf_der)?;
    let mut sid_body = issuer_der;
    sid_body.extend_from_slice(&serial_der);
    let sid = der_wrap(TAG_SEQUENCE, &sid_body);

    let sha256_alg = alg_id_with_null(OID_SHA256)?;
    let sig_alg = alg_id_with_null(OID_SHA256_WITH_RSA)?;
    let sig_octet = OctetStringRef::new(signature_bytes)
        .map_err(|_| CertificateError::SigningFailed)?
        .to_der()
        .map_err(|_| CertificateError::SigningFailed)?;

    let mut body = Vec::new();
    body.extend_from_slice(&[0x02, 0x01, 0x01]); // version = 1 (IssuerAndSerialNumber)
    body.extend_from_slice(&sid);
    body.extend_from_slice(&sha256_alg);
    body.extend_from_slice(&der_wrap(TAG_CONTEXT_0_CONSTRUCTED, signed_attrs_inner));
    body.extend_from_slice(&sig_alg);
    body.extend_from_slice(&sig_octet);
    Ok(der_wrap(TAG_SEQUENCE, &body))
}

fn build_signed_data(cert: &LoadedA1Certificate, signer_info: &[u8]) -> Result<Vec<u8>, CertificateError> {
    let sha256_alg = alg_id_with_null(OID_SHA256)?;
    let digest_algs = der_wrap(TAG_SET, &sha256_alg);
    let encap_content_info = der_wrap(TAG_SEQUENCE, &encode_oid(OID_DATA)?);

    let mut certs_inner = cert.info().leaf_der.clone();
    for ca_der in &cert.info().chain_der {
        certs_inner.extend_from_slice(ca_der);
    }
    let certs_field = der_wrap(TAG_CONTEXT_0_CONSTRUCTED, &certs_inner);
    let signer_infos = der_wrap(TAG_SET, signer_info);

    let mut body = Vec::new();
    body.extend_from_slice(&[0x02, 0x01, 0x01]); // version = 1
    body.extend_from_slice(&digest_algs);
    body.extend_from_slice(&encap_content_info);
    body.extend_from_slice(&certs_field);
    body.extend_from_slice(&signer_infos);
    Ok(der_wrap(TAG_SEQUENCE, &body))
}

fn wrap_content_info(signed_data: &[u8]) -> Result<Vec<u8>, CertificateError> {
    let mut body = encode_oid(OID_SIGNED_DATA)?;
    body.extend_from_slice(&der_wrap(TAG_CONTEXT_0_CONSTRUCTED, signed_data));
    Ok(der_wrap(TAG_SEQUENCE, &body))
}

fn alg_id_with_null(oid: ObjectIdentifier) -> Result<Vec<u8>, CertificateError> {
    let mut body = encode_oid(oid)?;
    body.extend_from_slice(&[0x05, 0x00]); // ASN.1 NULL
    Ok(der_wrap(TAG_SEQUENCE, &body))
}

fn encode_oid(oid: ObjectIdentifier) -> Result<Vec<u8>, CertificateError> {
    oid.to_der().map_err(|_| CertificateError::SigningFailed)
}

fn der_wrap(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 5 + content.len());
    out.push(tag);
    encode_der_length(content.len(), &mut out);
    out.extend_from_slice(content);
    out
}

fn encode_der_length(len: usize, out: &mut Vec<u8>) {
    if len < 0x80 {
        out.push(len as u8);
        return;
    }
    let bytes = len.to_be_bytes();
    let first_non_zero = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
    let len_bytes = &bytes[first_non_zero..];
    out.push(0x80 | (len_bytes.len() as u8));
    out.extend_from_slice(len_bytes);
}
