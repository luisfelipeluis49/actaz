//! Pure-Rust PKCS#12 (`.pfx`/`.p12`) loader for ICP-Brasil A1 certificates (#439, #436).

use std::fmt;

use laravel::time::Timestamp;
use p12_keystore::error::Error as P12Error;
use p12_keystore::{KeyStore, Pkcs12Archive, Pkcs12ImportPolicy};
use pkcs8::DecodePrivateKey;
use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use sha1::Sha1;
use sha2::Sha256;

use super::error::CertificateError;
use super::icp_brasil::{CertificateInfo, is_ca_certificate, parse_icp_brasil_certificate};
use super::secret::SecretBytes;

/// Unlocked ICP-Brasil A1 certificate ready for mTLS identity construction and signing.
///
/// Private key bytes are kept in `SecretBytes` (volatile-wiped on drop) and never exposed in `Debug`.
pub struct LoadedA1Certificate {
    info: CertificateInfo,
    private_key_pkcs8: SecretBytes,
}

impl fmt::Debug for LoadedA1Certificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedA1Certificate")
            .field("holder_cn", &self.info.holder_cn)
            .field("issuer_cn", &self.info.issuer_cn)
            .field("serial_number", &self.info.serial_number)
            .field("tax_id", &self.info.tax_id)
            .field("not_before", &self.info.not_before)
            .field("not_after", &self.info.not_after)
            .field("chain_len", &self.info.chain_der.len())
            .field("private_key", &"[REDACTED]")
            .finish()
    }
}

impl LoadedA1Certificate {
    /// Opens an A1 `.pfx`/`.p12` archive, validates ICP-Brasil shape and validity at `now`.
    pub fn open(pfx_bytes: &[u8], password: &str, now: Timestamp) -> Result<Self, CertificateError> {
        let loaded = Self::open_ignoring_validity(pfx_bytes, password)?;
        loaded.info.check_validity(now)?;
        Ok(loaded)
    }

    /// Opens an A1 `.pfx`/`.p12` archive and validates ICP-Brasil shape without enforcing validity timestamps.
    pub fn open_ignoring_validity(pfx_bytes: &[u8], password: &str) -> Result<Self, CertificateError> {
        if pfx_bytes.is_empty() {
            return Err(CertificateError::MalformedPfx);
        }
        let extracted = extract_key_and_chain(pfx_bytes, password)?;
        validate_rsa_private_key(&extracted.key_der)?;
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

fn validate_rsa_private_key(key_der: &SecretBytes) -> Result<(), CertificateError> {
    RsaPrivateKey::from_pkcs8_der(key_der.as_slice())
        .map(|_| ())
        .map_err(|_| CertificateError::UnsupportedKeyType)
}

struct ExtractedKeyChain {
    key_der: SecretBytes,
    leaf_der: Vec<u8>,
    chain_der: Vec<Vec<u8>>,
}

fn extract_key_and_chain(pfx_bytes: &[u8], password: &str) -> Result<ExtractedKeyChain, CertificateError> {
    let keystore = KeyStore::from_pkcs12(pfx_bytes, password, Pkcs12ImportPolicy::Strict).map_err(map_p12_error)?;
    if let Some((_, chain)) = keystore.private_key_chain() {
        return split_chain(chain.key().as_der().to_vec(), chain.certs());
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
    let certs: Vec<Vec<u8>> = archive
        .certs
        .into_iter()
        .map(|bag| bag.cert.as_der().to_vec())
        .collect();
    if certs.is_empty() {
        return Err(CertificateError::MissingKeyPair);
    }
    let leaf_pos = certs.iter().position(|der| !is_ca_certificate(der)).unwrap_or(0);
    let mut chain = certs;
    let leaf = chain.remove(leaf_pos);
    Ok(ExtractedKeyChain {
        key_der: SecretBytes::new(key_bag.key.as_der().to_vec()),
        leaf_der: leaf,
        chain_der: chain,
    })
}

fn split_chain(key_der: Vec<u8>, certs: &[p12_keystore::Certificate]) -> Result<ExtractedKeyChain, CertificateError> {
    let mut iter = certs.iter();
    let leaf = iter.next().ok_or(CertificateError::MissingKeyPair)?.as_der().to_vec();
    let chain: Vec<Vec<u8>> = iter.map(|c| c.as_der().to_vec()).collect();
    Ok(ExtractedKeyChain {
        key_der: SecretBytes::new(key_der),
        leaf_der: leaf,
        chain_der: chain,
    })
}

fn map_p12_error(err: P12Error) -> CertificateError {
    match err {
        P12Error::MacError(_) | P12Error::Pkcs5Error(_) | P12Error::UnpadError => CertificateError::WrongPassword,
        P12Error::InvalidPrivateKey => CertificateError::UnsupportedKeyType,
        _ => CertificateError::MalformedPfx,
    }
}
