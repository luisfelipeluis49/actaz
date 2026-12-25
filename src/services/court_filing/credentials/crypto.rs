//! Per-credential AES-256-GCM envelope encryption with AAD binding and memory zeroization (#359, ADR 0079).
//!
//! Shares `SecretBytes`, `SecretKey32`, and envelope encryption primitives with `services::certificates`
//! while preserving the court-filing KEK domain (`actaz.filing-cred.kek.v1\0`) and AAD format.

pub use crate::services::certificates::envelope::{decrypt_field, encrypt_field, generate_dek};
pub use crate::services::certificates::secret::{SecretBytes, SecretKey32, wipe_bytes};

use crate::services::certificates::envelope::{
    try_unwrap_dek_for_domain, unwrap_dek_for_domain, wrap_dek_for_domain, wrap_dek_with_app_key_for_domain,
};
use crate::support::key_rotation;

const KEK_DOMAIN: &[u8] = b"actaz.filing-cred.kek.v1\0";

pub const PURPOSE_WRAPPED_DEK: &str = "wrapped_dek";
pub const PURPOSE_A1_PFX: &str = "a1_pfx";
pub const PURPOSE_A1_PIN: &str = "a1_pin";

/// Builds canonical AAD binding `(firm_id, credential_id, user_id, purpose)`.
pub fn aad(firm_id: i64, credential_id: i64, user_id: i64, purpose: &str) -> Vec<u8> {
    format!("actaz:filing-cred:v1:{firm_id}:{credential_id}:{user_id}:{purpose}").into_bytes()
}

/// Wraps a credential DEK under the current `APP_KEY`-derived KEK.
pub fn wrap_dek(firm_id: i64, credential_id: i64, user_id: i64, dek: &SecretKey32) -> laravel::Result<String> {
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    wrap_dek_for_domain(KEK_DOMAIN, &bind, dek)
}

/// Wraps a credential DEK under an explicit raw `app_key` (used by `wrap_dek` and rotation tests).
pub fn wrap_dek_with_app_key(
    app_key: &[u8],
    firm_id: i64,
    credential_id: i64,
    user_id: i64,
    dek: &SecretKey32,
) -> laravel::Result<String> {
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    wrap_dek_with_app_key_for_domain(KEK_DOMAIN, app_key, &bind, dek)
}

/// Unwraps a credential DEK using `APP_KEY` or `APP_PREVIOUS_KEYS`.
/// Returns `(dek, used_previous_key)` so `sealed:rotate-keys` can re-wrap stale DEKs.
pub fn unwrap_dek(
    firm_id: i64,
    credential_id: i64,
    user_id: i64,
    wrapped: &str,
) -> laravel::Result<(SecretKey32, bool)> {
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    unwrap_dek_for_domain(KEK_DOMAIN, &bind, wrapped)
}

/// The DEK wrapped under the current key when a previous one opened it. `None` when it is current, and when no key
/// opens it: that one is counted as skipped (`sealed:rotate-keys`).
pub fn rewrap_dek(firm_id: i64, credential_id: i64, user_id: i64, wrapped: &str) -> laravel::Result<Option<String>> {
    let bind = aad(firm_id, credential_id, user_id, PURPOSE_WRAPPED_DEK);
    let Some((dek, used_previous)) = try_unwrap_dek_for_domain(KEK_DOMAIN, &bind, wrapped)? else {
        key_rotation::skip("filing_credentials", credential_id)?;
        return Ok(None);
    };
    used_previous
        .then(|| wrap_dek_for_domain(KEK_DOMAIN, &bind, &dek))
        .transpose()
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
        assert_ne!(&ct1[9..21], &ct2[9..21]);
    }
}
