use app::models::{Firm, FirmUser, Profile, User};
use app::services::vault::NewDocument;
use laravel::model::create;
use std::collections::BTreeSet;
use std::path::PathBuf;

mod access;
mod content;
mod erasure;
mod filing_proofs;
mod uploads;

const PDF: &[u8] = b"%PDF-1.7\nprivate vault document\n%%EOF";

struct Fixture {
    firm: Firm,
    admin: User,
    collaborator: User,
    foreign_firm: Firm,
    foreign_admin: User,
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;
    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo",
        email: "admin-vault@outro.com.br",
    })
    .await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok(Fixture {
        firm,
        admin,
        collaborator,
        foreign_firm,
        foreign_admin,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

fn staged_uploads() -> BTreeSet<PathBuf> {
    std::fs::read_dir(std::env::temp_dir())
        .expect("read temporary directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("laravel-upload-"))
        })
        .collect()
}

fn new_document(title: &str, user_id: i64) -> NewDocument<'_> {
    NewDocument {
        title,
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: Some(user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    }
}
