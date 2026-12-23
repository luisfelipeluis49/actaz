//! Atomic e-mail enqueue via `mail_outbox::enqueue_in_tx` and pre-delivery cancellation gate (#437).
//! E-mail delivery through `mail_outbox` is at-least-once: if a worker crashes after the SMTP provider
//! accepts the message and before the commit transaction records `sent`/`enviado`, stale-claim recovery
//! may resend once.

use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::json;

use crate::services::mail_outbox::{self, CATEGORY_COLLECTION_REMINDER, NewOutboxMail};

use super::super::reminders::{CONTRIBUTIONS_NOT_CALCULATED_REMINDER, build_email_content};
use super::super::window::{
    effective_timezone, is_backlog_expired, is_within_send_window, local_time, next_window_timestamp,
};
use super::{
    ClaimedOutbox, CollectionDeliveryReport, PrecheckOutcome, ValidatedRow, load_and_validate_tx,
    mark_failed_claimed_tx,
};

pub enum CollectionMailGate {
    Proceed,
    DeferUntil(Timestamp),
    Cancelled,
}

pub(super) async fn process_claimed(
    claimed: &ClaimedOutbox,
    now: Timestamp,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    db::transaction(async |tx| match load_and_validate_tx(tx, claimed, now).await? {
        PrecheckOutcome::Ready(row) => enqueue_email_tx(tx, &row, now, report).await,
        PrecheckOutcome::Deferred => {
            report.deferred += 1;
            Ok(())
        }
        PrecheckOutcome::Cancelled => {
            report.cancelled += 1;
            Ok(())
        }
        PrecheckOutcome::Released => Ok(()),
    })
    .await
}

async fn enqueue_email_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
    now: Timestamp,
    report: &mut CollectionDeliveryReport,
) -> laravel::Result<()> {
    let Some(email) = row.contact_email.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        mark_failed_claimed_tx(
            tx,
            row.firm_id,
            row.outbox_id,
            &row.claim_token,
            "contato_sem_canal",
            now,
        )
        .await?;
        report.failed += 1;
        return Ok(());
    };
    let (subject, mut body) = build_email_content(
        row.title_id,
        row.due_on,
        row.outstanding_cents,
        &row.firm_name,
        row.firm_phone.as_deref(),
    );
    if row.contributions_not_calculated {
        body.push('\n');
        body.push_str(CONTRIBUTIONS_NOT_CALCULATED_REMINDER);
    }
    let mail_id = enqueue_or_find_mail_id_tx(tx, row, email, &subject, &body).await?;
    if mark_enqueued_tx(tx, row, mail_id, &subject, &body, now).await? > 0 {
        report.email_enqueued += 1;
    }
    Ok(())
}

async fn enqueue_or_find_mail_id_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
    email: &str,
    subject: &str,
    body: &str,
) -> laravel::Result<Option<i64>> {
    let dedupe_key = format!("collection_outbox:{}", row.outbox_id);
    let mail_id = mail_outbox::enqueue_in_tx(
        tx,
        NewOutboxMail {
            firm_id: row.firm_id,
            recipient_user_id: None,
            recipient_email: email.to_string(),
            subject: subject.to_string(),
            text_body: body.to_string(),
            category: CATEGORY_COLLECTION_REMINDER.to_string(),
            dedupe_key: Some(dedupe_key),
        },
    )
    .await?;
    match mail_id {
        Some(id) => Ok(Some(id)),
        None => find_existing_mail_id_tx(tx, row.firm_id, row.outbox_id).await,
    }
}

async fn find_existing_mail_id_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    outbox_id: i64,
) -> laravel::Result<Option<i64>> {
    let dedupe_key = format!("collection_outbox:{outbox_id}");
    tx.query("SELECT id FROM mail_outbox WHERE firm_id = $1 AND dedupe_key = $2")
        .bind(firm_id)
        .bind(dedupe_key)
        .scalar::<i64>()
        .await
}

async fn mark_enqueued_tx(
    tx: &mut Transaction<'_>,
    row: &ValidatedRow,
    mail_id: Option<i64>,
    subject: &str,
    body: &str,
    now: Timestamp,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'enfileirado',
             mail_outbox_id = COALESCE($4, mail_outbox_id),
             subject = $5,
             body = $6,
             snapshot_due_on = $7,
             snapshot_outstanding_cents = $8,
             claimed_at = NULL,
             claim_token = NULL,
             failure_reason = NULL,
             updated_at = $9
         WHERE firm_id = $1 AND id = $2 AND status = 'processando' AND claim_token = $3",
    )
    .bind(row.firm_id)
    .bind(row.outbox_id)
    .bind(&row.claim_token)
    .bind(mail_id)
    .bind(subject)
    .bind(body)
    .bind(row.due_on)
    .bind(row.outstanding_cents)
    .bind(now)
    .update()
    .await
}

