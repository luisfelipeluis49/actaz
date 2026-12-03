//! Keyed blind indexes for exact lookups on encrypted values (ADR 0014).
//!
//! An index is `HMAC-SHA256(subkey, firm_id || value)`, written as lowercase hex. The subkey is derived from the
//! current `APP_KEY` with a fixed label, so the index key never equals the encryption key, and including the firm
//! keeps the same value in two firms from correlating. The framework's own HMAC helper is crate-private in
//! `laravel-rust` 0.1.4, so this uses the same `hmac`/`sha2` crates it does; nothing here is hand-rolled.

use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt::Encrypter;
use sha2::Sha256;

use crate::support::cnj::CnjNumber;

const CNJ_LABEL: &[u8] = b"actaz.legal-cases.cnj-index.v1";

/// Blind index of a CNJ number in a firm. Masked and bare input give the same index, since both parse alike.
pub fn cnj_index(firm_id: i64, number: &CnjNumber) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let subkey = mac(encrypter.key(), [CNJ_LABEL]).finalize().into_bytes();
    let firm = firm_id.to_be_bytes();
    let value = number.to_string();

    Ok(hex::encode(
        mac(&subkey, [&firm[..], value.as_bytes()]).finalize().into_bytes(),
    ))
}

fn mac<'a>(key: &[u8], parts: impl IntoIterator<Item = &'a [u8]>) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    for part in parts {
        mac.update(part);
    }
    mac
}
