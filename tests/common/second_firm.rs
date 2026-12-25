//! A second firm with its own address, for the checks between firms.
use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::create;

/// The second firm used for cross-tenant checks, with its administrator.
pub async fn create_firm_b_with_admin() -> laravel::Result<(Firm, User)> {
    let mut firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    laravel::model::update!(firm_b {
        domain: Some("firm-b.test".to_string()),
    })
    .await?;
    let admin_b = create!(User::factory() {
        email: "admin-b@escritoriob.com.br",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok((firm_b, admin_b))
}
