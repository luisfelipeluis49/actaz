use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde::Serialize;
use serde_json::json;

use crate::models::{
    DISPOSE_PERMISSION, MANAGE_LIFECYCLE_PERMISSION, ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL, STATE_APROVADO,
    STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO, STATE_EM_ASSINATURA, STATE_EM_REVISAO, STATE_RASCUNHO,
    STATE_RETENCAO, STATE_SOLICITADO, User, VaultDocument, VaultDocumentVersion, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::retention::{self, FINAL_STATUSES, with_erasure};
use crate::services::sod::{self, SodRule};
use crate::services::vault::{self, DOCUMENT_KINDS};
use crate::support::civil_periods::add_years_cc132;

/// Default per-category retention policies: `(document_kind, default_years, legal_floor_years)`.
/// Legal floors & defaults to be validated by a lawyer before launch (ADR 0065).
pub const DEFAULT_RETENTION_POLICIES: [(&str, i32, i32); 6] = [
    ("petition", 5, 5),
    ("evidence", 5, 5),
    ("power_of_attorney", 5, 5),
    ("contract", 5, 5),
    ("receipt", 5, 5),
    ("other", 5, 1),
];

#[derive(Clone, Debug, Serialize)]
pub struct RetentionPolicyRow {
    pub document_kind: String,
    pub retention_years: i32,
    pub legal_floor_years: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct DueDocumentItem {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub lifecycle_state: String,
    pub sha256: String,
    pub retention_ends_on: civil::Date,
    pub legal_hold: bool,
    pub legal_case_id: Option<i64>,
    pub blocked_reason: Option<String>,
    pub pending_request_id: Option<i64>,
}

pub fn default_policy_for_kind(kind: &str) -> (i32, i32) {
    DEFAULT_RETENTION_POLICIES
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, def, floor)| (*def, *floor))
        .unwrap_or((5, 1))
}

pub fn allowed_next_states(from_state: &str, requires_review: bool) -> &'static [&'static str] {
    match from_state {
        STATE_SOLICITADO => {
            if requires_review {
                &[STATE_RASCUNHO, STATE_EM_REVISAO]
            } else {
                &[STATE_RASCUNHO, STATE_EM_REVISAO, STATE_ARQUIVADO]
            }
        }
        STATE_RASCUNHO => {
            if requires_review {
                &[STATE_EM_REVISAO]
            } else {
                &[STATE_EM_REVISAO, STATE_APROVADO, STATE_ARQUIVADO]
            }
        }
        STATE_EM_REVISAO => &[STATE_RASCUNHO, STATE_APROVADO],
        STATE_APROVADO => &[STATE_EM_ASSINATURA, STATE_ASSINADO, STATE_ARQUIVADO, STATE_RASCUNHO],
        STATE_EM_ASSINATURA => &[STATE_ASSINADO, STATE_APROVADO, STATE_RASCUNHO],
        STATE_ASSINADO => &[STATE_ARQUIVADO, STATE_RETENCAO],
        STATE_ARQUIVADO => &[STATE_RETENCAO, STATE_RASCUNHO, STATE_EM_ASSINATURA],
        STATE_RETENCAO => &[STATE_ARQUIVADO],
        // `descartado` is terminal; `descartado` can only be entered through disposal execution.
        STATE_DESCARTADO => &[],
        _ => &[],
    }
}

pub async fn firm_policies(firm_id: i64) -> laravel::Result<Vec<RetentionPolicyRow>> {
    #[derive(FromRow)]
    struct StoredPolicy {
        document_kind: String,
        retention_years: i32,
        legal_floor_years: i32,
    }
    let stored = db::query!(
        "SELECT document_kind, retention_years, legal_floor_years
         FROM vault_retention_policies
         WHERE firm_id = {firm_id}"
    )
    .select_as::<StoredPolicy>()
    .await?;

    let mut out = Vec::with_capacity(DOCUMENT_KINDS.len());
    for kind in DOCUMENT_KINDS {
        if let Some(row) = stored.iter().find(|r| r.document_kind == kind) {
            out.push(RetentionPolicyRow {
                document_kind: row.document_kind.clone(),
                retention_years: row.retention_years,
                legal_floor_years: row.legal_floor_years,
            });
        } else {
            let (def, floor) = default_policy_for_kind(kind);
            out.push(RetentionPolicyRow {
                document_kind: kind.to_string(),
                retention_years: def,
                legal_floor_years: floor,
            });
        }
    }
    Ok(out)
}

