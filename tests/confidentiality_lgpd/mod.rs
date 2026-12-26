use app::models::{Firm, FirmUser, Permission, Profile, ProfilePermission, User};
use laravel::db;
use laravel::model::create;

mod authentication;
mod case_access;
mod case_access_rules;
mod first_visits;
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

/// The firm membership row linking `user` to `firm_id`.
async fn find_membership(firm_id: i64, user: &User) -> laravel::Result<FirmUser> {
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    Ok(membership)
}

/// Copies one permission onto a profile unless the profile already holds it.
async fn ensure_profile_permission(profile_id: i64, permission_id: i64) -> laravel::Result<()> {
    let exists = ProfilePermission::query()
        .filter(ProfilePermission::profile_id.eq(profile_id) & ProfilePermission::permission_id.eq(permission_id))
        .first()
        .await?;
    if exists.is_none() {
        create!(ProfilePermission {
            profile_id,
            permission_id,
        })
        .await?;
    }
    Ok(())
}

/// Also copies law.cases.view and law.vault.view so the user can reach case/vault routes.
async fn grant_base_permissions(profile_id: i64) -> laravel::Result<()> {
    for base in [
        "law.cases.view",
        "law.cases.manage",
        "law.vault.view",
        "crm.contacts.view",
        "finance.view",
    ] {
        if let Some(bp) = Permission::query().filter(Permission::key.eq(base)).first().await? {
            ensure_profile_permission(profile_id, bp.id).await?;
        }
    }
    Ok(())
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
    grant_base_permissions(profile.id).await?;
    db::query!("UPDATE firm_user SET profile_id = {profile.id} WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .update()
        .await?;
    Ok(())
}

/// Creates a user with the given name and email and links them to the firm with an active membership.
async fn create_member(firm_id: i64, profile: &Profile, name: &str, email: &str) -> laravel::Result<User> {
    let user = create!(User::factory() {
        name: name,
        email: email,
    })
    .await?;
    create!(FirmUser {
        firm_id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;
    Ok(user)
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

    let admin_a = create_member(firm_a.id, &admin_profile, "Admin Alpha", "admin-a-74@example.test").await?;
    let lawyer_1 = create_member(firm_a.id, &lawyer_profile, "Advogada Um", "lawyer1-74@example.test").await?;
    let lawyer_2 = create_member(firm_a.id, &lawyer_profile, "Advogado Dois", "lawyer2-74@example.test").await?;
    let admin_b = create_member(firm_b.id, &admin_profile, "Admin Beta", "admin-b-74@example.test").await?;

    Ok((firm_a, firm_b, admin_a, lawyer_1, lawyer_2, admin_b))
}
