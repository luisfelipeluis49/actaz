//! Pure-Rust PKCS#12 (`.pfx`/`.p12`) loader for ICP-Brasil A1 certificates (#439, #436).
//!
//! Validates X.509 v3 shape, owner CPF/CNPJ, private-key-to-leaf-SPKI match, and validity dates.
//! Chain trust and revocation are checked by the receiving tax authority or court portal.
//! Callers on an async runtime should use `LoadedA1Certificate::open_async` so PBKDF2/key
//! parsing runs on Tokio's blocking pool.

use std::fmt;

use laravel::time::Timestamp;
use p12_keystore::error::Error as P12Error;
use p12_keystore::{KeyStore, Pkcs12Archive, Pkcs12ImportPolicy};
use pkcs8::{DecodePrivateKey, EncodePublicKey};
use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use sha1::Sha1;
use sha2::Sha256;

use super::error::CertificateError;
use super::icp_brasil::{CertificateInfo, extract_spki_der, is_ca_certificate, parse_icp_brasil_certificate};
use super::secret::SecretBytes;

/// Maximum accepted `.pfx`/`.p12` input size (64 KiB) to bound PBKDF2/ASN.1 CPU work.
pub const MAX_PFX_BYTES: usize = 64 * 1024;

/// Unlocked ICP-Brasil A1 certificate ready for mTLS identity construction and signing.
///
/// Private key bytes are kept in `SecretBytes` (volatile-wiped on drop) and holder PII/keys
/// are redacted in `Debug`.
pub struct LoadedA1Certificate {
    info: CertificateInfo,
    private_key_pkcs8: SecretBytes,
}

impl fmt::Debug for LoadedA1Certificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedA1Certificate")
            .field("info", &self.info)
            .field("private_key", &"[REDACTED]")
            .finish()
    }
}

impl LoadedA1Certificate {
    /// Opens an A1 `.pfx`/`.p12` archive on Tokio's blocking thread pool so PBKDF2 does not stall workers.
    pub async fn open_async(
        pfx_bytes: SecretBytes,
        password: SecretBytes,
        now: Timestamp,
    ) -> Result<Self, CertificateError> {
        tokio::task::spawn_blocking(move || {
            let pin = password.as_str().map_err(|_| CertificateError::WrongPassword)?;
            Self::open(pfx_bytes.as_slice(), pin, now)
        })
        .await
        .map_err(|_| CertificateError::MalformedPfx)?
    }

    /// Opens an A1 `.pfx`/`.p12` archive, validates key-cert match, ICP-Brasil shape, and validity at `now`.
    pub fn open(pfx_bytes: &[u8], password: &str, now: Timestamp) -> Result<Self, CertificateError> {
        let loaded = Self::open_ignoring_validity(pfx_bytes, password)?;
        loaded.info.check_validity(now)?;
        Ok(loaded)
    }

    /// Opens an A1 `.pfx`/`.p12` archive and validates key-cert match and ICP-Brasil shape without checking timestamps.
    pub fn open_ignoring_validity(pfx_bytes: &[u8], password: &str) -> Result<Self, CertificateError> {
        if pfx_bytes.is_empty() {
            return Err(CertificateError::MalformedPfx);
        }
        if pfx_bytes.len() > MAX_PFX_BYTES {
            return Err(CertificateError::PfxTooLarge {
                max_bytes: MAX_PFX_BYTES,
            });
        }
        let extracted = extract_key_and_chain(pfx_bytes, password)?;
        verify_rsa_key_matches_leaf(&extracted.key_der, &extracted.leaf_der)?;
        let info = parse_icp_brasil_certificate(extracted.leaf_der, extracted.chain_der)?;
        Ok(Self {
            info,
            private_key_pkcs8: extracted.key_der,
        })
    }

    pub fn info(&self) -> &CertificateInfo {
        &self.info
    }

    pub(crate) fn private_key_pkcs8_der(&self) -> &[u8] {
        self.private_key_pkcs8.as_slice()
    }

    /// Signs `data` with RSASSA-PKCS1-v1_5 and SHA-256 (zeroizing the parsed RSA key on drop).
    pub(crate) fn sign_rsa_sha256(&self, data: &[u8]) -> Result<Vec<u8>, CertificateError> {
        let key = RsaPrivateKey::from_pkcs8_der(self.private_key_pkcs8.as_slice())
            .map_err(|_| CertificateError::UnsupportedKeyType)?;
        let signing_key = SigningKey::<Sha256>::new(key);
        Ok(signing_key.sign(data).to_bytes().into_vec())
    }

