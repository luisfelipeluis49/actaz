use laravel::crypt;
use laravel::db::{self, Transaction};

use super::{RequestAction, find_for_firm, record_event_in, revision_conflict};
use crate::models::DataSubjectRequest;
use crate::models::data_subject_request::{REQUEST_STATUSES, TERMINAL_STATUSES};

pub async fn update_status(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    next_status: &str,
    reason: Option<&str>,
) -> laravel::Result<DataSubjectRequest> {
    if !REQUEST_STATUSES.contains(&next_status) {
        return Err(laravel::abort_with(422, "Status inválido."));
    }

    let req = find_for_firm(firm_id, request_id).await?;
    ensure_change_allowed(&req, expected_revision, next_status)?;
    ensure_edge_allowed(&req.status, next_status)?;

    let reason_enc = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);

    db::transaction(async |tx| update_status_in(tx, &action, next_status, reason_enc, &req.status).await).await?;

    find_for_firm(firm_id, request_id).await
}

/// Revision, terminal, identity and deletion-matrix rules that apply before any status edge is checked.
fn ensure_change_allowed(req: &DataSubjectRequest, expected_revision: i64, next_status: &str) -> laravel::Result<()> {
    if req.revision != expected_revision {
        return Err(revision_conflict());
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Solicitações encerradas não podem ser reabertas ou alteradas.",
        ));
    }
    if next_status == "identidade_pendente" || next_status == req.status {
        return Err(laravel::abort_with(422, "Transição de status inválida."));
    }
    if req.status == "identidade_pendente" && next_status != "cancelada" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de avançar esta solicitação.",
        ));
    }
    if req.is_deletion_type() && matches!(next_status, "atendida" | "negada_parcial" | "negada") {
        return Err(laravel::abort_with(
            422,
            "Solicitações de eliminação devem ser decididas pela matriz de eliminação (segregação de funções).",
        ));
    }
    Ok(())
}

fn ensure_edge_allowed(from_status: &str, next_status: &str) -> laravel::Result<()> {
    let allowed = matches!(
        (from_status, next_status),
        ("identidade_pendente", "cancelada")
            | (
                "recebida",
                "em_analise" | "atendida" | "negada_parcial" | "negada" | "cancelada"
            )
            | ("em_analise", "atendida" | "negada_parcial" | "negada" | "cancelada")
    );
    if !allowed {
        return Err(laravel::abort_with(422, "Transição de status inválida."));
    }
    Ok(())
}

async fn update_status_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    next_status: &str,
    reason_enc: Option<String>,
    from_status: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE data_subject_requests
             SET status = $4,
                 decision_reason_encrypted = COALESCE($5, decision_reason_encrypted),
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(next_status)
        .bind(reason_enc)
        .update()
        .await?;
    if updated != 1 {
        return Err(revision_conflict());
    }

    record_event_in(
        tx,
        action.firm_id,
        action.request_id,
        Some(action.actor_user_id),
        "staff",
        "status_changed",
        Some(from_status),
        Some(next_status),
        None,
    )
    .await
}
