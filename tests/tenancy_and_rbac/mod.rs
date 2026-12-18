use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::create;

mod consent;
mod crm;
mod interactions;
mod tenancy;

async fn seed_two_firms_and_users() -> laravel::Result<(Firm, Firm, User, User)> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");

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

    Ok((firm_a, firm_b, admin_a, admin_b))
}

const INTERACTION: [(&str, &str); 4] = [
    ("kind", "nota"),
    ("direction", "interna"),
    ("occurred_at", "2026-12-01T23:00"),
    ("summary", "Private legal summary"),
];
