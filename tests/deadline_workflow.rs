//! Deadline work workflow (#29): state machine over HTTP, segregation of duties, mandatory filing proof, private
//! downloads, sealed-case encryption, permissions and tenant isolation. The full status × action table is unit
//! tested in `src/models/deadline_workflow.rs`.

use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingProof, Firm, FirmUser, LegalCase, Profile, Publication, User};
use app::seeders;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

/// Form fields of a test request.
type Form = Vec<(&'static str, String)>;

const PAST: &str = "2026-01-10T10:30";
const FUTURE: &str = "2099-01-10T10:30";
const PROTOCOL: &str = "PJE-2026-000123";
/// A marker inside the synthetic PDF, to prove an encrypted file holds no plaintext.
const PDF_MARKER: &str = "COMPROVANTE-SINTETICO-29";
const SEALED_TITLE_TEXT: &str = "Guarda do menor Joaquim";

struct World {
    firm_a: Firm,
    admin: User,
    autonomous: User,
    supervised: User,
    collaborator: User,
    case_a: LegalCase,
    admin_b: User,
    deadline_b: Deadline,
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;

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

fn url(deadline_id: i64, action: &str) -> String {
    format!("/erp/juridico/prazos/{deadline_id}/{action}")
}

fn pdf() -> Attachment {
    Attachment::from_data(
        format!("%PDF-1.4\n% {PDF_MARKER}\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n")
            .into_bytes(),
        "recibo do processo sigiloso.pdf",
    )
}

fn filing_form(filed_at: &str) -> Vec<(&'static str, String)> {
    vec![
        ("protocol_number", PROTOCOL.to_string()),
        ("filed_at", filed_at.to_string()),
    ]
}

async fn deadline_in(firm_id: i64, case_id: i64, status: WorkflowStatus, assignee: Option<i64>) -> Deadline {
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        assignee_id: assignee,
        workflow_status: Some(status),
    })
    .await
    .expect("deadline")
}

async fn status_of(deadline_id: i64) -> WorkflowStatus {
    Deadline::find_or_fail(deadline_id).await.expect("deadline").workflow()
}

async fn file_as(app: &Application, user: &User, deadline_id: i64) {
    app.post(url(deadline_id, "protocolo"))
        .acting_as(user)
        .from(&format!("/erp/juridico/prazos/{deadline_id}"))
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_redirect_to(format!("/erp/juridico/prazos/{deadline_id}"));
}

