//! Hearings and expert examinations (#30): CRUD, validation, permissions, tenancy, agenda integration and
//! deadlines derived through the engine. Spec: `docs/domain/hearings.md`.

use app::models::{
    ActivityLog, Deadline, ExpertExamination, Firm, FirmUser, Hearing, LegalCase, Permission, Profile,
    ProfilePermission, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    collaborator_a: User,
    admin_b: User,
    case_a: LegalCase,
    case_b: LegalCase,
}

async fn seed() -> laravel::Result<Fixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br").await?;
    let collaborator_a = seeded_user("colaborador@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;

    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de indenização",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso do outro escritório",
    })
    .await?;

    Ok(Fixture {
        firm_a,
        admin_a,
        collaborator_a,
        admin_b,
        case_a,
        case_b,
    })
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn add_member(firm: &Firm, user: &User, profile_id: i64) -> laravel::Result<()> {
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true,
    })
    .await?;
    Ok(())
}

/// A member of `firm` whose profile holds exactly `keys`.
async fn member_with_permissions(firm: &Firm, keys: &[&str]) -> laravel::Result<User> {
    let profile = Profile::factory().create().await?;
    for key in keys {
        let permission = Permission::query()
            .filter(Permission::key.eq(*key))
            .first()
            .await?
            .expect("seeded permission");
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: permission.id,
        })
        .await?;
    }
    let user = User::factory().create().await?;
    add_member(firm, &user, profile.id).await?;
    Ok(user)
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn ids_of(items: &[Value], kind: &str) -> Vec<i64> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

fn hearing_form(case_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("hearing_type", "conciliation".to_string()),
        ("starts_at", "2026-12-10T23:30".to_string()),
        ("ends_at", "2026-12-11T00:30".to_string()),
        ("mode", "virtual".to_string()),
        ("link", "https://videoconferencia.example.jus.br/sala/42".to_string()),
        ("status", "scheduled".to_string()),
    ]
}

fn examination_form(case_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("expert_name", "Dra. Perita Exemplo".to_string()),
        ("specialty", "Engenharia civil".to_string()),
        ("appointment_order_date", "2026-12-01".to_string()),
        ("examination_at", "2026-12-15T14:00".to_string()),
        ("examination_place", "Rua Exemplo, 100 — São Paulo/SP".to_string()),
        ("report_due_on", "2027-02-10".to_string()),
        ("assistant_expert_name", "Assistente Exemplo".to_string()),
        ("fee", "R$ 1.234,56".to_string()),
        ("status", "scheduled".to_string()),
    ]
}

async fn actions_for(subject_type: &str, subject_id: i64) -> laravel::Result<Vec<String>> {
    Ok(ActivityLog::query()
        .filter(ActivityLog::subject_type.eq(subject_type) & ActivityLog::subject_id.eq(subject_id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect())
}

mod access_and_pages;
mod agenda_and_deadlines;
mod crud;

fn derived_deadline_form(rule: &str, trigger_date: &str) -> Vec<(&'static str, String)> {
    vec![
        ("rule", rule.to_string()),
        ("title", "Quesitos e assistente técnico".to_string()),
        ("trigger_kind", "availability".to_string()),
        ("trigger_date", trigger_date.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}