#[derive(FromRow)]
struct LinkedMailCheck {
    outbox_id: i64,
    outbox_status: String,
    contact_id: i64,
    snapshot_due_on: Option<Date>,
    snapshot_outstanding_cents: Option<i64>,
    scheduled_at: Timestamp,
    reminder_active: bool,
    reminder_timezone: String,
    auto_send: bool,
    title_status: String,
    due_on: Date,
    outstanding_cents: i64,
    linked_contact_id: Option<i64>,
    contact_type: Option<String>,
    contact_anonymized: bool,
    contact_email: Option<String>,
    contact_timezone: Option<String>,
}

/// Re-checks claim ownership, receivable, contact address, age limit, and firm switch right before `mail_outbox` sends.
pub async fn verify_collection_mail_for_delivery(
    firm_id: i64,
    mail_outbox_id: i64,
    mail_claim_token: &str,
    queued_recipient_email: &str,
) -> laravel::Result<CollectionMailGate> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        let Some(row) = load_linked_mail_tx(tx, firm_id, mail_outbox_id).await? else {
            cancel_mail_processing_tx(tx, firm_id, mail_outbox_id, mail_claim_token, now).await?;
            return Ok(CollectionMailGate::Cancelled);
        };
        if !mail_claim_owned_tx(tx, firm_id, mail_outbox_id, mail_claim_token).await? {
            return Ok(CollectionMailGate::Cancelled);
        }
        let tz = effective_timezone(row.contact_timezone.as_deref().or(Some(&row.reminder_timezone)));
        if let Some(reason) = mail_invalidation_reason(&row, queued_recipient_email, tz, now)? {
            cancel_mail_and_outbox_tx(
                tx,
                firm_id,
                mail_outbox_id,
                mail_claim_token,
                row.outbox_id,
                reason,
                now,
            )
            .await?;
            return Ok(CollectionMailGate::Cancelled);
        }
        let local = local_time(now, tz)?;
        if !is_within_send_window(&local) {
            let next_at = next_window_timestamp(&local, tz)?;
            return Ok(CollectionMailGate::DeferUntil(next_at));
        }
        Ok(CollectionMailGate::Proceed)
    })
    .await
}

async fn mail_claim_owned_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    claim_token: &str,
) -> laravel::Result<bool> {
    let owned = tx
        .query(
            "SELECT EXISTS(
                SELECT 1 FROM mail_outbox
                WHERE firm_id = $1 AND id = $2 AND status = 'processing' AND claim_token = $3
            )",
        )
        .bind(firm_id)
        .bind(mail_outbox_id)
        .bind(claim_token)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(owned)
}

async fn load_linked_mail_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
) -> laravel::Result<Option<LinkedMailCheck>> {
    tx.query(
        "SELECT o.id AS outbox_id, o.status AS outbox_status, o.contact_id,
                o.snapshot_due_on, o.snapshot_outstanding_cents,
                r.scheduled_at, r.active AS reminder_active, r.timezone AS reminder_timezone,
                f.collection_reminders_auto_send AS auto_send,
                t.status AS title_status, t.due_on,
                (t.amount_cents - COALESCE((
                    SELECT SUM(s.principal_cents) FROM finance_title_settlements s
                    WHERE s.firm_id = t.firm_id AND s.title_id = t.id AND s.reversed_by_entry_id IS NULL
                ), 0))::bigint AS outstanding_cents,
                l.contact_id AS linked_contact_id, c.contact_type,
                (c.anonymized_at IS NOT NULL) AS contact_anonymized,
                c.email AS contact_email, c.timezone AS contact_timezone
         FROM collection_outbox o
         JOIN collection_reminders r ON r.firm_id = o.firm_id AND r.id = o.reminder_id
         JOIN firms f ON f.id = o.firm_id
         JOIN finance_titles t ON t.firm_id = o.firm_id AND t.id = o.title_id
         LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
         LEFT JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
         WHERE o.firm_id = $1 AND o.mail_outbox_id = $2
         FOR UPDATE OF o",
    )
    .bind(firm_id)
    .bind(mail_outbox_id)
    .select_one_as::<LinkedMailCheck>()
    .await
}

