//! Key-derivation limits of the PKCS#12 reader: 300,000 iterations per derivation, 600,000 per file (#455).
//!
//! In every file the MAC is valid, so an error comes from the limit or from the content, never from the password.
//! A file within the limits still fails, as `MalformedPfx`: its innermost content is not real ciphertext.

use app::services::certificates::CertificateError;

use super::pfx::open_test_pfx;
use super::pfx_fixtures::{
    pbe_3des_alg, pbe_rc2_40_alg, pbkdf2_sha1_aes256_alg, pbkdf2_sha256_aes256_alg, pfx_exceeding_cumulative_budget,
    pfx_with_encrypted_data, pfx_with_nested_key,
};

async fn error_of(file: Vec<u8>) -> CertificateError {
    open_test_pfx(file, "pw").await.unwrap_err()
}

#[tokio::test]
async fn one_derivation_over_its_limit_is_refused_while_the_total_is_not_reached() {
    // 300,001 iterations and one for the MAC: about half of the total limit.
    let file = pfx_with_encrypted_data(&pbkdf2_sha256_aes256_alg(300_001), "pw");
    assert_eq!(error_of(file).await, CertificateError::ExcessiveKdfWork);
    // The same limit holds for PBES1. No PBES1 file can exceed it alone: see the unit test in `pfx_pbe.rs`.
    let file = pfx_with_encrypted_data(&pbe_rc2_40_alg(300_001), "pw");
    assert_eq!(error_of(file).await, CertificateError::ExcessiveKdfWork);
}

#[tokio::test]
async fn only_the_total_is_exceeded_by_a_key_inside_encrypted_data() {
    // MAC 250,000 + EncryptedData 200,000 + key 150,001: one iteration over the total.
    let over = pfx_with_nested_key("pw", 250_000, 200_000, &pbkdf2_sha256_aes256_alg(150_001));
    assert_eq!(error_of(over).await, CertificateError::ExcessiveKdfWork);
    let at_the_limit = pfx_with_nested_key("pw", 250_000, 200_000, &pbkdf2_sha256_aes256_alg(150_000));
    assert_eq!(error_of(at_the_limit).await, CertificateError::MalformedPfx);
}

#[tokio::test]
async fn the_mac_and_a_later_bag_share_the_total() {
    assert_eq!(
        error_of(pfx_exceeding_cumulative_budget("pw")).await,
        CertificateError::ExcessiveKdfWork
    );
}

#[tokio::test]
async fn each_pass_of_a_derivation_is_charged() {
    // The MAC and the outer EncryptedData add one iteration each.
    let nested = |alg: Vec<u8>| pfx_with_nested_key("pw", 1, 1, &alg);
    let refused = [
        ("3DES takes three passes", pbe_3des_alg(200_000)),
        ("SHA-1 for a 32-byte key takes two", pbkdf2_sha1_aes256_alg(300_000)),
    ];
    for (reason, alg) in refused {
        assert_eq!(
            error_of(nested(alg)).await,
            CertificateError::ExcessiveKdfWork,
            "{reason}"
        );
    }
    let accepted = [
        ("3DES under the total", pbe_3des_alg(199_999)),
        ("RC2 takes two passes", pbe_rc2_40_alg(299_999)),
        ("SHA-256 for a 32-byte key takes one", pbkdf2_sha256_aes256_alg(300_000)),
    ];
    for (reason, alg) in accepted {
        assert_eq!(error_of(nested(alg)).await, CertificateError::MalformedPfx, "{reason}");
    }
}
