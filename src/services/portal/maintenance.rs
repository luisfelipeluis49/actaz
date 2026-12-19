use crate::jobs::DeliverMailOutbox;
use crate::mail::PortalDocumentRequestMail;
use crate::models::{Contact, DocumentRequirement, Firm, PortalAccess, PortalAuditLog, PortalSession};
use crate::services::mail_outbox::{self, CATEGORY_PORTAL_DOCUMENT_REQUEST, NewOutboxMail};
use crate::services::retention::{self, with_erasure};
use laravel::crypt::{self, Encrypted};
use laravel::db;
use laravel::queue;
use laravel::time::ToSpan;

use super::normalize_email;

fn build_document_request_outbox(firm: &Firm, contact: &Contact, email: String, portal_url: &str) -> NewOutboxMail {
    let mail_msg = PortalDocumentRequestMail {
        firm_name: firm.name.clone(),
        contact_name: contact.name.clone(),
        portal_url: portal_url.to_string(),
    };
    NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: email,
        subject: mail_msg.subject(),
        text_body: mail_msg.text_body(),
        category: CATEGORY_PORTAL_DOCUMENT_REQUEST.to_string(),
        dedupe_key: None,
    }
}

pub async fn notify_document_request(
    firm: &Firm,
    contact: &Contact,
    requirement: &mut DocumentRequirement,
    portal_url: &str,
) -> laravel::Result<()> {
    let Some(email) = contact.email.as_deref().map(normalize_email).filter(|e| !e.is_empty()) else {
        return Ok(());
    };
    let Some(access) = PortalAccess::find_for_contact(firm.id, contact.id).await? else {
        return Ok(());
    };
    if !access.is_login_allowed() {
        return Ok(());
    }

    let outbox_mail = build_document_request_outbox(firm, contact, email, portal_url);
    let now = laravel::now().timestamp();
    let (req_id, firm_id) = (requirement.id, firm.id);
    let inserted = db::transaction(async |tx| {
        tx.query(
            "UPDATE document_requirements SET portal_notified_at = $1, updated_at = $1 WHERE firm_id = $2 AND id = $3",
        )
        .bind(now)
        .bind(firm_id)
        .bind(req_id)
        .update()
        .await?;
        mail_outbox::enqueue_in_tx(tx, outbox_mail).await
    })
    .await?;

    requirement.portal_notified_at = Some(now);
    if inserted.is_some() {
        let _ = queue::dispatch(DeliverMailOutbox::default()).await;
    }
    Ok(())
}

