//! Mutual-TLS `reqwest::Identity` builder for Laravel for Rust's `reqwest 0.13` (`rustls-no-provider` + `ring`) (#439, #436).

use std::time::Duration;

use base64::Engine;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::redirect::Policy;

use super::error::CertificateError;
use super::pfx::LoadedA1Certificate;
use super::secret::SecretBytes;

/// Builds a `reqwest::Identity` from an unlocked A1 certificate (private key + leaf + chain).
///
/// Laravel for Rust compiles `reqwest 0.13` with `rustls-no-provider` and installs `rustls::crypto::ring`
/// as the process-wide crypto provider. `reqwest::Identity::from_pem` parses PKCS#8 private keys and
/// X.509 certificate chains directly into `rustls_pki_types` without OpenSSL. The intermediate PEM
/// buffer containing the private key is stored in `SecretBytes` and volatile-wiped before return.
pub fn build_reqwest_identity(cert: &LoadedA1Certificate) -> Result<reqwest::Identity, CertificateError> {
    let pem = build_identity_pem(cert);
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

fn build_identity_pem(cert: &LoadedA1Certificate) -> SecretBytes {
    let mut buf = Vec::with_capacity(4096);
    write_pem_block(&mut buf, "PRIVATE KEY", cert.private_key_pkcs8_der());
    write_pem_block(&mut buf, "CERTIFICATE", &cert.info().leaf_der);
    for ca_der in &cert.info().chain_der {
        write_pem_block(&mut buf, "CERTIFICATE", ca_der);
    }
    SecretBytes::new(buf)
}

fn write_pem_block(out: &mut Vec<u8>, label: &str, der: &[u8]) {
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    out.extend_from_slice(b"-----BEGIN ");
    out.extend_from_slice(label.as_bytes());
    out.extend_from_slice(b"-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.extend_from_slice(chunk);
        out.push(b'\n');
    }
    out.extend_from_slice(b"-----END ");
    out.extend_from_slice(label.as_bytes());
    out.extend_from_slice(b"-----\n");
}
