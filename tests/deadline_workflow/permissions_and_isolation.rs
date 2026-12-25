use super::support::{
    PAST, PDF_MARKER, PROTOCOL, SEALED_TITLE_TEXT, World, deadline_in, file_as, filing_form, pdf, shown_proof,
    status_of, url, world,
};
use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, FilingProof, LegalCase, Publication};
use app::services::filing_proofs::FilingProofFiles;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

#[laravel::test]
async fn another_firms_deadline_is_not_found_on_every_route(app: Application) -> laravel::Result<()> {
    let w = world().await?;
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
    let w = world().await?;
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

    assert_collaborator_may_view_but_not_work(&app, &w, assigned.id, in_progress.id).await;
    assert_supervised_cannot_check_and_the_checker_can_see_it(&app, &w, in_progress.id).await;

    Ok(())
}

/// The collaborator only views cases (law.cases.view): may open the page, may not work the deadline.
async fn assert_collaborator_may_view_but_not_work(
    app: &Application,
    w: &World,
    assigned_id: i64,
    in_progress_id: i64,
) {
    app.get(format!("/erp/juridico/prazos/{assigned_id}"))
        .acting_as(&w.collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("abilities.assign", false)
        .equals("abilities.start", false);
    app.post(url(assigned_id, "atribuicao"))
        .acting_as(&w.collaborator)
        .form([("assignee_id", w.admin.id.to_string())])
        .await
        .assert_forbidden();
    app.post(url(assigned_id, "inicio"))
        .acting_as(&w.collaborator)
        .await
        .assert_forbidden();
    app.post(url(in_progress_id, "protocolo"))
        .acting_as(&w.collaborator)
        .form(filing_form(PAST))
        .attach("proof", pdf())
        .await
        .assert_forbidden();
}

/// The supervised lawyer manages cases but does not hold law.deadlines.double_check.
async fn assert_supervised_cannot_check_and_the_checker_can_see_it(app: &Application, w: &World, in_progress_id: i64) {
    for (action, form) in [
        ("conclusao", [("proof_matches", "1")]),
        ("devolucao", [("reason", "Motivo qualquer")]),
    ] {
        app.post(url(in_progress_id, action))
            .acting_as(&w.supervised)
            .form(form)
            .await
            .assert_forbidden();
    }
    assert_eq!(status_of(in_progress_id).await, WorkflowStatus::Filed);

    app.get(format!("/erp/juridico/prazos/{in_progress_id}"))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .equals("abilities.check", true)
        .equals("abilities.is_filer", false);
}

#[laravel::test]
async fn new_deadlines_without_an_assignee_land_in_triage_and_the_list_filters_by_status(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let from_publication = triage_deadline_from_publication(&app, &w).await?;
    assert_assignee_at_creation_is_assigned(&app, &w).await?;

    // A factory row (NULL column) with an assignee counts as assigned in the filter too.
    create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        assignee_id: Some(w.admin.id),
    })
    .await?;

    assert_status_filters(&app, &w, from_publication.id).await;
    assert_static_pages_are_not_shadowed(&app, &w).await;
    Ok(())
}

/// A deadline created from a publication with no assignee lands in triage.
async fn triage_deadline_from_publication(app: &Application, w: &World) -> laravel::Result<Deadline> {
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
    Ok(from_publication)
}

async fn assert_assignee_at_creation_is_assigned(app: &Application, w: &World) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_status_filters(app: &Application, w: &World, triage_id: i64) {
    app.get("/erp/juridico/prazos?workflow_status=triage")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.id", triage_id)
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
}

async fn assert_static_pages_are_not_shadowed(app: &Application, w: &World) {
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
}

#[laravel::test]
async fn the_filer_cannot_return_their_own_filing(app: Application) -> laravel::Result<()> {
    let w = world().await?;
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

async fn return_what_is_shown(app: &Application, w: &World, deadline_id: i64) {
    app.post(url(deadline_id, "devolucao"))
        .acting_as(&w.admin)
        .form([
            ("reason", "Recibo ilegível".to_string()),
            ("proof_id", shown_proof(deadline_id).await),
        ])
        .await
        .assert_redirect();
}

#[laravel::test]
async fn sealing_a_case_reencrypts_proof_metadata_without_changing_vault_ciphertext(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let disk = storage::fake(VAULT_DISK)?;
    let mut case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: SEALED_TITLE_TEXT,
        responsible_user_id: Some(w.autonomous.id),
    })
    .await?;
    let deadline = deadline_in(w.firm_a.id, case.id, WorkflowStatus::InProgress, Some(w.autonomous.id)).await;
    file_as(&app, &w.autonomous, deadline.id).await;
    return_what_is_shown(&app, &w, deadline.id).await;
    let plain = FilingProof::latest_for(&deadline).await?.expect("proof");
    assert!(!plain.is_encrypted);
    let stored_before = disk.get_with_limit(&plain.storage_path, 1024 * 1024).await?;

    case.seal(w.admin.id).await?;

    let sealed = FilingProof::find_or_fail(plain.id).await?;
    assert_sealed_proof_metadata(&sealed, &plain)?;
    let stored = disk.get_with_limit(&sealed.storage_path, 1024 * 1024).await?;
    assert_eq!(stored, stored_before);
    assert!(!String::from_utf8_lossy(&stored).contains(PDF_MARKER));
    assert_members_read_the_sealed_proof(&app, &w, deadline.id, sealed.id).await;

    case.unseal().await?;

    let restored = assert_restored_proof_matches(&plain).await?;
    assert_eq!(
        disk.get_with_limit(&restored.storage_path, 1024 * 1024).await?,
        stored_before
    );
    Ok(())
}

/// Sealing keeps the ciphertext path and the integrity value, and re-encrypts the protocol and the return reason.
fn assert_sealed_proof_metadata(sealed: &FilingProof, plain: &FilingProof) -> laravel::Result<()> {
    assert!(sealed.is_encrypted);
    assert!(sealed.storage_path.ends_with(".enc"));
    assert_eq!(sealed.storage_path, plain.storage_path);
    assert_ne!(sealed.protocol_number, PROTOCOL);
    assert_ne!(sealed.return_reason.as_deref(), Some("Recibo ilegível"));
    assert_eq!(sealed.protocol_number_text()?, PROTOCOL);
    assert_eq!(sealed.return_reason_text()?.as_deref(), Some("Recibo ilegível"));
    assert_eq!(sealed.sha256, plain.sha256, "integrity value describes the plaintext");
    Ok(())
}

async fn assert_members_read_the_sealed_proof(app: &Application, w: &World, deadline_id: i64, proof_id: i64) {
    let response = app
        .get(format!("/erp/juridico/prazos/{deadline_id}/comprovantes/{proof_id}"))
        .acting_as(&w.autonomous)
        .await;
    response.assert_ok();
    assert!(response.text().contains(PDF_MARKER));
}

/// After unsealing the proof is plaintext again, at the same path.
async fn assert_restored_proof_matches(plain: &FilingProof) -> laravel::Result<FilingProof> {
    let restored = FilingProof::find_or_fail(plain.id).await?;
    assert!(!restored.is_encrypted);
    assert_eq!(restored.storage_path, plain.storage_path);
    assert_eq!(restored.protocol_number, PROTOCOL);
    assert!(restored.contents().await?.starts_with(b"%PDF"));
    Ok(restored)
}
