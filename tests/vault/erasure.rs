use super::{Fixture, PDF, fixture};
use app::config::filesystems::{FILING_PROOFS_DISK, VAULT_DISK};
use app::models::filing_proof::NewFilingProof;
use app::models::{Deadline, FilingProof, LegalCase, VaultAccessLog, VaultDocument};
use app::services::filing_proofs::FilingProofFiles;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn eligible_case_erasure_destroys_vault_keys_and_preserves_id_only_access_logs(
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Caso de retenção concluída",
    })
    .await?;
    close_long_ago(f.firm.id, legal_case.id).await?;
    let document = store_document_to_erase(&f, &legal_case).await?;

    let report = app::services::retention::purge_case(app::services::retention::today()?, &legal_case).await?;
    assert_eq!(report.vault_documents_erased, 1);
    disk.assert_missing(&document.storage_path).await;
    assert_document_tombstoned(&f, &document).await?;
    Ok(())
}

/// Marks a case closed in 2020, past its retention period.
async fn close_long_ago(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm_id} AND id={case_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// A vault document of the case, with its upload in the access log.
async fn store_document_to_erase(f: &Fixture, legal_case: &LegalCase) -> laravel::Result<VaultDocument> {
    vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento a eliminar",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await
}

/// The erased document keeps only its id and log trail: its keys and links are gone.
async fn assert_document_tombstoned(f: &Fixture, document: &VaultDocument) -> laravel::Result<()> {
    let erased = VaultDocument::find_or_fail(document.id).await?;
    assert!(erased.erased_at.is_some());
    assert!(erased.deleted_at.is_some());
    assert!(erased.title_encrypted.is_empty());
    assert!(erased.data_key_encrypted.is_empty());
    assert!(erased.legal_case_id.is_none());
    assert!(erased.contact_id.is_none());
    let logs = VaultAccessLog::query()
        .filter(VaultAccessLog::firm_id.eq(f.firm.id) & VaultAccessLog::document_id.eq(document.id))
        .pluck(VaultAccessLog::action)
        .await?;
    assert_eq!(logs, vec!["upload".to_string()]);
    Ok(())
}

#[laravel::test]
async fn filing_proof_erasure_is_a_safe_tombstone_and_finishes_pending_source_cleanup(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let vault_disk = storage::fake(VAULT_DISK)?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo com comprovante eliminado",
    })
    .await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo com comprovante",
    })
    .await?;
    let (proof, document, source_path) =
        store_proof_with_pending_cleanup(&f, &legal_case, &deadline, &source_disk).await?;
    close_long_ago(f.firm.id, legal_case.id).await?;

    let report = app::services::retention::purge_case(app::services::retention::today()?, &legal_case).await?;
    assert_eq!(report.vault_documents_erased, 1);
    source_disk.assert_missing(&source_path).await;
    vault_disk.assert_missing(&document.storage_path).await;
    assert!(vault::by_filing_proof(f.firm.id, proof.id).await?.is_none());

    assert_proof_tombstoned(&app, &f, &deadline, &proof).await?;
    Ok(())
}

/// A filing proof of the deadline whose legacy source file still awaits cleanup. Returns the proof, its vault
/// copy and the source path.
async fn store_proof_with_pending_cleanup(
    f: &Fixture,
    legal_case: &LegalCase,
    deadline: &Deadline,
    source_disk: &storage::FakeDisk,
) -> laravel::Result<(FilingProof, VaultDocument, String)> {
    let proof = FilingProof::store(
        deadline,
        legal_case,
        &f.admin,
        NewFilingProof {
            bytes: PDF.to_vec(),
            protocol_number: "PROTOCOLO-RETENCAO".to_string(),
            filed_at: laravel::now().timestamp(),
        },
    )
    .await?;
    let document = vault::by_filing_proof(f.firm.id, proof.id).await?.expect("Vault link");
    let source_path = format!("firms/{}/deadlines/{}/pending-legacy.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let source_disk_name = FILING_PROOFS_DISK;
    let proof_id = proof.id;
    let firm_id = f.firm.id;
    db::query!(
        "UPDATE filing_proofs SET source_cleanup_pending=TRUE,source_cleanup_disk={source_disk_name},
            source_cleanup_path={source_path} WHERE firm_id={firm_id} AND id={proof_id}"
    )
    .update()
    .await?;
    Ok((proof, document, source_path))
}

/// The erased proof is a tombstone: its text reads as deleted, its bytes answer 410, and the leftover cleanup and
/// key rotation find nothing left to do.
async fn assert_proof_tombstoned(
    app: &Application,
    f: &Fixture,
    deadline: &Deadline,
    proof: &FilingProof,
) -> laravel::Result<()> {
    let erased = FilingProof::find_or_fail(proof.id).await?;
    assert!(erased.erased_at.is_some());
    assert_eq!(erased.protocol_number_text()?, "Documento eliminado");
    assert!(erased.return_reason_text()?.is_none());
    let error = erased.contents().await.expect_err("erased proof has no readable bytes");
    assert_eq!(error.status().as_u16(), 410);
    assert!(error.to_string().contains("Documento eliminado"));
    app.get(format!(
        "/erp/juridico/prazos/{}/comprovantes/{}",
        deadline.id, proof.id
    ))
    .acting_as(&f.admin)
    .await
    .assert_status(410);
    assert!(!app::console::vault::migrate_one(f.firm.id, proof.id).await?);
    assert_eq!(vault::rotate_encrypted_fields().await?, 0);
    Ok(())
}
