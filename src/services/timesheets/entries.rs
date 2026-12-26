//! A member's own time entries: who may log them, the rules a new one must pass, its creation, and the logged minutes.

use laravel::db::{self, col, query};
use laravel::time::civil::Date;
use serde_json::{Value, json};

use super::{encrypt_description, parse_duration};
use crate::models::{FirmUser, LegalCase, User};
use crate::support::lenient_encrypted::{is_placeholder, placeholder_refused};
use crate::support::validation::field_error;

/// Whether the user may open their own timesheet (`/erp/horas`).
pub async fn can_access_entries(user: &User, firm_id: i64) -> laravel::Result<bool> {
    Ok(FirmUser::user_has_permission(user.id, firm_id, "timesheet.log").await?
        && FirmUser::user_has_permission(user.id, firm_id, "law.cases.view").await?)
}

/// Logging and viewing timesheets both require their permissions.
pub async fn require_entry_access(user: &User, firm_id: i64) -> laravel::Result<()> {
    match can_access_entries(user, firm_id).await? {
        true => Ok(()),
        false => Err(laravel::abort(403)),
    }
}

pub async fn membership_id(user: &User, firm_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user.id} AND active = TRUE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The minutes a member logged on each day from `from` to `to`, on cases the user may see, as on their timesheet.
/// Days without entries are left out.
pub async fn minutes_by_day(member: &FirmUser, from: Date, to: Date) -> laravel::Result<Vec<(Date, i64)>> {
    db::table("time_entries")
        .filter(col("firm_id").eq(member.firm_id) & col("membership_id").eq(member.id))
        .filter(col("worked_on").between(from, to))
        .filter(col("legal_case_id").is_in(LegalCase::visible_ids(member.user_id, member.firm_id)))
        .select(("worked_on", col("minutes").sum().alias("minutes")))
        .group_by(["worked_on"])
        .get()
        .await
}

/// Same as [`minutes_by_day`], excluding sealed cases unconditionally (used by MCP, #397).
pub async fn minutes_by_day_unsealed(member: &FirmUser, from: Date, to: Date) -> laravel::Result<Vec<(Date, i64)>> {
    let unsealed_visible = LegalCase::query()
        .filter(LegalCase::is_sealed.eq(false) & LegalCase::visible_to(member.user_id, member.firm_id))
        .select_column(LegalCase::id);
    db::table("time_entries")
        .filter(col("firm_id").eq(member.firm_id) & col("membership_id").eq(member.id))
        .filter(col("worked_on").between(from, to))
        .filter(col("legal_case_id").is_in(unsealed_visible))
        .select(("worked_on", col("minutes").sum().alias("minutes")))
        .group_by(["worked_on"])
        .get()
        .await
}

/// A new entry whose fields passed the form's rules. Whoever builds one checks the case first.
pub struct NewEntry {
    pub legal_case_id: i64,
    pub worked_on: Date,
    pub minutes: i32,
    pub description: String,
    pub billable: bool,
}

impl NewEntry {
    /// Reads the fields as the form sends them: an ISO date and a duration in minutes, "1h30" or "1:30".
    pub fn parse(
        legal_case_id: i64,
        worked_on: Option<&str>,
        duration: Option<&str>,
        description: Option<&str>,
        billable: Option<&Value>,
    ) -> laravel::Result<Self> {
        Ok(Self {
            legal_case_id,
            worked_on: parse_date(worked_on, "worked_on")?,
            minutes: parse_minutes(duration)?,
            description: parse_description(description)?,
            billable: parse_billable(billable, true)?,
        })
    }
}

/// The rules beyond the fields: the user may log hours and the day still has room for the entry. The assistant asks
/// this before it proposes one (#393), so nobody approves an entry that would be refused.
pub async fn check_new(user: &User, firm_id: i64, entry: &NewEntry) -> laravel::Result<()> {
    require_entry_access(user, firm_id).await?;
    let membership_id = membership_id(user, firm_id).await?;
    check_day_total(firm_id, membership_id, entry).await
}

