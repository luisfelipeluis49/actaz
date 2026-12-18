use std::collections::BTreeSet;
use std::str::FromStr;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};
use serde::Serialize;
use serde_json::json;

use crate::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};

#[derive(FromRow, Serialize)]
pub struct ReminderRow {
    pub id: i64,
    pub title_id: i64,
    pub offset_days: i16,
    pub channel: String,
    pub timezone: String,
    pub scheduled_at: String,
    pub status: String,
}

#[derive(FromRow)]
struct ReminderDue {
    id: i64,
    firm_id: i64,
}

#[derive(FromRow)]
struct TaskTarget {
    case_id: Option<i64>,
    assignee_id: Option<i64>,
    title_id: i64,
    firm_id: i64,
    due_on: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub queued: u32,
    pub cancelled: u32,
    pub tasks_created: u32,
}

/// Contact data of a receivable title; decides whether a reminder channel has a recipient.
struct TitleContact {
    contact_id: Option<i64>,
    kind: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

/// Validated inputs for rewriting one title's reminder schedule.
struct ReminderSchedule<'a> {
    firm_id: i64,
    title_id: i64,
    due: Date,
    offsets: &'a [i16],
    channels: &'a [String],
    timezone: &'a str,
}

impl TitleContact {
    fn has_recipient(&self, channel: &str) -> bool {
        self.kind.as_deref() == Some("client")
            && match channel {
                "email" => self.email.is_some(),
                "whatsapp" => self.phone.is_some(),
                _ => false,
            }
    }
}

