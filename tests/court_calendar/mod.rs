//! Court calendar (#25): pages, permissions, tenancy, and the "never silently change a fatal date" rule.
//! Dates were derived by hand; statutory text and sources are in docs/domain/court-calendar.md.

use app::models::calendar_entry::{AppliesTo, CalendarEntryStatus, CalendarScope, EntryFields};
use app::models::{CalendarEntry, Court, Deadline, DeadlineReview, Firm, FirmUser, LegalCase, Profile, User};
use app::support::deadlines::CalendarEntryType;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

struct World {
    firm_a: Firm,
    admin_a: User,
    supervised_a: User,
    collaborator_a: User,
    case_a: LegalCase,
    admin_b: User,
    firm_b: Firm,
    tjsp: Court,
}

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn seed_case_a(firm_a: &Firm) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await
}

/// Firm B with its own administrator, who is an active member of that firm.
async fn seed_firm_b() -> laravel::Result<(Firm, User)> {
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
    Ok((firm_b, admin_b))
}

async fn seed_tjsp() -> laravel::Result<Court> {
    Ok(Court::query()
        .filter(Court::segment.eq(8) & Court::tribunal_code.eq(26))
        .first()
        .await?
        .expect("seeded TJSP"))
}

async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let case_a = seed_case_a(&firm_a).await?;
    let (firm_b, admin_b) = seed_firm_b().await?;
    let tjsp = seed_tjsp().await?;

    Ok(World {
        firm_a,
        admin_a: user("admin@gammarogoncalves.com.br").await?,
        supervised_a: user("supervisionado@gammarogoncalves.com.br").await?,
        collaborator_a: user("colaborador@gammarogoncalves.com.br").await?,
        case_a,
        admin_b,
        firm_b,
        tjsp,
    })
}

/// A firm closure on Tue 15/09/2026 at TJSP, as the form sends it.
fn holiday_payload(w: &World) -> serde_json::Value {
    json!({
        "scope": "tribunal",
        "segment": null,
        "court_id": w.tjsp.id,
        "court_unit_id": null,
        "applies_to": "all",
        "entry_type": "no_court_business",
        "starts_on": "2026-09-15",
        "ends_on": "2026-09-15",
        "starts_time": null,
        "ends_time": null,
        "title": "Fechamento do fórum por obras",
        "legal_basis": "Comunicado de teste nº 1/2026",
        "source_url": "https://www.tjsp.jus.br/Comunicado/1",
        "change_reason": null,
    })
}

/// Availability Fri 04/09/2026, 15 business days, TJSP (8.26): publication Tue 08/09 and fatal Tue 29/09/2026
/// (Art. 219, Art. 224 §§2º–3º CPC; no TJSP day in between under Provimento CSM nº 2.813/2025). With a closure on
/// Tue 15/09 (Art. 216 CPC) that day is skipped and the 15th business day becomes Wed 30/09/2026.
fn deadline_payload(case_id: i64) -> serde_json::Value {
    json!({
        "legal_case_id": case_id,
        "title": "Contestação",
        "kind": "procedural",
        "trigger_kind": "availability",
        "trigger_date": "2026-09-04",
        "length": 15,
        "unit": "business_days",
        "doubled_reason": null,
        "assignee_id": null,
        "court_ref": "8.26",
        "soft_offset_days": 2,
    })
}

async fn deadline_of(case_id: i64) -> laravel::Result<Deadline> {
    Ok(Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .first()
        .await?
        .expect("stored deadline"))
}

async fn firm_entry(firm_id: i64) -> laravel::Result<CalendarEntry> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(firm_id) & CalendarEntry::is_current.eq(true))
        .first()
        .await?
        .expect("firm entry"))
}

async fn seeded(key: &str) -> laravel::Result<CalendarEntry> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq("seed") & CalendarEntry::import_external_id.eq(key))
        .first()
        .await?
        .expect("seeded entry"))
}

mod entries;
mod labour;
mod scoping;

fn tjsp_closure(court_id: i64, title: &str) -> EntryFields {
    EntryFields {
        scope: CalendarScope::Tribunal,
        segment: None,
        court_id: Some(court_id),
        court_unit_id: None,
        applies_to: AppliesTo::All,
        entry_type: CalendarEntryType::NoCourtBusiness,
        starts_on: d("2026-09-15"),
        ends_on: d("2026-09-15"),
        starts_at: None,
        ends_at: None,
        title: title.to_string(),
        legal_basis: "Comunicado de teste nº 2/2026".to_string(),
        source_url: Some("https://www.tjsp.jus.br/Comunicado/2".to_string()),
        civil_holiday: false,
    }
}
