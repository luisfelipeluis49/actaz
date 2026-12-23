//! Upload-only timeout receipt storage boundary for court filings (#436, ADR 0079).
//!
//! Only the object-storage upload (`vault::prepare_document`) is wrapped in `tokio::time::timeout`.
//! Database ID reservation and `db::transaction` inserts are NEVER cancelled mid-flight, preventing
//! abandoned pool connections and pinned test-transaction loss.

use std::time::Duration;

use laravel::db;

use crate::models::filing_proof::NewFilingProof;
use crate::models::{Deadline, FilingProof, LegalCase, User};
use crate::services::court_filing::{BoxFuture, FilingSubmissionResult};
use crate::services::filing_proofs::FilingProofFiles;
use crate::services::vault::{self, NewDocument};

const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
const SCREENSHOT_MIMES: [&str; 2] = ["image/png", "image/jpeg"];

/// Boundary for storing protocol receipts so production bounds ONLY the object-storage upload
/// and tests can deterministically hold storage open without racing a DB transaction.
pub trait ReceiptStorage: Send + Sync {
    fn store_filing_receipt<'a>(
        &'a self,
        firm_id: i64,
        deadline_id: Option<i64>,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<(Option<i64>, Option<i64>)>>;

    /// Late replies NEVER create a `filing_proofs` row; they archive the court receipt in Vault only.
    fn store_late_reply_vault_receipt<'a>(
        &'a self,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<i64>>;
}

/// Production `ReceiptStorage` backed by Vault / `FilingProof`, timing out ONLY the object upload.
#[derive(Clone, Copy, Debug, Default)]
pub struct VaultReceiptStorage;

impl ReceiptStorage for VaultReceiptStorage {
    fn store_filing_receipt<'a>(
        &'a self,
        firm_id: i64,
        deadline_id: Option<i64>,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<(Option<i64>, Option<i64>)>> {
        Box::pin(store_receipt_files(
            firm_id,
            deadline_id,
            legal_case,
            actor,
            result,
            upload_timeout,
        ))
    }

    fn store_late_reply_vault_receipt<'a>(
        &'a self,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<i64>> {
        Box::pin(store_vault_doc_bounded(
            legal_case,
            actor,
            "Comprovante de protocolo",
            "receipt",
            result.receipt_bytes.clone(),
            upload_timeout,
        ))
    }
}

async fn store_receipt_files(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
    upload_timeout: Duration,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let ids = store_primary_receipt(firm_id, deadline_id, legal_case, actor, result, upload_timeout).await?;
    Box::pin(store_evidence_screenshots(
        legal_case,
        actor,
        &result.evidence_screenshots,
        upload_timeout,
    ))
    .await?;
    Ok(ids)
}

async fn store_primary_receipt(
    firm_id: i64,
    deadline_id: Option<i64>,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
    upload_timeout: Duration,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    if let Some(dl_id) = deadline_id
        && let Some(deadline) = Deadline::query()
            .filter(Deadline::id.eq(dl_id) & Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(legal_case.id))
            .first()
            .await?
    {
        return Box::pin(store_deadline_proof_only(
            deadline,
            legal_case,
            actor,
            result,
            upload_timeout,
        ))
        .await;
    }
    let doc_id = store_vault_doc_bounded(
        legal_case,
        actor,
        "Comprovante de protocolo",
        "receipt",
        result.receipt_bytes.clone(),
        upload_timeout,
    )
    .await?;
    Ok((None, Some(doc_id)))
}

async fn store_vault_doc_bounded(
    legal_case: &LegalCase,
    actor: &User,
    title: &str,
    kind: &str,
    bytes: Vec<u8>,
    upload_timeout: Duration,
) -> laravel::Result<i64> {
    let id = vault::reserve_document_id().await?;
    let upload = Box::pin(vault::prepare_document(legal_case.firm_id, id, title, bytes));
    let prepared = tokio::time::timeout(upload_timeout, upload)
        .await
        .map_err(|_| laravel::abort_with(504, "Tempo esgotado ao arquivar o comprovante de protocolo."))??;
    let input = NewDocument {
        title,
        kind,
        legal_case_id: Some(legal_case.id),
        contact_id: legal_case.contact_id,
        uploaded_by_id: Some(actor.id),
        retention_obligation: true,
        source_filing_proof_id: None,
        record_upload: true,
    };
    let actual_id = match db::transaction(async |tx| vault::insert_prepared(tx, &prepared, &input, None).await).await {
        Ok(doc_id) => doc_id,
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            return Err(err);
        }
    };
    if actual_id != prepared.id {
        let _ = vault::discard_object(&prepared.storage_path).await;
    }
    Box::pin(vault::dispatch_rag_index(legal_case.firm_id, actual_id)).await;
    Ok(actual_id)
}

async fn store_evidence_screenshots(
    legal_case: &LegalCase,
    actor: &User,
    screenshots: &[Vec<u8>],
    upload_timeout: Duration,
) -> laravel::Result<()> {
    for (idx, bytes) in screenshots.iter().enumerate() {
        if bytes.is_empty() || bytes.len() > MAX_SCREENSHOT_BYTES {
            continue;
        }
        let Some(mime) = vault::sniff_mime(bytes) else {
            continue;
        };
        if !SCREENSHOT_MIMES.contains(&mime) {
            continue;
        }
        let title = format!("Evidência de protocolo #{}", idx + 1);
        store_vault_doc_bounded(legal_case, actor, &title, "evidence", bytes.clone(), upload_timeout).await?;
    }
    Ok(())
}

async fn store_deadline_proof_only(
    deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    result: &FilingSubmissionResult,
    upload_timeout: Duration,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let new_proof = NewFilingProof {
        bytes: result.receipt_bytes.clone(),
        protocol_number: result.protocol_number.clone(),
        filed_at: result.filed_at,
    };
    let proof = Box::pin(FilingProof::store_with_upload_timeout(
        &deadline,
        legal_case,
        actor,
        new_proof,
        Some(upload_timeout),
    ))
    .await?;
    let vault_doc = vault::by_filing_proof(legal_case.firm_id, proof.id).await?;
    Ok((Some(proof.id), vault_doc.map(|d| d.id)))
}
