use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;

use super::{enable_crm_erasure_in, restore_crm_erasure_in};
use crate::services::{retention, vault};
use crate::support::key_rotation::{rewrap, rotate_column};

async fn enable_key_rotation_in(tx: &mut Transaction<'_>) -> laravel::Result<String> {
    let previous = tx
        .query("SELECT current_setting('actaz.lgpd_key_rotation', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.lgpd_key_rotation', 'on', true)")
        .select_one()
        .await?;
    Ok(previous)
}

async fn restore_key_rotation_in(tx: &mut Transaction<'_>, previous: &str) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.lgpd_key_rotation', $1, true)")
        .bind(previous)
        .select_one()
        .await?;
    Ok(())
}

#[derive(FromRow)]
struct RequestRotationRow {
    id: i64,
    identity_verification_method_encrypted: Option<String>,
    decision_reason_encrypted: Option<String>,
    response_text_encrypted: Option<String>,
    interim_response_encrypted: Option<String>,
}

/// Re-wraps all encrypted columns on `data_subject_requests` and `data_subject_request_events` (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let rotated = rotate_request_rows().await?;
    let rotated_events = rotate_event_summaries().await?;
    Ok(rotated + rotated_events)
}

async fn rotate_request_rows() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    let requests = db::query!(
        "SELECT id, identity_verification_method_encrypted, decision_reason_encrypted, response_text_encrypted,
                interim_response_encrypted
         FROM data_subject_requests ORDER BY id"
    )
    .select_as::<RequestRotationRow>()
    .await?;

    for row in requests {
        rotated += u64::from(rewrap_request_row(&row).await?);
    }
    Ok(rotated)
}

async fn rewrap_request_row(row: &RequestRotationRow) -> laravel::Result<bool> {
    const TABLE: &str = "data_subject_requests";
    let method = rewrap(TABLE, row.id, row.identity_verification_method_encrypted.as_deref())?;
    let reason = rewrap(TABLE, row.id, row.decision_reason_encrypted.as_deref())?;
    let response = rewrap(TABLE, row.id, row.response_text_encrypted.as_deref())?;
    let interim = rewrap(TABLE, row.id, row.interim_response_encrypted.as_deref())?;
    if [&method, &reason, &response, &interim].into_iter().all(Option::is_none) {
        return Ok(false);
    }
    db::query!(
        "UPDATE data_subject_requests
         SET identity_verification_method_encrypted = COALESCE({method}, identity_verification_method_encrypted),
             decision_reason_encrypted = COALESCE({reason}, decision_reason_encrypted),
             response_text_encrypted = COALESCE({response}, response_text_encrypted),
             interim_response_encrypted = COALESCE({interim}, interim_response_encrypted)
         WHERE id = {row.id}"
    )
    .update()
    .await?;
    Ok(true)
}

/// Re-wraps stale event summaries in one transaction; returns how many were rewritten.
async fn rotate_event_summaries() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let previous = enable_key_rotation_in(tx).await?;
        let rotated = rotate_column(
            tx,
            "data_subject_request_events",
            "SELECT id, firm_id, summary_encrypted FROM data_subject_request_events
             WHERE summary_encrypted IS NOT NULL ORDER BY id",
            "UPDATE data_subject_request_events SET summary_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        restore_key_rotation_in(tx, &previous).await?;
        Ok(rotated)
    })
    .await
}

#[derive(FromRow)]
struct ExpiredExportRow {
    firm_id: i64,
    id: i64,
    export_vault_document_id: Option<i64>,
}

/// Expires downloadable export packages past their 7-day TTL and pseudonymizes
/// data-subject request records older than 5 years (LGPD Art. 16 I / ADR 0063).
pub async fn purge_expired(today: Date) -> laravel::Result<u64> {
    expire_exported_packages().await?;
    pseudonymize_old_requests(today).await
}

async fn expire_exported_packages() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let mut storage_paths = Vec::new();
    let expired_exports = db::query!(
        "SELECT firm_id, id, export_vault_document_id
         FROM data_subject_requests
         WHERE export_vault_document_id IS NOT NULL
           AND ((export_status = 'ready' AND export_expires_at <= {now}) OR export_status = 'expired')"
    )
    .select_as::<ExpiredExportRow>()
    .await?;

    for row in &expired_exports {
        db::transaction(async |tx| {
            tx.query(
                "UPDATE data_subject_requests
                 SET export_status = 'expired',
                     export_vault_document_id = NULL,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2",
            )
            .bind(row.firm_id)
            .bind(row.id)
            .update()
            .await?;
            if let Some(doc_id) = row.export_vault_document_id
                && let Some(path) = vault::erase_document_in(tx, row.firm_id, doc_id).await?
            {
                storage_paths.push(path);
            }
            Ok(())
        })
        .await?;
    }

    for path in storage_paths {
        let _ = vault::discard_object(&path).await;
    }
    Ok(())
}

async fn pseudonymize_old_requests(today: Date) -> laravel::Result<u64> {
    let cutoff = retention::cutoff(today);
    let pseudonymized = db::transaction(async |tx| {
        let previous = enable_crm_erasure_in(tx).await?;
        let count = tx
            .query(
                "UPDATE data_subject_requests
                 SET contact_id = NULL,
                     identity_verification_method_encrypted = NULL,
                     decision_reason_encrypted = NULL,
                     response_text_encrypted = NULL,
                     interim_response_encrypted = NULL,
                     pseudonymized_at = COALESCE(pseudonymized_at, now()),
                     updated_at = now()
                 WHERE pseudonymized_at IS NULL
                   AND status IN ('atendida', 'negada_parcial', 'negada', 'cancelada')
                   AND (created_at AT TIME ZONE 'America/Sao_Paulo')::date < $1",
            )
            .bind(cutoff)
            .update()
            .await?;

        tx.query(
            "UPDATE data_subject_request_events e
             SET summary_encrypted = NULL
             FROM data_subject_requests r
             WHERE e.firm_id = r.firm_id AND e.request_id = r.id
               AND r.pseudonymized_at IS NOT NULL
               AND e.summary_encrypted IS NOT NULL",
        )
        .update()
        .await?;

        restore_crm_erasure_in(tx, &previous).await?;
        Ok(count)
    })
    .await?;
    Ok(pseudonymized)
}
