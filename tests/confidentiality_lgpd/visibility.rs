use app::models::{
    BreakGlassRequest, CONFIDENTIAL_VIEW_ALL_PERMISSION, ConfidentialAccessLog, InAppNotification, LEVEL_CONFIDENCIAL,
    LEVEL_NORMAL, LegalCase, User, VaultDocument,
};
use app::services::agent_runtime::case_context::{CaseAccess, resolve_case};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{grant_permission_to_user, setup_fixture};

/// Opens a case through the ERP handler as `lawyer` and checks it defaults to confidential.
async fn create_case_via_handler(app: &Application, firm_id: i64, lawyer: &User) -> laravel::Result<LegalCase> {
    // New case created via handler defaults to firm's default (`confidencial`), adding creator to team.
    app.post("/erp/juridico/processos")
        .acting_as(lawyer)
        .form(vec![
            ("title", "Caso Confidencial Padrão".to_string()),
            ("case_type", "extrajudicial".to_string()),
            ("subject", "Consultoria societária".to_string()),
            ("status", "active".to_string()),
        ])
        .await
        .assert_redirect();

    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::title.eq("Caso Confidencial Padrão"))
        .first()
        .await?
        .expect("case created");
    assert_eq!(case.confidentiality_level, LEVEL_CONFIDENCIAL);
    assert!(!case.is_sealed);
    Ok(case)
}

/// Confidential access log rows cannot be updated or deleted.
async fn assert_access_log_append_only(log: &ConfidentialAccessLog) -> laravel::Result<()> {
    let log_id = log.id;
    // Append-only trigger rejects UPDATE and DELETE on confidential_access_logs.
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
    Ok(())
}

async fn assert_team_access_logged(
    app: &Application,
    firm_id: i64,
    case: &LegalCase,
    lawyer_1: &User,
) -> laravel::Result<()> {
    // Team member (creator) sees it and writes a confidential access log.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(lawyer_1)
        .await
        .assert_ok();

    let logs = ConfidentialAccessLog::query()
        .filter(
            ConfidentialAccessLog::firm_id.eq(firm_id)
                & ConfidentialAccessLog::resource_type.eq("legal_case")
                & ConfidentialAccessLog::resource_id.eq(case.id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].action, "open");

    assert_access_log_append_only(&logs[0]).await?;
    Ok(())
}

/// Non-team lawyer_2 and cross-firm admin_b cannot open the case.
async fn assert_outsiders_hidden(app: &Application, case: &LegalCase, lawyer_2: &User, admin_b: &User) {
    // Non-team lawyer_2 gets 404; cross-firm admin_b gets 404.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(lawyer_2)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(admin_b)
        .await
        .assert_status(404);
}

/// Lowering the level needs a reason; with one the change is applied.
async fn assert_lowering_requires_reason(app: &Application, case: &LegalCase, lawyer_1: &User) -> laravel::Result<()> {
    // Lowering confidentiality_level without reason fails; with reason succeeds and logs.
    app.patch(format!("/erp/juridico/cases/{}/confidencialidade", case.id))
        .acting_as(lawyer_1)
        .from(&format!("/erp/juridico/cases/{}", case.id))
        .form(vec![("confidentiality_level", LEVEL_NORMAL.to_string())])
        .await
        .assert_redirect_back_with_errors(&["reason"]);

    app.patch(format!("/erp/juridico/cases/{}/confidencialidade", case.id))
        .acting_as(lawyer_1)
        .form(vec![
            ("confidentiality_level", LEVEL_NORMAL.to_string()),
            ("reason", "Cliente autorizou compartilhamento interno.".to_string()),
        ])
        .await
        .assert_redirect();

    let updated = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(updated.confidentiality_level, LEVEL_NORMAL);
    Ok(())
}

/// Sealed (`sigiloso`) still never reaches LLM via `case_context::resolve_case`.
async fn assert_sealed_never_resolves(firm_id: i64, admin_a: &User) -> laravel::Result<()> {
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Segredo Supremo",
        responsible_user_id: admin_a.id,
    })
    .await?;
    sealed.seal(admin_a.id).await?;
    assert!(matches!(
        resolve_case(admin_a, firm_id, sealed.id).await?,
        CaseAccess::Sealed { .. }
    ));
    Ok(())
}

#[laravel::test]
async fn confidentiality_levels_visibility_lowering_and_sealed_isolation(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture().await?;

    let case = create_case_via_handler(&app, firm_a.id, &lawyer_1).await?;
    assert_team_access_logged(&app, firm_a.id, &case, &lawyer_1).await?;
    assert_outsiders_hidden(&app, &case, &lawyer_2, &admin_b).await;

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

    assert_lowering_requires_reason(&app, &case, &lawyer_1).await?;
    assert_sealed_never_resolves(firm_a.id, &admin_a).await?;

    Ok(())
}

