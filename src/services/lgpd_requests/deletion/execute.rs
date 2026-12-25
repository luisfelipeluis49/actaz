use laravel::crypt;
use laravel::db::{self, Transaction};

use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{DataSubjectRequest, record_activity};
use crate::services::crm_retention;

use super::LockedRequestRow;
use super::duties::{self, Decider};
use super::partial::partial_anonymize_contact_in;
use crate::services::lgpd_requests::{record_event_in, revision_conflict};

/// The validated, pre-encrypted inputs of one deletion decision.
struct DecisionInput<'a> {
    firm_id: i64,
    request_id: i64,
    decider_user_id: i64,
    expected_revision: i64,
    requested_status: &'a str,
    trimmed_reason: &'a str,
    reason_enc: Option<String>,
    response_enc: Option<String>,
    alone_reason: Option<&'a str>,
}

/// What the person who decides typed.
pub struct DecisionTexts<'a> {
    pub reason: &'a str,
    pub response_text: Option<&'a str>,
    /// Why there is no second person. Only for whoever registered the request themselves (`duties`).
    pub alone_reason: Option<&'a str>,
}

pub async fn execute_deletion_decision(
    firm_id: i64,
    request_id: i64,
    decider_user_id: i64,
    expected_revision: i64,
    requested_status: &str,
    texts: DecisionTexts<'_>,
) -> laravel::Result<DataSubjectRequest> {
    let input = DecisionInput::new(
        firm_id,
        request_id,
        decider_user_id,
        expected_revision,
        requested_status,
        texts,
    )?;
    let (final_status, erased_completely) =
        Box::pin(db::transaction(async |tx| apply_decision_in(tx, &input).await)).await?;

    record_activity(
        Some(firm_id),
        Some(decider_user_id),
        "lgpd.request.deletion_decided",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({
            "status": final_status,
            "erased_completely": erased_completely,
        }),
    )
    .await?;

    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

impl<'a> DecisionInput<'a> {
    /// Validates the decision and encrypts the reason and response texts, before any transaction starts.
    fn new(
        firm_id: i64,
        request_id: i64,
        decider_user_id: i64,
        expected_revision: i64,
        requested_status: &'a str,
        texts: DecisionTexts<'a>,
    ) -> laravel::Result<Self> {
        let trimmed_reason = texts.reason.trim();
        validate_decision(requested_status, trimmed_reason)?;

        let reason_enc = if trimmed_reason.is_empty() {
            None
        } else {
            Some(crypt::encrypt_string(trimmed_reason)?)
        };
        let response_enc = texts
            .response_text
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(crypt::encrypt_string)
            .transpose()?;

        Ok(Self {
            firm_id,
            request_id,
            decider_user_id,
            expected_revision,
            requested_status,
            trimmed_reason,
            reason_enc,
            response_enc,
            alone_reason: texts.alone_reason,
        })
    }
}

fn validate_decision(requested_status: &str, trimmed_reason: &str) -> laravel::Result<()> {
    if !matches!(requested_status, "atendida" | "negada_parcial" | "negada") {
        return Err(laravel::abort_with(422, "Status de decisão inválido."));
    }
    if matches!(requested_status, "negada" | "negada_parcial") && trimmed_reason.is_empty() {
        return Err(laravel::abort_with(
            422,
            "Informe o motivo legal para a recusa ou anonimização parcial.",
        ));
    }
    Ok(())
}

async fn apply_decision_in(tx: &mut Transaction<'_>, input: &DecisionInput<'_>) -> laravel::Result<(String, bool)> {
    let locked = lock_request_in(tx, input.firm_id, input.request_id).await?;
    let decider = duties::check(input.firm_id, input.decider_user_id, locked.created_by_user_id).await?;
    check_decision_allowed(&locked, input.expected_revision)?;
    if decider == Decider::Alone {
        duties::record_alone_in(
            tx,
            input.firm_id,
            input.request_id,
            input.decider_user_id,
            input.alone_reason,
        )
        .await?;
    }

    // Claim the revision FIRST inside the transaction so a concurrent 409 never erases/anonymizes the contact.
    claim_revision_in(tx, input).await?;

    let (final_status, erased_completely) = resolve_outcome_in(tx, input, locked.contact_id).await?;
    if final_status != input.requested_status {
        update_final_status_in(tx, input, &final_status).await?;
    }

    record_event_in(
        tx,
        input.firm_id,
        input.request_id,
        Some(input.decider_user_id),
        "staff",
        "deletion_executed",
        Some(&locked.status),
        Some(&final_status),
        Some(decision_event_summary(erased_completely, &final_status)),
    )
    .await?;

    Ok((final_status, erased_completely))
}

async fn update_final_status_in(
    tx: &mut Transaction<'_>,
    input: &DecisionInput<'_>,
    final_status: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE data_subject_requests
         SET status = $3, updated_at = now()
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(input.firm_id)
    .bind(input.request_id)
    .bind(final_status)
    .update()
    .await?;
    Ok(())
}

fn decision_event_summary(erased_completely: bool, final_status: &str) -> &'static str {
    if erased_completely {
        "Eliminação integral executada."
    } else if final_status == "negada" {
        "Pedido de eliminação recusado com justificativa legal."
    } else {
        "Anonimização parcial executada com retenção justificada."
    }
}

