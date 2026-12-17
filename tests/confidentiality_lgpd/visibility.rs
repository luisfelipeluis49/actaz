use app::models::{
    BreakGlassRequest, CONFIDENTIAL_VIEW_ALL_PERMISSION, ConfidentialAccessLog, InAppNotification, LEVEL_CONFIDENCIAL,
    LEVEL_NORMAL, LegalCase,
};
use app::services::agent_runtime::case_context::{CaseAccess, resolve_case};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{grant_permission_to_user, setup_fixture};

#[laravel::test]
async fn confidentiality_levels_visibility_lowering_and_sealed_isolation(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture().await?;

    // New case created via handler defaults to firm's default (`confidencial`), adding creator to team.
    app.post("/erp/juridico/processos")
        .acting_as(&lawyer_1)
        .form(vec![
            ("title", "Caso Confidencial Padrão".to_string()),
            ("case_type", "extrajudicial".to_string()),
            ("subject", "Consultoria societária".to_string()),
            ("status", "active".to_string()),
        ])
        .await
        .assert_redirect();

    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_a.id) & LegalCase::title.eq("Caso Confidencial Padrão"))
        .first()
        .await?
        .expect("case created");
    assert_eq!(case.confidentiality_level, LEVEL_CONFIDENCIAL);
    assert!(!case.is_sealed);

    // Team member (creator) sees it and writes a confidential access log.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer_1)
        .await
        .assert_ok();

    let logs = ConfidentialAccessLog::query()
        .filter(
            ConfidentialAccessLog::firm_id.eq(firm_a.id)
                & ConfidentialAccessLog::resource_type.eq("legal_case")
                & ConfidentialAccessLog::resource_id.eq(case.id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].action, "open");

    // Append-only trigger rejects UPDATE and DELETE on confidential_access_logs.
    let log_id = logs[0].id;
    assert!(
        db::query!("UPDATE confidential_access_logs SET action = 'download' WHERE id = {log_id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        db::query!("DELETE FROM confidential_access_logs WHERE id = {log_id}")
            .delete()
            .await
            .is_err()
    );

    // Non-team lawyer_2 gets 404; cross-firm admin_b gets 404.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin_b)
        .await
        .assert_status(404);

    // Admin with `confidencial.ver_todos` sees it.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin_a)
        .await
        .assert_ok();

    // Granting `confidencial.ver_todos` to lawyer_2 lets them see it too.
    grant_permission_to_user(firm_a.id, lawyer_2.id, CONFIDENTIAL_VIEW_ALL_PERMISSION).await?;
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_ok();

    // Lowering confidentiality_level without reason fails; with reason succeeds and logs.
    app.patch(format!("/erp/juridico/cases/{}/confidencialidade", case.id))
        .acting_as(&lawyer_1)
        .from(&format!("/erp/juridico/cases/{}", case.id))
        .form(vec![("confidentiality_level", LEVEL_NORMAL.to_string())])
        .await
        .assert_redirect_back_with_errors(&["reason"]);

    app.patch(format!("/erp/juridico/cases/{}/confidencialidade", case.id))
        .acting_as(&lawyer_1)
        .form(vec![
            ("confidentiality_level", LEVEL_NORMAL.to_string()),
            ("reason", "Cliente autorizou compartilhamento interno.".to_string()),
        ])
        .await
        .assert_redirect();

    let updated = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(updated.confidentiality_level, LEVEL_NORMAL);

    // Sealed (`sigiloso`) still never reaches LLM via `case_context::resolve_case`.
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Segredo Supremo",
        responsible_user_id: admin_a.id,
    })
    .await?;
    sealed.seal(admin_a.id).await?;
    assert!(matches!(
        resolve_case(&admin_a, firm_a.id, sealed.id).await?,
        CaseAccess::Sealed { .. }
    ));

    Ok(())
}

#[laravel::test]
async fn vault_confidential_visibility_and_access_logging(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture().await?;

    let doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Contrato Confidencial",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4 test".to_vec(),
    )
    .await?;

    let doc_id = doc.id;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = {doc_id}")
        .update()
        .await?;

    // Non-uploader without `confidencial.ver_todos` gets 404 on download; cross-firm gets 404.
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(&lawyer_2)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(&admin_b)
        .await
        .assert_status(404);

    // Uploader and admin can download, and download writes `confidential_access_logs`.
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(&admin_a)
        .await
        .assert_ok();

    let logs = ConfidentialAccessLog::query()
        .filter(
            ConfidentialAccessLog::firm_id.eq(firm_a.id)
                & ConfidentialAccessLog::resource_type.eq("vault_document")
                & ConfidentialAccessLog::resource_id.eq(doc_id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].action, "download");

    Ok(())
}

#[laravel::test]
async fn break_glass_request_sod_approval_expiry_and_sigiloso_refusal(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture().await?;

    let case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Confidencial BreakGlass",
        responsible_user_id: lawyer_1.id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
    })
    .await?;

    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Sigiloso",
        responsible_user_id: lawyer_1.id,
    })
    .await?;
    sealed.seal(lawyer_1.id).await?;

    // Break-glass returns uniform 404 for `sigiloso` (never leaks existence).
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", sealed.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Tentativa emergencial em processo sigiloso.")])
        .await
        .assert_status(404);

    // Request on `confidencial` case succeeds and notifies case team.
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Substituição urgente de audiência do cliente.")])
        .await
        .assert_redirect();

    // Duplicate pending request is refused (409) without notification spam.
    let notif_count_before = InAppNotification::query()
        .filter(InAppNotification::firm_id.eq(firm_a.id) & InAppNotification::user_id.eq(lawyer_1.id))
        .get()
        .await?
        .len();
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Segunda tentativa duplicada de acesso.")])
        .await
        .assert_status(409);
    let notif_count_after = InAppNotification::query()
        .filter(InAppNotification::firm_id.eq(firm_a.id) & InAppNotification::user_id.eq(lawyer_1.id))
        .get()
        .await?
        .len();
    assert_eq!(notif_count_before, notif_count_after);

    let req = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_a.id) & BreakGlassRequest::legal_case_id.eq(case.id))
        .first()
        .await?
        .expect("break-glass created");
    assert_eq!(req.status, "pending");

    let notif = InAppNotification::query()
        .filter(InAppNotification::firm_id.eq(firm_a.id) & InAppNotification::user_id.eq(lawyer_1.id))
        .first()
        .await?;
    assert!(notif.is_some());

    // Requester cannot approve their own request (403).
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(&lawyer_2)
        .json(json!({ "expected_revision": req.revision }))
        .await
        .assert_status(403);

    // Cross-firm admin gets 404.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(&admin_b)
        .json(json!({ "expected_revision": req.revision }))
        .await
        .assert_status(404);

    // Stale revision gets 409.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": req.revision + 99 }))
        .await
        .assert_status(409);

    // Case lead (lawyer_1) approves.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(&lawyer_1)
        .json(json!({ "expected_revision": req.revision, "duration_hours": 24 }))
        .await
        .assert_redirect();

    // Now lawyer_2 can open the confidential case.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_ok();

    // Simulate expiry in DB: read-time check immediately denies access (404) without any job!
    let req_id = req.id;
    db::query!("UPDATE break_glass_requests SET expires_at = NOW() - INTERVAL '1 minute' WHERE id = {req_id}")
        .update()
        .await?;

    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_status(404);

    Ok(())
}