/// Asserts an activity row for `action` on the deadline whose metadata contains every pair in `expected`.
async fn assert_logged(deadline_id: i64, action: &str, expected: serde_json::Value) {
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

#[laravel::test]
async fn a_deadline_goes_from_triage_to_completed_with_a_second_user_checking(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let deadline = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
    })
    .await?;
    assert_eq!(deadline.workflow(), WorkflowStatus::Triage, "no assignee, NULL column");

    app.post(url(deadline.id, "atribuicao"))
        .acting_as(&w.admin)
        .form([("assignee_id", w.autonomous.id.to_string())])
        .await
        .assert_redirect();
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Assigned);

    app.post(url(deadline.id, "inicio"))
        .acting_as(&w.autonomous)
        .await
        .assert_redirect();
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::InProgress);

    // The administrator files...
    file_as(&app, &w.admin, deadline.id).await;
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Filed);
    assert!(Deadline::find_or_fail(deadline.id).await?.completed_at.is_none());

    // ...and so may not check, even holding every permission (segregation of duties).
    app.post(url(deadline.id, "conclusao"))
        .acting_as(&w.admin)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .form([("proof_matches", "1")])
        .await
        .assert_invalid(&["workflow"]);
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Filed);

    app.get(format!("/erp/juridico/prazos/{}", deadline.id))
        .acting_as(&w.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("deadline.workflow_status", "filed")
        .equals("abilities.check", false)
        .equals("abilities.is_filer", true)
        .has_count("proofs", 1)
        .equals("proofs.0.protocol_number", PROTOCOL);

    // The checker must confirm the proof matches.
    app.post(url(deadline.id, "conclusao"))
        .acting_as(&w.autonomous)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .await
        .assert_invalid(&["proof_matches"]);

    app.post(url(deadline.id, "conclusao"))
        .acting_as(&w.autonomous)
        .form([("proof_matches", "1")])
        .await
        .assert_redirect_to(format!("/erp/juridico/prazos/{}", deadline.id));

    let completed = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(completed.workflow(), WorkflowStatus::Completed);
    assert_eq!(completed.workflow_status, Some(WorkflowStatus::Completed));
    assert!(completed.completed_at.is_some());
    let proof = FilingProof::latest_for(&completed).await?.expect("proof");
    assert_eq!(proof.review_status.as_deref(), Some("approved"));
    assert_eq!(proof.reviewed_by_id, Some(w.autonomous.id));

    for (action, from, to) in [
        ("deadline.assigned", "triage", "assigned"),
        ("deadline.started", "assigned", "in_progress"),
        ("deadline.filed", "in_progress", "filed"),
        ("deadline.double_checked", "filed", "completed"),
    ] {
        assert_logged(deadline.id, action, json!({ "from": from, "to": to })).await;
    }
    app.assert_database_has(
        "activity_log",
        json!({ "action": "deadline.completed", "subject_id": deadline.id, "user_id": w.autonomous.id }),
    )
    .await;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 0);

    Ok(())
}

#[laravel::test]
async fn the_checker_returns_a_filing_with_a_reason_kept_out_of_the_log(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let deadline = deadline_in(
        w.firm_a.id,
        w.case_a.id,
        WorkflowStatus::InProgress,
        Some(w.supervised.id),
    )
    .await;
    file_as(&app, &w.supervised, deadline.id).await;

    app.post(url(deadline.id, "devolucao"))
        .acting_as(&w.autonomous)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .await
        .assert_invalid(&["reason"]);

    let reason = "Documento errado: recibo de outro processo";
    app.post(url(deadline.id, "devolucao"))
        .acting_as(&w.autonomous)
        .form([("reason", reason)])
        .await
        .assert_redirect();

    let returned = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(returned.workflow(), WorkflowStatus::InProgress);
    assert!(returned.completed_at.is_none());
    let proof = FilingProof::latest_for(&returned).await?.expect("proof");
    assert_eq!(proof.review_status.as_deref(), Some("returned"));
    assert_eq!(proof.return_reason_text()?.as_deref(), Some(reason));
    assert_logged(
        deadline.id,
        "deadline.returned",
        json!({ "from": "filed", "to": "in_progress" }),
    )
    .await;
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(deadline.id))
        .get()
        .await?;
    for log in logs {
        let metadata = log.metadata.to_string();
        assert!(!metadata.contains("Documento errado"), "reason never logged");
        assert!(!metadata.contains(PROTOCOL), "protocol number never logged");
    }

    // A second filing after the return can be approved.
    file_as(&app, &w.supervised, deadline.id).await;
    assert_eq!(FilingProof::all_for(&returned).await?.len(), 2);
    app.post(url(deadline.id, "conclusao"))
        .acting_as(&w.autonomous)
        .form([("proof_matches", "1")])
        .await
        .assert_redirect();
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Completed);

    Ok(())
}

