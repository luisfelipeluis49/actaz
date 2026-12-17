use laravel::crypt;
use laravel::db;
use laravel::time::ToSpan;
use laravel::time::civil::Date;

use super::{PORTAL_HOURLY_REQUEST_CAP, compute_due_on, find_for_firm, record_event_in};
use crate::models::data_subject_request::{PORTAL_REQUEST_TYPES, REQUEST_CHANNELS, REQUEST_TYPES};
use crate::models::{DataSubjectRequest, record_activity};
use crate::services::retention;

pub async fn create_staff_request(
    firm_id: i64,
    contact_id: i64,
    request_type: &str,
    channel: &str,
    received_on: Option<Date>,
    simplified_immediate: bool,
    actor_user_id: i64,
) -> laravel::Result<DataSubjectRequest> {
    if !REQUEST_TYPES.contains(&request_type) {
        return Err(laravel::abort_with(422, "Tipo de solicitação LGPD inválido."));
    }
    if !REQUEST_CHANNELS.contains(&channel) {
        return Err(laravel::abort_with(422, "Canal de recebimento inválido."));
    }

    let contact_exists = db::query!(
        "SELECT EXISTS (SELECT 1 FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} AND anonymized_at IS NULL)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if !contact_exists {
        return Err(laravel::abort(404));
    }

    let today = retention::today()?;
    let received_on = received_on.unwrap_or(today);
    let due_on = compute_due_on(received_on)?;
    let simplified_replied_at = simplified_immediate.then(laravel::now);

    let request_id = db::transaction(async |tx| {
        let id = tx
            .query(
                "INSERT INTO data_subject_requests
                 (firm_id, contact_id, request_type, channel, received_on, due_on, simplified_replied_at,
                  status, created_by_user_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'identidade_pendente', $8)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(contact_id)
            .bind(request_type)
            .bind(channel)
            .bind(received_on)
            .bind(due_on)
            .bind(simplified_replied_at)
            .bind(actor_user_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;

        record_event_in(
            tx,
            firm_id,
            id,
            Some(actor_user_id),
            "staff",
            "created",
            None,
            Some("identidade_pendente"),
            Some("Solicitação registrada pela equipe; aguardando verificação de identidade."),
        )
        .await?;
        Ok(id)
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "lgpd.request.created",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "request_type": request_type, "channel": channel }),
    )
    .await?;

    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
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

    let received_on = retention::today()?;
    let due_on = compute_due_on(received_on)?;
    let now = laravel::now().timestamp();
    let one_hour_ago = now.checked_sub(1.hour()).unwrap_or(now);

    let request_id = db::transaction(async |tx| {
        let locked_contact = tx
            .query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL FOR UPDATE")
            .bind(firm_id)
            .bind(contact_id)
            .scalar::<i64>()
            .await?;
        if locked_contact.is_none() {
            return Err(laravel::abort(404));
        }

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
        .await?;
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

    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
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
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }
    if req.status != "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "A identidade desta solicitação já foi verificada ou a solicitação foi encerrada.",
        ));
    }

    let method_enc = crypt::encrypt_string(trimmed)?;
    db::transaction(async |tx| {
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
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(actor_user_id)
            .bind(method_enc)
            .update()
            .await?;

        if updated != 1 {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
            ));
        }

        record_event_in(
            tx,
            firm_id,
            request_id,
            Some(actor_user_id),
            "staff",
            "identity_verified",
            Some("identidade_pendente"),
            Some("recebida"),
            Some("Identidade do titular verificada."),
        )
        .await
    })
    .await?;

    find_for_firm(firm_id, request_id).await
}
