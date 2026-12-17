use crate::common::members::{add_member, member_with_permissions, seeded_user};
use crate::common::parse::{date, ids_of};
use app::models::{Appointment, Deadline, Firm, LegalCase, Profile, Task, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    collaborator_a: User,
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
    let admin_profile = profile_named("Administrator").await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        collaborator_a,
    })
}

async fn profile_named(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

async fn task_ids(app: &Application, user: &User, url: &str) -> Vec<i64> {
    let page = app.get(url).acting_as(user).await.assert_inertia();
    page.prop("tasks")
        .and_then(Value::as_array)
        .map(|tasks| tasks.iter().filter_map(|t| t["id"].as_i64()).collect())
        .unwrap_or_default()
}

mod appointments_and_tenancy;
mod board_and_tasks;
mod merged_and_payloads;
