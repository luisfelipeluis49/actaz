use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use super::policy::{allowed_next_states, compute_retention_ends_on_in};
use crate::models::{
    MANAGE_LIFECYCLE_PERMISSION, STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO,
    STATE_EM_ASSINATURA, STATE_RASCUNHO, STATE_RETENCAO, VaultDocument, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::retention;
use crate::services::sod::{self, SodRule};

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

        let firm_requires_review = tx
            .query("SELECT require_document_review FROM firm_security_policies WHERE firm_id = $1")
            .bind(firm_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        let requires_review = doc.requires_review || firm_requires_review;

        let allowed = allowed_next_states(&doc.lifecycle_state, requires_review);
        if !allowed.contains(&input.to_state) {
            return Err(field_error(
                "lifecycle_state",
                if requires_review && (input.to_state == STATE_APROVADO || input.to_state == STATE_ARQUIVADO) {
                    "Este documento exige revisão prévia (em revisão) antes de ser aprovado ou arquivado."
                } else {
                    "Transição de ciclo de vida não permitida a partir do estado atual."
                },
            ));
        }

        let mut recorded_reason = reason_trimmed.map(str::to_string);
        let mut outside_signed_flag = false;
        if input.to_state == STATE_ASSINADO && !input.via_signing_flow {
            let Some(justification) = reason_trimmed else {
                return Err(field_error(
                    "reason",
                    "Informe uma justificativa registrando que o documento foi assinado fora da plataforma.",
                ));
            };
            outside_signed_flag = true;
            recorded_reason = Some(format!("assinado fora da plataforma: {justification}"));
        }

        if input.to_state == STATE_APROVADO {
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
        }

        let new_draft_author = if input.to_state == STATE_RASCUNHO && doc.draft_author_id.is_none() {
            Some(actor_user_id)
        } else {
            doc.draft_author_id
        };

        let is_archiving = input.to_state == STATE_ARQUIVADO || input.to_state == STATE_RETENCAO;
        let retention_ends_on = if is_archiving {
            compute_retention_ends_on_in(tx, firm_id, &doc.kind, doc.legal_case_id, today).await?
        } else {
            None
        };

        let reason_encrypted = match recorded_reason.as_deref() {
            Some(text) => Some(crypt::encrypt_string(text)?),
            None => None,
        };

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
        .bind(input.to_state)
        .bind(new_draft_author)
        .bind(is_archiving)
        .bind(retention_ends_on)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;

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
        .bind(&doc.lifecycle_state)
        .bind(input.to_state)
        .bind(reason_encrypted)
        .bind(outside_signed_flag)
        .insert()
        .await?;

        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "vault_document.lifecycle_transitioned",
            Some("VaultDocument"),
            Some(document_id),
            json!({
                "from_state": doc.lifecycle_state,
                "to_state": input.to_state,
            }),
        )
        .await?;

        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))
    }))
    .await?;

    Ok(updated)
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
        #[derive(FromRow)]
        struct LockedDoc {
            lifecycle_state: String,
            revision: i64,
        }
        let Some(doc) = tx
            .query(
                "SELECT lifecycle_state, revision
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

        let full_reason = if doc.lifecycle_state == STATE_ASSINADO {
            let Some(just) = signed_trimmed else {
                return Err(field_error(
                    "signed_justification",
                    "Informe a justificativa específica para reabrir um documento já assinado.",
                ));
            };
            format!("Reabertura de documento assinado: {reason_trimmed} — Justificativa: {just}")
        } else {
            format!("Reabertura: {reason_trimmed}")
        };
        let reason_encrypted = crypt::encrypt_string(&full_reason)?;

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

        tx.query(
            "INSERT INTO vault_document_lifecycle_logs (
                firm_id, document_id, user_id, from_state, to_state, reason_encrypted
             )
             VALUES ($1, $2, $3, $4, 'rascunho', $5)",
        )
        .bind(firm_id)
        .bind(document_id)
        .bind(actor_user_id)
        .bind(&doc.lifecycle_state)
        .bind(reason_encrypted)
        .insert()
        .await?;

        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "vault_document.reopened",
            Some("VaultDocument"),
            Some(document_id),
            json!({ "from_state": doc.lifecycle_state, "to_state": STATE_RASCUNHO }),
        )
        .await?;

        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))
    }))
    .await
}
