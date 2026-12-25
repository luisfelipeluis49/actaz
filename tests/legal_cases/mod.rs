//! Case registry and dossier (#23): CRUD, validation (CNJ check digits, Res. CNJ 65/2008 Anexo VIII),
//! permissions, and tenant isolation.

use app::models::{ActivityLog, Contact, Deadline, Firm, FirmUser, LegalCase, Profile, Task, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    collaborator_a: User,
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator_a = user_by_email("colaborador@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        collaborator_a,
    })
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

async fn member_without_permissions(firm: &Firm) -> laravel::Result<User> {
    let empty_profile = Profile::factory().create().await?;
    let user = User::factory().create().await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: empty_profile.id,
        active: true,
    })
    .await?;
    Ok(user)
}

/// An editor who sees only their own confidential cases.
async fn lawyer(firm: &Firm) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: profile("AutonomousLawyer").await?.id,
        active: true,
    })
    .await?;
    Ok(user)
}

fn judicial_form(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("case_type", "judicial".into()),
        ("title", title.into()),
        ("status", "active".into()),
        ("case_number", "10001233520248260100".into()),
        ("court", "TJSP".into()),
        ("court_unit", "2ª Vara Cível".into()),
        ("district", "Foro Central Cível".into()),
        ("state", "SP".into()),
        ("instance", "first".into()),
        ("phase", "knowledge".into()),
        ("practice_area", "direito-empresarial".into()),
        ("opposing_party", "Empresa Ré Ltda.".into()),
        ("cause_value", "1.234,56".into()),
        ("opened_on", "2024-03-15".into()),
        ("description", "Ação de cobrança.".into()),
    ]
}

fn with(mut form: Vec<(&'static str, String)>, key: &'static str, value: &str) -> Vec<(&'static str, String)> {
    form.retain(|(k, _)| *k != key);
    form.push((key, value.to_string()));
    form
}

/// The day in the time zone of the firm.
fn today() -> laravel::Result<laravel::time::civil::Date> {
    Ok(laravel::now().timestamp().in_tz("America/Sao_Paulo")?.date())
}

mod client_page;
mod closing_dates;
mod polo;
mod reads;
mod same_number;
mod stale_form;
mod writes;
