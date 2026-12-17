//! Follow-ups (#36, ADR 0024). CRM legal rules, rule 7: at most three operational reminders at D+2, D+7 and D+15, the
//! weekend or national-holiday ones moved to the next business day, none once the lead is lost. Sources: CED arts.
//! 39–40; Provimento 205/2021 arts. 1º and 3º; EOAB art. 34, IV. Rule 6 (EOAB art. 1º, II): only the responsible lawyer
//! or an Administrator completes or cancels one.

use app::events::ContactInteractionLogged;
use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::services::follow_ups::{self, SweepReport, follow_up_dates, is_business_day};
use app::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, Weekday};
use laravel::time::{Timestamp, civil};
use laravel::{db, model::create};

const BOARD: &str = "/erp/crm/funil";
const PAGE: &str = "/erp/crm/follow-ups";

fn d(text: &str) -> Date {
    text.parse().expect("valid date")
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

mod handling_and_pages;
mod intake_and_replies;
mod rules;
mod sweeps;

// ---------------------------------------------------------------------------------------------------------------
// Database and HTTP.

async fn seeded() -> laravel::Result<(Firm, User, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let user = |email: &'static str| async move { User::query().filter(User::email.eq(email)).first_or_fail().await };
    Ok((
        firm,
        user("admin@gammarogoncalves.com.br").await?,
        user("autonomo@gammarogoncalves.com.br").await?,
        user("colaborador@gammarogoncalves.com.br").await?,
    ))
}

async fn intake(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", name)])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let opportunity =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((contact_id, opportunity))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[derive(db::FromRow, Debug, PartialEq)]
struct Row {
    id: i64,
    sequence: i16,
    due_on: civil::Date,
    status: String,
    cancel_reason: Option<String>,
    responsible_member_id: Option<i64>,
}

async fn follow_ups_of(firm_id: i64, opportunity_id: i64) -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT id, sequence, due_on, status, cancel_reason, responsible_member_id FROM follow_ups
            WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY sequence"
    )
    .select_as::<Row>()
    .await
}

fn statuses(rows: &[Row]) -> Vec<(&str, Option<&str>)> {
    rows.iter()
        .map(|row| (row.status.as_str(), row.cancel_reason.as_deref()))
        .collect()
}

async fn activity_count(firm_id: i64, action: &str, subject_id: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {firm_id} AND action = {action} AND subject_id = {subject_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

async fn member_id(user: &User, firm_id: i64) -> laravel::Result<i64> {
    Ok(FirmUser::active_in_firm(user.id, firm_id).await?.unwrap().id)
}

async fn assign(app: &Application, admin: &User, opportunity: i64, member: Option<i64>) {
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(admin)
        .json(json!({"title": "Atendimento inicial", "practice_area": "civel", "responsible_member_id": member}))
        .await
        .assert_redirect();
}
