use std::str::FromStr;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use super::delivery::{cancel_closed_titles_outbox, has_existing_delivery_for_offset_tx};
use super::reminders::{SweepReport, TitleContact, lock_firm_tx};
use super::window::{effective_timezone, is_backlog_expired};

#[derive(FromRow)]
struct TaskTarget {
    case_id: Option<i64>,
    assignee_id: Option<i64>,
    title_id: i64,
    firm_id: i64,
    due_on: String,
}

#[derive(FromRow)]
struct ReminderDue {
    id: i64,
    firm_id: i64,
}

pub async fn sweep(now: laravel::time::Timestamp) -> laravel::Result<SweepReport> {
    let today = now.in_tz("America/Sao_Paulo")?.date();
    let cancelled = cancel_closed_title_dispatches().await?;
    let due = db::query!(
        "SELECT r.id,r.firm_id FROM collection_reminders r
        JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
        WHERE r.active=true AND r.scheduled_at <= {now} AND t.status IN ('aberto','parcial') ORDER BY r.scheduled_at,r.id"
    )
    .select_as::<ReminderDue>()
    .await?;
    let mut report = SweepReport {
        cancelled: cancelled as u32,
        ..SweepReport::default()
    };
    for reminder in due {
        let inserted = db::transaction(async |tx| queue_reminder_tx(tx, &reminder, now).await).await?;
        report.queued += u32::from(inserted);
    }
    let targets = db::query!("SELECT t.id AS title_id,t.firm_id,l.legal_case_id AS case_id,t.due_on::text AS due_on,
        COALESCE((SELECT fu.user_id FROM firm_user fu WHERE fu.firm_id=t.firm_id AND fu.user_id=lc.responsible_user_id
            AND fu.active=true AND fu.status='ativo' AND fu.removed_at IS NULL LIMIT 1),admin_member.user_id) AS assignee_id
        FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
        LEFT JOIN LATERAL (SELECT fu.user_id FROM firm_user fu JOIN profiles p ON p.id=fu.profile_id
            WHERE fu.firm_id=t.firm_id AND fu.active=true AND p.name='Administrator' ORDER BY fu.id LIMIT 1) admin_member ON true
        LEFT JOIN finance_title_charges ch ON ch.firm_id=t.firm_id AND ch.title_id=t.id
        WHERE t.kind='receber' AND t.status='aberto' AND t.due_on + 30 <= {today}::date
          AND COALESCE(ch.collection_task_created_at IS NULL,true)")
        .select_as::<TaskTarget>().await?;
    for target in targets {
        let created = db::transaction(async |tx| create_collection_task_tx(tx, &target, today).await).await?;
        if created {
            report.tasks_created += 1;
        }
    }
    Ok(report)
}

/// Cancels pending dispatches (and linked `mail_outbox` rows) and deactivates reminders of closed titles.
async fn cancel_closed_title_dispatches() -> laravel::Result<u64> {
    let cancelled = cancel_closed_titles_outbox().await?;
    db::query!(
        "UPDATE collection_reminders r SET active=false FROM finance_titles t
        WHERE r.firm_id=t.firm_id AND r.title_id=t.id AND t.status IN ('quitado','cancelado') AND r.active=true"
    )
    .update()
    .await?;
    Ok(cancelled)
}

/// Queues one due reminder for dispatch, or marks it as having no recipient. Returns whether it was queued.
async fn queue_reminder_tx(tx: &mut Transaction<'_>, reminder: &ReminderDue, now: Timestamp) -> laravel::Result<bool> {
    lock_firm_tx(tx, reminder.firm_id).await?;
    let Some(row) = load_due_reminder_tx(tx, reminder).await? else {
        return Ok(false);
    };
    if !matches!(row.title_status.as_str(), "aberto" | "parcial") || (row.channel == "whatsapp" && row.offset_days > 0)
    {
        return Ok(false);
    }
    if deactivate_if_already_sent_tx(tx, reminder, &row).await? {
        return Ok(false);
    }
    let Some(contact_id) = row
        .contact
        .contact_id
        .filter(|_| row.contact.has_recipient(&row.channel))
    else {
        tx.query("UPDATE collection_reminders SET status='sem_destinatario' WHERE firm_id=$1 AND id=$2")
            .bind(reminder.firm_id)
            .bind(reminder.id)
            .update()
            .await?;
        return Ok(false);
    };
    let tz = effective_timezone(row.contact_timezone.as_deref().or(Some(&row.reminder_timezone)));
    let expired = is_backlog_expired(row.scheduled_at, tz, now)?;
    let inserted = enqueue_outbox_tx(tx, reminder, row.title_id, contact_id, now, expired).await?;
    if inserted {
        tx.query("UPDATE collection_reminders SET status='enfileirada' WHERE firm_id=$1 AND id=$2")
            .bind(reminder.firm_id)
            .bind(reminder.id)
            .update()
            .await?;
    }
    Ok(inserted && !expired)
}

async fn deactivate_if_already_sent_tx(
    tx: &mut Transaction<'_>,
    reminder: &ReminderDue,
    row: &DueReminderRow,
) -> laravel::Result<bool> {
    let already_sent = has_existing_delivery_for_offset_tx(
        tx,
        reminder.firm_id,
        row.title_id,
        &row.channel,
        row.offset_days,
        row.due_on,
        None,
    )
    .await?;
    if already_sent {
        tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND id=$2")
            .bind(reminder.firm_id)
            .bind(reminder.id)
            .update()
            .await?;
    }
    Ok(already_sent)
}

/// A due reminder joined to its title and the title's client contact.
struct DueReminderRow {
    title_id: i64,
    title_status: String,
    due_on: Date,
    channel: String,
    offset_days: i16,
    scheduled_at: Timestamp,
    reminder_timezone: String,
    contact_timezone: Option<String>,
    contact: TitleContact,
}

#[derive(FromRow)]
struct RawDueReminder {
    title_id: i64,
    title_status: String,
    due_on: Date,
    channel: String,
    offset_days: i16,
    scheduled_at: Timestamp,
    reminder_timezone: String,
    contact_id: Option<i64>,
    contact_type: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    contact_timezone: Option<String>,
}

/// Locks and loads the reminder with its title and contact; `None` when it is no longer active.
async fn load_due_reminder_tx(
    tx: &mut Transaction<'_>,
    reminder: &ReminderDue,
) -> laravel::Result<Option<DueReminderRow>> {
    let loaded = tx
        .query(
            "SELECT t.id AS title_id, t.status AS title_status, t.due_on, r.channel, r.offset_days,
                    r.scheduled_at, r.timezone AS reminder_timezone,
                    l.contact_id, c.contact_type, c.email, c.phone, c.timezone AS contact_timezone
                FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
                LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE r.firm_id=$1 AND r.id=$2 AND r.active=true FOR UPDATE OF t,r",
        )
        .bind(reminder.firm_id)
        .bind(reminder.id)
        .select_one_as::<RawDueReminder>()
        .await?;
    Ok(loaded.map(|r| DueReminderRow {
        title_id: r.title_id,
        title_status: r.title_status,
        due_on: r.due_on,
        channel: r.channel,
        offset_days: r.offset_days,
        scheduled_at: r.scheduled_at,
        reminder_timezone: r.reminder_timezone,
        contact_timezone: r.contact_timezone,
        contact: TitleContact {
            contact_id: r.contact_id,
            kind: r.contact_type,
            email: r.email,
            phone: r.phone,
        },
    }))
}

const INSERT_OUTBOX_SQL: &str = "INSERT INTO collection_outbox(firm_id,reminder_id,title_id,contact_id,channel,subject,body,status,failure_reason,snapshot_due_on,snapshot_outstanding_cents,next_attempt_at,created_at,updated_at)
    SELECT r.firm_id,r.id,t.id,$4,r.channel,
    'Honorários advocatícios — Fatura/Título nº ' || t.id::text || ' — Ref. ' || to_char(t.due_on,'MM/YYYY'),
    'Honorários advocatícios. Título nº ' || t.id::text || '. Valor: R$ ' ||
        ((balance.outstanding_cents / 100)::text || ',' || lpad((balance.outstanding_cents % 100)::text,2,'0')) ||
        ', vencimento em ' || to_char(t.due_on,'DD/MM/YYYY') || '.' ||
        CASE WHEN EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL)
             THEN E'\nObservação: a retenção de PIS, COFINS e CSLL não está calculada na fatura. Se aplicável ao pagamento, o valor líquido será menor.'
             ELSE '' END ||
        E'\n' || f.name || ' — ' || COALESCE(f.phone,''),
    $6,$7,t.due_on,balance.outstanding_cents,$5,$5,$5
    FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
    JOIN firms f ON f.id=t.firm_id
    LEFT JOIN LATERAL (SELECT t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS outstanding_cents
        FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id) balance ON true
    WHERE r.firm_id=$1 AND r.id=$2 AND t.id=$3 AND r.active=true AND t.status IN ('aberto','parcial')
    ON CONFLICT(firm_id,reminder_id) DO NOTHING RETURNING id";

