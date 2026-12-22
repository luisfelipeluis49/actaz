//! Atomic e-mail enqueue via `mail_outbox::enqueue_in_tx` and pre-delivery cancellation gate (#437).

use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::json;

use crate::services::mail_outbox::{self, CATEGORY_COLLECTION_REMINDER, NewOutboxMail};

use super::super::reminders::{build_email_content, is_within_send_window};
use super::{
    ClaimedOutbox, CollectionDeliveryReport, PrecheckOutcome, ValidatedRow, effective_timezone, load_and_validate_tx,
    local_time, mark_cancelled_tx, mark_failed_tx, next_window_timestamp_tx,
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
        mark_failed_tx(tx, row.firm_id, row.outbox_id, "contato_sem_canal", now).await?;
        report.failed += 1;
        return Ok(());
    };
    let (subject, body) = build_email_content(
        row.title_id,
        row.due_on,
        row.outstanding_cents,
        &row.firm_name,
        row.firm_phone.as_deref(),
    );
    let dedupe_key = format!("collection_outbox:{}", row.outbox_id);
    let mail_id = mail_outbox::enqueue_in_tx(
        tx,
        NewOutboxMail {
            firm_id: row.firm_id,
            recipient_user_id: None,
            recipient_email: email.to_string(),
            subject: subject.clone(),
            text_body: body.clone(),
            category: CATEGORY_COLLECTION_REMINDER.to_string(),
            dedupe_key: Some(dedupe_key),
        },
    )
    .await?;
    let mail_id = match mail_id {
        Some(id) => Some(id),
        None => find_existing_mail_id_tx(tx, row.firm_id, row.outbox_id).await?,
    };
    mark_enqueued_tx(tx, row, mail_id, &subject, &body, now).await?;
    report.email_enqueued += 1;
    Ok(())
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
) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_outbox
         SET status = 'enfileirado',
             mail_outbox_id = COALESCE($3, mail_outbox_id),
             subject = $4,
             body = $5,
             snapshot_due_on = $6,
             snapshot_outstanding_cents = $7,
             claimed_at = NULL,
             failure_reason = NULL,
             updated_at = $8
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(row.firm_id)
    .bind(row.outbox_id)
    .bind(mail_id)
    .bind(subject)
    .bind(body)
    .bind(row.due_on)
    .bind(row.outstanding_cents)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

#[derive(FromRow)]
struct LinkedMailCheck {
    outbox_id: i64,
    outbox_status: String,
    contact_id: i64,
    snapshot_due_on: Option<Date>,
    snapshot_outstanding_cents: Option<i64>,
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

/// Re-checks the receivable, contact, and firm switch right before `mail_outbox` sends a collection e-mail.
pub async fn verify_collection_mail_for_delivery(
    firm_id: i64,
    mail_outbox_id: i64,
) -> laravel::Result<CollectionMailGate> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        let Some(row) = load_linked_mail_tx(tx, firm_id, mail_outbox_id).await? else {
            cancel_mail_processing_tx(tx, firm_id, mail_outbox_id, now).await?;
            return Ok(CollectionMailGate::Cancelled);
        };
        if let Some(reason) = mail_invalidation_reason(&row) {
            cancel_mail_and_outbox_tx(tx, firm_id, mail_outbox_id, row.outbox_id, reason, now).await?;
            return Ok(CollectionMailGate::Cancelled);
        }
        let tz = effective_timezone(row.contact_timezone.as_deref());
        let local = local_time(now, tz)?;
        if !is_within_send_window(&local) {
            let next_at = next_window_timestamp_tx(tx, &local, tz).await?;
            return Ok(CollectionMailGate::DeferUntil(next_at));
        }
        Ok(CollectionMailGate::Proceed)
    })
    .await
}

async fn load_linked_mail_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
) -> laravel::Result<Option<LinkedMailCheck>> {
    tx.query(
        "SELECT o.id AS outbox_id, o.status AS outbox_status, o.contact_id,
                o.snapshot_due_on, o.snapshot_outstanding_cents,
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

fn mail_invalidation_reason(row: &LinkedMailCheck) -> Option<&'static str> {
    if row.outbox_status != "enfileirado" {
        return Some("cancelado");
    }
    if row.title_status == "quitado" || row.outstanding_cents <= 0 {
        return Some("titulo_quitado");
    }
    if row.title_status == "cancelado" || !matches!(row.title_status.as_str(), "aberto" | "parcial") {
        return Some("titulo_cancelado");
    }
    if row.snapshot_due_on.is_some_and(|saved| saved != row.due_on) {
        return Some("vencimento_alterado");
    }
    if row
        .snapshot_outstanding_cents
        .is_some_and(|saved| saved != row.outstanding_cents)
    {
        return Some("saldo_alterado");
    }
    if row.linked_contact_id != Some(row.contact_id)
        || row.contact_anonymized
        || row.contact_type.as_deref() != Some("client")
        || row.contact_email.as_deref().is_none_or(|e| e.trim().is_empty())
    {
        return Some("contato_removido");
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
    outbox_id: i64,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    cancel_mail_processing_tx(tx, firm_id, mail_outbox_id, now).await?;
    if reason != "cancelado" {
        mark_cancelled_tx(tx, firm_id, outbox_id, reason, now).await?;
    }
    Ok(())
}

async fn cancel_mail_processing_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE mail_outbox
         SET status = 'cancelled', updated_at = $3
         WHERE firm_id = $1 AND id = $2 AND status IN ('pending', 'processing')",
    )
    .bind(firm_id)
    .bind(mail_outbox_id)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

/// Marks the linked `collection_outbox` row sent after `mail_outbox` delivered the e-mail, with IDs-only audit.
pub async fn mark_email_outbox_sent(firm_id: i64, mail_outbox_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let updated = db::query!(
        "UPDATE collection_outbox
         SET status = 'enviado',
             sent_at = {now},
             failure_reason = NULL,
             claimed_at = NULL,
             updated_at = {now}
         WHERE firm_id = {firm_id} AND mail_outbox_id = {mail_outbox_id} AND status = 'enfileirado'
         RETURNING id, title_id"
    )
    .select_one_as::<(i64, i64)>()
    .await?;
    if let Some((outbox_id, title_id)) = updated {
        let meta = json!({"outbox_id": outbox_id, "channel": "email"});
        db::query!(
            "INSERT INTO activity_log(firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
             VALUES({firm_id}, NULL, 'finance.collection_outbox.sent', 'FinanceTitle', {title_id}, {meta}, {now})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// Marks the linked `collection_outbox` row failed when `mail_outbox` exhausted all retries.
pub async fn mark_email_outbox_failed(firm_id: i64, mail_outbox_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE collection_outbox
         SET status = 'falhou',
             failure_reason = 'tentativas_esgotadas',
             claimed_at = NULL,
             updated_at = {now}
         WHERE firm_id = {firm_id} AND mail_outbox_id = {mail_outbox_id} AND status = 'enfileirado'"
    )
    .update()
    .await?;
    Ok(())
}
