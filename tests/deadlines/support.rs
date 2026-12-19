use app::models::{Deadline, Firm, FirmUser, LegalCase, Profile, User};
use laravel::model::create;

pub(super) struct World {
    pub(super) firm_a: Firm,
    pub(super) admin_a: User,
    pub(super) collaborator_a: User,
    pub(super) case_a: LegalCase,
    pub(super) admin_b: User,
    pub(super) case_b: LegalCase,
    pub(super) deadline_b: Deadline,
}

pub(super) async fn world() -> laravel::Result<World> {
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
    let collaborator_a = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;

    let (admin_b, case_b, deadline_b) = seed_outsider_firm().await?;

    Ok(World {
        firm_a,
        admin_a,
        collaborator_a,
        case_a,
        admin_b,
        case_b,
        deadline_b,
    })
}

/// A second firm with its own administrator, case and deadline, to prove isolation between firms.
async fn seed_outsider_firm() -> laravel::Result<(User, LegalCase, Deadline)> {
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
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;
    let deadline_b = create!(Deadline::factory() {
        firm_id: firm_b.id,
        legal_case_id: case_b.id,
        title: "Prazo Secreto B",
    })
    .await?;
    Ok((admin_b, case_b, deadline_b))
}

pub(super) fn deadline_form(case_id: i64, assignee_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("title", "Contestação".to_string()),
        ("kind", "procedural".to_string()),
        ("trigger_kind", "availability".to_string()),
        ("trigger_date", "2026-09-04".to_string()),
        ("length", "15".to_string()),
        ("unit", "business_days".to_string()),
        ("assignee_id", assignee_id.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}
