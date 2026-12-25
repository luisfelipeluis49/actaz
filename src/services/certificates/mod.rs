//! Shared ICP-Brasil A1 certificate loading, mutual-TLS identity, XMLDSig, and detached CMS signing (#439, #436).
//!
//! Pure Rust (no OpenSSL). The TLS connection itself uses `reqwest 0.13` with `rustls` and `aws-lc-rs` (ADR 0093).
//! Secrets (`SecretBytes`, `SecretKey32`) are volatile-wiped on drop and never appear in `Debug`, logs, or errors.

pub mod c14n;
pub mod cms;
pub mod envelope;
pub mod error;
pub mod icp_brasil;
pub mod mtls;
pub mod pfx;
mod pfx_ber;
mod pfx_decode;
mod pfx_pbe;
pub mod secret;
pub mod xmldsig;

pub use cms::sign_cms_detached_at;
pub use envelope::{
    decrypt_field, encrypt_field, generate_dek, try_unwrap_dek_for_domain, unwrap_dek_for_domain, wrap_dek_for_domain,
    wrap_dek_with_app_key_for_domain,
};
pub use error::{CertificateError, IcpBrasilViolation};
pub use icp_brasil::{CertificateInfo, IcpBrasilTaxId, OID_ICP_BRASIL_CNPJ, OID_ICP_BRASIL_PF_DATA};
pub use mtls::{build_reqwest_identity, mtls_client_builder};
pub use pfx::{LoadedA1Certificate, MAX_PFX_BYTES, MAX_PFX_WAITERS, PfxOpenGate};
pub use secret::{SecretBytes, SecretKey32, wipe_bytes};
pub use xmldsig::{XmlSignatureAlgorithm, XmlSigner, sign_xml_enveloped};
