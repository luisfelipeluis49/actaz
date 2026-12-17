//! Stagnation alerts (#31): the "Processos parados" page, dismissals, the rules page and the dashboard widget.
//! Permissions, sealed cases and tenancy. The job itself is in `tests/stagnation_job.rs`.

use app::models::{
    ActivityLog, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, StagnationAlert, StagnationRule,
    User,
};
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

    // A lawyer who may view cases but not manage them, and a viewer with the same permissions.
    let lawyer = member_with_permissions(&firm_a, &["law.cases.view"]).await?;
    let viewer = member_with_permissions(&firm_a, &["law.cases.view"]).await?;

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

fn ids(rows: &[Value]) -> Vec<i64> {
    rows.iter().filter_map(|row| row["id"].as_i64()).collect()
}

fn dismiss_path(alert: &StagnationAlert) -> String {
    format!("/erp/juridico/processos-parados/{}/descarte", alert.id)
}

mod page_and_dismissal;
mod rules;
