use super::{PDF, fixture};
use app::config::filesystems::{FILING_PROOFS_DISK, VAULT_DISK};
use app::models::{Deadline, FilingProof, LegalCase, VaultDocument};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::Digest;

#[laravel::test]
async fn migration_and_case_resealing_serialize_for_a_linked_legacy_proof(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let _target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo da prova em migração",
    })
    .await?;
    let source_path = format!("firms/{}/deadlines/{}/race.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-RACE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Comprovante de protocolo",
            kind: "receipt",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: true,
            source_filing_proof_id: Some(proof.id),
            record_upload: false,
        },
        PDF.to_vec(),
    )
    .await?;

    let firm_id = f.firm.id;
    let proof_id = proof.id;
    let mut case_for_reseal = LegalCase::find_or_fail(legal_case.id).await?;
    let (migration, reseal) = tokio::join!(
        app::console::vault::migrate_one(firm_id, proof_id),
        case_for_reseal.seal(f.admin.id),
    );
    migration?;
    reseal?;

    let resealed = FilingProof::find_or_fail(proof.id).await?;
    assert!(resealed.is_encrypted);
    assert!(!resealed.source_cleanup_pending);
    assert_eq!(resealed.disk, document.disk);
    assert_eq!(resealed.storage_path, document.storage_path);
    assert_eq!(resealed.protocol_number_text()?, "PROTOCOLO-RACE");
    assert_eq!(resealed.contents().await?, PDF);
    source_disk.assert_missing(&source_path).await;
    Ok(())
}

#[laravel::test]
async fn filing_proof_migration_is_resumable_and_verifies_plaintext_hash(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo do Cofre",
    })
    .await?;
    let source_path = format!("firms/{}/deadlines/{}/legacy.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-123",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;

    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let migrated = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(migrated.disk, VAULT_DISK);
    assert!(
        migrated
            .storage_path
            .starts_with(&format!("firms/{}/documents/", f.firm.id))
    );
    source_disk.assert_missing(&source_path).await;
    let document = vault::by_filing_proof(f.firm.id, proof.id).await?.expect("Vault link");
    assert_eq!(vault::contents(&document).await?, PDF);
    target_disk.assert_exists(&document.storage_path).await;
    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_invalid_messages(&[("document", "prazo legal de guarda")]);
    assert!(VaultDocument::find_or_fail(document.id).await?.deleted_at.is_none());

    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let rerun = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(rerun.storage_path, migrated.storage_path);
    assert_eq!(vault::contents(&document).await?, PDF);

    let bad_source_path = format!("firms/{}/deadlines/{}/bad.pdf", f.firm.id, deadline.id);
    source_disk.put(&bad_source_path, PDF.to_vec()).await?;
    let bad_proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-456",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: bad_source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: "0".repeat(64),
        is_encrypted: false,
    })
    .await?;
    app.command("vault:migrate-filing-proofs").await.assert_failed();
    source_disk.assert_exists(&bad_source_path).await;
    assert!(vault::by_filing_proof(f.firm.id, bad_proof.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn filing_proof_migration_recovers_after_link_commit_and_serializes_concurrent_runs(
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let _target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Migração concorrente",
    })
    .await?;

    let source_path = format!("firms/{}/deadlines/{}/pending.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-PENDENTE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;

    // Simulate a process crash after the verified link and cleanup intent committed but before source deletion.
    let document_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(f.firm.id, document_id, "Comprovante de protocolo", PDF.to_vec()).await?;
    let input = NewDocument {
        title: "Comprovante de protocolo",
        kind: "receipt",
        legal_case_id: Some(legal_case.id),
        contact_id: legal_case.contact_id,
        uploaded_by_id: Some(f.admin.id),
        retention_obligation: true,
        source_filing_proof_id: Some(proof.id),
        record_upload: true,
    };
    db::transaction(async |tx| {
        vault::insert_prepared(tx, &prepared, &input, Some(proof.id)).await?;
        tx.query(
            "UPDATE filing_proofs SET disk=$1,storage_path=$2,source_cleanup_pending=TRUE,
                source_cleanup_disk=$3,source_cleanup_path=$4 WHERE firm_id=$5 AND id=$6",
        )
        .bind(VAULT_DISK)
        .bind(&prepared.storage_path)
        .bind(FILING_PROOFS_DISK)
        .bind(&source_path)
        .bind(f.firm.id)
        .bind(proof.id)
        .update()
        .await?;
        Ok(())
    })
    .await?;

    assert!(app::console::vault::migrate_one(f.firm.id, proof.id).await?);
    source_disk.assert_missing(&source_path).await;
    assert!(!FilingProof::find_or_fail(proof.id).await?.source_cleanup_pending);

    let concurrent_path = format!("firms/{}/deadlines/{}/concurrent.pdf", f.firm.id, deadline.id);
    source_disk.put(&concurrent_path, PDF.to_vec()).await?;
    let concurrent_proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-CONCORRENTE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: concurrent_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;
    let (first, second) = tokio::join!(
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
    );
    assert!(first? || second?);
    source_disk.assert_missing(&concurrent_path).await;
    assert!(vault::by_filing_proof(f.firm.id, concurrent_proof.id).await?.is_some());
    Ok(())
}