pub async fn upsert_retention_policy(
    firm_id: i64,
    actor_user_id: i64,
    kind: &str,
    retention_years: i32,
) -> laravel::Result<()> {
    if !DOCUMENT_KINDS.contains(&kind) {
        return Err(field_error("document_kind", "Categoria de documento inválida."));
    }
    let (_, floor) = default_policy_for_kind(kind);
    if retention_years < floor {
        return Err(field_error(
            "retention_years",
            &format!("O prazo mínimo legal para esta categoria é de {floor} ano(s)."),
        ));
    }
    if retention_years > 100 {
        return Err(field_error("retention_years", "Informe um prazo de até 100 anos."));
    }

    db::query!(
        "INSERT INTO vault_retention_policies (
            firm_id, document_kind, retention_years, legal_floor_years, updated_by_id
         )
         VALUES ({firm_id}, {kind}, {retention_years}, {floor}, {actor_user_id})
         ON CONFLICT (firm_id, document_kind)
         DO UPDATE SET
            retention_years = EXCLUDED.retention_years,
            updated_by_id = EXCLUDED.updated_by_id,
            updated_at = now()"
    )
    .insert()
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_retention_policy.updated",
        Some("VaultRetentionPolicy"),
        None,
        json!({ "document_kind": kind, "retention_years": retention_years }),
    )
    .await?;

    Ok(())
}

async fn retention_years_for_kind_in(tx: &mut Transaction<'_>, firm_id: i64, kind: &str) -> laravel::Result<i32> {
    let custom = tx
        .query("SELECT retention_years FROM vault_retention_policies WHERE firm_id = $1 AND document_kind = $2")
        .bind(firm_id)
        .bind(kind)
        .scalar::<i32>()
        .await?;
    Ok(custom.unwrap_or_else(|| default_policy_for_kind(kind).0))
}

