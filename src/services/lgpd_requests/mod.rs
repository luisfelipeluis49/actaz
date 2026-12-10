pub mod deletion;
pub mod export;
pub mod zip;

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::model::create;
use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::data_subject_request::{
    PORTAL_REQUEST_TYPES, REQUEST_CHANNELS, REQUEST_STATUSES, REQUEST_TYPES, TERMINAL_STATUSES,
};
use crate::models::{Contact, DataSubjectRequest, Task, record_activity};
use crate::services::{channel_capture, crm_funnel, retention, vault};

pub const LEGAL_DUE_DAYS: i64 = 15;
pub const PORTAL_HOURLY_REQUEST_CAP: i64 = 5;

pub(crate) async fn enable_crm_erasure_in(tx: &mut AnyTransaction<'_>) -> laravel::Result<String> {
    let previous = tx
        .query("SELECT current_setting('actaz.crm_erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.crm_erasure', 'on', true)")
        .select_one()
        .await?;
    Ok(previous)
}

pub(crate) async fn restore_crm_erasure_in(tx: &mut AnyTransaction<'_>, previous: &str) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.crm_erasure', $1, true)")
        .bind(previous)
        .select_one()
        .await?;
    Ok(())
}

async fn enable_key_rotation_in(tx: &mut AnyTransaction<'_>) -> laravel::Result<String> {
    let previous = tx
        .query("SELECT current_setting('actaz.lgpd_key_rotation', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.lgpd_key_rotation', 'on', true)")
        .select_one()
        .await?;
    Ok(previous)
}

async fn restore_key_rotation_in(tx: &mut AnyTransaction<'_>, previous: &str) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.lgpd_key_rotation', $1, true)")
        .bind(previous)
        .select_one()
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_event_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    request_id: i64,
    actor_user_id: Option<i64>,
    actor_kind: &str,
    event_type: &str,
    from_status: Option<&str>,
    to_status: Option<&str>,
    summary: Option<&str>,
) -> laravel::Result<()> {
    let summary_encrypted = summary.map(crypt::encrypt_string).transpose()?;
    tx.query(
        "INSERT INTO data_subject_request_events
         (firm_id, request_id, actor_user_id, actor_kind, event_type, from_status, to_status, summary_encrypted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(firm_id)
    .bind(request_id)
    .bind(actor_user_id)
    .bind(actor_kind)
    .bind(event_type)
    .bind(from_status)
    .bind(to_status)
    .bind(summary_encrypted)
    .insert()
    .await?;
    Ok(())
}

pub fn compute_due_on(received_on: Date) -> laravel::Result<Date> {
    received_on
        .checked_add(LEGAL_DUE_DAYS.days())
        .map_err(|_| laravel::abort(500))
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
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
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
    let allowed = matches!(
        (req.status.as_str(), next_status),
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

    let reason_enc = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    let from_status = req.status.clone();

    db::transaction(async |tx| {
        let updated = tx
            .query(
                "UPDATE data_subject_requests
                 SET status = $4,
                     decision_reason_encrypted = COALESCE($5, decision_reason_encrypted),
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(next_status)
            .bind(reason_enc)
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
            "status_changed",
            Some(&from_status),
            Some(next_status),
            None,
        )
        .await
    })
    .await?;

    find_for_firm(firm_id, request_id).await
}

pub async fn enqueue_export(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<DataSubjectRequest> {
    let req = find_for_firm(firm_id, request_id).await?;
    if !req.is_export_type() {
        return Err(laravel::abort_with(
            422,
            "A exportação de pacote está disponível apenas para solicitações de acesso ou portabilidade.",
        ));
    }
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de gerar o pacote de exportação.",
        ));
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Não é possível gerar pacote de exportação para uma solicitação encerrada.",
        ));
    }
    if req.export_status.as_deref() == Some("processing") {
        return Err(laravel::abort_with(
            409,
            "A geração do pacote de exportação já está em andamento.",
        ));
    }
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }

    let prev_storage_path = db::transaction(async |tx| {
        let prev_doc_id = tx
            .query(
                "SELECT export_vault_document_id FROM data_subject_requests
                 WHERE firm_id = $1 AND id = $2 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(request_id)
            .scalar::<Option<i64>>()
            .await?
            .flatten();

        let updated = tx
            .query(
                "UPDATE data_subject_requests
                 SET export_status = 'pending',
                     export_vault_document_id = NULL,
                     export_expires_at = NULL,
                     export_error_code = NULL,
                     status = CASE WHEN status = 'recebida' THEN 'em_analise' ELSE status END,
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3
                   AND status IN ('recebida', 'em_analise')
                   AND export_status IS DISTINCT FROM 'processing'",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .update()
            .await?;
        if updated != 1 {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi alterada ou já está em processamento. Recarregue a página antes de continuar.",
            ));
        }
        let path = if let Some(doc_id) = prev_doc_id {
            vault::erase_document_in(tx, firm_id, doc_id).await?
        } else {
            None
        };
        record_event_in(
            tx,
            firm_id,
            request_id,
            Some(actor_user_id),
            "staff",
            "export_requested",
            None,
            None,
            Some("Geração do pacote de exportação solicitada."),
        )
        .await?;
        Ok(path)
    })
    .await?;

    if let Some(path) = prev_storage_path {
        let _ = vault::discard_object(&path).await;
    }

    let _ = laravel::queue::dispatch(crate::jobs::GenerateLgpdExport { firm_id, request_id }).await;

    find_for_firm(firm_id, request_id).await
}

