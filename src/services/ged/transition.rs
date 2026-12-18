use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde_json::json;

use super::policy::{allowed_next_states, compute_retention_ends_on_in};
use crate::models::{
    MANAGE_LIFECYCLE_PERMISSION, STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO,
    STATE_EM_ASSINATURA, STATE_RASCUNHO, STATE_RETENCAO, VaultDocument, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::retention;
use crate::services::sod::{self, SodRule};

#[derive(FromRow)]
struct LockedDoc {
    lifecycle_state: String,
    requires_review: bool,
    draft_author_id: Option<i64>,
    uploaded_by_id: Option<i64>,
    revision: i64,
    kind: String,
    legal_case_id: Option<i64>,
}

#[derive(FromRow)]
struct LockedState {
    lifecycle_state: String,
    revision: i64,
}

/// Values written by a transition's UPDATE, computed before any write happens.
struct StateUpdate {
    draft_author_id: Option<i64>,
    is_archiving: bool,
    retention_ends_on: Option<civil::Date>,
}

async fn count_firm_approvers_in(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<i64> {
    let count = tx
        .query(
            "SELECT COUNT(DISTINCT fu.user_id)
             FROM firm_user fu
             JOIN profile_permission pp ON pp.profile_id = fu.profile_id
             JOIN permissions p ON p.id = pp.permission_id
             WHERE fu.firm_id = $1
               AND fu.active = TRUE
               AND fu.status = 'ativo'
               AND p.key = $2",
        )
        .bind(firm_id)
        .bind(MANAGE_LIFECYCLE_PERMISSION)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(count)
}

pub struct TransitionInput<'a> {
    pub to_state: &'a str,
    pub expected_revision: i64,
    pub reason: Option<&'a str>,
    pub outside_platform_signed: bool,
    pub via_signing_flow: bool,
}

pub async fn transition_document(
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    input: TransitionInput<'_>,
) -> laravel::Result<VaultDocument> {
    if input.to_state == STATE_DESCARTADO {
        return Err(field_error(
            "lifecycle_state",
            "O estado descartado só pode ser definido pelo fluxo de eliminação com aprovação dupla.",
        ));
    }

    let today = retention::today()?;
    let reason_trimmed = input.reason.map(str::trim).filter(|s| !s.is_empty());

    let updated = Box::pin(db::transaction(async |tx| {
        transition_in_tx(tx, firm_id, document_id, actor_user_id, &input, reason_trimmed, today).await
    }))
    .await?;

    Ok(updated)
}

async fn transition_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    input: &TransitionInput<'_>,
    reason_trimmed: Option<&str>,
    today: civil::Date,
) -> laravel::Result<VaultDocument> {
    let doc = load_locked_doc(tx, firm_id, document_id).await?;
    crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;

    if doc.revision != input.expected_revision {
        return Err(laravel::abort_with(
            409,
            "Este documento foi atualizado em outra aba. Recarregue a página antes de continuar.",
        ));
    }
    if doc.lifecycle_state == STATE_DESCARTADO {
        return Err(field_error(
            "lifecycle_state",
            "Documentos descartados não podem sofrer novas transições.",
        ));
    }

    let requires_review = requires_review_in(tx, firm_id, doc.requires_review).await?;
    check_transition_allowed(&doc, requires_review, input.to_state)?;
    let recorded_reason = recorded_reason_for(input, reason_trimmed)?;
    if input.to_state == STATE_APROVADO {
        enforce_approval_sod(tx, firm_id, actor_user_id, document_id, &doc).await?;
    }

    let update = plan_state_update(tx, firm_id, actor_user_id, input.to_state, &doc, today).await?;
    let reason_encrypted = encrypt_optional(recorded_reason.as_deref())?;
    write_state_update(tx, firm_id, document_id, input.to_state, &update).await?;
    log_lifecycle_transition(
        tx,
        firm_id,
        document_id,
        actor_user_id,
        &doc.lifecycle_state,
        input,
        reason_encrypted,
    )
    .await?;

    reload_document(firm_id, document_id).await
}

