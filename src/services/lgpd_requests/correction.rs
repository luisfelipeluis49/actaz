use laravel::db::{self, Transaction};
use laravel::model::create;
use laravel::time::ZonedDateTime;
use laravel::time::civil::Date;

use super::{RequestAction, find_for_firm, record_event_in, revision_conflict};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{Contact, DataSubjectRequest, Task, record_activity};
use crate::services::{channel_capture, crm_funnel, portal};

/// Contact fields a correction writes; `None` keeps the stored value.
struct ContactChange {
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

/// Per-action wording and the request type an action accepts.
struct ActionRules {
    request_type: &'static str,
    wrong_type_message: &'static str,
    pending_message: &'static str,
    terminal_message: &'static str,
}

const CORRECTION_RULES: ActionRules = ActionRules {
    request_type: "correcao",
    wrong_type_message: "Esta solicitação não é de correção.",
    pending_message: "Verifique a identidade do titular antes de registrar a correção.",
    terminal_message: "Esta solicitação já foi encerrada e não pode receber correção.",
};

const CONSENT_REVOCATION_RULES: ActionRules = ActionRules {
    request_type: "revogacao_consentimento",
    wrong_type_message: "Esta solicitação não é de revogação de consentimento.",
    pending_message: "Verifique a identidade do titular antes de revogar os consentimentos.",
    terminal_message: "Esta solicitação já foi encerrada e não pode executar revogação.",
};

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
    let req = load_actionable(firm_id, request_id, expected_revision, &CORRECTION_RULES).await?;

    let contact_id = req.contact_id.ok_or_else(|| laravel::abort(404))?;
    load_active_contact(firm_id, contact_id).await?;

    let task = create_correction_task(firm_id, request_id, actor_user_id, note, req.due_on).await?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);

    db::transaction(async |tx| {
        correct_contact_in(tx, (firm_id, contact_id), actor_user_id, [name, email, phone]).await?;
        mark_correction_applied_in(tx, &action, task.id, &req.status).await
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
    let req = load_actionable(firm_id, request_id, expected_revision, &CONSENT_REVOCATION_RULES).await?;

    let contact_id = req.contact_id.ok_or_else(|| laravel::abort(404))?;
    let now = laravel::now();
    let has_proceedings = crm_funnel::has_proceedings_ground(firm_id, contact_id).await?;
    let active_grants = load_active_grants(firm_id, contact_id).await?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);

    Box::pin(db::transaction(async |tx| {
        revoke_consents_in(
            tx,
            &action,
            contact_id,
            &now,
            has_proceedings,
            active_grants,
            &req.status,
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

/// Loads the request and rejects it when the type is wrong, identity is pending, it is closed,
/// or it was changed by someone else since the actor loaded it.
async fn load_actionable(
    firm_id: i64,
    request_id: i64,
    expected_revision: i64,
    rules: &ActionRules,
) -> laravel::Result<DataSubjectRequest> {
    let req = find_for_firm(firm_id, request_id).await?;
    if req.request_type != rules.request_type {
        return Err(laravel::abort_with(422, rules.wrong_type_message));
    }
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(422, rules.pending_message));
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(422, rules.terminal_message));
    }
    if req.revision != expected_revision {
        return Err(revision_conflict());
    }
    Ok(req)
}

fn non_empty_trimmed(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

async fn load_active_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn load_active_grants(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ContactConsent>> {
    let grants = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::status.eq("active"),
        )
        .order_by(ContactConsent::id.desc())
        .get()
        .await?;
    Ok(grants)
}

/// Submitted values win over stored ones when non-empty; blank or missing input keeps the stored value.
fn contact_change([name, email, phone]: [Option<&str>; 3], contact: &Contact) -> ContactChange {
    ContactChange {
        name: non_empty_trimmed(name).unwrap_or_else(|| contact.name.clone()),
        email: non_empty_trimmed(email).or(contact.email.clone()),
        phone: non_empty_trimmed(phone).or(contact.phone.clone()),
    }
}

async fn create_correction_task(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    note: &str,
    due_on: Date,
) -> laravel::Result<Task> {
    let task = create!(Task {
        firm_id,
        area: "adm".to_string(),
        title: format!("Correção de dados (LGPD) — solicitação #{request_id}"),
        description: Some(note.trim().to_string()).filter(|s| !s.is_empty()),
        status: "done".to_string(),
        due_on: Some(due_on),
        created_by_id: Some(actor_user_id),
        completed_at: Some(laravel::now()),
    })
    .await?;
    Ok(task)
}

/// Writes the submitted `[name, email, phone]` over what the contact has now. An address that changes ends the portal
/// logins and sessions of the old one: it may belong to somebody else.
async fn correct_contact_in(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    actor_user_id: i64,
    submitted: [Option<&str>; 3],
) -> laravel::Result<()> {
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?;
    let contact = load_active_contact(firm_id, contact_id).await?;
    let changes = contact_change(submitted, &contact);
    update_contact_fields_in(tx, firm_id, contact_id, &changes).await?;
    if changes.email != contact.email {
        portal::end_access_of_old_email_tx(tx, firm_id, contact_id).await?;
    }
    if changes.phone != contact.phone {
        // As the form of the client logs it: a number that staff confirmed for this contact counts no more.
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "contact.updated",
            Some("Contact"),
            Some(contact_id),
            serde_json::json!({ "fields": ["phone"] }),
        )
        .await?;
    }
    Ok(())
}

async fn update_contact_fields_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    changes: &ContactChange,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE contacts
         SET name = $3, email = $4, phone = $5, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(&changes.name)
    .bind(&changes.email)
    .bind(&changes.phone)
    .update()
    .await?;
    crate::services::contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await?;
    Ok(())
}

async fn mark_correction_applied_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    task_id: i64,
    from_status: &str,
) -> laravel::Result<()> {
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
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(task_id)
        .bind(action.actor_user_id)
        .update()
        .await?;

    if updated != 1 {
        return Err(revision_conflict());
    }
    record_staff_event_in(
        tx,
        action,
        "correction_recorded",
        from_status,
        "Correção aplicada ao contato e tarefa registrada.",
    )
    .await
}