pub async fn download_export(
    firm_id: i64,
    request_id: i64,
    actor_kind: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<Vec<u8>> {
    let req = find_for_firm(firm_id, request_id).await?;
    if req.export_status.as_deref() != Some("ready") {
        return Err(laravel::abort(404));
    }
    let now = laravel::now().timestamp();
    if req.export_expires_at.is_none_or(|exp| exp <= now) {
        db::query!(
            "UPDATE data_subject_requests SET export_status = 'expired', updated_at = now()
             WHERE firm_id = {firm_id} AND id = {request_id} AND export_status = 'ready'"
        )
        .update()
        .await?;
        return Err(laravel::abort_with(
            410,
            "O link de exportação expirou. Solicite a geração de um novo pacote.",
        ));
    }

    let doc_id = req.export_vault_document_id.ok_or_else(|| laravel::abort(404))?;
    let doc = crate::models::VaultDocument::query()
        .filter(
            crate::models::VaultDocument::firm_id.eq(firm_id)
                & crate::models::VaultDocument::id.eq(doc_id)
                & crate::models::VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let bytes = vault::contents(&doc).await?;
    if let Some(uid) = actor_user_id {
        vault::record_download(uid, &doc).await?;
    }

    db::transaction(async |tx| {
        record_event_in(
            tx,
            firm_id,
            request_id,
            actor_user_id,
            actor_kind,
            "export_downloaded",
            None,
            None,
            None,
        )
        .await
    })
    .await?;

    record_activity(
        Some(firm_id),
        actor_user_id,
        "lgpd.export.downloaded",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "actor_kind": actor_kind }),
    )
    .await?;

    Ok(bytes)
}

