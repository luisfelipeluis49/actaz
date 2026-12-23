//! Pure-Rust PKCS#12 (`.pfx`/`.p12`) loader for ICP-Brasil A1 certificates (#439, #436).
//!
//! Enforces a 64 KiB pre-queue file cap, a bounded waiter queue (`MAX_PFX_WAITERS`), and a
//! 1-at-a-time owned semaphore permit held inside `spawn_blocking` for the full decode even if
//! the caller future is cancelled. Decodes PKCS#12 in a single pass with a strict bag allowlist
//! and one cumulative KDF iteration budget, then verifies private-key-to-leaf-SPKI match,
//! issuer->subject chain order (omitting unrelated certificates), X.509 v3 shape, owner
//! CPF/CNPJ, and validity dates. Chain trust and revocation are checked by the receiving tax
//! authority or court portal.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use laravel::time::Timestamp;
use pkcs8::{DecodePrivateKey, EncodePublicKey};
use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use sha1::Sha1;
use sha2::Sha256;
use tokio::sync::Semaphore;

use super::error::CertificateError;
use super::icp_brasil::{
    CertificateInfo, extract_spki_der, is_ca_certificate, order_certificate_chain, parse_icp_brasil_certificate,
};
use super::pfx_decode::decode_pkcs12_single_pass;
use super::secret::SecretBytes;

/// Maximum accepted `.pfx`/`.p12` input size (64 KiB) to bound PBKDF2/ASN.1 CPU work.
pub const MAX_PFX_BYTES: usize = 64 * 1024;
/// Maximum concurrent callers allowed to wait for the single PFX decode slot before returning `Busy`.
/// A waiter holds its 64 KiB file and, in a filing, up to 1 MiB of petition documents (larger sends have
/// their own limit in `mni_vault.rs`). A filing that is turned away has to be repeated by the
/// lawyer, so the queue is long enough for several firms filing at the same moment.
pub const MAX_PFX_WAITERS: usize = 64;

/// Process-level gate serializing PKCS#12 KDF work to one decode at a time with bounded waiters.
pub struct PfxOpenGate {
    semaphore: Arc<Semaphore>,
    waiters: AtomicUsize,
    max_waiters: usize,
}

impl PfxOpenGate {
    pub fn new(max_waiters: usize) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(1)),
            waiters: AtomicUsize::new(0),
            max_waiters,
        }
    }

    /// Returns true while the single PFX opening permit is currently held.
    pub fn is_busy(&self) -> bool {
        self.semaphore.available_permits() == 0
    }

    fn try_enter_waiter(&self) -> Result<WaiterGuard<'_>, CertificateError> {
        let mut current = self.waiters.load(Ordering::Acquire);
        loop {
            if current >= self.max_waiters {
                return Err(CertificateError::Busy);
            }
            match self
                .waiters
                .compare_exchange_weak(current, current + 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return Ok(WaiterGuard { counter: &self.waiters }),
                Err(observed) => current = observed,
            }
        }
    }
}

fn default_open_gate() -> &'static PfxOpenGate {
    static GATE: OnceLock<PfxOpenGate> = OnceLock::new();
    GATE.get_or_init(|| PfxOpenGate::new(MAX_PFX_WAITERS))
}

struct WaiterGuard<'a> {
    counter: &'a AtomicUsize,
}

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Release);
    }
}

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
    /// Opens an A1 `.pfx`/`.p12` archive on Tokio's blocking pool, serialized one at a time per process.
    ///
    /// Size limits are checked before entering the queue, excess waiters fail fast with `Busy`,
    /// and the owned semaphore permit is moved into `spawn_blocking` so cancelling the caller
    /// future never releases the permit while CPU work is still running.
    pub async fn open_async(
        pfx_bytes: SecretBytes,
        password: SecretBytes,
        now: Timestamp,
    ) -> Result<Self, CertificateError> {
        Self::open_async_with_gate(default_open_gate(), pfx_bytes, password, now).await
    }

    /// Same as `open_async` against an explicit `PfxOpenGate` (for isolated concurrency tests).
    pub async fn open_async_with_gate(
        gate: &PfxOpenGate,
        pfx_bytes: SecretBytes,
        password: SecretBytes,
        now: Timestamp,
    ) -> Result<Self, CertificateError> {
        check_pfx_size(pfx_bytes.as_slice())?;
        let waiter = gate.try_enter_waiter()?;
        let permit = Arc::clone(&gate.semaphore)
            .acquire_owned()
            .await
            .map_err(|_| CertificateError::Busy)?;
        drop(waiter);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let pin = password.as_str().map_err(|_| CertificateError::WrongPassword)?;
            Self::open_sync(pfx_bytes.as_slice(), pin, now)
        })
        .await
        .map_err(|_| CertificateError::MalformedPfx)?
    }

    fn open_sync(pfx_bytes: &[u8], password: &str, now: Timestamp) -> Result<Self, CertificateError> {
        let loaded = Self::open_ignoring_validity(pfx_bytes, password)?;
        loaded.info.check_validity(now)?;
        Ok(loaded)
    }

    fn open_ignoring_validity(pfx_bytes: &[u8], password: &str) -> Result<Self, CertificateError> {
        check_pfx_size(pfx_bytes)?;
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

fn check_pfx_size(pfx_bytes: &[u8]) -> Result<(), CertificateError> {
    if pfx_bytes.is_empty() {
        return Err(CertificateError::MalformedPfx);
    }
    if pfx_bytes.len() > MAX_PFX_BYTES {
        return Err(CertificateError::PfxTooLarge {
            max_bytes: MAX_PFX_BYTES,
        });
    }
    Ok(())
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
    let mut decoded = decode_pkcs12_single_pass(pfx_bytes, password)?;
    let key_der = decoded
        .keys
        .into_iter()
        .next()
        .ok_or(CertificateError::MissingKeyPair)?;
    let key_spki = rsa_public_spki_der(&key_der)?;
    if decoded.certs.is_empty() {
        return Err(CertificateError::MissingKeyPair);
    }
    let leaf_pos = decoded
        .certs
        .iter()
        .position(|der| extract_spki_der(der).is_ok_and(|spki| spki == key_spki))
        .or_else(|| decoded.certs.iter().position(|der| !is_ca_certificate(der)))
        .unwrap_or(0);
    let leaf_der = decoded.certs.remove(leaf_pos);
    let chain_der = order_certificate_chain(&leaf_der, decoded.certs);
    Ok(ExtractedKeyChain {
        key_der,
        leaf_der,
        chain_der,
    })
}
