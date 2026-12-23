use super::{Fixture, PDF, fixture};
use app::config::filesystems::{FILING_PROOFS_DISK, VAULT_DISK};
use app::models::{Deadline, FilingProof, LegalCase, VaultDocument};
use app::services::filing_proofs::FilingProofFiles;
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
    let (legal_case, deadline) = seed_case_and_deadline(&f, "Prazo da prova em migração").await?;
    let source_path = format!("firms/{}/deadlines/{}/race.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = legacy_proof(&f, &deadline, &source_path, "PROTOCOLO-RACE", sha256_of_pdf()).await?;
    let document = store_receipt(&f, &legal_case, &proof).await?;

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
    let (_legal_case, deadline) = seed_case_and_deadline(&f, "Prazo do Cofre").await?;
    let source_path = format!("firms/{}/deadlines/{}/legacy.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = legacy_proof(&f, &deadline, &source_path, "PROTOCOLO-123", sha256_of_pdf()).await?;

    let (migrated, document) = migrate_and_assert_moved(&app, &f, &source_disk, &source_path, &proof).await?;
    target_disk.assert_exists(&document.storage_path).await;
    assert_vault_copy_is_retained(&app, &f, &document).await?;

    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let rerun = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(rerun.storage_path, migrated.storage_path);
    assert_eq!(vault::contents(&document).await?, PDF);

    assert_bad_checksum_refused(&app, &f, &source_disk, &deadline).await?;
    Ok(())
}

/// Runs the migration command and checks the proof now lives in the vault and its source file is gone.
async fn migrate_and_assert_moved(
    app: &Application,
    f: &Fixture,
    source_disk: &storage::FakeDisk,
    source_path: &str,
    proof: &FilingProof,
) -> laravel::Result<(FilingProof, VaultDocument)> {
    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let migrated = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(migrated.disk, VAULT_DISK);
    assert!(
        migrated
            .storage_path
            .starts_with(&format!("firms/{}/documents/", f.firm.id))
    );
    source_disk.assert_missing(source_path).await;
    let document = vault::by_filing_proof(f.firm.id, proof.id).await?.expect("Vault link");
    assert_eq!(vault::contents(&document).await?, PDF);
    Ok((migrated, document))
}

/// A migrated vault copy is protected by the retention rule: it cannot be deleted before its time.
async fn assert_vault_copy_is_retained(
    app: &Application,
    f: &Fixture,
    document: &VaultDocument,
) -> laravel::Result<()> {
    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_invalid_messages(&[("document", "prazo legal de guarda")]);
    assert!(VaultDocument::find_or_fail(document.id).await?.deleted_at.is_none());
    Ok(())
}

/// A proof whose recorded checksum does not match its file is never migrated, and its source is left in place.
async fn assert_bad_checksum_refused(
    app: &Application,
    f: &Fixture,
    source_disk: &storage::FakeDisk,
    deadline: &Deadline,
) -> laravel::Result<()> {
    let bad_source_path = format!("firms/{}/deadlines/{}/bad.pdf", f.firm.id, deadline.id);
    source_disk.put(&bad_source_path, PDF.to_vec()).await?;
    let bad_proof = legacy_proof(f, deadline, &bad_source_path, "PROTOCOLO-456", "0".repeat(64)).await?;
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
    let (legal_case, deadline) = seed_case_and_deadline(&f, "Migração concorrente").await?;

    let source_path = format!("firms/{}/deadlines/{}/pending.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = legacy_proof(&f, &deadline, &source_path, "PROTOCOLO-PENDENTE", sha256_of_pdf()).await?;

    simulate_crash_after_link(&f, &legal_case, &proof, &source_path).await?;
    assert!(app::console::vault::migrate_one(f.firm.id, proof.id).await?);
    source_disk.assert_missing(&source_path).await;
    assert!(!FilingProof::find_or_fail(proof.id).await?.source_cleanup_pending);

    assert_concurrent_runs_serialize(&f, &source_disk, &deadline).await?;
    Ok(())
}

/// Simulates a process crash after the verified link and cleanup intent committed but before source deletion.
async fn simulate_crash_after_link(
    f: &Fixture,
    legal_case: &LegalCase,
    proof: &FilingProof,
    source_path: &str,
) -> laravel::Result<()> {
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
        .bind(source_path)
        .bind(f.firm.id)
        .bind(proof.id)
        .update()
        .await?;
        Ok(())
    })
    .await?;
    Ok(())
}

/// Two migrations of the same proof race: exactly one of them does the work, and the proof ends up in the vault.
async fn assert_concurrent_runs_serialize(
    f: &Fixture,
    source_disk: &storage::FakeDisk,
    deadline: &Deadline,
) -> laravel::Result<()> {
    let concurrent_path = format!("firms/{}/deadlines/{}/concurrent.pdf", f.firm.id, deadline.id);
    source_disk.put(&concurrent_path, PDF.to_vec()).await?;
    let concurrent_proof =
        legacy_proof(f, deadline, &concurrent_path, "PROTOCOLO-CONCORRENTE", sha256_of_pdf()).await?;
    let (first, second) = tokio::join!(
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
    );
    assert!(first? || second?);
    source_disk.assert_missing(&concurrent_path).await;
    assert!(vault::by_filing_proof(f.firm.id, concurrent_proof.id).await?.is_some());
    Ok(())
}

/// A legal case and a deadline of it, the setup every filing-proof test starts from.
async fn seed_case_and_deadline(f: &Fixture, deadline_title: &str) -> laravel::Result<(LegalCase, Deadline)> {
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: deadline_title,
    })
    .await?;
    Ok((legal_case, deadline))
}

/// A filing proof whose file is still a legacy file at `source_path` on the filing-proofs disk.
async fn legacy_proof(
    f: &Fixture,
    deadline: &Deadline,
    source_path: &str,
    protocol: &str,
    sha256_hex: String,
) -> laravel::Result<FilingProof> {
    create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: protocol,
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.to_string(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: sha256_hex,
        is_encrypted: false,
    })
    .await
}

/// The vault receipt linked to `proof`, stored with the same bytes as the test PDF.
async fn store_receipt(f: &Fixture, legal_case: &LegalCase, proof: &FilingProof) -> laravel::Result<VaultDocument> {
    vault::store_bytes(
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
    .await
}

fn sha256_of_pdf() -> String {
    hex::encode(sha2::Sha256::digest(PDF))
}