/// Logs the entry as `user`'s draft and returns its id. Runs in the caller's transaction.
pub async fn create_entry(user: &User, firm_id: i64, entry: &NewEntry) -> laravel::Result<i64> {
    let membership_id = membership_id(user, firm_id).await?;
    let encrypted = encrypt_description(&entry.description)?;
    // The trigger takes the same transaction advisory lock and is the final concurrency guard.
    lock_member_day(firm_id, membership_id, &entry.worked_on).await?;
    check_day_total(firm_id, membership_id, entry).await?;
    let id = query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, billable)
         VALUES ({firm_id}, {membership_id}, {entry.legal_case_id}, {entry.worked_on}, {entry.minutes}, {encrypted},
                 {entry.billable}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    log_activity(firm_id, user.id, "time_entry.created", id, "rascunho").await?;
    Ok(id)
}

async fn check_day_total(firm_id: i64, membership_id: i64, entry: &NewEntry) -> laravel::Result<()> {
    let current: i64 = query!(
        "SELECT COALESCE(SUM(minutes), 0) FROM time_entries
         WHERE firm_id = {firm_id} AND membership_id = {membership_id} AND worked_on = {entry.worked_on}"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    if current + i64::from(entry.minutes) > 1440 {
        return Err(field_error("duration", "O total diário não pode ultrapassar 24 horas."));
    }
    Ok(())
}

async fn lock_member_day(firm_id: i64, membership_id: i64, date: &Date) -> laravel::Result<()> {
    lock_member_days(firm_id, membership_id, date, date).await
}

pub async fn lock_member_days(
    firm_id: i64,
    membership_id: i64,
    first_date: &Date,
    second_date: &Date,
) -> laravel::Result<()> {
    let first_key = format!("{firm_id}:{membership_id}:{first_date}");
    let second_key = format!("{firm_id}:{membership_id}:{second_date}");
    query!("SELECT pg_advisory_xact_lock(LEAST(hashtextextended({first_key}, 0), hashtextextended({second_key}, 0)))")
        .statement()
        .await?;
    query!(
        "SELECT pg_advisory_xact_lock(GREATEST(hashtextextended({first_key}, 0), hashtextextended({second_key}, 0)))"
    )
    .statement()
    .await?;
    Ok(())
}

pub async fn log_activity(
    firm_id: i64,
    user_id: i64,
    action: &str,
    entry_id: i64,
    status: &str,
) -> laravel::Result<()> {
    let metadata = json!({"id": entry_id, "status": status});
    query!(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
         VALUES ({firm_id}, {user_id}, {action}, 'time_entry', {entry_id}, {metadata}, now())"
    )
    .insert()
    .await?;
    Ok(())
}

pub fn parse_date(value: Option<&str>, field: &str) -> laravel::Result<Date> {
    let value = value.ok_or_else(|| field_error(field, "Informe a data."))?;
    value
        .parse::<Date>()
        .map_err(|_| field_error(field, "Informe uma data válida."))
}

pub fn parse_minutes(value: Option<&str>) -> laravel::Result<i32> {
    value
        .and_then(parse_duration)
        .ok_or_else(|| field_error("duration", "Use minutos, 1h30 ou 1:30, entre 1 minuto e 24 horas."))
}

pub fn parse_description(value: Option<&str>) -> laravel::Result<String> {
    let description = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error("description", "Informe a atividade."))?;
    if description.chars().count() > 500 {
        return Err(field_error("description", "A descrição deve ter até 500 caracteres."));
    }
    if is_placeholder(description) {
        return Err(placeholder_refused());
    }
    Ok(description.to_string())
}

pub fn parse_billable(value: Option<&Value>, default: bool) -> laravel::Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::String(value)) if value == "true" => Ok(true),
        Some(Value::String(value)) if value == "false" => Ok(false),
        Some(_) => Err(field_error("billable", "Informe se a atividade é faturável.")),
    }
}