async fn compute_retention_ends_on_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kind: &str,
    legal_case_id: Option<i64>,
    today: civil::Date,
) -> laravel::Result<Option<civil::Date>> {
    let policy_years = retention_years_for_kind_in(tx, firm_id, kind).await?;
    if let Some(case_id) = legal_case_id {
        #[derive(FromRow)]
        struct CaseDates {
            status: String,
            closed_on: Option<civil::Date>,
        }
        let case_row = tx
            .query("SELECT status, closed_on FROM legal_cases WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(case_id)
            .select_one_as::<CaseDates>()
            .await?;
        let Some(case_row) = case_row else {
            return Ok(None);
        };
        if !FINAL_STATUSES.contains(&case_row.status.as_str()) {
            return Ok(None);
        }
        let Some(closed_on) = case_row.closed_on else {
            return Ok(None);
        };
        let years = i64::from(policy_years.max(5));
        return Ok(Some(add_years_cc132(closed_on, years)));
    }
    Ok(Some(add_years_cc132(today, i64::from(policy_years))))
}

/// Recomputes `retention_ends_on` for all non-erased Vault documents linked to `legal_case_id`.
/// Call inside the case update transaction when status or `closed_on` changes.
pub async fn recompute_case_documents_retention_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    case_status: &str,
    closed_on: Option<civil::Date>,
) -> laravel::Result<()> {
    let is_final = FINAL_STATUSES.contains(&case_status) && closed_on.is_some();
    if !is_final {
        tx.query(
            "UPDATE vault_documents
             SET retention_ends_on = NULL, updated_at = now()
             WHERE firm_id = $1 AND legal_case_id = $2 AND erased_at IS NULL",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .update()
        .await?;
        return Ok(());
    }

    let closed = closed_on.expect("checked is_some");
    #[derive(FromRow)]
    struct CaseDoc {
        id: i64,
        kind: String,
    }
    let docs = tx
        .query(
            "SELECT id, kind FROM vault_documents
             WHERE firm_id = $1 AND legal_case_id = $2
               AND erased_at IS NULL AND lifecycle_state IN ('arquivado', 'retencao')
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .select_as::<CaseDoc>()
        .await?;
    for doc in docs {
        let policy_years = retention_years_for_kind_in(tx, firm_id, &doc.kind).await?;
        let ends_on = add_years_cc132(closed, i64::from(policy_years.max(5)));
        tx.query(
            "UPDATE vault_documents
             SET retention_ends_on = $1, archived_at = COALESCE(archived_at, now()), updated_at = now()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(ends_on)
        .bind(firm_id)
        .bind(doc.id)
        .update()
        .await?;
    }
    Ok(())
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

async fn check_and_resolve_version_state_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    current_state: &str,
    doc_requires_review: bool,
    field: &str,
) -> laravel::Result<(&'static str, bool)> {
    match current_state {
        STATE_SOLICITADO => Ok((STATE_SOLICITADO, false)),
        STATE_RASCUNHO => Ok((STATE_RASCUNHO, false)),
        STATE_EM_REVISAO => Ok((STATE_EM_REVISAO, false)),
        STATE_ARQUIVADO => {
            let firm_requires_review = tx
                .query("SELECT require_document_review FROM firm_security_policies WHERE firm_id = $1")
                .bind(firm_id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            let effective_review = doc_requires_review || firm_requires_review;
            let (next_state, log_reason, clear_retention) = if effective_review {
                (
                    STATE_RASCUNHO,
                    "Nova versão enviada; documento reaberto para revisão.",
                    true,
                )
            } else {
                (STATE_ARQUIVADO, "Nova versão enviada.", false)
            };
            let reason_enc = crypt::encrypt_string(log_reason)?;
            tx.query(
                "INSERT INTO vault_document_lifecycle_logs (
                    firm_id, document_id, user_id, from_state, to_state, reason_encrypted
                 )
                 VALUES ($1, $2, $3, 'arquivado', $4, $5)",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .bind(next_state)
            .bind(reason_enc)
            .insert()
            .await?;
            Ok((next_state, clear_retention))
        }
        STATE_APROVADO | STATE_EM_ASSINATURA | STATE_ASSINADO | STATE_RETENCAO | STATE_DESCARTADO => Err(field_error(
            field,
            "Não é possível enviar ou restaurar versão neste estado. Reabra o documento para rascunho por meio de uma transição registrada.",
        )),
        _ => Err(field_error(
            field,
            "Não é possível enviar ou restaurar versão neste estado.",
        )),
    }
}

pub async fn upload_new_version(
    firm_id: i64,
    document_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    bytes: Vec<u8>,
    change_note: Option<&str>,
) -> laravel::Result<VaultDocumentVersion> {
    let Some(mime_type) = vault::sniff_mime(&bytes) else {
        return Err(field_error("file", "Envie um arquivo PDF, JPEG ou PNG válido."));
    };
    let prepared = vault::prepare_version_bytes(firm_id, document_id, mime_type, bytes).await?;
    let note_encrypted = match change_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };

    let result = Box::pin(db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedDoc {
            revision: i64,
            current_version_number: i32,
            lifecycle_state: String,
            requires_review: bool,
            confidentiality_level: String,
            title_encrypted: String,
            data_key_encrypted: String,
        }
        let Some(doc) = tx
            .query(
                "SELECT revision, current_version_number, lifecycle_state, requires_review,
                        confidentiality_level, title_encrypted, data_key_encrypted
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
                "Este documento foi atualizado em outra aba. Recarregue a página antes de enviar nova versão.",
            ));
        }

        let (next_state, clear_retention) = check_and_resolve_version_state_in(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            &doc.lifecycle_state,
            doc.requires_review,
            "file",
        )
        .await?;

        let new_title_encrypted = vault::rewrap_title_for_new_data_key(
            firm_id,
            document_id,
            &doc.data_key_encrypted,
            &doc.title_encrypted,
            &prepared.data_key_encrypted,
        )?;

        let next_ver = doc.current_version_number + 1;
        let version_id = tx
            .query(
                "INSERT INTO vault_document_versions (
                    firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
                    mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted
                 )
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(next_ver)
            .bind(&prepared.disk)
            .bind(&prepared.storage_path)
            .bind(&prepared.data_key_encrypted)
            .bind(&prepared.mime_type)
            .bind(prepared.size_bytes)
            .bind(&prepared.sha256)
            .bind(actor_user_id)
            .bind(note_encrypted)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        tx.query(
            "UPDATE vault_documents
             SET title_encrypted = $1,
                 disk = $2,
                 storage_path = $3,
                 data_key_encrypted = $4,
                 mime_type = $5,
                 size_bytes = $6,
                 sha256 = $7,
                 current_version_number = $8,
                 lifecycle_state = $9::text,
                 retention_ends_on = CASE WHEN $10 THEN NULL ELSE retention_ends_on END,
                 draft_author_id = CASE WHEN $9::text = 'rascunho' THEN $11 ELSE draft_author_id END,
                 transcript_encrypted = NULL,
                 transcript_model = NULL,
                 transcribed_at = NULL,
                 last_integrity_check_at = NULL,
                 last_integrity_status = NULL,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $12 AND id = $13",
        )
        .bind(&new_title_encrypted)
        .bind(&prepared.disk)
        .bind(&prepared.storage_path)
        .bind(&prepared.data_key_encrypted)
        .bind(&prepared.mime_type)
        .bind(prepared.size_bytes)
        .bind(&prepared.sha256)
        .bind(next_ver)
        .bind(next_state)
        .bind(clear_retention)
        .bind(actor_user_id)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;

        tx.query("INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES ($1, $2, $3, 'upload')")
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .insert()
            .await?;

        let version = VaultDocumentVersion::query()
            .filter(VaultDocumentVersion::firm_id.eq(firm_id) & VaultDocumentVersion::id.eq(version_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        Ok((version, doc.confidentiality_level))
    }))
    .await;

    let (version, level) = match result {
        Ok(res) => res,
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            return Err(err);
        }
    };

    if level != crate::models::LEVEL_SIGILOSO {
        Box::pin(vault::dispatch_rag_index(firm_id, document_id)).await;
    }

    Ok(version)
}