/// Revokes every active grant (WhatsApp is mirrored once up front), then closes the request.
async fn revoke_consents_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    contact_id: i64,
    now: &ZonedDateTime,
    has_proceedings: bool,
    active_grants: Vec<ContactConsent>,
    from_status: &str,
) -> laravel::Result<()> {
    channel_capture::mirror_whatsapp_opt_out_tx(
        tx,
        action.firm_id,
        contact_id,
        "staff",
        Some(action.actor_user_id),
        now.timestamp(),
    )
    .await?;

    for grant in active_grants {
        revoke_grant_in(tx, action, contact_id, now, has_proceedings, &grant).await?;
    }
    close_consent_request_in(tx, action, from_status).await
}

async fn close_consent_request_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    from_status: &str,
) -> laravel::Result<()> {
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
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(action.actor_user_id)
        .update()
        .await?;

    if updated != 1 {
        return Err(revision_conflict());
    }
    record_staff_event_in(
        tx,
        action,
        "consent_revoked",
        from_status,
        "Consentimentos revogados entre todos os canais.",
    )
    .await
}

async fn record_staff_event_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    event_type: &str,
    from_status: &str,
    summary: &str,
) -> laravel::Result<()> {
    record_event_in(
        tx,
        action.firm_id,
        action.request_id,
        Some(action.actor_user_id),
        "staff",
        event_type,
        Some(from_status),
        Some("atendida"),
        Some(summary),
    )
    .await
}

async fn revoke_grant_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    contact_id: i64,
    now: &ZonedDateTime,
    has_proceedings: bool,
    grant: &ContactConsent,
) -> laravel::Result<()> {
    if grant.purpose == ConsentPurpose::WhatsappMessaging.key() {
        return Ok(()); // Already mirrored above.
    }
    let disposition = retention_disposition(&grant.purpose, has_proceedings);
    insert_revoked_copy_in(tx, action, contact_id, now, grant, disposition).await?;

    if disposition == Some("cleared") {
        clear_contact_triage_in(tx, action.firm_id, contact_id, now).await?;
    }
    Ok(())
}

fn retention_disposition(purpose: &str, has_proceedings: bool) -> Option<&'static str> {
    if purpose == ConsentPurpose::ServiceSensitiveData.key() {
        Some(if has_proceedings {
            "retained_art_11_ii_d"
        } else {
            "cleared"
        })
    } else {
        None
    }
}

async fn insert_revoked_copy_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    contact_id: i64,
    now: &ZonedDateTime,
    grant: &ContactConsent,
    disposition: Option<&str>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO contact_consents
         (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
          recorded_at, channel, recorded_by_id, revoked_at, grant_id, disposition)
         VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, 'staff', $8, $7, $9, $10)",
    )
    .bind(action.firm_id)
    .bind(contact_id)
    .bind(&grant.purpose)
    .bind(&grant.authorized_address)
    .bind(&grant.text_version)
    .bind(&grant.text_hash)
    .bind(now.timestamp())
    .bind(action.actor_user_id)
    .bind(grant.id)
    .bind(disposition)
    .insert()
    .await?;
    Ok(())
}

async fn clear_contact_triage_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: &ZonedDateTime,
) -> laravel::Result<()> {
    tx.query("UPDATE contacts SET subject = NULL, description = NULL, updated_at = $1 WHERE firm_id = $2 AND id = $3")
        .bind(now.clone())
        .bind(firm_id)
        .bind(contact_id)
        .update()
        .await?;
    Ok(())
}
