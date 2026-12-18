use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use super::transition::reload_document;
use crate::models::{
    STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_EM_ASSINATURA, STATE_RASCUNHO, VaultDocument,
    record_activity,
};
use crate::services::crm_funnel::field_error;

#[derive(FromRow)]
struct LockedState {
    lifecycle_state: String,
    revision: i64,
}

/// Explicitly reopens an `aprovado`, `em_assinatura`, `assinado`, or `arquivado` document back to `rascunho`.
/// Always logs to `vault_document_lifecycle_logs`; `assinado` additionally requires a stated justification.
pub async fn reabrir_document(
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    reason: &str,
    signed_justification: Option<&str>,
) -> laravel::Result<VaultDocument> {
    let reason_trimmed = reason.trim();
    if reason_trimmed.is_empty() {
        return Err(field_error("reason", "Informe o motivo para reabrir o documento."));
    }
    let signed_trimmed = signed_justification.map(str::trim).filter(|s| !s.is_empty());

    Box::pin(db::transaction(async |tx| {
        reopen_in_tx(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            expected_revision,
            reason_trimmed,
            signed_trimmed,
        )
        .await
    }))
    .await
}

async fn reopen_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    reason_trimmed: &str,
    signed_trimmed: Option<&str>,
) -> laravel::Result<VaultDocument> {
    let doc = load_locked_state(tx, firm_id, document_id).await?;
    crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;

    ensure_reopenable(&doc, expected_revision)?;

    let full_reason = reopen_reason(&doc.lifecycle_state, reason_trimmed, signed_trimmed)?;
    let reason_encrypted = crypt::encrypt_string(&full_reason)?;
    mark_reopened(tx, firm_id, document_id, actor_user_id).await?;
    log_reopen(
        tx,
        firm_id,
        document_id,
        actor_user_id,
        &doc.lifecycle_state,
        reason_encrypted,
    )
    .await?;

    reload_document(firm_id, document_id).await
}

fn ensure_reopenable(doc: &LockedState, expected_revision: i64) -> laravel::Result<()> {
    if doc.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "Este documento foi atualizado em outra aba. Recarregue a página antes de reabrir.",
        ));
    }
    if !matches!(
        doc.lifecycle_state.as_str(),
        STATE_APROVADO | STATE_EM_ASSINATURA | STATE_ASSINADO | STATE_ARQUIVADO
    ) {
        return Err(field_error(
            "lifecycle_state",
            "Apenas documentos aprovados, em assinatura, assinados ou arquivados podem ser reabertos.",
        ));
    }
    Ok(())
}

async fn load_locked_state(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<LockedState> {
    let Some(doc) = tx
        .query(
            "SELECT lifecycle_state, revision
             FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_one_as::<LockedState>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(doc)
}

/// Reopening a signed document needs its own justification on top of the general reason.
fn reopen_reason(lifecycle_state: &str, reason: &str, signed_justification: Option<&str>) -> laravel::Result<String> {
    if lifecycle_state != STATE_ASSINADO {
        return Ok(format!("Reabertura: {reason}"));
    }
    let Some(just) = signed_justification else {
        return Err(field_error(
            "signed_justification",
            "Informe a justificativa específica para reabrir um documento já assinado.",
        ));
    };
    Ok(format!(
        "Reabertura de documento assinado: {reason} — Justificativa: {just}"
    ))
}

async fn mark_reopened(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET lifecycle_state = 'rascunho',
             draft_author_id = $1,
             retention_ends_on = NULL,
             revision = revision + 1,
             updated_at = now()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(actor_user_id)
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

async fn log_reopen(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    from_state: &str,
    reason_encrypted: String,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO vault_document_lifecycle_logs (
            firm_id, document_id, user_id, from_state, to_state, reason_encrypted
         )
         VALUES ($1, $2, $3, $4, 'rascunho', $5)",
    )
    .bind(firm_id)
    .bind(document_id)
    .bind(actor_user_id)
    .bind(from_state)
    .bind(reason_encrypted)
    .insert()
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_document.reopened",
        Some("VaultDocument"),
        Some(document_id),
        json!({ "from_state": from_state, "to_state": STATE_RASCUNHO }),
    )
    .await?;
    Ok(())
}
