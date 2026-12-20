//! Case outcomes and jurimetrics (#71, #186, ADR 0071): the outcome form (permission, visibility, stale revision,
//! locking, activity without values), the jurimetrics page and the Taxa de êxito report tab (permissions, sealed and
//! other-firm exclusion, small-cell suppression, estimate threshold), and the LGPD export of the outcome.

use app::models::{Firm, LegalCase, User};
use laravel::db::query;
use laravel::model::create;
use laravel::time::civil;

mod outcome;
mod polo;
mod report;

const AREA: &str = "direito-do-trabalho";
const COURT: &str = "TRT-2";

fn day(text: &str) -> civil::Date {
    text.parse().expect("valid civil date")
}

async fn seed() -> laravel::Result<i64> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn grant(login: &str, permission: &str) -> laravel::Result<()> {
    let email = format!("{login}@gammarogoncalves.com.br");
    query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT fu.profile_id, p.id FROM firm_user fu
         JOIN users u ON u.id = fu.user_id, permissions p
         WHERE u.email = {email} AND p.key = {permission}
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// A closed case with a recorded outcome in `AREA` at `COURT`.
async fn closed_case(firm_id: i64, responsible: i64, outcome: &str, sealed: bool) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        status: "closed",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        opened_on: Some(day("2026-01-01")),
        outcome: Some(outcome.to_owned()),
        outcome_at: Some(day("2026-03-01")),
    })
    .await?
    .id)
}

async fn open_case(firm_id: i64, responsible: i64, sealed: bool) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        status: "active",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        opened_on: Some(day("2026-01-01")),
    })
    .await?
    .id)
}

fn outcome_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/desfecho")
}

#[derive(laravel::db::FromRow)]
struct OutcomeRow {
    outcome: Option<String>,
    outcome_at: Option<civil::Date>,
    outcome_amount_cents: Option<i64>,
    revision: i64,
}

async fn stored(case_id: i64) -> laravel::Result<OutcomeRow> {
    Ok(
        query!("SELECT outcome, outcome_at, outcome_amount_cents, revision FROM legal_cases WHERE id = {case_id}")
            .select_as::<OutcomeRow>()
            .await?
            .into_iter()
            .next()
            .expect("case row"),
    )
}

// --- Outcome form ------------------------------------------------------------------------------------------------
