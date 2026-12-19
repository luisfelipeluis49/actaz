use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan, ZonedDateTime};

use super::{
    PORTAL_HOURLY_REQUEST_CAP, RequestAction, compute_due_on, find_for_firm, record_event_in, revision_conflict,
};
use crate::models::data_subject_request::{PORTAL_REQUEST_TYPES, REQUEST_CHANNELS, REQUEST_TYPES};
use crate::models::{DataSubjectRequest, record_activity};
use crate::services::retention;

/// A staff-registered request, validated and dated, ready to insert.
struct StaffRequestDraft<'a> {
    firm_id: i64,
    contact_id: i64,
    request_type: &'a str,
    channel: &'a str,
    received_on: Date,
    due_on: Date,
    simplified_replied_at: Option<ZonedDateTime>,
    actor_user_id: i64,
}

pub async fn create_staff_request(
    firm_id: i64,
    contact_id: i64,
    request_type: &str,
    channel: &str,
    received_on: Option<Date>,
    simplified_immediate: bool,
    actor_user_id: i64,
) -> laravel::Result<DataSubjectRequest> {
    validate_staff_input(request_type, channel)?;
    ensure_contact_exists(firm_id, contact_id).await?;

    let today = retention::today()?;
    let received_on = received_on.unwrap_or(today);
    let draft = StaffRequestDraft {
        firm_id,
        contact_id,
        request_type,
        channel,
        received_on,
        due_on: compute_due_on(received_on)?,
        simplified_replied_at: simplified_immediate.then(laravel::now),
        actor_user_id,
    };
    let request_id = db::transaction(async |tx| insert_staff_request_in(tx, &draft).await).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "lgpd.request.created",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "request_type": request_type, "channel": channel }),
    )
    .await?;

    load_request(firm_id, request_id).await
}

fn validate_staff_input(request_type: &str, channel: &str) -> laravel::Result<()> {
    if !REQUEST_TYPES.contains(&request_type) {
        return Err(laravel::abort_with(422, "Tipo de solicitação LGPD inválido."));
    }
    if !REQUEST_CHANNELS.contains(&channel) {
        return Err(laravel::abort_with(422, "Canal de recebimento inválido."));
    }
    Ok(())
}

async fn ensure_contact_exists(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let contact_exists = db::query!(
        "SELECT EXISTS (SELECT 1 FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} AND anonymized_at IS NULL)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if !contact_exists {
        return Err(laravel::abort(404));
    }
    Ok(())
}

async fn insert_staff_request_in(tx: &mut Transaction<'_>, draft: &StaffRequestDraft<'_>) -> laravel::Result<i64> {
    let id = tx
        .query(
            "INSERT INTO data_subject_requests
             (firm_id, contact_id, request_type, channel, received_on, due_on, simplified_replied_at,
              status, created_by_user_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'identidade_pendente', $8)
             RETURNING id",
        )
        .bind(draft.firm_id)
        .bind(draft.contact_id)
        .bind(draft.request_type)
        .bind(draft.channel)
        .bind(draft.received_on)
        .bind(draft.due_on)
        .bind(&draft.simplified_replied_at)
        .bind(draft.actor_user_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

    record_event_in(
        tx,
        draft.firm_id,
        id,
        Some(draft.actor_user_id),
        "staff",
        "created",
        None,
        Some("identidade_pendente"),
        Some("Solicitação registrada pela equipe; aguardando verificação de identidade."),
    )
    .await?;
    Ok(id)
}

pub async fn create_portal_request(
    firm_id: i64,
    contact_id: i64,
    request_type: &str,
) -> laravel::Result<DataSubjectRequest> {
    if !PORTAL_REQUEST_TYPES.contains(&request_type) {
        return Err(laravel::abort_with(
            422,
            "Tipo de solicitação não disponível pelo Portal do Cliente.",
        ));
    }

    let now = laravel::now().timestamp();
    let one_hour_ago = now.checked_sub(1.hour()).unwrap_or(now);

    let request_id = db::transaction(async |tx| {
        lock_active_contact_in(tx, firm_id, contact_id).await?;
        ensure_no_open_request_in(tx, firm_id, contact_id, request_type).await?;
        ensure_under_hourly_cap_in(tx, firm_id, contact_id, one_hour_ago).await?;
        let id = insert_portal_request_in(tx, firm_id, contact_id, request_type, now).await?;
        record_portal_created_in(tx, firm_id, id).await?;
        Ok(id)
    })
    .await?;

    record_activity(
        Some(firm_id),
        None,
        "lgpd.request.created",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "request_type": request_type, "channel": "client_portal" }),
    )
    .await?;

    load_request(firm_id, request_id).await
}