fn mail_invalidation_reason(
    row: &LinkedMailCheck,
    queued_recipient_email: &str,
    tz: &str,
    now: Timestamp,
) -> laravel::Result<Option<&'static str>> {
    if row.outbox_status != "enfileirado" {
        return Ok(Some("cancelado"));
    }
    if row.title_status == "quitado" || row.outstanding_cents <= 0 {
        return Ok(Some("titulo_quitado"));
    }
    if row.title_status == "cancelado" || !matches!(row.title_status.as_str(), "aberto" | "parcial") {
        return Ok(Some("titulo_cancelado"));
    }
    if !row.reminder_active {
        return Ok(Some("agenda_substituida"));
    }
    if is_backlog_expired(row.scheduled_at, tz, now)? {
        return Ok(Some("backlog_expirado"));
    }
    if row.snapshot_due_on.is_some_and(|saved| saved != row.due_on) {
        return Ok(Some("vencimento_alterado"));
    }
    if row
        .snapshot_outstanding_cents
        .is_some_and(|saved| saved != row.outstanding_cents)
    {
        return Ok(Some("saldo_alterado"));
    }
    Ok(contact_and_switch_invalidation(row, queued_recipient_email))
}

fn contact_and_switch_invalidation(row: &LinkedMailCheck, queued_recipient_email: &str) -> Option<&'static str> {
    let current_email = row.contact_email.as_deref().map(str::trim).filter(|e| !e.is_empty());
    if row.linked_contact_id != Some(row.contact_id)
        || row.contact_anonymized
        || row.contact_type.as_deref() != Some("client")
        || current_email.is_none()
    {
        return Some("contato_removido");
    }
    if current_email.is_some_and(|email| !email.eq_ignore_ascii_case(queued_recipient_email.trim())) {
        return Some("destinatario_alterado");
    }
    if !row.auto_send {
        return Some("auto_envio_desativado");
    }
    None
}

async fn cancel_mail_and_outbox_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    mail_claim_token: &str,
    outbox_id: i64,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    if reason != "cancelado" {
        tx.query(
            "UPDATE collection_outbox
             SET status = 'cancelado', failure_reason = $3, claimed_at = NULL, claim_token = NULL, updated_at = $4
             WHERE firm_id = $1 AND id = $2 AND status = 'enfileirado'",
        )
        .bind(firm_id)
        .bind(outbox_id)
        .bind(reason)
        .bind(now)
        .update()
        .await?;
    }
    cancel_mail_processing_tx(tx, firm_id, mail_outbox_id, mail_claim_token, now).await?;
    Ok(())
}

async fn cancel_mail_processing_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    mail_claim_token: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE mail_outbox
         SET status = 'cancelled', claim_token = NULL, updated_at = $4
         WHERE firm_id = $1 AND id = $2
           AND (status = 'pending' OR (status = 'processing' AND claim_token = $3))",
    )
    .bind(firm_id)
    .bind(mail_outbox_id)
    .bind(mail_claim_token)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

/// Marks the linked `collection_outbox` row sent inside the same transaction as `mail_outbox`.
/// A row cancelled while the provider was already accepting the message is recorded as sent too: the
/// client received it, and the same offset must not be sent again.
pub async fn mark_email_outbox_sent_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE collection_outbox
             SET status = 'enviado',
                 sent_at = $3,
                 failure_reason = NULL,
                 claimed_at = NULL,
                 claim_token = NULL,
                 updated_at = $3
             WHERE firm_id = $1 AND mail_outbox_id = $2 AND status IN ('enfileirado', 'cancelado')
             RETURNING id, title_id",
        )
        .bind(firm_id)
        .bind(mail_outbox_id)
        .bind(now)
        .select_one_as::<(i64, i64)>()
        .await?;
    if let Some((outbox_id, title_id)) = updated {
        let meta = json!({"outbox_id": outbox_id, "channel": "email"});
        tx.query(
            "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
             VALUES($1, NULL, 'finance.collection_outbox.sent', 'FinanceTitle', $2, $3, $4)",
        )
        .bind(firm_id)
        .bind(title_id)
        .bind(meta)
        .bind(now)
        .insert()
        .await?;
    }
    Ok(())
}

/// Marks the linked `collection_outbox` row failed inside the same transaction as `mail_outbox`.
pub async fn mark_email_outbox_failed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'falhou',
             failure_reason = 'tentativas_esgotadas',
             claimed_at = NULL,
             claim_token = NULL,
             updated_at = $3
         WHERE firm_id = $1 AND mail_outbox_id = $2 AND status = 'enfileirado'",
    )
    .bind(firm_id)
    .bind(mail_outbox_id)
    .bind(now)
    .update()
    .await?;
    Ok(())
}
