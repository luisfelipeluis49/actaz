use laravel::db;
use laravel::model::create;

use super::{find_for_firm, record_event_in};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{Contact, DataSubjectRequest, Task, record_activity};
use crate::services::{channel_capture, crm_funnel};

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