pub async fn restore_version(
    firm_id: i64,
    document_id: i64,
    version_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    change_note: Option<&str>,
) -> laravel::Result<VaultDocumentVersion> {
    let target = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(firm_id)
                & VaultDocumentVersion::document_id.eq(document_id)
                & VaultDocumentVersion::id.eq(version_id)
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let bytes = vault::read_version_bytes(&target).await?;

    let prepared = vault::prepare_version_bytes(firm_id, document_id, &target.mime_type, bytes).await?;
    let default_note = format!("Restaurada a versão v{}", target.version_number);
    let note_text = change_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_note);
    let note_encrypted = crypt::encrypt_string(note_text)?;

    let result = Box::pin(db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedDoc {
            revision: i64,
            current_version_number: i32,
            lifecycle_state: String,
            requires_review: bool,
            confidentiality_level: String,
            title_encrypted: String,
            data_key_encrypted: String,
        }
        let Some(doc) = tx
            .query(
                "SELECT revision, current_version_number, lifecycle_state, requires_review,
                        confidentiality_level, title_encrypted, data_key_encrypted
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
                "Este documento foi atualizado em outra aba. Recarregue a página antes de restaurar a versão.",
            ));
        }

        let (next_state, clear_retention) = check_and_resolve_version_state_in(
            tx,
            firm_id,
            document_id,
            actor_user_id,
            &doc.lifecycle_state,
            doc.requires_review,
            "version",
        )
        .await?;

        let new_title_encrypted = vault::rewrap_title_for_new_data_key(
            firm_id,
            document_id,
            &doc.data_key_encrypted,
            &doc.title_encrypted,
            &prepared.data_key_encrypted,
        )?;

        let next_ver = doc.current_version_number + 1;
        let new_version_id = tx
            .query(
                "INSERT INTO vault_document_versions (
                    firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
                    mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted, restored_from_version_id
                 )
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(document_id)
            .bind(next_ver)
            .bind(&prepared.disk)
            .bind(&prepared.storage_path)
            .bind(&prepared.data_key_encrypted)
            .bind(&prepared.mime_type)
            .bind(prepared.size_bytes)
            .bind(&prepared.sha256)
            .bind(actor_user_id)
            .bind(note_encrypted)
            .bind(target.id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        tx.query(
            "UPDATE vault_documents
             SET title_encrypted = $1,
                 disk = $2,
                 storage_path = $3,
                 data_key_encrypted = $4,
                 mime_type = $5,
                 size_bytes = $6,
                 sha256 = $7,
                 current_version_number = $8,
                 lifecycle_state = $9::text,
                 retention_ends_on = CASE WHEN $10 THEN NULL ELSE retention_ends_on END,
                 draft_author_id = CASE WHEN $9::text = 'rascunho' THEN $11 ELSE draft_author_id END,
                 transcript_encrypted = NULL,
                 transcript_model = NULL,
                 transcribed_at = NULL,
                 last_integrity_check_at = NULL,
                 last_integrity_status = NULL,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $12 AND id = $13",
        )
        .bind(&new_title_encrypted)
        .bind(&prepared.disk)
        .bind(&prepared.storage_path)
        .bind(&prepared.data_key_encrypted)
        .bind(&prepared.mime_type)
        .bind(prepared.size_bytes)
        .bind(&prepared.sha256)
        .bind(next_ver)
        .bind(next_state)
        .bind(clear_retention)
        .bind(actor_user_id)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;

        tx.query("INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES ($1, $2, $3, 'upload')")
            .bind(firm_id)
            .bind(document_id)
            .bind(actor_user_id)
            .insert()
            .await?;

        let version = VaultDocumentVersion::query()
            .filter(VaultDocumentVersion::firm_id.eq(firm_id) & VaultDocumentVersion::id.eq(new_version_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        Ok((version, doc.confidentiality_level))
    }))
    .await;

    let (version, level) = match result {
        Ok(res) => res,
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            return Err(err);
        }
    };

    if level != crate::models::LEVEL_SIGILOSO {
        Box::pin(vault::dispatch_rag_index(firm_id, document_id)).await;
    }

    Ok(version)
}

