use laravel::db;
use laravel::time::ToSpan;

use crate::models::{VaultDocument, record_activity};
use crate::services::vault::{self, NewDocument};

use super::{EXPORT_TTL_DAYS, build_contact_export_package, build_export_zip};
use crate::services::lgpd_requests::record_event_in;

/// Atomically claims and executes the background export job for a `data_subject_requests` row.
/// Idempotent and retry-safe; never sends export content to an LLM.
pub async fn process_export_job(firm_id: i64, request_id: i64) -> laravel::Result<()> {
    let Some(maybe_contact_id) = claim_export_job(firm_id, request_id).await? else {
        return Ok(());
    };
    let Some(contact_id) = maybe_contact_id else {
        return fail_contact_erased(firm_id, request_id).await;
    };

    match build_and_store_export(firm_id, request_id, contact_id).await {
        Ok(doc) => {
            mark_export_ready(firm_id, request_id, doc.id).await?;
            record_activity(
                Some(firm_id),
                None,
                "lgpd.export.generated",
                Some("data_subject_request"),
                Some(request_id),
                serde_json::json!({ "vault_document_id": doc.id }),
            )
            .await?;
            Ok(())
        }
        Err(err) => {
            fail_export_generation(firm_id, request_id).await?;
            Err(err)
        }
    }
}

/// Returns `None` when the job is not claimable; `Some(None)` when the contact was already erased.
async fn claim_export_job(firm_id: i64, request_id: i64) -> laravel::Result<Option<Option<i64>>> {
    let claimed = db::transaction(async |tx| {
        let row = tx
            .query(
                "UPDATE data_subject_requests
                 SET export_status = 'processing',
                     export_claimed_at = now(),
                     export_error_code = NULL,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2
                   AND request_type IN ('acesso', 'portabilidade')
                   AND export_status IN ('pending', 'failed')
                   AND status NOT IN ('cancelada', 'negada')
                 RETURNING contact_id",
            )
            .bind(firm_id)
            .bind(request_id)
            .select_one_as::<(Option<i64>,)>()
            .await?;
        Ok(row.map(|(cid,)| cid))
    })
    .await?;
    Ok(claimed)
}

async fn fail_contact_erased(firm_id: i64, request_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(
            "UPDATE data_subject_requests
             SET export_status = 'failed',
                 export_error_code = 'contact_erased',
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(request_id)
        .update()
        .await?;
        record_event_in(
            tx,
            firm_id,
            request_id,
            None,
            "system",
            "export_failed",
            None,
            None,
            None,
        )
        .await
    })
    .await?;
    Ok(())
}

async fn build_and_store_export(firm_id: i64, request_id: i64, contact_id: i64) -> laravel::Result<VaultDocument> {
    let pkg = Box::pin(build_contact_export_package(firm_id, contact_id)).await?;
    let zip_bytes = build_export_zip(&pkg)?;
    let title = format!("Exportação LGPD #{request_id}");
    vault::store_export_zip(
        firm_id,
        NewDocument {
            title: &title,
            kind: "other",
            legal_case_id: None,
            contact_id: Some(contact_id),
            uploaded_by_id: None,
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        zip_bytes,
    )
    .await
}

async fn mark_export_ready(firm_id: i64, request_id: i64, vault_document_id: i64) -> laravel::Result<()> {
    let expires_at = laravel::now()
        .checked_add(EXPORT_TTL_DAYS.days())
        .map_err(|_| laravel::abort(500))?;
    db::transaction(async |tx| {
        tx.query(
            "UPDATE data_subject_requests
             SET export_vault_document_id = $3,
                 export_status = 'ready',
                 export_expires_at = $4,
                 export_error_code = NULL,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(request_id)
        .bind(vault_document_id)
        .bind(expires_at)
        .update()
        .await?;
        record_event_in(
            tx,
            firm_id,
            request_id,
            None,
            "system",
            "export_ready",
            None,
            None,
            None,
        )
        .await
    })
    .await?;
    Ok(())
}

async fn fail_export_generation(firm_id: i64, request_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(
            "UPDATE data_subject_requests
             SET export_status = 'failed',
                 export_error_code = 'export_generation_failed',
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(request_id)
        .update()
        .await?;
        record_event_in(
            tx,
            firm_id,
            request_id,
            None,
            "system",
            "export_failed",
            None,
            None,
            None,
        )
        .await
    })
    .await?;
    Ok(())
}