    /// Signs `data` with RSASSA-PKCS1-v1_5 and SHA-1 (for legacy municipal specs such as São Paulo).
    pub(crate) fn sign_rsa_sha1(&self, data: &[u8]) -> Result<Vec<u8>, CertificateError> {
        let key = RsaPrivateKey::from_pkcs8_der(self.private_key_pkcs8.as_slice())
            .map_err(|_| CertificateError::UnsupportedKeyType)?;
        let signing_key = SigningKey::<Sha1>::new(key);
        Ok(signing_key.sign(data).to_bytes().into_vec())
    }
}

fn rsa_public_spki_der(key_der: &SecretBytes) -> Result<Vec<u8>, CertificateError> {
    let key = RsaPrivateKey::from_pkcs8_der(key_der.as_slice()).map_err(|_| CertificateError::UnsupportedKeyType)?;
    key.to_public_key()
        .to_public_key_der()
        .map(|doc| doc.as_bytes().to_vec())
        .map_err(|_| CertificateError::UnsupportedKeyType)
}

fn verify_rsa_key_matches_leaf(key_der: &SecretBytes, leaf_der: &[u8]) -> Result<(), CertificateError> {
    let key_spki = rsa_public_spki_der(key_der)?;
    let cert_spki = extract_spki_der(leaf_der)?;
    if key_spki != cert_spki {
        return Err(CertificateError::KeyCertMismatch);
    }
    Ok(())
}

struct ExtractedKeyChain {
    key_der: SecretBytes,
    leaf_der: Vec<u8>,
    chain_der: Vec<Vec<u8>>,
}

fn extract_key_and_chain(pfx_bytes: &[u8], password: &str) -> Result<ExtractedKeyChain, CertificateError> {
    let keystore = KeyStore::from_pkcs12(pfx_bytes, password, Pkcs12ImportPolicy::Strict).map_err(map_p12_error)?;
    if let Some((_, chain)) = keystore.private_key_chain() {
        return split_chain(SecretBytes::from_slice(chain.key().as_der()), chain.certs());
    }
    extract_from_unlinked_archive(pfx_bytes, password)
}

fn extract_from_unlinked_archive(pfx_bytes: &[u8], password: &str) -> Result<ExtractedKeyChain, CertificateError> {
    let archive = Pkcs12Archive::from_pkcs12(pfx_bytes, password).map_err(map_p12_error)?;
    let key_bag = archive
        .keys
        .into_iter()
        .next()
        .ok_or(CertificateError::MissingKeyPair)?;
    let key_der = SecretBytes::from_slice(key_bag.key.as_der());
    let key_spki = rsa_public_spki_der(&key_der)?;
    let mut certs: Vec<Vec<u8>> = archive
        .certs
        .into_iter()
        .map(|bag| bag.cert.as_der().to_vec())
        .collect();
    if certs.is_empty() {
        return Err(CertificateError::MissingKeyPair);
    }
    let leaf_pos = certs
        .iter()
        .position(|der| extract_spki_der(der).is_ok_and(|spki| spki == key_spki))
        .or_else(|| certs.iter().position(|der| !is_ca_certificate(der)))
        .unwrap_or(0);
    let leaf_der = certs.remove(leaf_pos);
    Ok(ExtractedKeyChain {
        key_der,
        leaf_der,
        chain_der: certs,
    })
}

fn split_chain(
    key_der: SecretBytes,
    certs: &[p12_keystore::Certificate],
) -> Result<ExtractedKeyChain, CertificateError> {
    let mut iter = certs.iter();
    let leaf_der = iter.next().ok_or(CertificateError::MissingKeyPair)?.as_der().to_vec();
    let chain_der: Vec<Vec<u8>> = iter.map(|c| c.as_der().to_vec()).collect();
    Ok(ExtractedKeyChain {
        key_der,
        leaf_der,
        chain_der,
    })
}

fn map_p12_error(err: P12Error) -> CertificateError {
    match err {
        P12Error::MacError(_) | P12Error::Pkcs5Error(_) | P12Error::UnpadError => CertificateError::WrongPassword,
        P12Error::InvalidPrivateKey => CertificateError::UnsupportedKeyType,
        _ => CertificateError::MalformedPfx,
    }
}