pub fn national_business_day(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !NationalCalendar
            .non_working_reason(&CourtRef::unknown(), date)
            .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

pub fn next_reminder_date(mut date: Date) -> Date {
    for _ in 0..14 {
        if national_business_day(date) {
            return date;
        }
        date = date.checked_add(1.day()).expect("reminder dates stay within calendar");
    }
    date
}

pub fn next_send_slot(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    if national_business_day(date) {
        if hour < 8 {
            return (date, 9, 0);
        }
        if hour < 18 || (hour == 18 && minute == 0) {
            return (date, hour, minute);
        }
    }
    let next = if national_business_day(date) && (hour > 18 || (hour == 18 && minute > 0)) {
        date.checked_add(1.day()).expect("reminder dates stay within calendar")
    } else {
        date
    };
    (next_reminder_date(next), 9, 0)
}

/// Fixed pt-BR collection content always references the finance title id.
pub fn reminder_content(title_id: i64, due_on: Date, amount_cents: i64) -> (String, String) {
    let subject = format!(
        "Honorários advocatícios — Fatura/Título nº {title_id} — Ref. {:02}/{:04}",
        due_on.month(),
        due_on.year()
    );
    let body = format!(
        "Honorários advocatícios\nTítulo nº {title_id}\nValor: R$ {}, vencimento em {:02}/{:02}/{:04}.\n{{nome e contato do escritório}}",
        format_cents(amount_cents),
        due_on.day(),
        due_on.month(),
        due_on.year()
    );
    (subject, body)
}

fn format_cents(cents: i64) -> String {
    format!("{},{:02}", cents / 100, cents.unsigned_abs() % 100)
}

pub async fn title_reminders(firm_id: i64, title_id: i64) -> laravel::Result<Vec<ReminderRow>> {
    db::query!("SELECT id,title_id,offset_days,channel,timezone,scheduled_at::text AS scheduled_at,status FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND active=true ORDER BY offset_days,channel")
        .select_as::<ReminderRow>().await
}

pub async fn reminders_for_titles(firm_id: i64) -> laravel::Result<Vec<ReminderRow>> {
    db::query!("SELECT id,title_id,offset_days,channel,timezone,scheduled_at::text AS scheduled_at,status FROM collection_reminders WHERE firm_id={firm_id} AND active=true ORDER BY title_id,offset_days,channel")
        .select_as::<ReminderRow>().await
}

pub async fn save_reminders(
    firm_id: i64,
    title_id: i64,
    offsets: &[i16],
    channels: &[String],
    client_timezone: &str,
    user_id: i64,
) -> laravel::Result<()> {
    let (due_text, contact) = load_receivable_title(firm_id, title_id).await?;
    validate_reminder_request(offsets, channels)?;
    let due = Date::from_str(&due_text).map_err(|_| laravel::abort(500))?;
    let timezone_valid = db::query!("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name={client_timezone})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !timezone_valid || (!channels.is_empty() && offsets.is_empty()) {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    let schedule = ReminderSchedule {
        firm_id,
        title_id,
        due,
        offsets,
        channels,
        timezone: client_timezone,
    };
    db::transaction(async |tx| save_reminders_tx(tx, &schedule, &contact, user_id).await).await
}

async fn load_receivable_title(firm_id: i64, title_id: i64) -> laravel::Result<(String, TitleContact)> {
    let title = db::query!(
        "SELECT t.due_on::text,l.contact_id,c.contact_type,c.email,c.phone FROM finance_titles t
        LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
        WHERE t.firm_id={firm_id} AND t.id={title_id} AND t.kind='receber'"
    )
    .select_one_as::<(String, Option<i64>, Option<String>, Option<String>, Option<String>)>()
    .await?;
    let Some((due_text, contact_id, kind, email, phone)) = title else {
        return Err(laravel::abort(404));
    };
    Ok((
        due_text,
        TitleContact {
            contact_id,
            kind,
            email,
            phone,
        },
    ))
}

fn validate_reminder_request(offsets: &[i16], channels: &[String]) -> laravel::Result<()> {
    if offsets.len() > 5
        || offsets.iter().any(|d| !(-30..=30).contains(d))
        || offsets.iter().collect::<BTreeSet<_>>().len() != offsets.len()
        || channels.iter().any(|c| !matches!(c.as_str(), "email" | "whatsapp"))
        || channels.iter().collect::<BTreeSet<_>>().len() != channels.len()
    {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    Ok(())
}

async fn lock_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn save_reminders_tx(
    tx: &mut Transaction<'_>,
    schedule: &ReminderSchedule<'_>,
    contact: &TitleContact,
    user_id: i64,
) -> laravel::Result<()> {
    let (firm_id, title_id) = (schedule.firm_id, schedule.title_id);
    lock_firm_tx(tx, firm_id).await?;
    let status = tx
        .query("SELECT status FROM finance_titles WHERE firm_id=$1 AND id=$2 AND kind='receber' FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !matches!(status.as_str(), "aberto" | "parcial") {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    if let Some(contact_id) = contact.contact_id {
        tx.query("UPDATE contacts SET timezone=$1 WHERE firm_id=$2 AND id=$3")
            .bind(schedule.timezone)
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
    }
    cancel_pending_reminders_tx(tx, firm_id, title_id).await?;
    insert_reminder_rows_tx(tx, schedule, contact).await?;
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.collection_reminders.saved','FinanceTitle',$3,$4,now())")
        .bind(firm_id).bind(user_id).bind(title_id).bind(json!({"kind":"receber"})).insert().await?;
    Ok(())
}

/// Cancels queued dispatches and removes the title's reminders that have no dispatch yet.
async fn cancel_pending_reminders_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    tx.query("UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    tx.query(
        "DELETE FROM collection_reminders r WHERE r.firm_id=$1 AND r.title_id=$2 AND NOT EXISTS
            (SELECT 1 FROM collection_outbox o WHERE o.firm_id=r.firm_id AND o.reminder_id=r.id)",
    )
    .bind(firm_id)
    .bind(title_id)
    .delete()
    .await?;
    Ok(())
}

async fn insert_reminder_rows_tx(
    tx: &mut Transaction<'_>,
    schedule: &ReminderSchedule<'_>,
    contact: &TitleContact,
) -> laravel::Result<()> {
    for offset in schedule.offsets {
        let due_date = schedule
            .due
            .checked_add(i64::from(*offset).days())
            .map_err(|_| laravel::abort(500))?;
        let date = next_send_slot(due_date, 9, 0).0;
        for channel in schedule.channels {
            let status = if contact.has_recipient(channel) {
                "agendada"
            } else {
                "sem_destinatario"
            };
            tx.query(
                "INSERT INTO collection_reminders(firm_id,title_id,offset_days,channel,timezone,scheduled_at,status)
                    VALUES($1,$2,$3,$4,$5,(($6::date + time '09:00') AT TIME ZONE $5),$7)",
            )
            .bind(schedule.firm_id)
            .bind(schedule.title_id)
            .bind(*offset)
            .bind(channel)
            .bind(schedule.timezone)
            .bind(date.to_string())
            .bind(status)
            .insert()
            .await?;
        }
    }
    Ok(())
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
        let inserted = db::transaction(async |tx| queue_reminder_tx(tx, &reminder).await).await?;
        report.queued += u32::from(inserted);
    }
    let targets = db::query!("SELECT t.id AS title_id,t.firm_id,l.legal_case_id AS case_id,t.due_on::text AS due_on,
        COALESCE(lc.responsible_user_id,admin_member.user_id) AS assignee_id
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

/// Cancels pending dispatches and deactivates reminders of titles already settled or cancelled.
async fn cancel_closed_title_dispatches() -> laravel::Result<u64> {
    let cancelled = db::query!(
        "UPDATE collection_outbox o SET status='cancelado' FROM finance_titles t
        WHERE o.firm_id=t.firm_id AND o.title_id=t.id AND t.status IN ('quitado','cancelado') AND o.status='pendente'"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE collection_reminders r SET active=false FROM finance_titles t
        WHERE r.firm_id=t.firm_id AND r.title_id=t.id AND t.status IN ('quitado','cancelado') AND r.active=true"
    )
    .update()
    .await?;
    Ok(cancelled)
}

/// Queues one due reminder for dispatch, or marks it as having no recipient. Returns whether it was queued.
async fn queue_reminder_tx(tx: &mut Transaction<'_>, reminder: &ReminderDue) -> laravel::Result<bool> {
    lock_firm_tx(tx, reminder.firm_id).await?;
    let Some(row) = load_due_reminder_tx(tx, reminder).await? else {
        return Ok(false);
    };
    if !matches!(row.title_status.as_str(), "aberto" | "parcial") {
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
    let inserted = enqueue_outbox_tx(tx, reminder, row.title_id, contact_id).await?;
    if inserted {
        tx.query("UPDATE collection_reminders SET status='enfileirada' WHERE firm_id=$1 AND id=$2")
            .bind(reminder.firm_id)
            .bind(reminder.id)
            .update()
            .await?;
    }
    Ok(inserted)
}

/// A due reminder joined to its title and the title's client contact.
struct DueReminderRow {
    title_id: i64,
    title_status: String,
    channel: String,
    contact: TitleContact,
}

/// Locks and loads the reminder with its title and contact; `None` when it is no longer active.
async fn load_due_reminder_tx(
    tx: &mut Transaction<'_>,
    reminder: &ReminderDue,
) -> laravel::Result<Option<DueReminderRow>> {
    let loaded = tx
        .query(
            "SELECT t.id,t.status,r.channel,l.contact_id,c.contact_type,c.email,c.phone
                FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
                LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE r.firm_id=$1 AND r.id=$2 AND r.active=true FOR UPDATE OF t,r",
        )
        .bind(reminder.firm_id)
        .bind(reminder.id)
        .select_one_as::<(
            i64,
            String,
            String,
            Option<i64>,
            Option<String>,
            Option<String>,
            Option<String>,
        )>()
        .await?;
    Ok(loaded.map(
        |(title_id, title_status, channel, contact_id, kind, email, phone)| DueReminderRow {
            title_id,
            title_status,
            channel,
            contact: TitleContact {
                contact_id,
                kind,
                email,
                phone,
            },
        },
    ))
}

async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_>,
    reminder: &ReminderDue,
    title_id: i64,
    contact_id: i64,
) -> laravel::Result<bool> {
    let inserted = tx
        .query(
            "INSERT INTO collection_outbox(firm_id,reminder_id,title_id,contact_id,channel,subject,body)
                SELECT r.firm_id,r.id,t.id,$4,r.channel,
                'Honorários advocatícios — Fatura/Título nº ' || t.id::text || ' — Ref. ' || to_char(t.due_on,'MM/YYYY'),
                'Honorários advocatícios. Título nº ' || t.id::text || '. Valor: R$ ' ||
                    ((balance.outstanding_cents / 100)::text || ',' || lpad((balance.outstanding_cents % 100)::text,2,'0')) ||
                    ', vencimento em ' || to_char(t.due_on,'DD/MM/YYYY') || '.\n' || f.name || ' — ' || COALESCE(f.phone,'')
                FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
                JOIN firms f ON f.id=t.firm_id
                LEFT JOIN LATERAL (SELECT t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS outstanding_cents
                    FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id) balance ON true
                WHERE r.firm_id=$1 AND r.id=$2 AND t.id=$3 AND r.active=true AND t.status IN ('aberto','parcial')
                ON CONFLICT(firm_id,reminder_id) DO NOTHING RETURNING id",
        )
        .bind(reminder.firm_id)
        .bind(reminder.id)
        .bind(title_id)
        .bind(contact_id)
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
