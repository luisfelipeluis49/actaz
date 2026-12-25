use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use sha2::{Digest, Sha256};

pub(super) const MAX_CIPHERTEXT_BYTES: u64 = 32 * 1024 * 1024;
const ENVELOPE_PREFIX: &[u8; 8] = b"ACTAZVLT";
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const ENVELOPE_HEADER_BYTES: usize = ENVELOPE_PREFIX.len() + 1 + NONCE_BYTES;
const TAG_BYTES: usize = 16;
const WRAPPED_KEY_PREFIX: &str = "v1:";
const APP_KEY_DOMAIN: &[u8] = b"actaz.vault.app-key.v1\0";

pub(super) fn wrap_data_key(firm_id: i64, id: i64, data_key: &[u8; 32]) -> laravel::Result<String> {
    let encrypter = laravel::crypt::Encrypter::from_config(&laravel::config().app)?;
    let wrap_key = derive_app_key(encrypter.key());
    let aad = associated_data(firm_id, id, b"wrapped-key");
    Ok(encode_database_envelope(encrypt_envelope(&wrap_key, &aad, data_key)?))
}

pub(super) fn unwrap_data_key(firm_id: i64, id: i64, envelope: &str) -> laravel::Result<[u8; 32]> {
    try_unwrap_data_key(firm_id, id, envelope)?
        .map(|(key, _)| key)
        .ok_or_else(|| laravel::abort(500))
}

/// The data key, and whether a previous key opened it. `None` when no key of the application does.
pub(super) fn try_unwrap_data_key(firm_id: i64, id: i64, envelope: &str) -> laravel::Result<Option<([u8; 32], bool)>> {
    let aad = associated_data(firm_id, id, b"wrapped-key");
    let config = laravel::config();
    let mut app_keys = Vec::with_capacity(config.app.previous_keys.len() + 1);
    let current = laravel::crypt::Encrypter::from_config(&config.app)?;
    app_keys.push((derive_app_key(current.key()), false));
    for key in &config.app.previous_keys {
        let previous = laravel::crypt::Encrypter::new(key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
        app_keys.push((derive_app_key(previous.key()), true));
    }
    let Ok(encrypted) = decode_database_envelope(envelope) else {
        return Ok(None);
    };
    for (key, previous) in app_keys {
        if let Some(plaintext) = try_decrypt_envelope(&key, &aad, &encrypted)
            && let Ok(data_key) = <[u8; 32]>::try_from(plaintext)
        {
            return Ok(Some((data_key, previous)));
        }
    }
    Ok(None)
}

fn derive_app_key(key: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(APP_KEY_DOMAIN);
    hash.update(key);
    hash.finalize().into()
}

pub(super) fn associated_data(firm_id: i64, id: i64, purpose: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(30 + purpose.len());
    aad.extend_from_slice(b"actaz-vault\0");
    aad.push(FORMAT_VERSION);
    aad.extend_from_slice(&firm_id.to_be_bytes());
    aad.extend_from_slice(&id.to_be_bytes());
    aad.extend_from_slice(&(purpose.len() as u16).to_be_bytes());
    aad.extend_from_slice(purpose);
    aad
}

pub(super) fn encrypt_envelope(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> laravel::Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| laravel::abort(500))?;
    let nonce = uuid::Uuid::new_v4();
    let nonce_bytes: [u8; NONCE_BYTES] = nonce.as_bytes()[..NONCE_BYTES]
        .try_into()
        .map_err(|_| laravel::abort(500))?;
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, Payload { msg: plaintext, aad })
        .map_err(|_| laravel::abort(500))?;
    let mut envelope = Vec::with_capacity(ENVELOPE_HEADER_BYTES + ciphertext.len());
    envelope.extend_from_slice(ENVELOPE_PREFIX);
    envelope.push(FORMAT_VERSION);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&ciphertext);
    Ok(envelope)
}

pub(super) fn decrypt_envelope(key: &[u8; 32], aad: &[u8], envelope: Vec<u8>) -> laravel::Result<Vec<u8>> {
    try_decrypt_envelope(key, aad, &envelope).ok_or_else(|| laravel::abort(500))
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

pub(super) fn encode_database_envelope(envelope: Vec<u8>) -> String {
    format!(
        "{WRAPPED_KEY_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(envelope)
    )
}

pub(super) fn decode_database_envelope(envelope: &str) -> laravel::Result<Vec<u8>> {
    let encoded = envelope
        .strip_prefix(WRAPPED_KEY_PREFIX)
        .ok_or_else(|| laravel::abort(500))?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| laravel::abort(500))
}
