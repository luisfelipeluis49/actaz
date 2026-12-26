//! Lawyer approval, rejection, Client Portal sync, and WhatsApp dispatch (#220, ADR 0082).

use std::sync::Arc;

use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::case_act_explanation::{
    CHANNEL_SESSION_24H, CHANNEL_UTILITY_TEMPLATE, CaseActExplanation, SOURCE_PUBLICATION, STATUS_APPROVED,
    STATUS_REJECTED, STATUS_SENT,
};
use crate::models::{WhatsappThread, record_activity};
use crate::services::whatsapp::retention::{send_manual_reply, send_template_message};
use crate::services::whatsapp::templates::TEMPLATE_LANGUAGE_PT_BR;
use crate::services::whatsapp::{WhatsappClient, sender};

use super::eligibility::{EligibleCase, verify_case_eligibility};

const PORTAL_UPDATE_TEMPLATE: &str = "atualizacao_portal";
const PORTAL_UPDATE_SUBJECT: &str = "andamento processual";

pub struct ApproveExplanationInput<'a> {
    pub firm_id: i64,
    pub case_id: i64,
    pub explanation_id: i64,
    pub actor_user_id: i64,
    pub approved_text: &'a str,
    pub publish_to_portal: bool,
    pub send_whatsapp: bool,
    pub expected_revision: i64,
}

#[derive(FromRow)]
struct LockedExplanation {
    source_kind: String,
    source_id: i64,
    status: String,
    revision: i64,
}

/// Approves a draft explanation inside a `FOR UPDATE` + optimistic `revision` transaction.
/// Optionally publishes to the Client Portal and/or dispatches via WhatsApp (24h window or `atualizacao_portal` template).
pub async fn approve_explanation(
    input: ApproveExplanationInput<'_>,
    whatsapp_client: Option<&Arc<dyn WhatsappClient>>,
) -> laravel::Result<CaseActExplanation> {
    let trimmed = input.approved_text.trim();
    if trimmed.is_empty() {
        return Err(laravel::abort_with(
            422,
            "Informe o texto aprovado da explicação antes de confirmar.",
        ));
    }
    let eligible = verify_case_eligibility(input.firm_id, input.case_id).await?;
    let approved_enc = crypt::encrypt_string(trimmed)?;
    let whatsapp_dispatch = resolve_optional_whatsapp(&input, &eligible, whatsapp_client).await?;

    Box::pin(db::transaction(async |tx| {
        apply_approval_tx(tx, &input, eligible.contact.id, &approved_enc).await
    }))
    .await?;
    log_approval(&input).await?;

    if let Some((thread_id, mode, client)) = whatsapp_dispatch {
        dispatch_whatsapp_explanation(&input, thread_id, mode, trimmed, client).await?;
    }
    reload_explanation(input.firm_id, input.explanation_id).await
}

async fn resolve_optional_whatsapp<'a>(
    input: &ApproveExplanationInput<'_>,
    eligible: &EligibleCase,
    whatsapp_client: Option<&'a Arc<dyn WhatsappClient>>,
) -> laravel::Result<Option<(i64, &'static str, &'a Arc<dyn WhatsappClient>)>> {
    if !input.send_whatsapp {
        return Ok(None);
    }
    ensure_text_may_leave(eligible)?;
    let client =
        whatsapp_client.ok_or_else(|| laravel::abort_with(422, "Cliente de WhatsApp indisponível para envio."))?;
    let (thread_id, mode) = resolve_whatsapp_target(input.firm_id, eligible.contact.id).await?;
    if mode == CHANNEL_UTILITY_TEMPLATE && !input.publish_to_portal {
        return Err(laravel::abort_with(
            422,
            "Fora da janela de 24 horas, o aviso por WhatsApp direciona ao Portal do Cliente e exige publicação no Portal.",
        ));
    }
    Ok(Some((thread_id, mode, client)))
}

fn ensure_text_may_leave(eligible: &EligibleCase) -> laravel::Result<()> {
    if eligible.legal_case.text_may_leave() {
        return Ok(());
    }
    Err(laravel::abort_with(
        422,
        "Explicações de processos confidenciais não são enviadas por WhatsApp. Publique no Portal do Cliente.",
    ))
}

/// Holds the case and asks again: its level, its release or its client may have changed since the approval began.
async fn hold_eligible_case(
    tx: &mut Transaction<'_>,
    input: &ApproveExplanationInput<'_>,
    contact_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(input.firm_id)
        .bind(input.case_id)
        .scalar::<i64>()
        .await?;
    let eligible = verify_case_eligibility(input.firm_id, input.case_id).await?;
    if eligible.contact.id != contact_id {
        return Err(laravel::abort_with(
            409,
            "O cliente deste processo mudou. Recarregue a página e tente novamente.",
        ));
    }
    if input.send_whatsapp {
        ensure_text_may_leave(&eligible)?;
    }
    Ok(())
}

