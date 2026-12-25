use crate::common::members::seeded_user;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingProof, Firm, FirmUser, LegalCase, Profile, User};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;

pub(super) const PAST: &str = "2026-01-10T10:30";

pub(super) const PROTOCOL: &str = "PJE-2026-000123";

/// A marker inside the synthetic PDF, to prove an encrypted file holds no plaintext.
pub(super) const PDF_MARKER: &str = "COMPROVANTE-SINTETICO-29";

pub(super) const SEALED_TITLE_TEXT: &str = "Guarda do menor Joaquim";

pub(super) struct World {
    pub(super) firm_a: Firm,
    pub(super) admin: User,
    pub(super) autonomous: User,
    pub(super) supervised: User,
    pub(super) collaborator: User,
    pub(super) case_a: LegalCase,
    pub(super) admin_b: User,
    pub(super) deadline_b: Deadline,
}

pub(super) async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin = seeded_user("admin@gammarogoncalves.com.br").await?;
    let autonomous = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let supervised = seeded_user("supervisionado@gammarogoncalves.com.br").await?;
    let collaborator = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
    })
    .await?;

    let (admin_b, deadline_b) = seed_outsider_firm().await?;

    Ok(World {
        firm_a,
        admin,
        autonomous,
        supervised,
        collaborator,
        case_a,
        admin_b,
        deadline_b,
    })
}

/// A second firm with its own administrator, case and deadline, to prove isolation between firms.
async fn seed_outsider_firm() -> laravel::Result<(User, Deadline)> {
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
        title: "Processo B",
    })
    .await?;
    let deadline_b = create!(Deadline::factory() {
        firm_id: firm_b.id,
        legal_case_id: case_b.id,
        assignee_id: Some(admin_b.id),
        title: "Prazo B",
    })
    .await?;
    Ok((admin_b, deadline_b))
}

pub(super) fn url(deadline_id: i64, action: &str) -> String {
    format!("/erp/juridico/prazos/{deadline_id}/{action}")
}

pub(super) fn pdf() -> Attachment {
    Attachment::from_data(
        format!("%PDF-1.4\n% {PDF_MARKER}\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n")
            .into_bytes(),
        "recibo do processo sigiloso.pdf",
    )
}

pub(super) fn filing_form(filed_at: &str) -> Vec<(&'static str, String)> {
    vec![
        ("protocol_number", PROTOCOL.to_string()),
        ("filed_at", filed_at.to_string()),
    ]
}

pub(super) async fn deadline_in(firm_id: i64, case_id: i64, status: WorkflowStatus, assignee: Option<i64>) -> Deadline {
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        assignee_id: assignee,
        workflow_status: Some(status),
    })
    .await
    .expect("deadline")
}

pub(super) async fn status_of(deadline_id: i64) -> WorkflowStatus {
    Deadline::find_or_fail(deadline_id).await.expect("deadline").workflow()
}

/// The proof the page shows, as its forms send it.
pub(super) async fn shown_proof(deadline_id: i64) -> String {
    let deadline = Deadline::find_or_fail(deadline_id).await.expect("deadline");
    let proof = FilingProof::latest_for(&deadline)
        .await
        .expect("proofs")
        .expect("a proof");
    proof.id.to_string()
}

pub(super) async fn file_as(app: &Application, user: &User, deadline_id: i64) {
    app.post(url(deadline_id, "protocolo"))
        .acting_as(user)
        .from(&format!("/erp/juridico/prazos/{deadline_id}"))
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_redirect_to(format!("/erp/juridico/prazos/{deadline_id}"));
}

/// Asserts an activity row for `action` on the deadline whose metadata contains every pair in `expected`.
pub(super) async fn assert_logged(deadline_id: i64, action: &str, expected: serde_json::Value) {
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(deadline_id) & ActivityLog::action.eq(action))
        .get()
        .await
        .expect("activity log");
    let found = logs.iter().any(|log| {
        expected
            .as_object()
            .expect("object")
            .iter()
            .all(|(key, value)| log.metadata.get(key) == Some(value))
    });
    assert!(
        found,
        "no `{action}` row with {expected} in {:?}",
        logs.iter().map(|l| &l.metadata).collect::<Vec<_>>()
    );
}
