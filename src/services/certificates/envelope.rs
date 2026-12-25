//! Shared AES-256-GCM envelope encryption and domain-separated DEK wrapping (#359, #439).
//!
//! Used by both personal lawyer credentials (`filing_credentials`, ADR 0079) and firm e-CNPJ
//! custody (`firm_certificates`, ADR 0086) with distinct KEK domains and AAD bindings.

use aes_gcm::aead::{Aead, Generate, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use sha2::{Digest, Sha256};

use super::secret::{SecretBytes, SecretKey32, wipe_bytes};

const ENVELOPE_PREFIX: &[u8; 8] = b"ACTAZCRD";
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const ENVELOPE_HEADER_BYTES: usize = ENVELOPE_PREFIX.len() + 1 + NONCE_BYTES;
const TAG_BYTES: usize = 16;
const WRAPPED_DEK_PREFIX: &str = "v1:";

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

/// Wraps `dek` under a domain-separated KEK derived from the current `APP_KEY`.
pub fn wrap_dek_for_domain(kek_domain: &[u8], aad: &[u8], dek: &SecretKey32) -> laravel::Result<String> {
    let current = laravel::crypt::Encrypter::from_config(&laravel::config().app)?;
    wrap_dek_with_app_key_for_domain(kek_domain, current.key(), aad, dek)
}

/// Wraps `dek` under an explicit raw `app_key` and `kek_domain` (used by `wrap_dek_for_domain` and rotation tests).
pub fn wrap_dek_with_app_key_for_domain(
    kek_domain: &[u8],
    app_key: &[u8],
    aad: &[u8],
    dek: &SecretKey32,
) -> laravel::Result<String> {
    let kek = derive_kek(kek_domain, app_key);
    let encrypted = encrypt_field(&kek, aad, dek.as_bytes())?;
    Ok(format!(
        "{WRAPPED_DEK_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(encrypted)
    ))
}

/// Unwraps a DEK using `APP_KEY` or `APP_PREVIOUS_KEYS` under `kek_domain`.
/// Returns `(dek, used_previous_key)` so `sealed:rotate-keys` can re-wrap stale DEKs.
pub fn unwrap_dek_for_domain(kek_domain: &[u8], aad: &[u8], wrapped: &str) -> laravel::Result<(SecretKey32, bool)> {
    try_unwrap_dek_for_domain(kek_domain, aad, wrapped)?.ok_or_else(|| laravel::abort(500))
}

/// [`unwrap_dek_for_domain`] that answers `None` for a DEK that no key opens, for the key rotation to skip.
pub fn try_unwrap_dek_for_domain(
    kek_domain: &[u8],
    aad: &[u8],
    wrapped: &str,
) -> laravel::Result<Option<(SecretKey32, bool)>> {
    let keks = configured_keks(kek_domain)?;
    let Some(encrypted) = decode_wrapped_dek(wrapped) else {
        return Ok(None);
    };
    Ok(keks
        .into_iter()
        .find_map(|(kek, is_previous)| try_unwrap_with_kek(&kek, aad, &encrypted).map(|dek| (dek, is_previous))))
}

fn try_unwrap_with_kek(kek: &SecretKey32, aad: &[u8], encrypted: &[u8]) -> Option<SecretKey32> {
    let mut plain = try_decrypt_envelope(kek.as_bytes(), aad, encrypted)?;
    let key_res = <[u8; 32]>::try_from(plain.as_slice());
    wipe_bytes(&mut plain);
    key_res.ok().map(SecretKey32::new)
}

fn configured_keks(kek_domain: &[u8]) -> laravel::Result<Vec<(SecretKey32, bool)>> {
    let config = laravel::config();
    let mut keks = Vec::with_capacity(config.app.previous_keys.len() + 1);
    let current = laravel::crypt::Encrypter::from_config(&config.app)?;
    keks.push((derive_kek(kek_domain, current.key()), false));
    for key in &config.app.previous_keys {
        let prev = laravel::crypt::Encrypter::new(key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
        keks.push((derive_kek(kek_domain, prev.key()), true));
    }
    Ok(keks)
}

fn derive_kek(kek_domain: &[u8], app_key: &[u8]) -> SecretKey32 {
    let mut hash = Sha256::new();
    hash.update(kek_domain);
    hash.update(app_key);
    SecretKey32::new(hash.finalize().into())
}

fn decode_wrapped_dek(wrapped: &str) -> Option<Vec<u8>> {
    let encoded = wrapped.strip_prefix(WRAPPED_DEK_PREFIX)?;
    base64::engine::general_purpose::STANDARD.decode(encoded).ok()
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
