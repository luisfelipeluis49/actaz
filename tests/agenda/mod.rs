use app::models::{
    Appointment, Deadline, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, Task, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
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

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile_named(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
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

async fn task_ids(app: &Application, user: &User, url: &str) -> Vec<i64> {
    let page = app.get(url).acting_as(user).await.assert_inertia();
    page.prop("tasks")
        .and_then(Value::as_array)
        .map(|tasks| tasks.iter().filter_map(|t| t["id"].as_i64()).collect())
        .unwrap_or_default()
}

fn ids_of(items: &[Value], kind: &str) -> Vec<i64> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

mod appointments_and_tenancy;
mod board_and_tasks;
mod merged_and_payloads;