#[laravel::test]
async fn forbidden_transitions_are_pt_br_validation_errors(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let assignee = Some(w.admin.id);
    let triage = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::Triage, None).await;
    let assigned = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::Assigned, assignee).await;
    let in_progress = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, assignee).await;
    let filed = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::Filed, assignee).await;
    let completed = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        assignee_id: assignee,
        workflow_status: Some(WorkflowStatus::Completed),
        completed_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let assign = || vec![("assignee_id", w.autonomous.id.to_string())];
    let cases: Vec<(&Deadline, &str, Form)> = vec![
        (&triage, "inicio", vec![]),
        (&triage, "conclusao", vec![("proof_matches", "1".into())]),
        (&triage, "devolucao", vec![("reason", "Motivo qualquer".into())]),
        (&assigned, "conclusao", vec![("proof_matches", "1".into())]),
        (&assigned, "devolucao", vec![("reason", "Motivo qualquer".into())]),
        (&in_progress, "inicio", vec![]),
        (&in_progress, "conclusao", vec![("proof_matches", "1".into())]),
        (&in_progress, "devolucao", vec![("reason", "Motivo qualquer".into())]),
        (&filed, "atribuicao", assign()),
        (&filed, "inicio", vec![]),
        (&completed, "atribuicao", assign()),
        (&completed, "inicio", vec![]),
        (&completed, "conclusao", vec![("proof_matches", "1".into())]),
        (&completed, "devolucao", vec![("reason", "Motivo qualquer".into())]),
    ];
    for (deadline, action, form) in cases {
        let before = deadline.workflow();
        app.post(url(deadline.id, action))
            .acting_as(&w.admin)
            .from(&format!("/erp/juridico/prazos/{}", deadline.id))
            .form(form)
            .await
            .assert_invalid(&["workflow"]);
        assert_eq!(status_of(deadline.id).await, before, "{action} on {before:?}");
    }

    for deadline in [&triage, &assigned, &filed, &completed] {
        app.post(url(deadline.id, "protocolo"))
            .acting_as(&w.admin)
            .from(&format!("/erp/juridico/prazos/{}", deadline.id))
            .form(filing_form(PAST))
            .attach("proof", pdf())
            .await
            .assert_invalid(&["workflow"]);
    }
    app.assert_database_count("filing_proofs", 0).await;

    // A filed deadline with no proof (e.g. data from elsewhere) cannot be checked either.
    app.post(url(filed.id, "conclusao"))
        .acting_as(&w.autonomous)
        .from(&format!("/erp/juridico/prazos/{}", filed.id))
        .form([("proof_matches", "1")])
        .await
        .assert_invalid_messages(&[("workflow", "não tem comprovante")]);

    Ok(())
}