pub async fn verify_integrity(firm_id: i64, document: &VaultDocument, actor_user_id: i64) -> laravel::Result<bool> {
    let ok = vault::verify_object_integrity(
        firm_id,
        document.id,
        &document.disk,
        &document.storage_path,
        &document.data_key_encrypted,
        document.size_bytes,
        &document.sha256,
    )
    .await?;

    let status = if ok { "ok" } else { "corrupted" };
    db::query!(
        "UPDATE vault_documents
         SET last_integrity_check_at = now(), last_integrity_status = {status}, updated_at = now()
         WHERE firm_id = {firm_id} AND id = {document.id}
           AND erased_at IS NULL AND lifecycle_state <> 'descartado'"
    )
    .update()
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        if ok {
            "vault_document.integrity_verified"
        } else {
            "vault_document.integrity_failed"
        },
        Some("VaultDocument"),
        Some(document.id),
        json!({
            "version_number": document.current_version_number,
            "status": status,
        }),
    )
    .await?;

    Ok(ok)
}

pub struct DigitizationInput<'a> {
    pub document_origin: &'a str,
    pub digitized_at: Option<civil::Date>,
    pub digitized_by_name: Option<&'a str>,
    pub digitization_document_type: Option<&'a str>,
    pub digitization_process: Option<&'a str>,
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
        return Ok(());
    }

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

    let by_name_enc = crypt::encrypt_string(by_name)?;
    let process_enc = crypt::encrypt_string(process)?;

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
        #[derive(FromRow)]
        struct Locked {
            revision: i64,
            lifecycle_state: String,
        }
        let Some(doc) = tx
            .query(
                "SELECT revision, lifecycle_state
                 FROM vault_documents
                 WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL
                 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(document_id)
            .select_one_as::<Locked>()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        if doc.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "Este documento foi atualizado em outra aba. Recarregue a página antes de alterar a retenção.",
            ));
        }
        if doc.lifecycle_state == STATE_DESCARTADO {
            return Err(field_error("legal_hold", "Documento já descartado."));
        }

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

        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))
    }))
    .await
}

