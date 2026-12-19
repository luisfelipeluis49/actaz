use crate::common::members::seeded_user;
use app::models::{Deadline, Firm, FirmUser, Hearing, LegalCase, Profile, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{self};

pub(super) struct World {
    pub(super) firm_a: Firm,
    pub(super) admin: User,
    pub(super) autonomous: User,
    pub(super) collaborator: User,
    pub(super) case_a: LegalCase,
    pub(super) admin_b: User,
    pub(super) case_b: LegalCase,
}

pub(super) async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de indenização",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;
    let (admin_b, case_b) = seed_outsider_firm().await?;

    Ok(World {
        firm_a,
        admin: seeded_user("admin@gammarogoncalves.com.br").await?,
        autonomous: seeded_user("autonomo@gammarogoncalves.com.br").await?,
        collaborator: seeded_user("colaborador@gammarogoncalves.com.br").await?,
        case_a,
        admin_b,
        case_b,
    })
}

/// A second firm with its own administrator and case, to prove isolation between firms.
async fn seed_outsider_firm() -> laravel::Result<(User, LegalCase)> {
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo B",
    })
    .await?;
    Ok((admin_b, case_b))
}

pub(super) fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

pub(super) fn day(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

pub(super) async fn hearing(firm_id: i64, case_id: i64, hearing_type: &str, starts_at: &str) -> Hearing {
    create!(Hearing::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        hearing_type: hearing_type,
        starts_at: instant(starts_at),
    })
    .await
    .expect("hearing")
}

pub(super) fn preset_form(rule: &str, title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("rule", rule.to_string()),
        ("title", title.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

pub(super) async fn only_deadline(case_id: i64) -> Deadline {
    let rows = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .get()
        .await
        .expect("deadlines");
    assert_eq!(rows.len(), 1, "exactly one deadline");
    rows.into_iter().next().unwrap()
}

// --- #104: STF and STJ seeds ---------------------------------------------------------------------------------------
pub(super) async fn preview(app: &Application, w: &World, query: &str) -> serde_json::Value {
    let response = app
        .get(format!(
            "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&unit=business_days&soft_offset_days=0&{query}",
            w.case_a.id
        ))
        .acting_as(&w.admin)
        .await;
    response.assert_ok();
    response.json()
}

pub(super) fn fatal(preview: &serde_json::Value) -> String {
    preview["calculation"]["fatal_date"]
        .as_str()
        .unwrap_or_else(|| panic!("no fatal date: {preview}"))
        .to_string()
}

pub(super) fn codes(preview: &serde_json::Value) -> Vec<String> {
    preview["calculation"]["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|w| w["code"].as_str().unwrap_or_default().to_string())
        .collect()
}