#[allow(clippy::too_many_arguments)]
pub async fn record_correction(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    name: Option<&str>,
    email: Option<&str>,
    phone: Option<&str>,
    note: &str,
) -> laravel::Result<DataSubjectRequest> {
    let req = find_for_firm(firm_id, request_id).await?;
    if req.request_type != "correcao" {
        return Err(laravel::abort_with(422, "Esta solicitação não é de correção."));
    }
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de registrar a correção.",
        ));
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Esta solicitação já foi encerrada e não pode receber correção.",
        ));
    }
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }
    let contact_id = req.contact_id.ok_or_else(|| laravel::abort(404))?;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let next_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&contact.name)
        .to_string();
    let next_email = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(contact.email.clone());
    let next_phone = phone
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(contact.phone.clone());

    let task = create!(Task {
        firm_id,
        area: "adm".to_string(),
        title: format!("Correção de dados (LGPD) — solicitação #{request_id}"),
        description: Some(note.trim().to_string()).filter(|s| !s.is_empty()),
        status: "done".to_string(),
        due_on: Some(req.due_on),
        created_by_id: Some(actor_user_id),
        completed_at: Some(laravel::now()),
    })
    .await?;

    let from_status = req.status.clone();
    db::transaction(async |tx| {
        tx.query(
            "UPDATE contacts
             SET name = $3, email = $4, phone = $5, updated_at = now() AT TIME ZONE 'UTC'
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(&next_name)
        .bind(&next_email)
        .bind(&next_phone)
        .update()
        .await?;

        let updated = tx
            .query(
                "UPDATE data_subject_requests
                 SET correction_task_id = $4,
                     status = 'atendida',
                     decided_by_user_id = $5,
                     decided_at = now(),
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(task.id)
            .bind(actor_user_id)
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
            "correction_recorded",
            Some(&from_status),
            Some("atendida"),
            Some("Correção aplicada ao contato e tarefa registrada."),
        )
        .await
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "lgpd.request.correction_recorded",
        Some("contact"),
        Some(contact_id),
        serde_json::json!({ "request_id": request_id, "task_id": task.id }),
    )
    .await?;

    find_for_firm(firm_id, request_id).await
}

pub async fn execute_consent_revocation(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<DataSubjectRequest> {
    let req = find_for_firm(firm_id, request_id).await?;
    if req.request_type != "revogacao_consentimento" {
        return Err(laravel::abort_with(
            422,
            "Esta solicitação não é de revogação de consentimento.",
        ));
    }
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de revogar os consentimentos.",
        ));
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Esta solicitação já foi encerrada e não pode executar revogação.",
        ));
    }
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }
    let contact_id = req.contact_id.ok_or_else(|| laravel::abort(404))?;
    let now = laravel::now();
    let has_proceedings = crm_funnel::has_proceedings_ground(firm_id, contact_id).await?;

    let active_grants = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::status.eq("active"),
        )
        .order_by(ContactConsent::id.desc())
        .get()
        .await?;

    let from_status = req.status.clone();
    Box::pin(db::transaction(async |tx| {
        channel_capture::mirror_whatsapp_opt_out_tx(
            tx,
            firm_id,
            contact_id,
            "staff",
            Some(actor_user_id),
            now.timestamp(),
        )
        .await?;

        for grant in active_grants {
            if grant.purpose == ConsentPurpose::WhatsappMessaging.key() {
                continue; // Already mirrored above.
            }
            let disposition = if grant.purpose == ConsentPurpose::ServiceSensitiveData.key() {
                Some(if has_proceedings {
                    "retained_art_11_ii_d"
                } else {
                    "cleared"
                })
            } else {
                None
            };

            tx.query(
                "INSERT INTO contact_consents
                 (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
                  recorded_at, channel, recorded_by_id, revoked_at, grant_id, disposition)
                 VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, 'staff', $8, $7, $9, $10)",
            )
            .bind(firm_id)
            .bind(contact_id)
            .bind(&grant.purpose)
            .bind(&grant.authorized_address)
            .bind(&grant.text_version)
            .bind(&grant.text_hash)
            .bind(now.timestamp())
            .bind(actor_user_id)
            .bind(grant.id)
            .bind(disposition)
            .insert()
            .await?;

            if disposition == Some("cleared") {
                tx.query(
                    "UPDATE contacts SET subject = NULL, description = NULL, updated_at = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(now.clone())
                .bind(firm_id)
                .bind(contact_id)
                .update()
                .await?;
            }
        }

        let updated = tx
            .query(
                "UPDATE data_subject_requests
                 SET status = 'atendida',
                     decided_by_user_id = $4,
                     decided_at = now(),
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(actor_user_id)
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
            "consent_revoked",
            Some(&from_status),
            Some("atendida"),
            Some("Consentimentos revogados entre todos os canais."),
        )
        .await
    }))
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "lgpd.request.consent_revoked",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "contact_id": contact_id }),
    )
    .await?;

    find_for_firm(firm_id, request_id).await
}

