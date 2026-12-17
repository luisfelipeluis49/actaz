use app::models::{Firm, FirmUser, Permission, Profile, ProfilePermission, User};
use laravel::db;
use laravel::model::create;

mod authentication;
mod governance;
mod routes;
mod visibility;

async fn ensure_permission(key: &str, area: &str, desc: &str) -> laravel::Result<Permission> {
    if let Some(p) = Permission::query().filter(Permission::key.eq(key)).first().await? {
        return Ok(p);
    }
    create!(Permission {
        key,
        area,
        description: desc,
    })
    .await
}

async fn grant_permission_to_user(firm_id: i64, user_id: i64, perm_key: &str) -> laravel::Result<()> {
    let perm = ensure_permission(perm_key, "law", perm_key).await?;
    let profile = create!(Profile::factory() {
        name: format!("Custom_{}_{}", user_id, perm_key),
        label_pt: "Custom",
    })
    .await?;
    create!(ProfilePermission {
        profile_id: profile.id,
        permission_id: perm.id,
    })
    .await?;
    // Also copy law.cases.view and law.vault.view so the user can reach case/vault routes.
    for base in [
        "law.cases.view",
        "law.cases.manage",
        "law.vault.view",
        "crm.contacts.view",
        "finance.view",
    ] {
        if let Some(bp) = Permission::query().filter(Permission::key.eq(base)).first().await? {
            let exists = ProfilePermission::query()
                .filter(ProfilePermission::profile_id.eq(profile.id) & ProfilePermission::permission_id.eq(bp.id))
                .first()
                .await?;
            if exists.is_none() {
                create!(ProfilePermission {
                    profile_id: profile.id,
                    permission_id: bp.id,
                })
                .await?;
            }
        }
    }
    db::query!("UPDATE firm_user SET profile_id = {profile.id} WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .update()
        .await?;
    Ok(())
}

async fn setup_fixture() -> laravel::Result<(Firm, Firm, User, User, User, User)> {
    let firm_a = create!(Firm::factory() {
        name: "Escritório Alpha",
        slug: "alpha-74",
        domain: "alpha-74.test",
    })
    .await?;
    let firm_b = create!(Firm::factory() {
        name: "Escritório Beta",
        slug: "beta-74",
    })
    .await?;

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .unwrap();
    let lawyer_profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .unwrap();

    let admin_a = create!(User::factory() {
        name: "Admin Alpha",
        email: "admin-a-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let lawyer_1 = create!(User::factory() {
        name: "Advogada Um",
        email: "lawyer1-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: lawyer_1.id,
        profile_id: lawyer_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let lawyer_2 = create!(User::factory() {
        name: "Advogado Dois",
        email: "lawyer2-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: lawyer_2.id,
        profile_id: lawyer_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let admin_b = create!(User::factory() {
        name: "Admin Beta",
        email: "admin-b-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok((firm_a, firm_b, admin_a, lawyer_1, lawyer_2, admin_b))
}
