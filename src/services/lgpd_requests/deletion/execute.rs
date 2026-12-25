use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;

use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{DataSubjectRequest, record_activity};
use crate::services::{channel_capture, crm_retention};

use super::{ActiveMarketingConsentRow, LockedRequestRow};
use crate::services::lgpd_requests::{
    enable_crm_erasure_in, record_event_in, restore_crm_erasure_in, revision_conflict,
};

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
}

pub async fn execute_deletion_decision(
    firm_id: i64,
    request_id: i64,
    decider_user_id: i64,
    expected_revision: i64,
    requested_status: &str,
    reason: &str,
    response_text: Option<&str>,
) -> laravel::Result<DataSubjectRequest> {
    let input = DecisionInput::new(
        firm_id,
        request_id,
        decider_user_id,
        expected_revision,
        requested_status,
        reason,
        response_text,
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
        reason: &'a str,
        response_text: Option<&str>,
    ) -> laravel::Result<Self> {
        let trimmed_reason = reason.trim();
        validate_decision(requested_status, trimmed_reason)?;

        let reason_enc = if trimmed_reason.is_empty() {
            None
        } else {
            Some(crypt::encrypt_string(trimmed_reason)?)
        };
        let response_enc = response_text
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
    check_decision_allowed(&locked, input.decider_user_id, input.expected_revision)?;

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

fn check_decision_allowed(
    locked: &LockedRequestRow,
    decider_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    // Two-person rule (SoD): the staff member who registered the request cannot decide deletion.
    if locked.created_by_user_id == Some(decider_user_id) {
        return Err(laravel::abort_with(
            403,
            "Segregação de funções: quem registrou a solicitação não pode decidir sobre a eliminação.",
        ));
    }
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

async fn partial_anonymize_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
) -> laravel::Result<()> {
    let previous = enable_crm_erasure_in(tx).await?;
    let now = laravel::now().timestamp();

    scrub_portal_access_in(tx, firm_id, contact_id, now).await?;
    scrub_assistant_reads_in(tx, firm_id, contact_id).await?;
    channel_capture::scrub_for_contact_in(tx, firm_id, contact_id).await?;
    channel_capture::mirror_whatsapp_opt_out_tx(tx, firm_id, contact_id, "staff", Some(actor_user_id), now).await?;
    revoke_marketing_consents_in(tx, firm_id, contact_id, actor_user_id, now).await?;

    // Electronic signatures (#67, ADR 0068), watchlists (#217), case-act explanations (#220) and assistant runs (#393).
    scrub_law_contact_records_in(tx, firm_id, contact_id).await?;

    // Expiration and obligation alerts (#68, ADR 0067): the titles, notes and event reasons of this contact's
    // obligations are scrubbed and the link is cut; the obligation rows stay for the firm's own records.
    let scrubbed = laravel::crypt::encrypt_string("[removido]")?;
    scrub_obligation_events_in(tx, firm_id, contact_id).await?;
    scrub_generated_drafts_in(tx, firm_id, contact_id).await?;
    scrub_obligations_in(tx, firm_id, contact_id, scrubbed).await?;
    scrub_contact_triage_in(tx, firm_id, contact_id).await?;

    restore_crm_erasure_in(tx, &previous).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "crm.contact.partial_anonymization",
        Some("contact"),
        Some(contact_id),
        serde_json::json!({ "basis": "lgpd_partial_anonymization" }),
    )
    .await?;

    Ok(())
}

/// Assistant runs that read or proposed something about the contact (#393).
async fn scrub_assistant_reads_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let source = crate::models::agent_runtime::SOURCE_CONTACT;
    Box::pin(crate::services::agent_runtime::scrub_runs_for_source_in(
        tx,
        firm_id,
        source,
        contact_id,
        "[removido]",
    ))
    .await
}

async fn scrub_law_contact_records_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    crate::services::signing::scrub_contact_in(tx, firm_id, contact_id).await?;
    crate::services::publications::watchlist::lifecycle::erase_for_contact_in(tx, firm_id, contact_id).await?;
    crate::services::case_act_explanations::scrub_for_contact_in(tx, firm_id, contact_id).await?;
    Box::pin(crate::services::agent_runtime::scrub_runs_for_contact_in(
        tx,
        firm_id,
        contact_id,
        "[removido]",
    ))
    .await?;
    Ok(())
}

// Revoke portal sessions & login tokens and delete the e-mails to the client, without wiping audit log history.
async fn scrub_portal_access_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE portal_sessions
         SET revoked_at = COALESCE(revoked_at, $1),
             ip_address_encrypted = NULL,
             user_agent_encrypted = NULL,
             updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    tx.query("DELETE FROM portal_login_tokens WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    crate::services::mail_outbox::erase_for_contact(firm_id, contact_id).await?;
    Ok(())
}

// Revoke active marketing consents (e.g. newsletter) while preserving the consent proof rows.
async fn revoke_marketing_consents_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    let active_marketing = tx
        .query(
            "SELECT DISTINCT ON (purpose, authorized_address)
                    id, purpose, authorized_address, text_version, text_hash
             FROM contact_consents
             WHERE firm_id = $1 AND contact_id = $2
               AND purpose = 'newsletter'
               AND status = 'active'
             ORDER BY purpose, authorized_address, id DESC",
        )
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<ActiveMarketingConsentRow>()
        .await?;

    for grant in active_marketing {
        insert_revoked_copy_in(tx, firm_id, contact_id, actor_user_id, now, &grant).await?;
    }
    Ok(())
}

/// Inserts the revoked copy of an active grant, keeping the original consent proof row.
async fn insert_revoked_copy_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    now: Timestamp,
    grant: &ActiveMarketingConsentRow,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO contact_consents
         (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
          recorded_at, channel, recorded_by_id, revoked_at, grant_id)
         VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, 'staff', $8, $7, $9)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(&grant.purpose)
    .bind(&grant.authorized_address)
    .bind(&grant.text_version)
    .bind(&grant.text_hash)
    .bind(now)
    .bind(actor_user_id)
    .bind(grant.id)
    .insert()
    .await?;
    Ok(())
}

async fn scrub_obligation_events_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_obligation_events SET reason_encrypted = NULL
         WHERE firm_id = $1 AND obligation_id IN (SELECT id FROM document_obligations WHERE firm_id = $1 AND contact_id = $2)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

// Merge-field values stored with generated drafts identify the client: scrub them, keep the generation record.
async fn scrub_generated_drafts_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_generations
         SET values_encrypted = NULL, scrubbed_at = now()
         WHERE firm_id = $1 AND contact_id = $2 AND values_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

async fn scrub_obligations_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    scrubbed: String,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_obligations SET title_encrypted = $3, notes_encrypted = NULL, contact_id = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

// Scrub optional triage description if not needed, keeping identification for ongoing proceedings.
async fn scrub_contact_triage_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE contacts
         SET subject = NULL, description = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}
