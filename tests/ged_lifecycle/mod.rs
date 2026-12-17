use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::create;

mod lifecycle;
mod retention;
mod versions;

const PDF_V1: &[u8] = b"%PDF-1.7\nGED version 1\n%%EOF";
const PDF_V2: &[u8] = b"%PDF-1.7\nGED version 2 updated\n%%EOF";

struct Fixture {
    firm: Firm,
    admin: User,
    second_admin: User,
    collaborator: User,
    foreign_firm: Firm,
    foreign_admin: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;

    let second_admin = create!(User::factory() {
        name: "Segunda Administradora",
        email: "admin2-ged@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: second_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório GED",
        slug: "outro-escritorio-ged",
    })
    .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo GED",
        email: "admin-ged@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok(Fixture {
        firm,
        admin,
        second_admin,
        collaborator,
        foreign_firm,
        foreign_admin,
    })
}
