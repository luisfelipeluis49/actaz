use super::{ScriptedProvider, app_with_gemini, call_documentos_exigidos, minimal_pdf, setup_fixture};
use app::models::{DocumentRequirement, DocumentValidationResult};
use app::services::agent_runtime::{RuntimeLlmOverride, SEALED_PLACEHOLDER};
use app::services::agents::ContentPart;
use app::services::document_validation::{self, ModelValidationOutput, evaluate_findings};
use app::services::vault::{NewDocument, store_bytes};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use laravel::{crypt, db};
use serde_json::json;
use std::sync::Arc;

#[test]
fn deterministic_age_kind_and_indeterminado_evaluation() {
    let today: civil::Date = "2026-12-06".parse().unwrap();

    // 1. Within max_age_days -> ok
    let ok_output = ModelValidationOutput {
        detected_kind: "comprovante_residencia".to_string(),
        legibility: "ok".to_string(),
        detected_issue_date: Some("2026-10-01".to_string()),
        detected_expiry_date: None,
        holder_name_matches: "match".to_string(),
        completeness: "complete".to_string(),
        confidence: "high".to_string(),
        issues: vec![],
        summary: "OK".to_string(),
    };
    let eval = evaluate_findings("comprovante_residencia", Some(90), &ok_output, today);
    assert_eq!(eval.outcome, "ok");
    assert_eq!(eval.kind_matches, Some(true));
    assert_eq!(eval.age_days, Some(66));
    assert_eq!(eval.within_max_age, Some(true));

    // 2. Older than max_age_days -> requer_atencao
    let old_output = ModelValidationOutput {
        detected_issue_date: Some("2026-08-01".to_string()),
        ..ok_output.clone()
    };
    let eval_old = evaluate_findings("comprovante_residencia", Some(90), &old_output, today);
    assert_eq!(eval_old.outcome, "requer_atencao");
    assert_eq!(eval_old.age_days, Some(127));
    assert_eq!(eval_old.within_max_age, Some(false));

    // 3. Kind mismatch -> requer_atencao
    let mismatch_output = ModelValidationOutput {
        detected_kind: "cpf".to_string(),
        ..ok_output.clone()
    };
    let eval_mismatch = evaluate_findings("comprovante_residencia", Some(90), &mismatch_output, today);
    assert_eq!(eval_mismatch.outcome, "requer_atencao");
    assert_eq!(eval_mismatch.kind_matches, Some(false));

    // 4. Indeterminado -> never guessed, flagged for staff
    let indet_output = ModelValidationOutput {
        detected_kind: "indeterminado".to_string(),
        legibility: "indeterminado".to_string(),
        detected_issue_date: None,
        detected_expiry_date: None,
        holder_name_matches: "indeterminado".to_string(),
        completeness: "indeterminado".to_string(),
        confidence: "indeterminado".to_string(),
        issues: vec![],
        summary: "".to_string(),
    };
    let eval_indet = evaluate_findings("rg_cnh", Some(90), &indet_output, today);
    assert_eq!(eval_indet.outcome, "requer_atencao");
    assert_eq!(eval_indet.kind_matches, None);
    assert_eq!(eval_indet.within_max_age, None);
    assert!(!eval_indet.issues.is_empty());

    // 5. Future detected_issue_date is flagged even when max_age_days is None
    let future_output = ModelValidationOutput {
        detected_kind: "rg_cnh".to_string(),
        detected_issue_date: Some("2026-12-10".to_string()),
        ..ok_output.clone()
    };
    let eval_future = evaluate_findings("rg_cnh", None, &future_output, today);
    assert_eq!(eval_future.outcome, "requer_atencao");
    assert_eq!(eval_future.within_max_age, Some(false));
    assert!(
        eval_future
            .issues
            .iter()
            .any(|i| i.contains("Data de emissão posterior à data atual.")),
        "future issue date must be flagged even when max_age_days is None"
    );

    // 6. Issues count and lengths are bounded
    let many_issues_output = ModelValidationOutput {
        issues: (0..30)
            .map(|idx| format!("Problema #{idx}: {}", "x".repeat(400)))
            .collect(),
        summary: "s".repeat(1500),
        ..ok_output
    };
    let eval_bounded = evaluate_findings("comprovante_residencia", Some(90), &many_issues_output, today);
    assert!(eval_bounded.issues.len() <= 20);
    assert!(eval_bounded.issues.iter().all(|i| i.chars().count() <= 300));
    assert!(eval_bounded.summary.chars().count() <= 1000);
}