async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_>,
    reminder: &ReminderDue,
    title_id: i64,
    contact_id: i64,
    now: Timestamp,
    expired: bool,
) -> laravel::Result<bool> {
    let (status, reason) = if expired {
        ("cancelado", Some("backlog_expirado"))
    } else {
        ("pendente", None)
    };
    let inserted = tx
        .query(INSERT_OUTBOX_SQL)
        .bind(reminder.firm_id)
        .bind(reminder.id)
        .bind(title_id)
        .bind(contact_id)
        .bind(now)
        .bind(status)
        .bind(reason)
        .scalar::<i64>()
        .await?
        .is_some();
    Ok(inserted)
}

/// Opens the overdue (30+ days) collection task for a title, once. Returns whether a task was created.
async fn create_collection_task_tx(
    tx: &mut Transaction<'_>,
    target: &TaskTarget,
    today: Date,
) -> laravel::Result<bool> {
    lock_firm_tx(tx, target.firm_id).await?;
    let Some((status, ready)) = tx
        .query(
            "SELECT status,t.due_on + 30 <= $2::date
                FROM finance_titles t WHERE t.firm_id=$1 AND t.id=$3 FOR UPDATE",
        )
        .bind(target.firm_id)
        .bind(today)
        .bind(target.title_id)
        .select_one_as::<(String, bool)>()
        .await?
    else {
        return Ok(false);
    };
    if status != "aberto" || !ready {
        return Ok(false);
    }
    let due_on = Date::from_str(&target.due_on).map_err(|_| laravel::abort(500))?;
    let task_due = due_on.checked_add(30.days()).map_err(|_| laravel::abort(500))?;
    let made = tx.query("INSERT INTO tasks(firm_id,legal_case_id,assignee_id,area,title,description,status,due_on,priority,collection_title_id,created_at,updated_at)
                VALUES($1,$2,$3,'adm','Cobrança: título vencido há 30 dias',NULL,'todo',$5::date,'normal',$4,now(),now())
                ON CONFLICT(firm_id,collection_title_id) WHERE collection_title_id IS NOT NULL DO NOTHING RETURNING id")
        .bind(target.firm_id).bind(target.case_id).bind(target.assignee_id).bind(target.title_id)
        .bind(task_due)
        .scalar::<i64>().await?.is_some();
    tx.query("INSERT INTO finance_title_charges(firm_id,title_id) VALUES($1,$2) ON CONFLICT(firm_id,title_id) DO UPDATE SET collection_task_created_at=now(),updated_at=now()")
        .bind(target.firm_id).bind(target.title_id).insert().await?;
    Ok(made)
}
