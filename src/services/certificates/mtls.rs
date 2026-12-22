//! Mutual-TLS `reqwest::Identity` builder for Laravel for Rust's `reqwest 0.13` (`rustls-no-provider` + `ring`) (#439, #436).

use std::time::Duration;

use base64::Engine;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::redirect::Policy;

use super::error::CertificateError;
use super::pfx::LoadedA1Certificate;
use super::secret::SecretBytes;

const PEM_LINE_WIDTH: usize = 64;

/// Builds a `reqwest::Identity` from an unlocked A1 certificate (private key + leaf + chain).
///
/// Encodes the intermediate PEM buffer into an exact-sized `SecretBytes` (zero reallocations)
/// using a `SecretBytes` scratch buffer for the private-key base64 so ActaZ's own intermediate
/// buffers are volatile-wiped on drop before return. Note: the private key copy parsed inside
/// `reqwest::Identity` / `rustls` lives inside the HTTP client for the client's lifetime and
/// is not explicitly zeroized by `rustls-pki-types` on drop (see ADR 0086).
pub fn build_reqwest_identity(cert: &LoadedA1Certificate) -> Result<reqwest::Identity, CertificateError> {
    let pem = build_identity_pem(cert)?;
    reqwest::Identity::from_pem(pem.as_slice()).map_err(|_| CertificateError::TlsIdentityFailed)
}

/// Builds a hardened `reqwest::ClientBuilder` configured with the A1 mutual-TLS identity,
/// redirects disabled, and the requested timeout.
pub fn mtls_client_builder(
    cert: &LoadedA1Certificate,
    timeout: Duration,
) -> Result<reqwest::ClientBuilder, CertificateError> {
    let identity = build_reqwest_identity(cert)?;
    Ok(reqwest::Client::builder()
        .identity(identity)
        .redirect(Policy::none())
        .timeout(timeout))
}

pub(crate) fn build_identity_pem(cert: &LoadedA1Certificate) -> Result<SecretBytes, CertificateError> {
    let total_len = exact_pem_block_len("PRIVATE KEY", cert.private_key_pkcs8_der().len())
        + exact_pem_block_len("CERTIFICATE", cert.info().leaf_der.len())
        + cert
            .info()
            .chain_der
            .iter()
            .map(|der| exact_pem_block_len("CERTIFICATE", der.len()))
            .sum::<usize>();
    let mut out = SecretBytes::with_capacity(total_len);
    write_secret_pem_block(&mut out, "PRIVATE KEY", cert.private_key_pkcs8_der())?;
    write_secret_pem_block(&mut out, "CERTIFICATE", &cert.info().leaf_der)?;
    for ca_der in &cert.info().chain_der {
        write_secret_pem_block(&mut out, "CERTIFICATE", ca_der)?;
    }
    debug_assert_eq!(out.len(), total_len);
    debug_assert_eq!(out.capacity(), total_len);
    Ok(out)
}

fn exact_b64_len(der_len: usize) -> usize {
    der_len.div_ceil(3) * 4
}

fn exact_pem_block_len(label: &str, der_len: usize) -> usize {
    let b64_len = exact_b64_len(der_len);
    let line_breaks = b64_len.div_ceil(PEM_LINE_WIDTH);
    "-----BEGIN ".len()
        + label.len()
        + "-----\n".len()
        + b64_len
        + line_breaks
        + "-----END ".len()
        + label.len()
        + "-----\n".len()
}

fn write_secret_pem_block(out: &mut SecretBytes, label: &str, der: &[u8]) -> Result<(), CertificateError> {
    let b64_len = exact_b64_len(der.len());
    let mut b64 = SecretBytes::zeroed(b64_len);
    let written = base64::engine::general_purpose::STANDARD
        .encode_slice(der, b64.as_mut_slice())
        .map_err(|_| CertificateError::TlsIdentityFailed)?;
    out.extend_from_slice(b"-----BEGIN ");
    out.extend_from_slice(label.as_bytes());
    out.extend_from_slice(b"-----\n");
    for chunk in b64.as_slice()[..written].chunks(PEM_LINE_WIDTH) {
        out.extend_from_slice(chunk);
        out.push(b'\n');
    }
    out.extend_from_slice(b"-----END ");
    out.extend_from_slice(label.as_bytes());
    out.extend_from_slice(b"-----\n");
    Ok(())
}