async fn disposal_blocker_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<Option<String>> {
    if doc.legal_hold {
        return Ok(Some("Documento sob bloqueio legal (legal hold).".to_string()));
    }
    if doc.retention_obligation {
        return Ok(Some("Documento marcado com obrigação de retenção.".to_string()));
    }
    let Some(ends_on) = doc.retention_ends_on else {
        return Ok(Some(
            "Prazo de retenção ainda não iniciado ou processo ativo.".to_string(),
        ));
    };
    if ends_on >= today {
        return Ok(Some("Prazo de retenção ainda em curso.".to_string()));
    }
    if let Some(case_id) = doc.legal_case_id {
        #[derive(FromRow)]
        struct CaseState {
            status: String,
            closed_on: Option<civil::Date>,
        }
        let case_row = tx
            .query("SELECT status, closed_on FROM legal_cases WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(case_id)
            .select_one_as::<CaseState>()
            .await?;
        let is_archived = case_row
            .as_ref()
            .is_some_and(|c| FINAL_STATUSES.contains(&c.status.as_str()) && c.closed_on.is_some());
        if !is_archived {
            return Ok(Some(
                "Processo vinculado ainda está ativo ou sem arquivamento definitivo.".to_string(),
            ));
        }
    }
    if let Some(contact_id) = doc.contact_id {
        let open_lgpd = tx
            .query(
                "SELECT EXISTS(
                    SELECT 1 FROM data_subject_requests
                    WHERE firm_id = $1 AND contact_id = $2
                      AND request_type IN ('eliminacao', 'anonimizacao_bloqueio_eliminacao')
                      AND status NOT IN ('atendida', 'negada', 'cancelada')
                 )",
            )
            .bind(firm_id)
            .bind(contact_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if open_lgpd {
            return Ok(Some(
                "Existe solicitação de eliminação LGPD (#76) em aberto para o titular; conclua o fluxo LGPD primeiro."
                    .to_string(),
            ));
        }
    }
    Ok(None)
}

pub async fn list_due_documents(
    firm_id: i64,
    user: &User,
    today: civil::Date,
) -> laravel::Result<Vec<DueDocumentItem>> {
    let docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::erased_at.is_null()
                & VaultDocument::retention_ends_on.is_not_null(),
        )
        .order_by(VaultDocument::retention_ends_on.asc())
        .order_by(VaultDocument::id.asc())
        .limit(100)
        .get()
        .await?;

    let mut out = Vec::new();
    for doc in docs {
        if doc.lifecycle_state != STATE_ARQUIVADO && doc.lifecycle_state != STATE_RETENCAO {
            continue;
        }
        let Some(ends_on) = doc.retention_ends_on else {
            continue;
        };
        if ends_on >= today {
            continue;
        }
        let visible = doc.is_visible_to(user).await.unwrap_or(false);
        let title = if visible {
            vault::title(&doc).unwrap_or_else(|_| format!("Documento #{}", doc.id))
        } else {
            format!("Documento restrito #{}", doc.id)
        };
        let (blocked_reason, pending_request_id) = db::transaction(async |tx| {
            let blocked_reason = disposal_blocker_in(tx, firm_id, &doc, today).await?;
            let pending_request_id = tx
                .query(
                    "SELECT r.id
                     FROM vault_disposal_request_items i
                     JOIN vault_disposal_requests r ON r.firm_id = i.firm_id AND r.id = i.disposal_request_id
                     WHERE i.firm_id = $1 AND i.document_id = $2 AND r.status = 'pending'
                     LIMIT 1",
                )
                .bind(firm_id)
                .bind(doc.id)
                .scalar::<i64>()
                .await?;
            Ok((blocked_reason, pending_request_id))
        })
        .await?;
        out.push(DueDocumentItem {
            id: doc.id,
            title,
            kind: doc.kind,
            lifecycle_state: doc.lifecycle_state,
            sha256: doc.sha256,
            retention_ends_on: ends_on,
            legal_hold: doc.legal_hold,
            legal_case_id: doc.legal_case_id,
            blocked_reason,
            pending_request_id,
        });
    }
    Ok(out)
}