#[laravel::test]
async fn only_the_assignee_starts_and_only_eligible_lawyers_are_assigned(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = deadline_in(
        w.firm_a.id,
        w.case_a.id,
        WorkflowStatus::Assigned,
        Some(w.autonomous.id),
    )
    .await;

    app.post(url(deadline.id, "inicio"))
        .acting_as(&w.admin)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .await
        .assert_invalid_messages(&[("workflow", "Somente o responsável")]);

    // The collaborator cannot manage cases, so could never work the deadline; another firm's admin is not a member.
    for assignee in [&w.collaborator, &w.admin_b] {
        app.post(url(deadline.id, "atribuicao"))
            .acting_as(&w.admin)
            .from(&format!("/erp/juridico/prazos/{}", deadline.id))
            .form([("assignee_id", assignee.id.to_string())])
            .await
            .assert_invalid(&["assignee_id"]);
    }

    // Reassignment keeps the status outside triage.
    app.post(url(deadline.id, "atribuicao"))
        .acting_as(&w.admin)
        .form([("assignee_id", w.supervised.id.to_string())])
        .await
        .assert_redirect();
    let reassigned = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(reassigned.assignee_id, Some(w.supervised.id));
    assert_eq!(reassigned.workflow(), WorkflowStatus::Assigned);
    assert_logged(
        deadline.id,
        "deadline.assigned",
        json!({ "from": "assigned", "to": "assigned", "assignee_id": w.supervised.id,
                "previous_assignee_id": w.autonomous.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn filing_requires_a_real_small_proof_and_a_past_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let deadline = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, Some(w.admin.id)).await;
    let back = format!("/erp/juridico/prazos/{}", deadline.id);

    // No file at all.
    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(PAST))
        .await
        .assert_invalid_messages(&[("proof", "Anexe o comprovante")]);

    // Text renamed to .pdf: the type is read from the content, not the name.
    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(PAST))
        .attach(
            "proof",
            Attachment::from_data(b"hello, not a pdf".to_vec(), "recibo.pdf"),
        )
        .await
        .assert_invalid_messages(&[("proof", "PDF, JPG ou PNG")]);

    // A real PDF header, over 5 MB.
    let mut big = b"%PDF-1.4\n".to_vec();
    big.resize(5 * 1024 * 1024 + 10, b'0');
    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(PAST))
        .attach("proof", Attachment::from_data(big, "recibo.pdf"))
        .await
        .assert_invalid_messages(&[("proof", "no máximo 5 MB")]);

    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(FUTURE))
        .attach("proof", pdf())
        .await
        .assert_invalid_messages(&[("filed_at", "não podem estar no futuro")]);

    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form([("protocol_number", ""), ("filed_at", "ontem")])
        .attach("proof", pdf())
        .await
        .assert_invalid(&["protocol_number"]);

    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form([("protocol_number", PROTOCOL), ("filed_at", "ontem")])
        .attach("proof", pdf())
        .await
        .assert_invalid_messages(&[("filed_at", "data e hora válidas")]);

    assert_eq!(status_of(deadline.id).await, WorkflowStatus::InProgress);
    app.assert_database_count("filing_proofs", 0).await;

    // A PNG is accepted too.
    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .form(filing_form(PAST))
        .attach("proof", Attachment::fake_image("print.png", 40, 40))
        .await
        .assert_redirect();
    let proof = FilingProof::latest_for(&deadline).await?.expect("proof");
    assert_eq!(proof.mime, "image/png");

    Ok(())
}

#[laravel::test]
async fn a_filing_after_the_fatal_date_is_accepted_with_a_warning(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let deadline = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        assignee_id: Some(w.admin.id),
        workflow_status: Some(WorkflowStatus::InProgress),
        soft_deadline: date(2026, 1, 5),
        fatal_deadline: date(2026, 1, 9),
    })
    .await?;

    app.post(url(deadline.id, "protocolo"))
        .acting_as(&w.admin)
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_redirect()
        .assert_session_has(
            "warning",
            "Protocolo registrado após o prazo fatal, no horário local do juízo (America/Sao_Paulo; Art. 213, \
             parágrafo único, CPC). Verifique a tempestividade antes da conferência.",
        );

    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Filed);
    assert_logged(deadline.id, "deadline.filed", json!({ "after_fatal_deadline": true })).await;

    Ok(())
}

