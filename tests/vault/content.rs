use super::{PDF, fixture, new_document};
use app::config::filesystems::VAULT_DISK;
use app::services::vault;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn upload_sniffs_content_and_enforces_the_ten_megabyte_limit(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    assert!(
        vault::store_bytes(
            f.firm.id,
            new_document("Arquivo inválido", f.admin.id),
            b"not a PDF".to_vec()
        )
        .await
        .is_err()
    );
    let oversized = [b"%PDF-1.7\n".as_slice(), &vec![b'x'; 10 * 1024 * 1024]].concat();
    assert!(
        vault::store_bytes(f.firm.id, new_document("Arquivo grande", f.admin.id), oversized)
            .await
            .is_err()
    );

    Ok(())
}

#[laravel::test]
async fn maximum_size_document_uses_a_compact_binary_ciphertext_and_round_trips(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let disk = storage::fake(VAULT_DISK)?;
    let mut bytes = vec![b'x'; vault::MAX_DOCUMENT_BYTES];
    bytes[..5].copy_from_slice(b"%PDF-");
    let document = vault::store_bytes(f.firm.id, new_document("Máximo válido", f.admin.id), bytes.clone()).await?;
    let ciphertext = disk.get_with_limit(&document.storage_path, 12 * 1024 * 1024).await?;
    assert!(ciphertext.starts_with(b"ACTAZVLT\x01"));
    assert!(ciphertext.len() < bytes.len() + 1024);
    assert_eq!(vault::contents(&document).await?, bytes);
    Ok(())
}

#[laravel::test]
async fn encrypted_fields_cannot_be_substituted_between_firms_or_documents(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let first = vault::store_bytes(f.firm.id, new_document("Documento original", f.admin.id), PDF.to_vec()).await?;
    let second = vault::store_bytes(f.firm.id, new_document("Documento distinto", f.admin.id), PDF.to_vec()).await?;

    let mut same_firm_swap = second.clone();
    same_firm_swap.title_encrypted.clone_from(&first.title_encrypted);
    same_firm_swap.data_key_encrypted.clone_from(&first.data_key_encrypted);
    same_firm_swap.storage_path.clone_from(&first.storage_path);
    same_firm_swap.sha256.clone_from(&first.sha256);
    same_firm_swap.size_bytes = first.size_bytes;
    same_firm_swap.mime_type.clone_from(&first.mime_type);
    assert!(vault::title(&same_firm_swap).is_err());
    assert!(vault::contents(&same_firm_swap).await.is_err());

    let mut cross_firm_swap = first.clone();
    cross_firm_swap.firm_id = f.foreign_firm.id;
    assert!(vault::title(&cross_firm_swap).is_err());
    assert!(vault::contents(&cross_firm_swap).await.is_err());
    Ok(())
}