pub async fn request_disposal(
    firm_id: i64,
    actor_user_id: i64,
    document_ids: &[i64],
    reason: &str,
) -> laravel::Result<i64> {
    let trimmed = reason.trim();
    if trimmed.is_empty() {
        return Err(field_error("reason", "Informe a justificativa para a eliminação."));
    }
    if document_ids.is_empty() {
        return Err(field_error(
            "document_ids",
            "Selecione ao menos um documento para eliminação.",
        ));
    }
    let mut unique_ids: Vec<i64> = document_ids.to_vec();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    let today = retention::today()?;
    let reason_enc = crypt::encrypt_string(trimmed)?;

    Box::pin(db::transaction(async |tx| {
        let mut locked_docs = Vec::with_capacity(unique_ids.len());
        for doc_id in &unique_ids {
            let Some(doc) = tx
                .query(
                    "SELECT * FROM vault_documents
                     WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL
                     FOR UPDATE",
                )
                .bind(firm_id)
                .bind(*doc_id)
                .select_one_as::<VaultDocument>()
                .await?
            else {
                return Err(laravel::abort(404));
            };
            if doc.lifecycle_state != STATE_ARQUIVADO && doc.lifecycle_state != STATE_RETENCAO {
                return Err(field_error(
                    "document_ids",
                    "Apenas documentos arquivados ou em retenção podem entrar em eliminação.",
                ));
            }
            if let Some(reason_msg) = disposal_blocker_in(tx, firm_id, &doc, today).await? {
                return Err(field_error("document_ids", &reason_msg));
            }
            let already_pending = tx
                .query(
                    "SELECT EXISTS(
                        SELECT 1 FROM vault_disposal_request_items i
                        JOIN vault_disposal_requests r ON r.firm_id = i.firm_id AND r.id = i.disposal_request_id
                        WHERE i.firm_id = $1 AND i.document_id = $2 AND r.status = 'pending'
                     )",
                )
                .bind(firm_id)
                .bind(doc.id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            if already_pending {
                return Err(field_error(
                    "document_ids",
                    "Já existe solicitação de eliminação pendente para um dos documentos selecionados.",
                ));
            }
            locked_docs.push(doc);
        }

        let request_id = tx
            .query(
                "INSERT INTO vault_disposal_requests (firm_id, requested_by_id, reason_encrypted, status)
                 VALUES ($1, $2, $3, 'pending')
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(actor_user_id)
            .bind(reason_enc)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        for doc in &locked_docs {
            tx.query(
                "INSERT INTO vault_disposal_request_items (firm_id, disposal_request_id, document_id, sha256)
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(doc.id)
            .bind(&doc.sha256)
            .insert()
            .await?;
        }

        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "vault_document.disposal_requested",
            Some("VaultDisposalRequest"),
            Some(request_id),
            json!({ "document_count": locked_docs.len() }),
        )
        .await?;

        Ok(request_id)
    }))
    .await
}

pub async fn approve_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<i64> {
    let today = retention::today()?;
    let note_enc = match decision_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };

    let (term_id, objects_to_delete) = Box::pin(with_erasure(async || {
        db::transaction(async |tx| {
            #[derive(FromRow)]
            struct LockedReq {
                requested_by_id: Option<i64>,
                reason_encrypted: Encrypted<String>,
                status: String,
                revision: i64,
            }
            let Some(req) = tx
                .query(
                    "SELECT requested_by_id, reason_encrypted, status, revision
                     FROM vault_disposal_requests
                     WHERE firm_id = $1 AND id = $2
                     FOR UPDATE",
                )
                .bind(firm_id)
                .bind(request_id)
                .select_one_as::<LockedReq>()
                .await?
            else {
                return Err(laravel::abort(404));
            };

            if req.revision != expected_revision {
                return Err(laravel::abort_with(
                    409,
                    "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir.",
                ));
            }
            if req.status != "pending" {
                return Err(laravel::abort_with(
                    409,
                    "Esta solicitação de eliminação já foi decidida.",
                ));
            }

            if req.requested_by_id == Some(actor_user_id) {
                record_activity(
                    Some(firm_id),
                    Some(actor_user_id),
                    "sod.refused",
                    Some("VaultDisposalRequest"),
                    Some(request_id),
                    json!({ "rule": "document_disposal_two_person" }),
                )
                .await?;
                return Err(field_error(
                    "sod",
                    "Segregação de funções: quem solicitou a eliminação não pode aprová-la.",
                ));
            }

            let doc_ids = tx
                .query(
                    "SELECT document_id FROM vault_disposal_request_items
                     WHERE firm_id = $1 AND disposal_request_id = $2
                     ORDER BY document_id ASC",
                )
                .bind(firm_id)
                .bind(request_id)
                .select_as::<i64>()
                .await?;

            let mut term_items = Vec::with_capacity(doc_ids.len());
            let mut locked_docs = Vec::with_capacity(doc_ids.len());
            for doc_id in doc_ids {
                let Some(doc) = tx
                    .query(
                        "SELECT * FROM vault_documents
                         WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL
                         FOR UPDATE",
                    )
                    .bind(firm_id)
                    .bind(doc_id)
                    .select_one_as::<VaultDocument>()
                    .await?
                else {
                    return Err(field_error("disposal", "Um dos documentos já foi eliminado."));
                };
                if doc.lifecycle_state == STATE_DESCARTADO {
                    return Err(field_error("disposal", "Um dos documentos já está descartado."));
                }
                if let Some(blocker) = disposal_blocker_in(tx, firm_id, &doc, today).await? {
                    return Err(field_error("disposal", &blocker));
                }
                term_items.push(json!({
                    "document_id": doc.id,
                    "sha256": doc.sha256,
                    "kind": doc.kind,
                }));
                locked_docs.push(doc);
            }

            tx.query(
                "UPDATE vault_disposal_requests
                 SET status = 'approved',
                     decided_by_id = $1,
                     decided_at = now(),
                     decision_note_encrypted = $2,
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $3 AND id = $4",
            )
            .bind(actor_user_id)
            .bind(note_enc)
            .bind(firm_id)
            .bind(request_id)
            .update()
            .await?;

            let reason_copy = crypt::encrypt_string(req.reason_encrypted.as_str())?;
            let items_json = serde_json::Value::Array(term_items);
            let term_id = tx
                .query(
                    "INSERT INTO vault_disposal_terms (
                        firm_id, disposal_request_id, requested_by_id, approved_by_id,
                        reason_encrypted, items_json
                     )
                     VALUES ($1, $2, $3, $4, $5, $6)
                     RETURNING id",
                )
                .bind(firm_id)
                .bind(request_id)
                .bind(req.requested_by_id)
                .bind(actor_user_id)
                .bind(reason_copy)
                .bind(items_json)
                .scalar::<i64>()
                .await?
                .ok_or_else(|| laravel::abort(500))?;

            let mut objects = Vec::new();
            let log_reason = crypt::encrypt_string(&format!("Termo de eliminação #{term_id}"))?;
            for doc in locked_docs {
                tx.query(
                    "INSERT INTO vault_document_lifecycle_logs (
                        firm_id, document_id, user_id, from_state, to_state, reason_encrypted
                     )
                     VALUES ($1, $2, $3, $4, 'descartado', $5)",
                )
                .bind(firm_id)
                .bind(doc.id)
                .bind(actor_user_id)
                .bind(&doc.lifecycle_state)
                .bind(&log_reason)
                .insert()
                .await?;

                tx.query(
                    "DELETE FROM rag_chunks
                     WHERE firm_id = $1 AND source_type = 'vault_document' AND source_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .delete()
                .await?;

                tx.query(
                    "UPDATE document_requirements
                     SET vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                tx.query(
                    "UPDATE lgpd_governance_records
                     SET ripd_vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND ripd_vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                tx.query(
                    "UPDATE data_subject_requests
                     SET export_vault_document_id = NULL, updated_at = now()
                     WHERE firm_id = $1 AND export_vault_document_id = $2",
                )
                .bind(firm_id)
                .bind(doc.id)
                .update()
                .await?;

                if let Some(proof_id) = doc.source_filing_proof_id {
                    tx.query(
                        "UPDATE filing_proofs
                         SET erased_at = now(),
                             protocol_number = '',
                             return_reason = NULL,
                             disk = 'vault',
                             storage_path = 'erased/proofs/' || firm_id::text || '/' || id::text,
                             size = 1,
                             mime = 'application/pdf',
                             sha256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                             is_encrypted = FALSE,
                             source_cleanup_pending = FALSE,
                             source_cleanup_disk = NULL,
                             source_cleanup_path = NULL,
                             updated_at = now()
                         WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL",
                    )
                    .bind(firm_id)
                    .bind(proof_id)
                    .update()
                    .await?;
                }

                // Boxed: the erasure future (now including the signature link scrub, #67) would otherwise overflow the stack.
                let doc_paths = Box::pin(vault::erase_document_and_versions_in(tx, firm_id, doc.id)).await?;
                objects.extend(doc_paths);
            }

            record_activity(
                Some(firm_id),
                Some(actor_user_id),
                "vault_document.disposal_approved",
                Some("VaultDisposalTerm"),
                Some(term_id),
                json!({ "request_id": request_id }),
            )
            .await?;

            Ok((term_id, objects))
        })
        .await
    }))
    .await?;

    for (disk_name, path) in objects_to_delete {
        if let Ok(disk) = laravel::storage::disk(&disk_name) {
            let _ = disk.delete(&path).await;
        }
    }

    Ok(term_id)
}

pub async fn reject_disposal(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    decision_note: Option<&str>,
) -> laravel::Result<()> {
    let note_enc = match decision_note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(crypt::encrypt_string(n)?),
        None => None,
    };
    db::transaction(async |tx| {
        #[derive(FromRow)]
        struct LockedReq {
            status: String,
            revision: i64,
        }
        let Some(req) = tx
            .query("SELECT status, revision FROM vault_disposal_requests WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(request_id)
            .select_one_as::<LockedReq>()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if req.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir.",
            ));
        }
        if req.status != "pending" {
            return Err(laravel::abort_with(
                409,
                "Esta solicitação de eliminação já foi decidida.",
            ));
        }
        tx.query(
            "UPDATE vault_disposal_requests
             SET status = 'rejected',
                 decided_by_id = $1,
                 decided_at = now(),
                 decision_note_encrypted = $2,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $3 AND id = $4",
        )
        .bind(actor_user_id)
        .bind(note_enc)
        .bind(firm_id)
        .bind(request_id)
        .update()
        .await?;

        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "vault_document.disposal_rejected",
            Some("VaultDisposalRequest"),
            Some(request_id),
            json!({ "permission": DISPOSE_PERMISSION }),
        )
        .await?;
        Ok(())
    })
    .await
}