async fn apply_approval_tx(
    tx: &mut Transaction<'_>,
    input: &ApproveExplanationInput<'_>,
    contact_id: i64,
    approved_enc: &str,
) -> laravel::Result<()> {
    hold_eligible_case(tx, input, contact_id).await?;
    let locked = lock_explanation(tx, input.firm_id, input.case_id, input.explanation_id).await?;
    ensure_mutable_revision(&locked, input.expected_revision)?;
    if locked.source_kind == SOURCE_PUBLICATION {
        lock_publication_in_case(tx, input.firm_id, input.case_id, locked.source_id).await?;
    }
    update_approved_row(tx, input, contact_id, approved_enc).await?;
    if locked.source_kind == SOURCE_PUBLICATION {
        if input.publish_to_portal {
            sync_publication_portal_summary(
                tx,
                input.firm_id,
                input.case_id,
                locked.source_id,
                input.actor_user_id,
                approved_enc,
            )
            .await?;
        } else {
            clear_publication_portal_summary(tx, input.firm_id, input.case_id, locked.source_id).await?;
        }
    }
    Ok(())
}

/// Rejects an explanation inside a `FOR UPDATE` + optimistic `revision` transaction.
pub async fn reject_explanation(
    firm_id: i64,
    case_id: i64,
    explanation_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<CaseActExplanation> {
    db::transaction(async |tx| {
        apply_reject_tx(tx, firm_id, case_id, explanation_id, actor_user_id, expected_revision).await
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "case_act_explanation.rejected",
        Some("case_act_explanation"),
        Some(explanation_id),
        json!({ "explanation_id": explanation_id, "case_id": case_id }),
    )
    .await?;

    reload_explanation(firm_id, explanation_id).await
}

async fn apply_reject_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    explanation_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let locked = lock_explanation(tx, firm_id, case_id, explanation_id).await?;
    ensure_mutable_revision(&locked, expected_revision)?;
    tx.query(
        "UPDATE case_act_explanations
         SET status = $4, portal_visible = FALSE, rejected_by_user_id = $5,
             rejected_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $1 AND id = $2 AND revision = $3",
    )
    .bind(firm_id)
    .bind(explanation_id)
    .bind(expected_revision)
    .bind(STATUS_REJECTED)
    .bind(actor_user_id)
    .update()
    .await?;
    if locked.source_kind == SOURCE_PUBLICATION {
        clear_publication_portal_summary(tx, firm_id, case_id, locked.source_id).await?;
    }
    Ok(())
}

async fn lock_explanation(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    explanation_id: i64,
) -> laravel::Result<LockedExplanation> {
    tx.query(
        "SELECT source_kind, source_id, status, revision
         FROM case_act_explanations
         WHERE firm_id = $1 AND legal_case_id = $2 AND id = $3
         FOR UPDATE",
    )
    .bind(firm_id)
    .bind(case_id)
    .bind(explanation_id)
    .select_one_as::<LockedExplanation>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

fn ensure_mutable_revision(locked: &LockedExplanation, expected_revision: i64) -> laravel::Result<()> {
    if matches!(locked.status.as_str(), STATUS_SENT | STATUS_REJECTED) {
        return Err(laravel::abort_with(
            409,
            "Esta explicação já está em estado final e não pode ser alterada.",
        ));
    }
    if locked.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A explicação foi alterada por outro usuário. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

/// The approved text belongs to `contact_id`, the case's client now: the draft may be older than a change of client.
async fn update_approved_row(
    tx: &mut Transaction<'_>,
    input: &ApproveExplanationInput<'_>,
    contact_id: i64,
    approved_enc: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE case_act_explanations
             SET approved_text_encrypted = $4,
                 status = $5,
                 portal_visible = $6,
                 approved_by_user_id = $7,
                 contact_id = $8,
                 approved_at = NOW(),
                 revision = revision + 1,
                 updated_at = NOW()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(input.firm_id)
        .bind(input.explanation_id)
        .bind(input.expected_revision)
        .bind(approved_enc)
        .bind(STATUS_APPROVED)
        .bind(input.publish_to_portal)
        .bind(input.actor_user_id)
        .bind(contact_id)
        .update()
        .await?;
    if updated != 1 {
        return Err(laravel::abort_with(409, "Conflito de revisão ao aprovar explicação."));
    }
    Ok(())
}

async fn sync_publication_portal_summary(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    publication_id: i64,
    actor_user_id: i64,
    approved_enc: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE publications
         SET portal_visible = TRUE,
             portal_summary_encrypted = $4,
             portal_summary_approved_by_id = $5,
             portal_summary_approved_at = NOW(),
             updated_at = NOW()
         WHERE firm_id = $1 AND id = $2 AND legal_case_id = $3",
    )
    .bind(firm_id)
    .bind(publication_id)
    .bind(case_id)
    .bind(approved_enc)
    .bind(actor_user_id)
    .update()
    .await?;
    Ok(())
}

/// Holds the publication in its case until the transaction ends. An explanation of a publication that was moved to another
/// case must not reach the client of this one.
pub(super) async fn lock_publication_in_case(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    publication_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM publications WHERE firm_id = $1 AND id = $2 AND legal_case_id = $3 FOR UPDATE")
        .bind(firm_id)
        .bind(publication_id)
        .bind(case_id)
        .scalar::<i64>()
        .await?
        .map(|_| ())
        .ok_or_else(|| {
            laravel::abort_with(
                409,
                "A publicação desta explicação não pertence mais a este processo. Recarregue a página.",
            )
        })
}

pub(super) async fn clear_publication_portal_summary(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    publication_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE publications
         SET portal_visible = FALSE,
             portal_summary_encrypted = NULL,
             portal_summary_approved_by_id = NULL,
             portal_summary_approved_at = NULL,
             updated_at = NOW()
         WHERE firm_id = $1 AND id = $2 AND legal_case_id = $3",
    )
    .bind(firm_id)
    .bind(publication_id)
    .bind(case_id)
    .update()
    .await?;
    Ok(())
}

/// Why there is no conversation to send to: none at all, or only one of a number that is no longer the client's.
async fn no_thread(firm_id: i64, contact_id: i64) -> laravel::Result<laravel::Error> {
    let linked = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(contact_id)))
        .get()
        .await?;
    if let Some(refusal) = linked.iter().find_map(|thread| thread.phone_to_send().err()) {
        return Ok(refusal);
    }
    let reason = if linked.is_empty() {
        "Este cliente não possui conversa ativa de WhatsApp para envio."
    } else {
        "O número da conversa de WhatsApp não é mais o do cliente. Confira o telefone no cadastro antes de enviar."
    };
    Ok(laravel::abort_with(422, reason))
}

