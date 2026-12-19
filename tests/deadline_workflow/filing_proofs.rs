use super::support::{
    PAST, PDF_MARKER, PROTOCOL, SEALED_TITLE_TEXT, World, assert_logged, deadline_in, file_as, filing_form, pdf,
    status_of, url, world,
};
use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingProof, LegalCase};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

const FUTURE: &str = "2099-01-10T10:30";

#[laravel::test]
async fn filing_requires_a_real_small_proof_and_a_past_date(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    storage::fake(VAULT_DISK)?;
    let deadline = deadline_in(w.firm_a.id, w.case_a.id, WorkflowStatus::InProgress, Some(w.admin.id)).await;
    assert_bad_proof_files_are_rejected(&app, &w, deadline.id).await;
    assert_bad_fields_are_rejected(&app, &w, deadline.id).await;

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

async fn assert_bad_proof_files_are_rejected(app: &Application, w: &World, deadline_id: i64) {
    let back = format!("/erp/juridico/prazos/{deadline_id}");

    // No file at all.
    app.post(url(deadline_id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(PAST))
        .await
        .assert_invalid_messages(&[("proof", "Anexe o comprovante")]);

    // Text renamed to .pdf: the type is read from the content, not the name.
    app.post(url(deadline_id, "protocolo"))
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
    app.post(url(deadline_id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(PAST))
        .attach("proof", Attachment::from_data(big, "recibo.pdf"))
        .await
        .assert_invalid_messages(&[("proof", "no máximo 5 MB")]);
}

async fn assert_bad_fields_are_rejected(app: &Application, w: &World, deadline_id: i64) {
    let back = format!("/erp/juridico/prazos/{deadline_id}");
    app.post(url(deadline_id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form(filing_form(FUTURE))
        .attach("proof", pdf())
        .await
        .assert_invalid_messages(&[("filed_at", "não podem estar no futuro")]);

    app.post(url(deadline_id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form([("protocol_number", ""), ("filed_at", "ontem")])
        .attach("proof", pdf())
        .await
        .assert_invalid(&["protocol_number"]);

    app.post(url(deadline_id, "protocolo"))
        .acting_as(&w.admin)
        .from(&back)
        .form([("protocol_number", PROTOCOL), ("filed_at", "ontem")])
        .attach("proof", pdf())
        .await
        .assert_invalid_messages(&[("filed_at", "data e hora válidas")]);
}

#[laravel::test]
async fn a_filing_after_the_fatal_date_is_accepted_with_a_warning(app: Application) -> laravel::Result<()> {
    let w = world().await?;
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
    let w = world().await?;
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

    assert_download_is_limited_to_the_case(&app, &w, deadline.id, &proof).await;
    Ok(())
}

async fn assert_download_is_limited_to_the_case(app: &Application, w: &World, deadline_id: i64, proof: &FilingProof) {
    let download = format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline_id, proof.id);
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
}

#[laravel::test]
async fn a_sealed_cases_proof_is_encrypted_and_hidden_from_non_members(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let disk = storage::fake(VAULT_DISK)?;
    let (sealed, deadline) = seed_sealed_deadline(&w).await?;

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

    assert_members_download_the_plaintext(&app, &w, deadline.id, &proof).await;
    assert_outsiders_get_not_found(&app, &w, deadline.id, &proof).await;
    assert_outsider_cannot_be_assigned(&app, &w, sealed.id).await;
    assert_members_see_the_case_text_and_logs_hold_ids_only(&app, &w, deadline.id).await?;
    Ok(())
}

/// A sealed case with a deadline assigned to the autonomous lawyer, who is on the allow-list.
async fn seed_sealed_deadline(w: &World) -> laravel::Result<(LegalCase, Deadline)> {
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
    Ok((sealed, deadline))
}

async fn assert_members_download_the_plaintext(app: &Application, w: &World, deadline_id: i64, proof: &FilingProof) {
    let download = format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline_id, proof.id);
    let response = app.get(&download).acting_as(&w.admin).await;
    response.assert_ok().assert_download(&proof.download_name());
    assert!(response.text().contains(PDF_MARKER), "members get the plaintext");
    assert!(!proof.download_name().contains("Joaquim"));
}

async fn assert_outsiders_get_not_found(app: &Application, w: &World, deadline_id: i64, proof: &FilingProof) {
    // The supervised lawyer is not on the allow-list: every route is a 404.
    let download = format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline_id, proof.id);
    app.get(&download).acting_as(&w.supervised).await.assert_not_found();
    app.get(format!("/erp/juridico/prazos/{}", deadline_id))
        .acting_as(&w.supervised)
        .await
        .assert_not_found();
    for action in ["atribuicao", "inicio", "protocolo", "conclusao", "devolucao"] {
        app.post(url(deadline_id, action))
            .acting_as(&w.supervised)
            .form([("proof_matches", "1"), ("reason", "Motivo qualquer")])
            .await
            .assert_not_found();
    }
}

async fn assert_outsider_cannot_be_assigned(app: &Application, w: &World, sealed_id: i64) {
    // A lawyer outside the allow-list cannot be assigned either.
    let open = deadline_in(
        w.firm_a.id,
        sealed_id,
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
}

async fn assert_members_see_the_case_text_and_logs_hold_ids_only(
    app: &Application,
    w: &World,
    deadline_id: i64,
) -> laravel::Result<()> {
    // Members see the real case text on the page; the log has ids only.
    app.get(format!("/erp/juridico/prazos/{}", deadline_id))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .equals("deadline.case_title", SEALED_TITLE_TEXT)
        .equals("proofs.0.protocol_number", PROTOCOL);
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(deadline_id))
        .get()
        .await?;
    for log in logs {
        let metadata = log.metadata.to_string();
        assert!(!metadata.contains("Joaquim") && !metadata.contains(PROTOCOL));
    }
    Ok(())
}
