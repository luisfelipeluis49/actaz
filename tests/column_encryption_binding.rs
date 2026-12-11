use app::models::Firm;
use app::services::vault::{self, NewDocument};
use laravel::crypt::{Cipher, Encrypter};
use laravel::model::create;
use laravel::testing::prelude::*;

const KEY: &str = "test-only-column-key-no-aad-0123";

const PDF: &[u8] = b"%PDF-1.7\nprivate vault document\n%%EOF";

fn document(title: &str) -> NewDocument<'_> {
    NewDocument {
        title,
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    }
}

/// Records CURRENT behaviour, not a requirement (#223). Framework column encryption (`Encrypted<T>`) calls
/// AES-GCM with empty associated data, so a ciphertext is not bound to a firm or a column. The Vault envelope
/// does bind firm and object id. When the "AAD-bound column encryption" follow-up lands, parts (a) and (b)
/// must change to assert that a ciphertext moved to another firm or column fails to decrypt.
#[laravel::test]
async fn current_behaviour_column_encryption_has_no_aad(_app: Application) -> laravel::Result<()> {
    column_ciphertext_is_not_bound_to_firm_or_column()?;
    vault_object_is_bound_to_firm_and_id().await
}

fn column_ciphertext_is_not_bound_to_firm_or_column() -> laravel::Result<()> {
    let encrypter = Encrypter::new(KEY, Cipher::Aes256Gcm)?;
    let for_firm_a = encrypter.encrypt_string("same plaintext")?;
    let for_firm_b = encrypter.encrypt_string("same plaintext")?;
    // (a) encrypting the same plaintext under one key for two firms or columns works.
    assert_ne!(for_firm_a, for_firm_b, "random IV, no firm or column in the ciphertext");
    // (b) both decrypt with the one key, whatever firm or column they are read for.
    assert_eq!(encrypter.decrypt_string(&for_firm_a)?, "same plaintext");
    assert_eq!(encrypter.decrypt_string(&for_firm_b)?, "same plaintext");
    Ok(())
}

// (c) a Vault object copied to another firm or id fails to open.
async fn vault_object_is_bound_to_firm_and_id() -> laravel::Result<()> {
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let firm = create!(Firm::factory() {}).await?;
    let other = create!(Firm::factory() {}).await?;
    let stored = vault::store_bytes(firm.id, document("Original"), PDF.to_vec()).await?;
    assert_eq!(vault::contents(&stored).await?, PDF);
    let mut other_firm = stored.clone();
    other_firm.firm_id = other.id;
    assert!(vault::contents(&other_firm).await.is_err());
    let mut other_id = stored.clone();
    other_id.id += 1;
    assert!(vault::contents(&other_id).await.is_err());
    Ok(())
}
