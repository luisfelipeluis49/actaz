use app::models::profile::MEMBER_STATUS_ACTIVE;
use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::create;

mod invites;
mod membership;
mod sod_review;

async fn setup() -> laravel::Result<(Firm, Firm, User, User, User, Profile, Profile)> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let autonomous_a = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let autonomous_profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first_or_fail()
        .await?;

    let (firm_b, admin_b) = seed_firm_b_with_admin(&admin_profile).await?;

    Ok((
        firm_a,
        firm_b,
        admin_a,
        autonomous_a,
        admin_b,
        admin_profile,
        autonomous_profile,
    ))
}

async fn seed_firm_b_with_admin(admin_profile: &Profile) -> laravel::Result<(Firm, User)> {
    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@escritorio-b.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;
    Ok((firm_b, admin_b))
}
