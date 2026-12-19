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
const MOVEMENT_LABEL: &[u8] = b"actaz.process-movements.raw-hash.v1";
const CONTACT_EMAIL_LABEL: &[u8] = b"actaz.contacts.match.email.v1";
const CONTACT_PHONE_BR_LABEL: &[u8] = b"actaz.contacts.match.phone-br.v1";
const CONTACT_PHONE_WA_LABEL: &[u8] = b"actaz.contacts.match.phone-wa.v1";
const CONTACT_DOCUMENT_LABEL: &[u8] = b"actaz.contacts.match.document.v1";
const WHATSAPP_PHONE_LABEL: &[u8] = b"actaz.whatsapp.phone-hash.v1";

/// Kind of normalized contact identifier stored in `contact_match_keys` (#174).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContactMatchKind {
    Email,
    PhoneBr,
    PhoneWa,
    Document,
}

impl ContactMatchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::PhoneBr => "phone_br",
            Self::PhoneWa => "phone_wa",
            Self::Document => "document",
        }
    }

    fn label(self) -> &'static [u8] {
        match self {
            Self::Email => CONTACT_EMAIL_LABEL,
            Self::PhoneBr => CONTACT_PHONE_BR_LABEL,
            Self::PhoneWa => CONTACT_PHONE_WA_LABEL,
            Self::Document => CONTACT_DOCUMENT_LABEL,
        }
    }
}

/// Blind index of a normalized contact identifier in a firm (#174).
pub fn contact_match_index(firm_id: i64, kind: ContactMatchKind, normalized: &str) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    Ok(firm_index(encrypter.key(), kind.label(), firm_id, normalized))
}

/// Blind index of a normalized WhatsApp phone number in a firm (#228).
pub fn whatsapp_phone_index(firm_id: i64, normalized_phone: &str) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    Ok(firm_index(
        encrypter.key(),
        WHATSAPP_PHONE_LABEL,
        firm_id,
        normalized_phone,
    ))
}

/// Blind index of a CNJ number in a firm. Masked and bare input give the same index, since both parse alike.
pub fn cnj_index(firm_id: i64, number: &CnjNumber) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    Ok(firm_index(encrypter.key(), CNJ_LABEL, firm_id, &number.to_string()))
}

/// Keyed digest of one court movement (#70, ADR 0073), so the stored `raw_sha256` cannot be used to guess the text of a
/// sealed case. It only detects that the provider changed an item; no lookup depends on it, so rotating `APP_KEY`
/// needs no re-computation.
pub fn movement_digest(firm_id: i64, canonical: &str) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    Ok(firm_index(encrypter.key(), MOVEMENT_LABEL, firm_id, canonical))
}

/// Domain-separated, firm-scoped keyed index. Callers supply a versioned label and canonical value.
pub(crate) fn firm_index(key: &[u8], label: &[u8], firm_id: i64, value: &str) -> String {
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
