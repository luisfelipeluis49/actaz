use super::support::{
    PAST, PDF_MARKER, PROTOCOL, SEALED_TITLE_TEXT, deadline_in, file_as, filing_form, pdf, status_of, url, world,
};
use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, FilingProof, LegalCase, Publication};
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
    let w = world().await?;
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
