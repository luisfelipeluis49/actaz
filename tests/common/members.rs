//! Members with an exact permission set, shared by the agenda, hearings and stagnation tests.

use app::models::{Firm, FirmUser, Permission, Profile, ProfilePermission, User};
use laravel::model::create;

/// A user created by the demo seeder.
pub async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

pub async fn add_member(firm: &Firm, user: &User, profile_id: i64) -> laravel::Result<()> {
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
pub async fn member_with_permissions(firm: &Firm, keys: &[&str]) -> laravel::Result<User> {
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
