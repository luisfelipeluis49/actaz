//! FROZEN ORACLE COPIES of the app's private helpers at tag `rust-final` (`src/services/vault.rs`,
//! `src/support/blind_index.rs`). They are copied, not imported, because the app crate is deleted after the Go port;
//! do not "improve" them, they define what the Go code must match. The only change is that `encrypt_envelope` takes
//! the nonce instead of drawing a random one, so the output is reproducible.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

const ENVELOPE_PREFIX: &[u8; 8] = b"ACTAZVLT";
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const ENVELOPE_HEADER_BYTES: usize = ENVELOPE_PREFIX.len() + 1 + NONCE_BYTES;
const TAG_BYTES: usize = 16;
const WRAPPED_KEY_PREFIX: &str = "v1:";
const APP_KEY_DOMAIN: &[u8] = b"actaz.vault.app-key.v1\0";

pub fn derive_app_key(key: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(APP_KEY_DOMAIN);
    hash.update(key);
    hash.finalize().into()
}

pub fn associated_data(firm_id: i64, id: i64, purpose: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(30 + purpose.len());
    aad.extend_from_slice(b"actaz-vault\0");
    aad.push(FORMAT_VERSION);
    aad.extend_from_slice(&firm_id.to_be_bytes());
    aad.extend_from_slice(&id.to_be_bytes());
    aad.extend_from_slice(&(purpose.len() as u16).to_be_bytes());
    aad.extend_from_slice(purpose);
    aad
}

pub fn encrypt_envelope(key: &[u8; 32], nonce_bytes: &[u8; NONCE_BYTES], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let cipher = Aes256Gcm::new_from_slice(key).expect("key");
    let nonce = Nonce::from(*nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, Payload { msg: plaintext, aad })
        .expect("encrypts");
    let mut envelope = Vec::with_capacity(ENVELOPE_HEADER_BYTES + ciphertext.len());
    envelope.extend_from_slice(ENVELOPE_PREFIX);
    envelope.push(FORMAT_VERSION);
    envelope.extend_from_slice(nonce_bytes);
    envelope.extend_from_slice(&ciphertext);
    envelope
}

pub fn decrypt_envelope(key: &[u8; 32], aad: &[u8], envelope: &[u8]) -> Option<Vec<u8>> {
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

pub fn encode(envelope: &[u8]) -> String {
    format!(
        "{WRAPPED_KEY_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(envelope)
    )
}

pub fn unwrap(wrap_key: &[u8; 32], firm_id: i64, id: i64, db: &str) -> Option<Vec<u8>> {
    let envelope = base64::engine::general_purpose::STANDARD
        .decode(db.strip_prefix(WRAPPED_KEY_PREFIX)?)
        .ok()?;
    decrypt_envelope(wrap_key, &associated_data(firm_id, id, b"wrapped-key"), &envelope)
}

pub fn firm_index(key: &[u8], label: &[u8], firm_id: i64, value: &str) -> String {
    let subkey = mac(key, [label]).finalize().into_bytes();
    hex::encode(
        mac(&subkey, [&firm_id.to_be_bytes()[..], value.as_bytes()])
            .finalize()
            .into_bytes(),
    )
}

fn mac<'a>(key: &[u8], parts: impl IntoIterator<Item = &'a [u8]>) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    for part in parts {
        mac.update(part);
    }
    mac
}