pub async fn send_response(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    response_text: &str,
) -> laravel::Result<DataSubjectRequest> {
    let trimmed = response_text.trim();
    if trimmed.is_empty() {
        return Err(laravel::abort_with(422, "Informe o texto da resposta ao titular."));
    }

    let req = find_for_firm(firm_id, request_id).await?;
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de registrar a resposta.",
        ));
    }
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }

    let response_channel = if req.channel == "client_portal" {
        "portal"
    } else {
        "manual"
    };
    let encrypted = crypt::encrypt_string(trimmed)?;
    let from_status = req.status.clone();
    let next_status = if matches!(req.status.as_str(), "recebida" | "em_analise") {
        "atendida"
    } else {
        req.status.as_str()
    };

    db::transaction(async |tx| {
        let updated = tx
            .query(
                "UPDATE data_subject_requests
                 SET response_text_encrypted = $4,
                     response_sent_at = now(),
                     response_channel = $5,
                     status = $6,
                     decided_by_user_id = COALESCE(decided_by_user_id, $7),
                     decided_at = COALESCE(decided_at, now()),
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(encrypted)
            .bind(response_channel)
            .bind(next_status)
            .bind(actor_user_id)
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
            "response_sent",
            Some(&from_status),
            Some(next_status),
            Some(if response_channel == "portal" {
                "Resposta registrada e disponibilizada no Portal do Cliente."
            } else {
                "Resposta registrada para envio manual ao titular."
            }),
        )
        .await
    })
    .await?;

    find_for_firm(firm_id, request_id).await
}

pub fn default_response_template(request_type: &str, status: &str, reason: Option<&str>) -> String {
    let reason_note = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|r| format!("\n\nFundamentação: {r}"))
        .unwrap_or_default();

    match (request_type, status) {
        ("acesso" | "portabilidade", _) => format!(
            "Em atendimento à sua solicitação com base no art. 18 da LGPD, disponibilizamos o pacote com os dados pessoais tratados pelo escritório, excluídos conteúdos sob segredo de justiça, credenciais e documentos protegidos por sigilo profissional.{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", "negada_parcial" | "negada") => format!(
            "Analisamos sua solicitação de eliminação/anonimização (art. 18, IV e VI, da LGPD). Os dados desnecessários foram eliminados ou anonimizados; os registros vinculados a processos, contratos em curso ou obrigações legais/fiscais permanecem conservados nos termos dos arts. 7º, VI, e 16, I, da LGPD.{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", _) => format!(
            "Sua solicitação de eliminação/anonimização foi atendida integralmente nos termos do art. 18 da LGPD.{reason_note}"
        ),
        ("correcao", _) => format!(
            "Os dados cadastrais informados foram atualizados conforme solicitado (art. 18, III, da LGPD).{reason_note}"
        ),
        ("revogacao_consentimento", _) => format!(
            "Seu pedido de revogação de consentimento (art. 18, IX, da LGPD) foi registrado e aplicado aos canais de comunicação.{reason_note}"
        ),
        ("confirmacao", _) => format!(
            "Confirmamos a existência de tratamento de dados pessoais pelo escritório para as finalidades contratuais e de exercício regular de direitos (arts. 7º, V e VI, e 18, I, da LGPD).{reason_note}"
        ),
        _ => format!(
            "Sua solicitação prevista no art. 18 da LGPD foi analisada e respondida pelo escritório.{reason_note}"
        ),
    }
}

