//! Início (#392): the indicators and lists of `/erp`. Each block shows what its own page shows the same user, and no
//! more; without its permission it is `null`.

use app::models::{Deadline, Firm, LegalCase, Publication, User};
use laravel::inertia::AssertablePage;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};
use serde_json::Value;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, add_member, seeded_firm, seeded_profile, seeded_user};
use crate::common::parse::{date, instant};

mod access;
mod agenda;
mod deadlines;
mod first_steps;
mod indicators;
mod publications;

/// Wednesday 10/03/2027, 12:00 in São Paulo: no holiday, recess or suspension for the next two weeks.
const NOW: &str = "2027-03-10T15:00:00Z";
const CASE_NUMBER: &str = "0001234-56.2026.8.26.0100";

struct Office {
    firm: Firm,
    /// Sees every case and the finance module.
    admin: User,
    /// Sees sealed and confidential cases only from their allow-list, and no finance.
    lawyer: User,
}

async fn office(app: &Application) -> laravel::Result<Office> {
    app.travel_to(instant(NOW));
    Ok(Office {
        firm: seeded_firm().await?,
        admin: seeded_user(ADMIN_EMAIL).await?,
        lawyer: seeded_user(LAWYER_EMAIL).await?,
    })
}

/// A second firm and its administrator.
async fn other_office() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin = User::factory().create().await?;
    add_member(&firm, &admin, seeded_profile("Administrator").await?.id).await?;
    Ok((firm, admin))
}

async fn case(firm: &Firm, title: &str, number: Option<&str>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: title,
        case_number: number.map(str::to_owned),
    })
    .await
}

/// A case sealed by `actor`: strict, so only its allow-list and the firm's administrators see it.
async fn sealed_case(firm: &Firm, actor: &User, title: &str, number: Option<&str>) -> laravel::Result<LegalCase> {
    let mut sealed = case(firm, title, number).await?;
    sealed.seal(actor.id).await?;
    Ok(sealed)
}

/// An open deadline whose internal date is two days before the fatal one.
async fn deadline(case: &LegalCase, title: &str, fatal: &str) -> laravel::Result<Deadline> {
    let fatal = date(fatal);
    create!(Deadline::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        title: title,
        soft_deadline: fatal.minus(2.days()),
        fatal_deadline: fatal,
    })
    .await
}

/// A publication nobody opened yet, waiting for triage and linked to no case.
async fn publication(firm: &Firm, available: &str) -> laravel::Result<Publication> {
    create!(Publication::factory() {
        firm_id: firm.id,
        availability_date: date(available),
        case_number: Some(CASE_NUMBER.to_owned()),
        communication_type: Some("Intimação".to_owned()),
    })
    .await
}

async fn home(app: &Application, user: &User) -> AssertablePage {
    let response = app.get("/erp").acting_as(user).await;
    response.assert_ok().assert_nothing_reported();
    let page = response.assert_inertia();
    page.component("Erp/Dashboard");
    page
}

/// One prop of Início, `null` included.
async fn prop(app: &Application, user: &User, path: &str) -> Value {
    let page = home(app, user).await;
    page.prop(path)
        .cloned()
        .unwrap_or_else(|| panic!("Início has no `{path}`"))
}

/// The `field` of every row.
fn each(rows: &Value, field: &str) -> Vec<Value> {
    let rows = rows.as_array().expect("a list");
    rows.iter().map(|row| row[field].clone()).collect()
}