/// Daily retention sweep: cleans up expired/consumed tokens, expired/revoked sessions, and 5-year-old audit logs.
pub async fn sweep_expired() -> laravel::Result<(u64, u64, u64)> {
    let token_cutoff = laravel::now().timestamp() - 24.hours();
    let tokens_deleted = db::query!(
        "DELETE FROM portal_login_tokens
         WHERE expires_at < {token_cutoff} OR (consumed_at IS NOT NULL AND consumed_at < {token_cutoff})"
    )
    .delete()
    .await?;

    let sessions_deleted = db::query!(
        "DELETE FROM portal_sessions
         WHERE expires_at < {token_cutoff} OR (revoked_at IS NOT NULL AND revoked_at < {token_cutoff})"
    )
    .delete()
    .await?;

    let today = retention::today()?;
    let audit_cutoff = retention::cutoff(today);
    let audits_deleted = with_erasure(async || {
        db::query!(
            "DELETE FROM portal_audit_logs
             WHERE (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {audit_cutoff}"
        )
        .delete()
        .await
    })
    .await?;

    Ok((tokens_deleted, sessions_deleted, audits_deleted))
}

/// Scrubs/deletes portal data during CRM contact erasure or anonymization (under `actaz.crm_erasure = 'on'`).
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    erase_completely: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE portal_sessions SET revoked_at = COALESCE(revoked_at, {now}),
         ip_address_encrypted = NULL, user_agent_encrypted = NULL, updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    db::query!("DELETE FROM portal_login_tokens WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM portal_accesses WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;

    scrub_audit_logs_for_contact(firm_id, contact_id, erase_completely).await?;

    let encrypted_placeholder = crypt::encrypt_string(placeholder)?;
    scrub_requirement_texts(firm_id, contact_id, encrypted_placeholder).await
}

async fn scrub_audit_logs_for_contact(firm_id: i64, contact_id: i64, erase_completely: bool) -> laravel::Result<()> {
    if erase_completely {
        db::query!("DELETE FROM portal_audit_logs WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .delete()
            .await?;
    } else {
        db::query!(
            "UPDATE portal_audit_logs SET ip_address_encrypted = NULL, user_agent_encrypted = NULL
             WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

async fn scrub_requirement_texts(firm_id: i64, contact_id: i64, encrypted_placeholder: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE document_requirements
         SET portal_requested = false,
             portal_instruction_encrypted = CASE WHEN portal_instruction_encrypted IS NOT NULL THEN {encrypted_placeholder} ELSE NULL END,
             portal_client_message_encrypted = CASE WHEN portal_client_message_encrypted IS NOT NULL THEN {encrypted_placeholder} ELSE NULL END
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct EncRow {
    id: i64,
    firm_id: i64,
    val: Option<Encrypted<String>>,
}

/// Re-wraps encrypted portal columns after `APP_KEY` rotation (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = rotate_portal_sessions().await?;
    rotated += rotate_portal_audit_logs().await?;
    rotated += rotate_legal_case_summaries().await?;
    rotated += rotate_publication_summaries().await?;
    rotated += rotate_document_requirement_texts().await?;
    Ok(rotated)
}

async fn rotate_portal_sessions() -> laravel::Result<u64> {
    let mut rotated = 0_u64;

    let mut sessions = PortalSession::query().get().await?;
    for s in &mut sessions {
        let stale_ip = s
            .ip_address_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key);
        let stale_ua = s
            .user_agent_encrypted
            .as_ref()
            .is_some_and(Encrypted::uses_previous_key);
        if !stale_ip && !stale_ua {
            continue;
        }
        let next_ip = s
            .ip_address_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        let next_ua = s
            .user_agent_encrypted
            .as_deref()
            .map(|v| crypt::encrypt_string(v))
            .transpose()?;
        db::query!(
            "UPDATE portal_sessions SET ip_address_encrypted = {next_ip}, user_agent_encrypted = {next_ua}
             WHERE firm_id = {s.firm_id} AND id = {s.id}"
        )
        .update()
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_portal_audit_logs() -> laravel::Result<u64> {
    let audit_rows = db::transaction(async |tx| {
        let previous: String = tx
            .query("SELECT COALESCE(current_setting('actaz.portal_key_rotation', true), '')")
            .scalar()
            .await?
            .unwrap_or_default();
        tx.query("SELECT set_config('actaz.portal_key_rotation', 'on', true)")
            .select_one()
            .await?;
        let mut count = 0_u64;
        let logs = PortalAuditLog::query().get().await?;
        for l in logs {
            let stale_ip = l.ip_address_encrypted.as_ref().is_some_and(Encrypted::uses_previous_key);
            let stale_ua = l.user_agent_encrypted.as_ref().is_some_and(Encrypted::uses_previous_key);
            if !stale_ip && !stale_ua {
                continue;
            }
            let next_ip = l.ip_address_encrypted.as_deref().map(|v| crypt::encrypt_string(v)).transpose()?;
            let next_ua = l.user_agent_encrypted.as_deref().map(|v| crypt::encrypt_string(v)).transpose()?;
            tx.query("UPDATE portal_audit_logs SET ip_address_encrypted = $1, user_agent_encrypted = $2 WHERE firm_id = $3 AND id = $4")
                .bind(next_ip)
                .bind(next_ua)
                .bind(l.firm_id)
                .bind(l.id)
                .update()
                .await?;
            count += 1;
        }
        tx.query("SELECT set_config('actaz.portal_key_rotation', $1, true)")
            .bind(previous)
            .select_one()
            .await?;
        Ok::<_, laravel::Error>(count)
    })
    .await?;
    Ok(audit_rows)
}

async fn rotate_legal_case_summaries() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for r in db::query!("SELECT id, firm_id, portal_status_summary_encrypted AS val FROM legal_cases WHERE portal_status_summary_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE legal_cases SET portal_status_summary_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }
    Ok(rotated)
}

async fn rotate_publication_summaries() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for r in db::query!("SELECT id, firm_id, portal_summary_encrypted AS val FROM publications WHERE portal_summary_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE publications SET portal_summary_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_summary_draft_encrypted AS val FROM publications WHERE portal_summary_draft_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE publications SET portal_summary_draft_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }
    Ok(rotated)
}

async fn rotate_document_requirement_texts() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    for r in db::query!("SELECT id, firm_id, portal_instruction_encrypted AS val FROM document_requirements WHERE portal_instruction_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE document_requirements SET portal_instruction_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }

    for r in db::query!("SELECT id, firm_id, portal_client_message_encrypted AS val FROM document_requirements WHERE portal_client_message_encrypted IS NOT NULL")
        .select_as::<EncRow>()
        .await?
    {
        if let Some(enc) = r.val
            && enc.uses_previous_key()
        {
            let next = crypt::encrypt_string(enc.as_str())?;
            db::query!("UPDATE document_requirements SET portal_client_message_encrypted = {next} WHERE firm_id = {r.firm_id} AND id = {r.id}")
                .update()
                .await?;
            rotated += 1;
        }
    }
    Ok(rotated)
}