async fn find_for_firm(firm_id: i64, request_id: i64) -> laravel::Result<DataSubjectRequest> {
    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

#[derive(FromRow)]
struct RequestRotationRow {
    id: i64,
    identity_verification_method_encrypted: Option<Encrypted<String>>,
    decision_reason_encrypted: Option<Encrypted<String>>,
    response_text_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct EventRotationRow {
    id: i64,
    summary_encrypted: Option<Encrypted<String>>,
}

/// Re-wraps all encrypted columns on `data_subject_requests` and `data_subject_request_events` (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    let requests = db::query!(
        "SELECT id, identity_verification_method_encrypted, decision_reason_encrypted, response_text_encrypted
         FROM data_subject_requests ORDER BY id"
    )
    .select_as::<RequestRotationRow>()
    .await?;

    for row in requests {
        let stale = row
            .identity_verification_method_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key)
            || row
                .decision_reason_encrypted
                .as_ref()
                .is_some_and(Encrypted::uses_previous_key)
            || row
                .response_text_encrypted
                .as_ref()
                .is_some_and(Encrypted::uses_previous_key);
        if !stale {
            continue;
        }
        let method = row
            .identity_verification_method_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        let reason = row
            .decision_reason_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        let response = row
            .response_text_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        db::query!(
            "UPDATE data_subject_requests
             SET identity_verification_method_encrypted = {method},
                 decision_reason_encrypted = {reason},
                 response_text_encrypted = {response}
             WHERE id = {row.id}"
        )
        .update()
        .await?;
        rotated += 1;
    }

    let events = db::query!(
        "SELECT id, summary_encrypted FROM data_subject_request_events
         WHERE summary_encrypted IS NOT NULL ORDER BY id"
    )
    .select_as::<EventRotationRow>()
    .await?;

    let mut stale_events = Vec::new();
    for ev in events {
        if let Some(summary) = ev.summary_encrypted
            && summary.uses_previous_key()
        {
            stale_events.push((ev.id, crypt::encrypt_string(summary.as_str())?));
        }
    }

    if !stale_events.is_empty() {
        db::transaction(async |tx| {
            let previous = enable_key_rotation_in(tx).await?;
            for (id, summary) in stale_events {
                tx.query("UPDATE data_subject_request_events SET summary_encrypted = $1 WHERE id = $2")
                    .bind(summary)
                    .bind(id)
                    .update()
                    .await?;
                rotated += 1;
            }
            restore_key_rotation_in(tx, &previous).await
        })
        .await?;
    }

    Ok(rotated)
}

#[derive(FromRow)]
struct ExpiredExportRow {
    firm_id: i64,
    id: i64,
    export_vault_document_id: Option<i64>,
}

/// Expires downloadable export packages past their 7-day TTL and pseudonymizes
/// data-subject request records older than 5 years (LGPD Art. 16 I / ADR 0063).
pub async fn purge_expired(today: Date) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let mut storage_paths = Vec::new();
    let expired_exports = db::query!(
        "SELECT firm_id, id, export_vault_document_id
         FROM data_subject_requests
         WHERE export_vault_document_id IS NOT NULL
           AND ((export_status = 'ready' AND export_expires_at <= {now}) OR export_status = 'expired')"
    )
    .select_as::<ExpiredExportRow>()
    .await?;

    for row in &expired_exports {
        db::transaction(async |tx| {
            tx.query(
                "UPDATE data_subject_requests
                 SET export_status = 'expired',
                     export_vault_document_id = NULL,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2",
            )
            .bind(row.firm_id)
            .bind(row.id)
            .update()
            .await?;
            if let Some(doc_id) = row.export_vault_document_id
                && let Some(path) = vault::erase_document_in(tx, row.firm_id, doc_id).await?
            {
                storage_paths.push(path);
            }
            Ok(())
        })
        .await?;
    }

    for path in storage_paths {
        let _ = vault::discard_object(&path).await;
    }

    let cutoff = retention::cutoff(today);
    let pseudonymized = db::transaction(async |tx| {
        let previous = enable_crm_erasure_in(tx).await?;
        let count = tx
            .query(
                "UPDATE data_subject_requests
                 SET contact_id = NULL,
                     identity_verification_method_encrypted = NULL,
                     decision_reason_encrypted = NULL,
                     response_text_encrypted = NULL,
                     pseudonymized_at = COALESCE(pseudonymized_at, now()),
                     updated_at = now()
                 WHERE pseudonymized_at IS NULL
                   AND status IN ('atendida', 'negada_parcial', 'negada', 'cancelada')
                   AND (created_at AT TIME ZONE 'America/Sao_Paulo')::date < $1",
            )
            .bind(cutoff)
            .update()
            .await?;

        tx.query(
            "UPDATE data_subject_request_events e
             SET summary_encrypted = NULL
             FROM data_subject_requests r
             WHERE e.firm_id = r.firm_id AND e.request_id = r.id
               AND r.pseudonymized_at IS NOT NULL
               AND e.summary_encrypted IS NOT NULL",
        )
        .update()
        .await?;

        restore_crm_erasure_in(tx, &previous).await?;
        Ok(count)
    })
    .await?;

    Ok(pseudonymized)
}