/// Resolves the contact's active WhatsApp thread and determines whether to send inside the 24h window
/// (`session_24h`) or via the neutral `atualizacao_portal` template (`utility_template`).
async fn resolve_whatsapp_target(firm_id: i64, contact_id: i64) -> laravel::Result<(i64, &'static str)> {
    let threads = sender::current_threads(firm_id, contact_id).await?;
    let Some(thread) = threads.into_iter().next() else {
        return Err(no_thread(firm_id, contact_id).await?);
    };
    if thread.is_opted_out() || crate::services::channel_capture::is_whatsapp_opted_out(firm_id, contact_id).await? {
        return Err(laravel::abort_with(
            422,
            "Este contato solicitou o cancelamento de mensagens (opt-out) no WhatsApp.",
        ));
    }
    let now_ts: Timestamp = laravel::now().timestamp();
    if thread.is_window_open(now_ts) {
        return Ok((thread.id, CHANNEL_SESSION_24H));
    }
    if !thread.is_opted_in() {
        return Err(laravel::abort_with(
            422,
            "Fora da janela de 24 horas, o envio por WhatsApp exige opt-in ativo do cliente.",
        ));
    }
    Ok((thread.id, CHANNEL_UTILITY_TEMPLATE))
}

async fn dispatch_whatsapp_explanation(
    input: &ApproveExplanationInput<'_>,
    thread_id: i64,
    mode: &'static str,
    approved_text: &str,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    if mode == CHANNEL_SESSION_24H {
        send_manual_reply(input.firm_id, thread_id, input.actor_user_id, approved_text, client).await?;
    } else {
        let params = vec![PORTAL_UPDATE_SUBJECT.to_string()];
        send_template_message(
            input.firm_id,
            thread_id,
            Some(input.actor_user_id),
            PORTAL_UPDATE_TEMPLATE,
            TEMPLATE_LANGUAGE_PT_BR,
            &params,
            client,
        )
        .await?;
    }
    mark_explanation_sent(input, mode).await
}

async fn mark_explanation_sent(input: &ApproveExplanationInput<'_>, mode: &'static str) -> laravel::Result<()> {
    let (firm_id, explanation_id) = (input.firm_id, input.explanation_id);
    let updated = db::query!(
        "UPDATE case_act_explanations
         SET status = {STATUS_SENT}, whatsapp_sent_at = NOW(), whatsapp_channel_mode = {mode},
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {explanation_id} AND status = {STATUS_APPROVED}"
    )
    .update()
    .await?;
    if updated == 1 {
        record_activity(
            Some(firm_id),
            Some(input.actor_user_id),
            "case_act_explanation.sent",
            Some("case_act_explanation"),
            Some(explanation_id),
            json!({ "explanation_id": explanation_id, "case_id": input.case_id, "channel_mode": mode }),
        )
        .await?;
    }
    Ok(())
}

async fn log_approval(input: &ApproveExplanationInput<'_>) -> laravel::Result<()> {
    record_activity(
        Some(input.firm_id),
        Some(input.actor_user_id),
        "case_act_explanation.approved",
        Some("case_act_explanation"),
        Some(input.explanation_id),
        json!({
            "explanation_id": input.explanation_id,
            "case_id": input.case_id,
            "publish_to_portal": input.publish_to_portal,
            "send_whatsapp": input.send_whatsapp,
        }),
    )
    .await?;
    Ok(())
}

async fn reload_explanation(firm_id: i64, explanation_id: i64) -> laravel::Result<CaseActExplanation> {
    CaseActExplanation::query()
        .filter(CaseActExplanation::firm_id.eq(firm_id) & CaseActExplanation::id.eq(explanation_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