/// Stores a document marked confidential and returns it.
async fn store_confidential_document(firm_id: i64, uploader: &User) -> laravel::Result<VaultDocument> {
    let doc = vault::store_bytes(
        firm_id,
        NewDocument {
            title: "Contrato Confidencial",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(uploader.id),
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
    Ok(doc)
}

/// Non-uploader without `confidencial.ver_todos` and cross-firm users get 404 on download.
async fn assert_download_gated(app: &Application, doc: &VaultDocument, lawyer_2: &User, admin_b: &User) {
    let doc_id = doc.id;
    // Non-uploader without `confidencial.ver_todos` gets 404 on download; cross-firm gets 404.
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(lawyer_2)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(admin_b)
        .await
        .assert_status(404);
}

/// The uploader or an admin can download, and the download is written to the access log.
async fn assert_download_logged(
    app: &Application,
    firm_id: i64,
    doc: &VaultDocument,
    admin_a: &User,
) -> laravel::Result<()> {
    let doc_id = doc.id;
    // Uploader and admin can download, and download writes `confidential_access_logs`.
    app.get(format!("/erp/juridico/documentos/arquivos/{doc_id}"))
        .acting_as(admin_a)
        .await
        .assert_ok();

    let logs = ConfidentialAccessLog::query()
        .filter(
            ConfidentialAccessLog::firm_id.eq(firm_id)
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
async fn vault_confidential_visibility_and_access_logging(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture().await?;

    let doc = store_confidential_document(firm_a.id, &lawyer_1).await?;
    assert_download_gated(&app, &doc, &lawyer_2, &admin_b).await;
    assert_download_logged(&app, firm_a.id, &doc, &admin_a).await?;

    Ok(())
}

async fn notification_count(firm_id: i64, user_id: i64) -> laravel::Result<usize> {
    let notifications = InAppNotification::query()
        .filter(InAppNotification::firm_id.eq(firm_id) & InAppNotification::user_id.eq(user_id))
        .get()
        .await?;
    Ok(notifications.len())
}

/// A second pending request is refused with 409 and does not notify the case team again.
async fn assert_duplicate_request_refused(
    app: &Application,
    firm_id: i64,
    case: &LegalCase,
    lawyer_1: &User,
    lawyer_2: &User,
) -> laravel::Result<()> {
    // Duplicate pending request is refused (409) without notification spam.
    let notif_count_before = notification_count(firm_id, lawyer_1.id).await?;
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(lawyer_2)
        .form(vec![("justification", "Segunda tentativa duplicada de acesso.")])
        .await
        .assert_status(409);
    let notif_count_after = notification_count(firm_id, lawyer_1.id).await?;
    assert_eq!(notif_count_before, notif_count_after);
    Ok(())
}

async fn assert_pending_and_notified(firm_id: i64, lawyer_1: &User, req: &BreakGlassRequest) -> laravel::Result<()> {
    assert_eq!(req.status, "pending");

    let notif = InAppNotification::query()
        .filter(InAppNotification::firm_id.eq(firm_id) & InAppNotification::user_id.eq(lawyer_1.id))
        .first()
        .await?;
    assert!(notif.is_some());
    Ok(())
}

/// Requests break-glass access to a confidential case and returns the pending request.
async fn request_break_glass_access(
    app: &Application,
    firm_id: i64,
    case: &LegalCase,
    lawyer_1: &User,
    lawyer_2: &User,
) -> laravel::Result<BreakGlassRequest> {
    // Request on `confidencial` case succeeds and notifies case team.
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(lawyer_2)
        .form(vec![("justification", "Substituição urgente de audiência do cliente.")])
        .await
        .assert_redirect();

    assert_duplicate_request_refused(app, firm_id, case, lawyer_1, lawyer_2).await?;

    let req = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id) & BreakGlassRequest::legal_case_id.eq(case.id))
        .first()
        .await?
        .expect("break-glass created");
    assert_pending_and_notified(firm_id, lawyer_1, &req).await?;
    Ok(req)
}

/// Requester cannot approve, cross-firm admin gets 404, and a stale revision gets 409.
async fn assert_approval_guards(
    app: &Application,
    admin_a: &User,
    admin_b: &User,
    lawyer_2: &User,
    req: &BreakGlassRequest,
) {
    // Requester cannot approve their own request (403).
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(lawyer_2)
        .json(json!({ "expected_revision": req.revision }))
        .await
        .assert_status(403);

    // Cross-firm admin gets 404.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(admin_b)
        .json(json!({ "expected_revision": req.revision }))
        .await
        .assert_status(404);

    // Stale revision gets 409.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": req.revision + 99 }))
        .await
        .assert_status(409);
}

/// Approves the request as case lead, then checks that access is granted and expires at read time.
async fn approve_and_check_expiry(
    app: &Application,
    lawyer_1: &User,
    lawyer_2: &User,
    case: &LegalCase,
    req: &BreakGlassRequest,
) -> laravel::Result<()> {
    // Case lead (lawyer_1) approves.
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", req.id))
        .acting_as(lawyer_1)
        .json(json!({ "expected_revision": req.revision, "duration_hours": 24 }))
        .await
        .assert_redirect();

    // Now lawyer_2 can open the confidential case.
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(lawyer_2)
        .await
        .assert_ok();

    // Simulate expiry in DB: read-time check immediately denies access (404) without any job!
    let req_id = req.id;
    db::query!("UPDATE break_glass_requests SET expires_at = NOW() - INTERVAL '1 minute' WHERE id = {req_id}")
        .update()
        .await?;

    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(lawyer_2)
        .await
        .assert_status(404);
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

    let req = request_break_glass_access(&app, firm_a.id, &case, &lawyer_1, &lawyer_2).await?;
    assert_approval_guards(&app, &admin_a, &admin_b, &lawyer_2, &req).await;
    approve_and_check_expiry(&app, &lawyer_1, &lawyer_2, &case, &req).await?;

    Ok(())
}
