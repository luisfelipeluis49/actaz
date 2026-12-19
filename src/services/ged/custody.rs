use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde_json::json;

use super::transition::reload_document;
use crate::models::{ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL, STATE_DESCARTADO, VaultDocument, record_activity};
use crate::services::crm_funnel::field_error;

#[derive(FromRow)]
struct LockedHold {
    revision: i64,
    lifecycle_state: String,
}

pub struct DigitizationInput<'a> {
    pub document_origin: &'a str,
    pub digitized_at: Option<civil::Date>,
    pub digitized_by_name: Option<&'a str>,
    pub digitization_document_type: Option<&'a str>,
    pub digitization_process: Option<&'a str>,
}

/// Digitization fields that passed validation for a `digitalizado` document.
struct Digitization<'a> {
    digitized_at: civil::Date,
    by_name: &'a str,
    doc_type: &'a str,
    process: &'a str,
}

pub async fn save_digitization_metadata(
    firm_id: i64,
    document_id: i64,
    input: DigitizationInput<'_>,
) -> laravel::Result<()> {
    if input.document_origin != ORIGIN_NATO_DIGITAL && input.document_origin != ORIGIN_DIGITALIZADO {
        return Err(field_error("document_origin", "Origem do documento inválida."));
    }
    if input.document_origin == ORIGIN_NATO_DIGITAL {
        return clear_digitization(firm_id, document_id).await;
    }

    let fields = validate_digitization(&input)?;
    mark_digitized(firm_id, document_id, fields).await
}

async fn clear_digitization(firm_id: i64, document_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE vault_documents
         SET document_origin = 'nato_digital',
             digitized_at = NULL,
             digitized_by_name_encrypted = NULL,
             digitization_document_type = NULL,
             digitization_process_encrypted = NULL,
             updated_at = now()
         WHERE firm_id = {firm_id} AND id = {document_id}
           AND erased_at IS NULL AND lifecycle_state <> 'descartado'"
    )
    .update()
    .await?;
    Ok(())
}

/// Each field is required by Decreto 10.278/2020; the first missing one is reported.
fn validate_digitization<'a>(input: &DigitizationInput<'a>) -> laravel::Result<Digitization<'a>> {
    let Some(digitized_at) = input.digitized_at else {
        return Err(field_error(
            "digitized_at",
            "Informe a data da digitalização (Decreto 10.278/2020).",
        ));
    };
    let Some(by_name) = input.digitized_by_name.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(field_error(
            "digitized_by_name",
            "Informe o responsável pela digitalização (Decreto 10.278/2020).",
        ));
    };
    let Some(doc_type) = input
        .digitization_document_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(field_error(
            "digitization_document_type",
            "Informe o tipo documental (Decreto 10.278/2020).",
        ));
    };
    let Some(process) = input.digitization_process.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(field_error(
            "digitization_process",
            "Informe a descrição do processo de digitalização (Decreto 10.278/2020).",
        ));
    };
    Ok(Digitization {
        digitized_at,
        by_name,
        doc_type,
        process,
    })
}

async fn mark_digitized(firm_id: i64, document_id: i64, fields: Digitization<'_>) -> laravel::Result<()> {
    let digitized_at = fields.digitized_at;
    let doc_type = fields.doc_type;
    let by_name_enc = crypt::encrypt_string(fields.by_name)?;
    let process_enc = crypt::encrypt_string(fields.process)?;

    db::query!(
        "UPDATE vault_documents
         SET document_origin = 'digitalizado',
             digitized_at = {digitized_at},
             digitized_by_name_encrypted = {by_name_enc},
             digitization_document_type = {doc_type},
             digitization_process_encrypted = {process_enc},
             updated_at = now()
         WHERE firm_id = {firm_id} AND id = {document_id}
           AND erased_at IS NULL AND lifecycle_state <> 'descartado'"
    )
    .update()
    .await?;

    Ok(())
}

pub async fn set_legal_hold(
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    hold: bool,
    reason: Option<&str>,
) -> laravel::Result<VaultDocument> {
    let reason_trimmed = reason.map(str::trim).filter(|s| !s.is_empty());
    if hold && reason_trimmed.is_none() {
        return Err(field_error(
            "reason",
            "Informe o motivo da suspensão de descarte (legal hold).",
        ));
    }
    let reason_enc = match (hold, reason_trimmed) {
        (true, Some(r)) => Some(crypt::encrypt_string(r)?),
        _ => None,
    };

    Box::pin(db::transaction(async |tx| {
        set_hold_in_tx(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            expected_revision,
            hold,
            reason_enc,
        )
        .await
    }))
    .await
}

async fn set_hold_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    hold: bool,
    reason_enc: Option<String>,
) -> laravel::Result<VaultDocument> {
    let doc = lock_document_for_hold(tx, firm_id, document_id).await?;
    if doc.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "Este documento foi atualizado em outra aba. Recarregue a página antes de alterar a retenção.",
        ));
    }
    if doc.lifecycle_state == STATE_DESCARTADO {
        return Err(field_error("legal_hold", "Documento já descartado."));
    }

    write_legal_hold(tx, firm_id, document_id, actor_user_id, hold, reason_enc).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        if hold {
            "vault_document.legal_hold_set"
        } else {
            "vault_document.legal_hold_released"
        },
        Some("VaultDocument"),
        Some(document_id),
        json!({ "legal_hold": hold }),
    )
    .await?;

    reload_document(firm_id, document_id).await
}

async fn lock_document_for_hold(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<LockedHold> {
    let Some(doc) = tx
        .query(
            "SELECT revision, lifecycle_state
             FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_one_as::<LockedHold>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(doc)
}

async fn write_legal_hold(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    hold: bool,
    reason_enc: Option<String>,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET legal_hold = $1,
             legal_hold_reason_encrypted = $2,
             legal_hold_by_id = CASE WHEN $1 THEN $3 ELSE NULL END,
             legal_hold_at = CASE WHEN $1 THEN now() ELSE NULL END,
             revision = revision + 1,
             updated_at = now()
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(hold)
    .bind(reason_enc)
    .bind(actor_user_id)
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}
