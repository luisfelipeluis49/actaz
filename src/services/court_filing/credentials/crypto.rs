//! Per-credential AES-256-GCM envelope encryption with AAD binding and memory zeroization (#359, ADR 0079).
//!
//! Every A1 credential receives a fresh 256-bit DEK wrapped with a domain-separated KEK derived
//! from `APP_KEY` (with `APP_PREVIOUS_KEYS` fallback for `sealed:rotate-keys`). Plaintext `.pfx`
//! bytes, PINs, and DEKs are wrapped in `SecretBytes`/`SecretKey32`, never formatted in `Debug`,
//! and volatile-wiped on drop.

use std::fmt;
use std::ptr::write_volatile;
use std::sync::atomic::{Ordering, compiler_fence};

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use sha2::{Digest, Sha256};

const ENVELOPE_PREFIX: &[u8; 8] = b"ACTAZCRD";
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const ENVELOPE_HEADER_BYTES: usize = ENVELOPE_PREFIX.len() + 1 + NONCE_BYTES;
const TAG_BYTES: usize = 16;
const WRAPPED_DEK_PREFIX: &str = "v1:";
const KEK_DOMAIN: &[u8] = b"actaz.filing-cred.kek.v1\0";

pub const PURPOSE_WRAPPED_DEK: &str = "wrapped_dek";
pub const PURPOSE_A1_PFX: &str = "a1_pfx";
pub const PURPOSE_A1_PIN: &str = "a1_pin";