async fn lock_request_in(tx: &mut Transaction<'_>, firm_id: i64, request_id: i64) -> laravel::Result<LockedRequestRow> {
    let locked = tx
        .query(
            "SELECT contact_id, request_type, status, created_by_user_id, revision
             FROM data_subject_requests
             WHERE firm_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(request_id)
        .select_one_as::<LockedRequestRow>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if !matches!(
        locked.request_type.as_str(),
        "eliminacao" | "anonimizacao_bloqueio_eliminacao"
    ) {
        return Err(laravel::abort_with(
            422,
            "Esta solicitação não é de eliminação ou anonimização.",
        ));
    }
    Ok(locked)
}

fn check_decision_allowed(locked: &LockedRequestRow, expected_revision: i64) -> laravel::Result<()> {
    if locked.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de decidir sobre a eliminação.",
        ));
    }
    if TERMINAL_STATUSES.contains(&locked.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Esta solicitação já foi encerrada e não pode receber nova decisão.",
        ));
    }
    if locked.revision != expected_revision {
        return Err(revision_conflict());
    }
    Ok(())
}

async fn claim_revision_in(tx: &mut Transaction<'_>, input: &DecisionInput<'_>) -> laravel::Result<()> {
    let claimed = tx
        .query(
            "UPDATE data_subject_requests
             SET status = $4,
                 decided_by_user_id = $5,
                 decided_at = now(),
                 decision_reason_encrypted = COALESCE($6, decision_reason_encrypted),
                 response_text_encrypted = COALESCE($7, response_text_encrypted),
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(input.firm_id)
        .bind(input.request_id)
        .bind(input.expected_revision)
        .bind(input.requested_status)
        .bind(input.decider_user_id)
        .bind(&input.reason_enc)
        .bind(&input.response_enc)
        .update()
        .await?;

    if claimed != 1 {
        return Err(revision_conflict());
    }
    Ok(())
}

/// Returns the final status and whether the contact was erased completely.
async fn resolve_outcome_in(
    tx: &mut Transaction<'_>,
    input: &DecisionInput<'_>,
    contact_id: Option<i64>,
) -> laravel::Result<(String, bool)> {
    let contact_id = match contact_id {
        Some(contact_id) if input.requested_status != "negada" => contact_id,
        _ => return Ok((input.requested_status.to_string(), false)),
    };

    let erased_completely =
        crm_retention::request_erasure_in(tx, input.firm_id, contact_id, input.decider_user_id).await?;
    if erased_completely {
        return Ok(("atendida".to_string(), true));
    }
    if input.trimmed_reason.is_empty() {
        return Err(laravel::abort_with(
            422,
            "O titular possui processo ou obrigação legal de retenção; informe o motivo legal para anonimização parcial.",
        ));
    }
    partial_anonymize_contact_in(tx, input.firm_id, contact_id, input.decider_user_id).await?;
    Ok(("negada_parcial".to_string(), false))
}