async fn load_locked_doc(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<LockedDoc> {
    let Some(doc) = tx
        .query(
            "SELECT lifecycle_state, requires_review, draft_author_id, uploaded_by_id,
                    revision, kind, legal_case_id
             FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_one_as::<LockedDoc>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(doc)
}

/// Whether the document needs a prior review: its own flag or the firm-wide policy.
async fn requires_review_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_requires_review: bool,
) -> laravel::Result<bool> {
    let firm_requires_review = tx
        .query("SELECT require_document_review FROM firm_security_policies WHERE firm_id = $1")
        .bind(firm_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(doc_requires_review || firm_requires_review)
}

fn check_transition_allowed(doc: &LockedDoc, requires_review: bool, to_state: &str) -> laravel::Result<()> {
    let allowed = allowed_next_states(&doc.lifecycle_state, requires_review);
    if allowed.contains(&to_state) {
        return Ok(());
    }
    Err(field_error(
        "lifecycle_state",
        if requires_review && (to_state == STATE_APROVADO || to_state == STATE_ARQUIVADO) {
            "Este documento exige revisão prévia (em revisão) antes de ser aprovado ou arquivado."
        } else {
            "Transição de ciclo de vida não permitida a partir do estado atual."
        },
    ))
}

/// Reason stored in the lifecycle log; moving to `assinado` outside the signing flow needs a justification.
fn recorded_reason_for(input: &TransitionInput<'_>, reason_trimmed: Option<&str>) -> laravel::Result<Option<String>> {
    if input.to_state != STATE_ASSINADO || input.via_signing_flow {
        return Ok(reason_trimmed.map(str::to_string));
    }
    let Some(justification) = reason_trimmed else {
        return Err(field_error(
            "reason",
            "Informe uma justificativa registrando que o documento foi assinado fora da plataforma.",
        ));
    };
    Ok(Some(format!("assinado fora da plataforma: {justification}")))
}

/// Two-person rule for approval; a small firm (one approver) only logs the relaxed rule.
async fn enforce_approval_sod(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    document_id: i64,
    doc: &LockedDoc,
) -> laravel::Result<()> {
    let approvers_count = count_firm_approvers_in(tx, firm_id).await?;
    let author = doc.draft_author_id.or(doc.uploaded_by_id);
    if approvers_count > 1 {
        sod::enforce_on_field(
            firm_id,
            actor_user_id,
            author,
            SodRule::DocumentApprove,
            "VaultDocument",
            document_id,
            "lifecycle_state",
        )
        .await?;
    } else if author == Some(actor_user_id) {
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "sod.small_firm_relaxed",
            Some("VaultDocument"),
            Some(document_id),
            json!({
                "rule": "document_approve",
                "approvers_count": approvers_count,
            }),
        )
        .await?;
    }
    Ok(())
}

async fn plan_state_update(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    to_state: &str,
    doc: &LockedDoc,
    today: civil::Date,
) -> laravel::Result<StateUpdate> {
    let draft_author_id = if to_state == STATE_RASCUNHO && doc.draft_author_id.is_none() {
        Some(actor_user_id)
    } else {
        doc.draft_author_id
    };
    let is_archiving = to_state == STATE_ARQUIVADO || to_state == STATE_RETENCAO;
    let retention_ends_on = if is_archiving {
        compute_retention_ends_on_in(tx, firm_id, &doc.kind, doc.legal_case_id, today).await?
    } else {
        None
    };
    Ok(StateUpdate {
        draft_author_id,
        is_archiving,
        retention_ends_on,
    })
}

async fn write_state_update(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    to_state: &str,
    update: &StateUpdate,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET lifecycle_state = $1,
             draft_author_id = $2,
             archived_at = CASE WHEN $3 THEN COALESCE(archived_at, now()) ELSE archived_at END,
             retention_ends_on = CASE WHEN $3 THEN $4 ELSE NULL END,
             revision = revision + 1,
             updated_at = now()
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(to_state)
    .bind(update.draft_author_id)
    .bind(update.is_archiving)
    .bind(update.retention_ends_on)
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

async fn log_lifecycle_transition(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    from_state: &str,
    input: &TransitionInput<'_>,
    reason_encrypted: Option<String>,
) -> laravel::Result<()> {
    let outside_signed_flag = input.to_state == STATE_ASSINADO && !input.via_signing_flow;
    tx.query(
        "INSERT INTO vault_document_lifecycle_logs (
            firm_id, document_id, user_id, from_state, to_state,
            reason_encrypted, outside_platform_signed
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(firm_id)
    .bind(document_id)
    .bind(actor_user_id)
    .bind(from_state)
    .bind(input.to_state)
    .bind(reason_encrypted)
    .bind(outside_signed_flag)
    .insert()
    .await?;

    record_transition_activity(firm_id, actor_user_id, document_id, from_state, input.to_state).await
}

async fn record_transition_activity(
    firm_id: i64,
    actor_user_id: i64,
    document_id: i64,
    from_state: &str,
    to_state: &str,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_document.lifecycle_transitioned",
        Some("VaultDocument"),
        Some(document_id),
        json!({
            "from_state": from_state,
            "to_state": to_state,
        }),
    )
    .await?;
    Ok(())
}

pub(super) async fn reload_document(firm_id: i64, document_id: i64) -> laravel::Result<VaultDocument> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

fn encrypt_optional(text: Option<&str>) -> laravel::Result<Option<String>> {
    match text {
        Some(text) => Ok(Some(crypt::encrypt_string(text)?)),
        None => Ok(None),
    }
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
