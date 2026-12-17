use app::models::legal_case::LegalCase;
use app::models::{Firm, User};
use app::services::timesheets;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

mod approval;
mod basics;
mod mutations;
mod reports;

const DAY: &str = "2026-12-04";

const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

struct Fixture {
    firm: Firm,
    admin: User,
    autonomous: User,
    supervised: User,
    collaborator: User,
    legal_case: LegalCase,
}

async fn setup() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    let autonomous = user("autonomo@gammarogoncalves.com.br").await?;
    let supervised = user("supervisionado@gammarogoncalves.com.br").await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id: firm.id, responsible_user_id: Some(autonomous.id) }).await?;
    Ok(Fixture {
        firm,
        admin,
        autonomous,
        supervised,
        collaborator,
        legal_case,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .expect("seeded membership"),
    )
}

async fn band_id(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM rate_bands WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .expect("seeded rate band"),
    )
}

async fn set_rate(firm_id: i64, user_id: i64, rate: i64) -> laravel::Result<()> {
    let membership_id = member_id(firm_id, user_id).await?;
    query!(
        "UPDATE firm_user SET default_hourly_rate_cents = {rate} WHERE firm_id = {firm_id} AND id = {membership_id}"
    )
    .update()
    .await?;
    Ok(())
}

fn time_entry(case_id: i64, date: &str, duration: &str, description: &str) -> Value {
    json!({"legal_case_id":case_id,"worked_on":date,"duration":duration,"description":description,"billable":true})
}

#[allow(clippy::too_many_arguments)]
async fn direct_non_billable_entry(
    firm_id: i64,
    membership_id: i64,
    case_id: i64,
    date: &str,
    minutes: i32,
    status: &str,
    rate: Option<i64>,
    band: Option<&str>,
) -> laravel::Result<i64> {
    let encrypted = timesheets::encrypt_description("Internal non-billable work")?;
    Ok(query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description,
            billable, status, rate_cents_snapshot, band_code_snapshot)
         VALUES ({firm_id}, {membership_id}, {case_id}, {date}::date, {minutes}, {encrypted}, FALSE,
            {status}, {rate}, {band}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("inserted non-billable time entry"))
}

async fn create_http_entry(
    app: &Application,
    user: &User,
    legal_case_id: i64,
    date: &str,
    duration: &str,
) -> laravel::testing::TestResponse {
    app.post("/erp/horas")
        .acting_as(user)
        .json(time_entry(legal_case_id, date, duration, "Análise contratual interna"))
        .await
}

#[allow(clippy::too_many_arguments)]
async fn direct_entry(
    firm_id: i64,
    membership_id: i64,
    case_id: i64,
    date: &str,
    minutes: i32,
    description: &str,
    status: &str,
    rate: Option<i64>,
    band: Option<&str>,
) -> laravel::Result<i64> {
    let encrypted = timesheets::encrypt_description(description)?;
    let row = query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, status,
            rate_cents_snapshot, band_code_snapshot)
         VALUES ({firm_id}, {membership_id}, {case_id}, {date}::date, {minutes}, {encrypted}, {status}, {rate}, {band}) RETURNING id"
    ).scalar::<i64>().await?.expect("inserted time entry");
    Ok(row)
}