async fn lock_active_contact_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let locked_contact = tx
        .query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?;
    if locked_contact.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(())
}

async fn ensure_no_open_request_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    request_type: &str,
) -> laravel::Result<()> {
    let existing_open = tx
        .query(
            "SELECT id FROM data_subject_requests
             WHERE firm_id = $1 AND contact_id = $2 AND request_type = $3
               AND status IN ('recebida', 'identidade_pendente', 'em_analise')
             LIMIT 1",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(request_type)
        .scalar::<i64>()
        .await?;
    if existing_open.is_some() {
        return Err(laravel::abort_with(
            409,
            "Já existe uma solicitação em aberto deste mesmo tipo.",
        ));
    }
    Ok(())
}

async fn ensure_under_hourly_cap_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    one_hour_ago: Timestamp,
) -> laravel::Result<()> {
    let recent_count = tx
        .query(
            "SELECT count(*) FROM data_subject_requests
             WHERE firm_id = $1 AND contact_id = $2
               AND channel = 'client_portal'
               AND created_at >= $3",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(one_hour_ago)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if recent_count >= PORTAL_HOURLY_REQUEST_CAP {
        return Err(laravel::abort_with(
            429,
            "Limite horário de solicitações atingido. Tente novamente mais tarde.",
        ));
    }
    Ok(())
}

async fn insert_portal_request_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    request_type: &str,
    now: Timestamp,
) -> laravel::Result<i64> {
    let received_on = retention::today()?;
    let due_on = compute_due_on(received_on)?;
    let id = tx
        .query(
            "INSERT INTO data_subject_requests
             (firm_id, contact_id, request_type, channel, received_on, due_on,
              status, identity_verified_at, identity_verification_method_encrypted)
             VALUES ($1, $2, $3, 'client_portal', $4, $5, 'recebida', $6, $7)
             RETURNING id",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(request_type)
        .bind(received_on)
        .bind(due_on)
        .bind(now)
        .bind(crypt::encrypt_string("Sessão autenticada do Portal do Cliente")?)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    Ok(id)
}

async fn record_portal_created_in(tx: &mut Transaction<'_>, firm_id: i64, id: i64) -> laravel::Result<()> {
    record_event_in(
        tx,
        firm_id,
        id,
        None,
        "portal_client",
        "created",
        None,
        Some("recebida"),
        Some("Solicitação aberta pelo titular no Portal do Cliente."),
    )
    .await
}

pub async fn verify_identity(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    method: &str,
) -> laravel::Result<DataSubjectRequest> {
    let trimmed = method.trim();
    if trimmed.is_empty() {
        return Err(laravel::abort_with(
            422,
            "Informe como a identidade do titular foi verificada.",
        ));
    }

    let req = find_for_firm(firm_id, request_id).await?;
    ensure_verifiable(&req, expected_revision)?;

    let method_enc = crypt::encrypt_string(trimmed)?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);
    db::transaction(async |tx| mark_identity_verified_in(tx, &action, method_enc).await).await?;

    find_for_firm(firm_id, request_id).await
}

fn ensure_verifiable(req: &DataSubjectRequest, expected_revision: i64) -> laravel::Result<()> {
    if req.revision != expected_revision {
        return Err(revision_conflict());
    }
    if req.status != "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "A identidade desta solicitação já foi verificada ou a solicitação foi encerrada.",
        ));
    }
    Ok(())
}

async fn mark_identity_verified_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    method_enc: String,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE data_subject_requests
             SET status = 'recebida',
                 identity_verified_at = now(),
                 identity_verified_by_user_id = $4,
                 identity_verification_method_encrypted = $5,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(action.actor_user_id)
        .bind(method_enc)
        .update()
        .await?;

    if updated != 1 {
        return Err(revision_conflict());
    }

    record_identity_verified(tx, action).await
}

async fn record_identity_verified(tx: &mut Transaction<'_>, action: &RequestAction) -> laravel::Result<()> {
    record_event_in(
        tx,
        action.firm_id,
        action.request_id,
        Some(action.actor_user_id),
        "staff",
        "identity_verified",
        Some("identidade_pendente"),
        Some("recebida"),
        Some("Identidade do titular verificada."),
    )
    .await
}

async fn load_request(firm_id: i64, request_id: i64) -> laravel::Result<DataSubjectRequest> {
    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
