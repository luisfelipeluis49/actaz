//! Stagnation alerts (#31): the "Processos parados" page, dismissals, the rules page and the dashboard widget.
//! Permissions, sealed cases and tenancy. The job itself is in `tests/stagnation_job.rs`.

use crate::common::members::{add_member, member_with_permissions, seeded_user};
use app::models::{ActivityLog, Firm, LegalCase, Profile, StagnationAlert, StagnationRule, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    lawyer: User,
    viewer: User,
    case_mine: LegalCase,
    case_other: LegalCase,
    sealed: LegalCase,
    alert_mine: StagnationAlert,
    alert_other: StagnationAlert,
    alert_sealed: StagnationAlert,
    alert_b: StagnationAlert,
}

async fn seed() -> laravel::Result<Fixture> {
    let (firm_a, admin_a, firm_b, admin_b) = seed_firms().await?;
    let (lawyer, viewer) = seed_members(&firm_a).await?;
    let (case_mine, case_other, sealed, case_b) = seed_cases(&firm_a, &firm_b, &admin_a, &lawyer).await?;

    let alert_mine = alert(&case_mine, 75).await?;
    let alert_other = alert(&case_other, 90).await?;
    let alert_sealed = alert(&sealed, 80).await?;
    let alert_b = alert(&case_b, 100).await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        lawyer,
        viewer,
        case_mine,
        case_other,
        sealed,
        alert_mine,
        alert_other,
        alert_sealed,
        alert_b,
    })
}

/// Firm A (seeded) with its admin, and a second firm with an administrator of its own.
async fn seed_firms() -> laravel::Result<(Firm, User, Firm, User)> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br").await?;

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
    let admin_b = User::factory().create().await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;
    Ok((firm_a, admin_a, firm_b, admin_b))
}

/// A lawyer who may view cases but not manage them, and a viewer with the same permissions.
async fn seed_members(firm_a: &Firm) -> laravel::Result<(User, User)> {
    let lawyer = member_with_permissions(firm_a, &["law.cases.view"]).await?;
    let viewer = member_with_permissions(firm_a, &["law.cases.view"]).await?;
    Ok((lawyer, viewer))
}

/// The cases behind the alerts: two open in firm A, one sealed in firm A, one in firm B.
async fn seed_cases(
    firm_a: &Firm,
    firm_b: &Firm,
    admin_a: &User,
    lawyer: &User,
) -> laravel::Result<(LegalCase, LegalCase, LegalCase, LegalCase)> {
    let case_mine = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de cobrança parada",
        practice_area: Some("direito-do-trabalho".to_string()),
        responsible_user_id: Some(lawyer.id),
    })
    .await?;
    let case_other = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação revisional parada",
        practice_area: Some("direito-tributario".to_string()),
        responsible_user_id: Some(admin_a.id),
    })
    .await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Divórcio litigioso sigiloso",
        responsible_user_id: Some(lawyer.id),
    })
    .await?;
    sealed.seal(admin_a.id).await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso do outro escritório",
    })
    .await?;
    Ok((case_mine, case_other, sealed, case_b))
}

async fn alert(case: &LegalCase, days: i32) -> laravel::Result<StagnationAlert> {
    create!(StagnationAlert::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: case.responsible_user_id,
        last_movement_on: civil::date(2026, 1, 5),
        days_without_movement: days,
        threshold_days: 60,
    })
    .await
}

fn ids(rows: &[Value]) -> Vec<i64> {
    rows.iter().filter_map(|row| row["id"].as_i64()).collect()
}

fn dismiss_path(alert: &StagnationAlert) -> String {
    format!("/erp/juridico/processos-parados/{}/descarte", alert.id)
}

mod page_and_dismissal;
mod rules;