/// Volatile-wipes `buf` so the compiler cannot elide clearing sensitive key material or PINs.
pub fn wipe_bytes(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, mutable reference within `buf`.
        unsafe { write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned secret byte buffer that never prints its contents and volatile-wipes on drop.
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_string(s: String) -> Self {
        Self(s.into_bytes())
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(&self.0)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        wipe_bytes(&mut self.0);
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Owned 256-bit key material that never prints its contents and volatile-wipes on drop.
pub struct SecretKey32([u8; 32]);

impl SecretKey32 {
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Drop for SecretKey32 {
    fn drop(&mut self) {
        wipe_bytes(&mut self.0);
    }
}

impl fmt::Debug for SecretKey32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Builds canonical AAD binding `(firm_id, credential_id, user_id, purpose)`.
pub fn aad(firm_id: i64, credential_id: i64, user_id: i64, purpose: &str) -> Vec<u8> {
    format!("actaz:filing-cred:v1:{firm_id}:{credential_id}:{user_id}:{purpose}").into_bytes()
}

/// Generates a fresh 256-bit random DEK directly from the OS CSPRNG without intermediate strings.
pub fn generate_dek() -> laravel::Result<SecretKey32> {
    let key = <[u8; 32]>::try_generate().map_err(|_| laravel::abort(500))?;
    Ok(SecretKey32::new(key))
}

/// Encrypts `plaintext` with `dek` and `aad` into a compact binary envelope using a 96-bit OS CSPRNG nonce.
pub fn encrypt_field(dek: &SecretKey32, aad: &[u8], plaintext: &[u8]) -> laravel::Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(dek.as_bytes()).map_err(|_| laravel::abort(500))?;
    let nonce_bytes = <[u8; NONCE_BYTES]>::try_generate().map_err(|_| laravel::abort(500))?;
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, Payload { msg: plaintext, aad })
        .map_err(|_| laravel::abort(500))?;
    let mut out = Vec::with_capacity(ENVELOPE_HEADER_BYTES + ciphertext.len());
    out.extend_from_slice(ENVELOPE_PREFIX);
    out.push(FORMAT_VERSION);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts a binary envelope with `dek` and `aad`, returning zeroizing `SecretBytes`.
pub fn decrypt_field(dek: &SecretKey32, aad: &[u8], envelope: &[u8]) -> laravel::Result<SecretBytes> {
    try_decrypt_envelope(dek.as_bytes(), aad, envelope)
        .map(SecretBytes::new)
        .ok_or_else(|| laravel::abort(500))
}

/// Wraps a credential DEK under the current `APP_KEY`-derived KEK.
pub fn wrap_dek(firm_id: i64, credential_id: i64, user_id: i64, dek: &SecretKey32) -> laravel::Result<String> {
    let current = laravel::crypt::Encrypter::from_config(&laravel::config().app)?;
    wrap_dek_with_app_key(current.key(), firm_id, credential_id, user_id, dek)
}

/// Wraps a credential DEK under an explicit raw `app_key` (used by `wrap_dek` and rotation tests).
pub fn wrap_dek_with_app_key(
    app_key: &[u8],
    firm_id: i64,
    credential_id: i64,
    user_id: i64,
    dek: &SecretKey32,
) -> laravel::Result<String> {
    let kek = derive_kek(app_key);
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    let encrypted = encrypt_field(&kek, &bind, dek.as_bytes())?;
    Ok(format!(
        "{WRAPPED_DEK_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(encrypted)
    ))
}

/// Unwraps a credential DEK using `APP_KEY` or `APP_PREVIOUS_KEYS`.
/// Returns `(dek, used_previous_key)` so `sealed:rotate-keys` can re-wrap stale DEKs.
pub fn unwrap_dek(
    firm_id: i64,
    credential_id: i64,
    user_id: i64,
    wrapped: &str,
) -> laravel::Result<(SecretKey32, bool)> {
    let encrypted = decode_wrapped_dek(wrapped)?;
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    for (kek, is_previous) in configured_keks()? {
        if let Some(mut plain) = try_decrypt_envelope(kek.as_bytes(), &bind, &encrypted) {
            let key_res = <[u8; 32]>::try_from(plain.as_slice());
            wipe_bytes(&mut plain);
            if let Ok(key) = key_res {
                return Ok((SecretKey32::new(key), is_previous));
            }
        }
    }
    Err(laravel::abort(500))
}

fn configured_keks() -> laravel::Result<Vec<(SecretKey32, bool)>> {
    let config = laravel::config();
    let mut keks = Vec::with_capacity(config.app.previous_keys.len() + 1);
    let current = laravel::crypt::Encrypter::from_config(&config.app)?;
    keks.push((derive_kek(current.key()), false));
    for key in &config.app.previous_keys {
        let prev = laravel::crypt::Encrypter::new(key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
        keks.push((derive_kek(prev.key()), true));
    }
    Ok(keks)
}

fn derive_kek(app_key: &[u8]) -> SecretKey32 {
    let mut hash = Sha256::new();
    hash.update(KEK_DOMAIN);
    hash.update(app_key);
    SecretKey32::new(hash.finalize().into())
}

fn decode_wrapped_dek(wrapped: &str) -> laravel::Result<Vec<u8>> {
    let encoded = wrapped
        .strip_prefix(WRAPPED_DEK_PREFIX)
        .ok_or_else(|| laravel::abort(500))?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| laravel::abort(500))
}

fn try_decrypt_envelope(key: &[u8; 32], aad: &[u8], envelope: &[u8]) -> Option<Vec<u8>> {
    if envelope.len() < ENVELOPE_HEADER_BYTES + TAG_BYTES
        || &envelope[..ENVELOPE_PREFIX.len()] != ENVELOPE_PREFIX
        || envelope[ENVELOPE_PREFIX.len()] != FORMAT_VERSION
    {
        return None;
    }
    let nonce_start = ENVELOPE_PREFIX.len() + 1;
    let nonce_end = nonce_start + NONCE_BYTES;
    let nonce_bytes: [u8; NONCE_BYTES] = envelope[nonce_start..nonce_end].try_into().ok()?;
    let nonce = Nonce::from(nonce_bytes);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &envelope[nonce_end..],
                aad,
            },
        )
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip_and_aad_binding() {
        let dek = SecretKey32::new([0x42; 32]);
        let good_aad = aad(10, 20, 30, PURPOSE_A1_PFX);
        let ct = encrypt_field(&dek, &good_aad, b"secret-pfx-bytes").expect("encrypt");
        assert!(!ct.windows(16).any(|w| w == b"secret-pfx-bytes"));

        let pt = decrypt_field(&dek, &good_aad, &ct).expect("decrypt");
        assert_eq!(pt.as_slice(), b"secret-pfx-bytes");

        // Wrong firm, credential, user, or purpose must fail authentication.
        assert!(decrypt_field(&dek, &aad(11, 20, 30, PURPOSE_A1_PFX), &ct).is_err());
        assert!(decrypt_field(&dek, &aad(10, 21, 30, PURPOSE_A1_PFX), &ct).is_err());
        assert!(decrypt_field(&dek, &aad(10, 20, 31, PURPOSE_A1_PFX), &ct).is_err());
        assert!(decrypt_field(&dek, &aad(10, 20, 30, PURPOSE_A1_PIN), &ct).is_err());
    }

    #[test]
    fn secret_types_redact_debug_output() {
        let s = SecretBytes::from_string("super-secret-pin".to_string());
        let k = SecretKey32::new([0xAB; 32]);
        assert_eq!(format!("{s:?}"), "[REDACTED]");
        assert_eq!(format!("{k:?}"), "[REDACTED]");
    }

    #[test]
    fn generate_dek_and_nonces_use_fresh_csprng_entropy() {
        let dek1 = generate_dek().expect("dek1");
        let dek2 = generate_dek().expect("dek2");
        assert_ne!(dek1.as_bytes(), &[0u8; 32]);
        assert_ne!(dek1.as_bytes(), dek2.as_bytes());

        let bind = aad(1, 2, 3, PURPOSE_A1_PIN);
        let ct1 = encrypt_field(&dek1, &bind, b"pin-1234").expect("ct1");
        let ct2 = encrypt_field(&dek1, &bind, b"pin-1234").expect("ct2");
        let nonce_start = ENVELOPE_PREFIX.len() + 1;
        let nonce_end = nonce_start + NONCE_BYTES;
        assert_ne!(&ct1[nonce_start..nonce_end], &ct2[nonce_start..nonce_end]);
    }
}