#[laravel::test]
async fn policy_and_cross_firm_isolation_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, collaborator, _firm_b, admin_b, contact, legal_case) = setup_fixture(true).await?;

    // Collaborator without `documentos.validar` gets 403
    app.post(format!("/erp/juridico/processos/{}/documentos-exigidos", legal_case.id))
        .json(json!({
            "label": "RG",
            "expected_kind": "rg_cnh",
            "max_age_days": null,
            "contact_id": contact.id,
        }))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    // Admin A creates requirement
    app.post(format!("/erp/juridico/processos/{}/documentos-exigidos", legal_case.id))
        .json(json!({
            "label": "Comprovante de residência",
            "expected_kind": "comprovante_residencia",
            "max_age_days": 90,
            "contact_id": contact.id,
        }))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    let req = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_a.id) & DocumentRequirement::legal_case_id.eq(legal_case.id))
        .first()
        .await?
        .expect("created requirement");

    // Cross-firm Admin B gets 404 on every endpoint
    app.post(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/decisao",
        legal_case.id, req.id
    ))
    .json(json!({ "status": "validado" }))
    .acting_as(&admin_b)
    .await
    .assert_not_found();

    app.delete(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}",
        legal_case.id, req.id
    ))
    .acting_as(&admin_b)
    .await
    .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn ai_gate_off_uses_manual_validation_with_zero_provider_calls(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(false).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Comprovante")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Comprovante",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Manual);
    assert!(
        provider.requests().is_empty(),
        "zero provider calls when AI gate is off"
    );

    let refreshed = DocumentRequirement::find_or_fail(req.id).await?;
    assert!(refreshed.manual_validation);
    assert_eq!(refreshed.status, "recebido");

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn sealed_case_never_sends_document_or_case_data_to_provider(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, mut legal_case) = setup_fixture(true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let text = legal_case.text();
    legal_case.write_text(text, true).await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("RG sigiloso")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "RG",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Sealed);
    assert!(
        provider.requests().is_empty(),
        "sealed case must never reach LLM provider"
    );

    // Agent tool `documentos_exigidos` also returns SEALED_PLACEHOLDER
    let tool_out = call_documentos_exigidos(&admin_a, firm_a.id, legal_case.id, provider.as_ref()).await?;
    assert_eq!(tool_out.outcome, "sealed_placeholder");
    assert_eq!(tool_out.result["message"], SEALED_PLACEHOLDER);

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn validation_is_append_only_minimal_pii_and_staff_confirmed(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Comprovante de residência")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Conta de Luz",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Queued);

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let user_msg = format!("{:?}", requests[0].turns);
    assert!(user_msg.contains("Maria Clara Oliveira"), "contact name sent");
    assert!(!user_msg.contains("maria@cliente.com.br"), "email must not be sent");
    assert!(!user_msg.contains("11999990000"), "phone must not be sent");
    assert!(!user_msg.contains("1000222-33.2026.8.26.0100"), "CNJ must not be sent");
    assert!(matches!(
        requests[0].turns[1],
        app::services::agents::AgentTurn::Message(ref m) if m.parts.iter().any(|p| matches!(p, ContentPart::Document { .. }))
    ));

    // Status is `recebido` (never auto-validated)
    let refreshed = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(refreshed.status, "recebido");

    // Re-validation creates a second append-only result
    let mut req = refreshed;
    document_validation::validate(&admin_a, &mut req, &doc).await?;
    let results = DocumentValidationResult::query()
        .filter(DocumentValidationResult::firm_id.eq(firm_a.id) & DocumentValidationResult::requirement_id.eq(req.id))
        .order_by(DocumentValidationResult::id.asc())
        .get()
        .await?;
    assert_eq!(results.len(), 2);

    // Append-only trigger rejects plain UPDATE and DELETE
    let first_id = results[0].id;
    let upd_err = db::query!("UPDATE document_validation_results SET outcome = 'error' WHERE id = {first_id}")
        .update()
        .await;
    assert!(upd_err.is_err());
    let del_err = db::query!("DELETE FROM document_validation_results WHERE id = {first_id}")
        .delete()
        .await;
    assert!(del_err.is_err());

    // Staff confirms `validado`
    app.post(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/decisao",
        legal_case.id, req.id
    ))
    .json(json!({ "status": "validado", "notes": "Conferido pela equipe." }))
    .acting_as(&admin_a)
    .await
    .assert_redirect();

    let decided = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(decided.status, "validado");
    assert_eq!(decided.reviewed_by_id, Some(admin_a.id));
    assert!(decided.reviewed_at.is_some());

    // Agent tool `documentos_exigidos` exposes statuses and findings (no file bytes)
    let tool_out = call_documentos_exigidos(&admin_a, firm_a.id, legal_case.id, provider.as_ref()).await?;
    assert_eq!(tool_out.outcome, "ok");
    assert_eq!(tool_out.result["requirements"][0]["status"], "validado");

    Ok(())
}