#[laravel::test]
async fn proofs_download_privately_and_only_through_their_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let deadline = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, Some(w.admin.id)).await;
    file_as(&app, &w.admin, deadline.id).await;
    let proof = FilingProof::latest_for(&deadline).await?.expect("proof");

    // Stored as encrypted Vault ciphertext under the firm, never under the client's filename.
    assert!(
        proof
            .storage_path
            .starts_with(&format!("firms/{}/documents/", w.firm_a.id))
    );
    assert!(proof.storage_path.ends_with(".enc"));
    assert!(!proof.storage_path.contains("recibo"));
    disk.assert_exists(&proof.storage_path).await;
    assert!(!proof.is_encrypted);
    let stored = disk.get_with_limit(&proof.storage_path, 1024 * 1024).await?;
    assert!(!String::from_utf8_lossy(&stored).contains(PDF_MARKER));
    assert_eq!(proof.sha256.len(), 64);

    let download = format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id);
    // Viewers of the case (the collaborator holds law.cases.view) may download.
    let response = app.get(&download).acting_as(&w.collaborator).await;
    response
        .assert_ok()
        .assert_download(&proof.download_name())
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("content-type", "application/pdf");
    assert!(response.text().contains(PDF_MARKER));

    // Another firm's admin, and the proof through another deadline or another firm's deadline: 404.
    app.get(&download).acting_as(&w.admin_b).await.assert_not_found();
    let other = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, Some(w.admin.id)).await;
    app.get(format!("/erp/juridico/prazos/{}/comprovantes/{}", other.id, proof.id))
        .acting_as(&w.admin)
        .await
        .assert_not_found();
    app.get(format!(
        "/erp/juridico/prazos/{}/comprovantes/{}",
        w.deadline_b.id, proof.id
    ))
    .acting_as(&w.admin_b)
    .await
    .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_sealed_cases_proof_is_encrypted_and_hidden_from_non_members(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: SEALED_TITLE_TEXT,
        responsible_user_id: Some(w.autonomous.id),
    })
    .await?;
    sealed.seal(w.admin.id).await?;
    let deadline = deadline_in(
        w.firm_a.id,
        sealed.id,
        WorkflowStatus::InProgress,
        Some(w.autonomous.id),
    )
    .await;

    file_as(&app, &w.autonomous, deadline.id).await;
    let proof = FilingProof::latest_for(&deadline).await?.expect("proof");

    assert!(proof.is_encrypted);
    assert!(proof.storage_path.ends_with(".enc"));
    let stored = disk.get_with_limit(&proof.storage_path, 1024 * 1024).await?;
    let stored = String::from_utf8_lossy(&stored);
    assert!(
        !stored.contains(PDF_MARKER) && !stored.contains("%PDF"),
        "file encrypted at rest"
    );
    assert_ne!(proof.protocol_number, PROTOCOL, "protocol number encrypted at rest");
    assert_eq!(proof.protocol_number_text()?, PROTOCOL);

    let download = format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id);
    let response = app.get(&download).acting_as(&w.admin).await;
    response.assert_ok().assert_download(&proof.download_name());
    assert!(response.text().contains(PDF_MARKER), "members get the plaintext");
    assert!(!proof.download_name().contains("Joaquim"));

    // The supervised lawyer is not on the allow-list: every route is a 404.
    app.get(&download).acting_as(&w.supervised).await.assert_not_found();
    app.get(format!("/erp/juridico/prazos/{}", deadline.id))
        .acting_as(&w.supervised)
        .await
        .assert_not_found();
    for action in ["atribuicao", "inicio", "protocolo", "conclusao", "devolucao"] {
        app.post(url(deadline.id, action))
            .acting_as(&w.supervised)
            .form([("proof_matches", "1"), ("reason", "Motivo qualquer")])
            .await
            .assert_not_found();
    }

    // A lawyer outside the allow-list cannot be assigned either.
    let open = deadline_in(
        w.firm_a.id,
        sealed.id,
        WorkflowStatus::InProgress,
        Some(w.autonomous.id),
    )
    .await;
    app.post(url(open.id, "atribuicao"))
        .acting_as(&w.admin)
        .from(&format!("/erp/juridico/prazos/{}", open.id))
        .form([("assignee_id", w.supervised.id.to_string())])
        .await
        .assert_invalid(&["assignee_id"]);

    // Members see the real case text on the page; the log has ids only.
    app.get(format!("/erp/juridico/prazos/{}", deadline.id))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .equals("deadline.case_title", SEALED_TITLE_TEXT)
        .equals("proofs.0.protocol_number", PROTOCOL);
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(deadline.id))
        .get()
        .await?;
    for log in logs {
        let metadata = log.metadata.to_string();
        assert!(!metadata.contains("Joaquim") && !metadata.contains(PROTOCOL));
    }

    Ok(())
}

