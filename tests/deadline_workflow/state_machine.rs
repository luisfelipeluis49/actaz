use super::support::{PAST, PROTOCOL, assert_logged, deadline_in, file_as, filing_form, pdf, status_of, url, world};
use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{ActivityLog, Deadline, FilingProof};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

/// Form fields of a test request.
type Form = Vec<(&'static str, String)>;

#[laravel::test]
async fn a_deadline_goes_from_triage_to_completed_with_a_second_user_checking(app: Application) -> laravel::Result<()> {
    let w = world().await?;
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
    let w = world().await?;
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
    let w = world().await?;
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
    let w = world().await?;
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
