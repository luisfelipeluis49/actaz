use crate::common::members::seeded_user;
use app::models::{Firm, FirmUser, Profile, User, VaultDocument};
use app::services::vault::{self, NewDocument};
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

async fn store_pdf_v1(f: &Fixture, title: &str, kind: &str) -> laravel::Result<VaultDocument> {
    vault::store_bytes(
        f.firm.id,
        NewDocument {
            title,
            kind,
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await
}

async fn add_firm_user(
    firm: &Firm,
    profile: &Profile,
    name: &'static str,
    email: &'static str,
) -> laravel::Result<User> {
    let user = create!(User::factory() {
        name: name,
        email: email,
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;
    Ok(user)
}

async fn foreign_firm_with_admin(profile: &Profile) -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {
        name: "Outro Escritório GED",
        slug: "outro-escritorio-ged",
    })
    .await?;
    let admin = add_firm_user(&firm, profile, "Admin Externo GED", "admin-ged@outro.com.br").await?;
    Ok((firm, admin))
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = seeded_user("admin@gammarogoncalves.com.br").await?;
    let collaborator = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;

    let second_admin = add_firm_user(
        &firm,
        &admin_profile,
        "Segunda Administradora",
        "admin2-ged@gammarogoncalves.com.br",
    )
    .await?;

    let (foreign_firm, foreign_admin) = foreign_firm_with_admin(&admin_profile).await?;

    Ok(Fixture {
        firm,
        admin,
        second_admin,
        collaborator,
        foreign_firm,
        foreign_admin,
    })
}