#[laravel::test]
async fn another_firms_deadline_is_not_found_on_every_route(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let id = w.deadline_b.id;

    app.get(format!("/erp/juridico/prazos/{id}"))
        .acting_as(&w.admin)
        .await
        .assert_not_found();
    for action in ["atribuicao", "inicio", "conclusao", "devolucao"] {
        app.post(url(id, action))
            .acting_as(&w.admin)
            .form([
                ("assignee_id", w.admin.id.to_string()),
                ("proof_matches", "1".to_string()),
                ("reason", "Motivo qualquer".to_string()),
            ])
            .await
            .assert_not_found();
    }
    app.post(url(id, "protocolo"))
        .acting_as(&w.admin)
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_not_found();

    assert_eq!(status_of(id).await, WorkflowStatus::Assigned);
    app.assert_database_count("filing_proofs", 0).await;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 0);

    Ok(())
}

#[laravel::test]
async fn each_action_needs_its_permission(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let assigned = deadline_in(
        w.firm_a.id,
        w.case_a.id,
        WorkflowStatus::Assigned,
        Some(w.collaborator.id),
    )
    .await;
    let in_progress = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, Some(w.admin.id)).await;
    file_as(&app, &w.admin, in_progress.id).await;

    // The collaborator only views cases (law.cases.view): may open the page, may not work the deadline.
    app.get(format!("/erp/juridico/prazos/{}", assigned.id))
        .acting_as(&w.collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("abilities.assign", false)
        .equals("abilities.start", false);
    app.post(url(assigned.id, "atribuicao"))
        .acting_as(&w.collaborator)
        .form([("assignee_id", w.admin.id.to_string())])
        .await
        .assert_forbidden();
    app.post(url(assigned.id, "inicio"))
        .acting_as(&w.collaborator)
        .await
        .assert_forbidden();
    app.post(url(in_progress.id, "protocolo"))
        .acting_as(&w.collaborator)
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_forbidden();

    // The supervised lawyer manages cases but does not hold law.deadlines.double_check.
    for (action, form) in [
        ("conclusao", [("proof_matches", "1")]),
        ("devolucao", [("reason", "Motivo qualquer")]),
    ] {
        app.post(url(in_progress.id, action))
            .acting_as(&w.supervised)
            .form(form)
            .await
            .assert_forbidden();
    }
    assert_eq!(status_of(in_progress.id).await, WorkflowStatus::Filed);

    app.get(format!("/erp/juridico/prazos/{}", in_progress.id))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .equals("abilities.check", true)
        .equals("abilities.is_filer", false);

    Ok(())
}

#[laravel::test]
async fn new_deadlines_without_an_assignee_land_in_triage_and_the_list_filters_by_status(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Consulta pré-processual",
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000029",
        availability_date: date(2026, 9, 4),
        legal_case_id: Some(case.id),
        match_reason: Some("manual".to_string()),
        status: "matched",
    })
    .await?;

    app.post(format!("/erp/juridico/publicacoes/{}/prazos", publication.id))
        .acting_as(&w.admin)
        .form([
            ("title", "Manifestação"),
            ("kind", "procedural"),
            ("length", "15"),
            ("unit", "business_days"),
            ("soft_offset_days", "2"),
        ])
        .await
        .assert_redirect();
    let from_publication = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case.id))
        .first()
        .await?
        .expect("deadline");
    assert_eq!(from_publication.workflow_status, Some(WorkflowStatus::Triage));

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form([
            ("legal_case_id", w.case_a.id.to_string()),
            ("title", "Contestação".to_string()),
            ("kind", "procedural".to_string()),
            ("trigger_kind", "availability".to_string()),
            ("trigger_date", "2026-09-04".to_string()),
            ("length", "15".to_string()),
            ("unit", "business_days".to_string()),
            ("assignee_id", w.autonomous.id.to_string()),
            ("soft_offset_days", "2".to_string()),
        ])
        .await
        .assert_redirect();
    let assigned = Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case_a.id))
        .first()
        .await?
        .expect("deadline");
    assert_eq!(assigned.workflow_status, Some(WorkflowStatus::Assigned));

    // A factory row (NULL column) with an assignee counts as assigned in the filter too.
    create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        assignee_id: Some(w.admin.id),
    })
    .await?;

    app.get("/erp/juridico/prazos?workflow_status=triage")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.id", from_publication.id)
        .equals("deadlines.0.workflow_status", "triage");
    app.get("/erp/juridico/prazos?workflow_status=assigned")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 2);
    app.get("/erp/juridico/prazos?workflow_status=filed")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 0);

    // The detail route does not shadow the static deadline pages.
    app.get("/erp/juridico/prazos/novo")
        .acting_as(&w.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Deadlines/Create");
    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days",
        w.case_a.id
    ))
    .acting_as(&w.admin)
    .await
    .assert_ok()
    .assert_json_path("ready", true);

    Ok(())
}

