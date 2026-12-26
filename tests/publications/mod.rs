//! Publications inbox (#27): filters, triage (link, dismiss, deadline), permissions and tenant isolation.

use app::models::{Deadline, Firm, FirmUser, LegalCase, Profile, Publication, PublicationDeadline, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";

struct World {
    firm_a: Firm,
    admin_a: User,
    collaborator_a: User,
    case_a: LegalCase,
    matched_a: Publication,
    unmatched_a: Publication,
    admin_b: User,
    case_b: LegalCase,
    publication_b: Publication,
}

async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator_a = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");
    let (case_a, matched_a, unmatched_a) = seed_firm_a_publications(&firm_a).await?;
    let (admin_b, case_b, publication_b) = seed_firm_b().await?;

    Ok(World {
        firm_a,
        admin_a,
        collaborator_a,
        case_a,
        matched_a,
        unmatched_a,
        admin_b,
        case_b,
        publication_b,
    })
}

/// Firm A's case with a matched and an unmatched publication.
async fn seed_firm_a_publications(firm_a: &Firm) -> laravel::Result<(LegalCase, Publication, Publication)> {
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    let matched_a = create!(Publication::factory() {
        firm_id: firm_a.id,
        source_id: "900000001",
        case_number: Some(CASE_NUMBER.to_string()),
        availability_date: date(2026, 9, 4),
        raw_text: "<p>Intima&ccedil;&atilde;o sint&eacute;tica A.</p>",
        legal_case_id: Some(case_a.id),
        match_reason: Some("cnj_number".to_string()),
        status: "matched",
    })
    .await?;
    let unmatched_a = create!(Publication::factory() {
        firm_id: firm_a.id,
        source_id: "900000002",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
        match_reason: Some("oab".to_string()),
    })
    .await?;
    Ok((case_a, matched_a, unmatched_a))
}

/// Firm B, an administrator of it, and a case with a publication that firm A must never see.
async fn seed_firm_b() -> laravel::Result<(User, LegalCase, Publication)> {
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
        title: "Processo Sigiloso B",
    })
    .await?;
    let publication_b = create!(Publication::factory() {
        firm_id: firm_b.id,
        source_id: "900000009",
        raw_text: "<p>Texto secreto B</p>",
        legal_case_id: Some(case_b.id),
        status: "matched",
    })
    .await?;
    Ok((admin_b, case_b, publication_b))
}

fn path(publication: &Publication) -> String {
    format!("/erp/juridico/publicacoes/{}", publication.id)
}

fn deadline_form() -> Vec<(&'static str, String)> {
    vec![
        ("title", "Manifestação".to_string()),
        ("kind", "procedural".to_string()),
        ("length", "15".to_string()),
        ("unit", "business_days".to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

mod browse;
mod case_place;
mod court_unit;
mod triage;
mod unreadable;
