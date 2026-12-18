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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub queued: u32,
    pub cancelled: u32,
    pub tasks_created: u32,
}

/// Contact data of a receivable title; decides whether a reminder channel has a recipient.
pub(super) struct TitleContact {
    pub(super) contact_id: Option<i64>,
    pub(super) kind: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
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
    pub(super) fn has_recipient(&self, channel: &str) -> bool {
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

pub(super) async fn lock_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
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