#[laravel::test]
async fn the_filer_cannot_return_their_own_filing(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(VAULT_DISK)?;
    let deadline = deadline_in(
        w.firm_a.id,
        w.case_a.id,
        WorkflowStatus::InProgress,
        Some(w.autonomous.id),
    )
    .await;
    file_as(&app, &w.autonomous, deadline.id).await;

    app.post(url(deadline.id, "devolucao"))
        .acting_as(&w.autonomous)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .form([("reason", "Quero corrigir o anexo")])
        .await
        .assert_invalid_messages(&[("workflow", "quem protocolou não pode conferir")]);
    assert_eq!(status_of(deadline.id).await, WorkflowStatus::Filed);

    Ok(())
}

#[laravel::test]
async fn sealing_a_case_reencrypts_proof_metadata_without_changing_vault_ciphertext(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let mut case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: SEALED_TITLE_TEXT,
        responsible_user_id: Some(w.autonomous.id),
    })
    .await?;
    let deadline = deadline_in(w.firm_a.id, case.id, WorkflowStatus::InProgress, Some(w.autonomous.id)).await;
    file_as(&app, &w.autonomous, deadline.id).await;
    app.post(url(deadline.id, "devolucao"))
        .acting_as(&w.admin)
        .form([("reason", "Recibo ilegível")])
        .await
        .assert_redirect();
    let plain = FilingProof::latest_for(&deadline).await?.expect("proof");
    assert!(!plain.is_encrypted);
    let stored_before = disk.get_with_limit(&plain.storage_path, 1024 * 1024).await?;

    case.seal(w.admin.id).await?;

    let sealed = FilingProof::find_or_fail(plain.id).await?;
    assert!(sealed.is_encrypted);
    assert!(sealed.storage_path.ends_with(".enc"));
    assert_eq!(sealed.storage_path, plain.storage_path);
    let stored = disk.get_with_limit(&sealed.storage_path, 1024 * 1024).await?;
    assert_eq!(stored, stored_before);
    assert!(!String::from_utf8_lossy(&stored).contains(PDF_MARKER));
    assert_ne!(sealed.protocol_number, PROTOCOL);
    assert_ne!(sealed.return_reason.as_deref(), Some("Recibo ilegível"));
    assert_eq!(sealed.protocol_number_text()?, PROTOCOL);
    assert_eq!(sealed.return_reason_text()?.as_deref(), Some("Recibo ilegível"));
    assert_eq!(sealed.sha256, plain.sha256, "integrity value describes the plaintext");
    let response = app
        .get(format!(
            "/erp/juridico/prazos/{}/comprovantes/{}",
            deadline.id, sealed.id
        ))
        .acting_as(&w.autonomous)
        .await;
    response.assert_ok();
    assert!(response.text().contains(PDF_MARKER));

    case.unseal().await?;

    let restored = FilingProof::find_or_fail(plain.id).await?;
    assert!(!restored.is_encrypted);
    assert_eq!(restored.storage_path, plain.storage_path);
    assert_eq!(restored.protocol_number, PROTOCOL);
    assert_eq!(
        disk.get_with_limit(&restored.storage_path, 1024 * 1024).await?,
        stored_before
    );
    assert!(restored.contents().await?.starts_with(b"%PDF"));

    Ok(())
}
