use app::models::{BreakGlassRequest, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, User, UserTwoFactor};
use app::services::security_hardening::compute_totp_code;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{find_membership, grant_permission_to_user, setup_fixture};

/// Enrols 2FA for `user` through the routes, confirms the first TOTP code and checks a second enrol is refused.
async fn enable_two_factor(app: &Application, user: &User) -> laravel::Result<()> {
    // Enrol 2FA on lawyer_1.
    app.post("/seguranca/2fa/iniciar")
        .acting_as(user)
        .form(vec![("current_password", "password")])
        .await
        .assert_redirect();
    let tfa_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(tfa_row.totp_secret_encrypted.as_str(), step).unwrap();
    app.post("/seguranca/2fa/confirmar")
        .acting_as(user)
        .form(vec![("code", code)])
        .await
        .assert_redirect();

    // Calling /seguranca/2fa/iniciar again when already enabled returns 409.
    app.post("/seguranca/2fa/iniciar")
        .acting_as(user)
        .form(vec![("current_password", "password")])
        .await
        .assert_status(409);
    Ok(())
}

async fn create_confidential_case(firm_id: i64, responsible: &User, title: &str) -> laravel::Result<LegalCase> {
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: title,
        responsible_user_id: responsible.id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
    })
    .await?;
    Ok(case)
}

async fn suspend_member(app: &Application, admin: &User, user: &User, firm_id: i64) -> laravel::Result<()> {
    let membership = find_membership(firm_id, user).await?;
    app.post(format!("/adm/users/{}/suspender", membership.id))
        .acting_as(admin)
        .json(json!({ "revision": membership.revision, "reason": "Suspensão de teste" }))
        .await
        .assert_redirect();
    Ok(())
}

async fn reactivate_member(app: &Application, admin: &User, user: &User, firm_id: i64) -> laravel::Result<()> {
    let membership = find_membership(firm_id, user).await?;
    let current = FirmUser::find_or_fail(membership.id).await?;
    app.post(format!("/adm/users/{}/reativar", membership.id))
        .acting_as(admin)
        .json(json!({ "revision": current.revision }))
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_suspended_member_blocked(app: &Application, lawyer_1: &User) {
    // Suspended member cannot call POST /seguranca/senha or GET /seguranca/2fa (403).
    app.get("/seguranca/2fa").acting_as(lawyer_1).await.assert_status(403);
    app.post("/seguranca/senha")
        .acting_as(lawyer_1)
        .form(vec![("current_password", "password"), ("new_password", "NewPass123")])
        .await
        .assert_status(403);
}

async fn request_break_glass(app: &Application, requester: &User, case: &LegalCase, justification: &str) {
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(requester)
        .form(vec![("justification", justification)])
        .await
        .assert_redirect();
}

async fn requester_break_glass(firm_id: i64, requester: &User) -> laravel::Result<BreakGlassRequest> {
    let bg = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id) & BreakGlassRequest::requester_user_id.eq(requester.id))
        .first()
        .await?
        .unwrap();
    Ok(bg)
}

async fn approve_break_glass(app: &Application, admin: &User, bg: &BreakGlassRequest) {
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", bg.id))
        .acting_as(admin)
        .json(json!({ "expected_revision": bg.revision }))
        .await
        .assert_redirect();
}

async fn assert_bulk_exports_forbidden(app: &Application, lawyer_2: &User, conf_case: &LegalCase) {
    // Newly guarded bulk exports (finance_books, timesheets, client_funds) require `exportar.dados`.
    app.get("/erp/financeiro/valores-de-terceiros/prestacoes.csv")
        .acting_as(lawyer_2)
        .await
        .assert_status(403);
    app.get("/erp/financeiro/exportacao/arquivos/readme?from=2026-12&until=2026-12")
        .acting_as(lawyer_2)
        .await
        .assert_status(403);
    app.get(format!("/erp/horas/relatorio.csv?case_id={}", conf_case.id))
        .acting_as(lawyer_2)
        .await
        .assert_status(403);
}

#[laravel::test]
async fn security_routes_enforce_active_membership_and_start_2fa_rejects_active_2fa(
    app: Application,
) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;

    enable_two_factor(&app, &lawyer_1).await?;

    // Suspended member cannot call POST /seguranca/senha or GET /seguranca/2fa (403).
    suspend_member(&app, &admin_a, &lawyer_1, firm_a.id).await?;
    assert_suspended_member_blocked(&app, &lawyer_1).await;

    // Break-glass suspension revocation: approve break-glass for lawyer_2, then suspend lawyer_2 -> revoked!
    let conf_case = create_confidential_case(firm_a.id, &admin_a, "Caso Suspensão BreakGlass").await?;
    request_break_glass(&app, &lawyer_2, &conf_case, "Acesso antes da suspensão.").await;
    let bg = requester_break_glass(firm_a.id, &lawyer_2).await?;
    approve_break_glass(&app, &admin_a, &bg).await;

    suspend_member(&app, &admin_a, &lawyer_2, firm_a.id).await?;
    let bg_after = BreakGlassRequest::find_or_fail(bg.id).await?;
    assert_eq!(bg_after.status, "revoked");

    // Reactivate lawyer_2: prior break-glass grant stays revoked!
    reactivate_member(&app, &admin_a, &lawyer_2, firm_a.id).await?;
    app.get(format!("/erp/juridico/cases/{}", conf_case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_status(404);

    // Newly guarded bulk exports (finance_books, timesheets, client_funds) require `exportar.dados`.
    grant_permission_to_user(firm_a.id, lawyer_2.id, "finance.view").await?;
    assert_bulk_exports_forbidden(&app, &lawyer_2, &conf_case).await;

    Ok(())
}

/// Rejects a request, then checks that its terminal status cannot be revoked afterwards.
async fn assert_rejected_grant_cannot_be_revoked(
    app: &Application,
    admin_a: &User,
    bg: &BreakGlassRequest,
) -> laravel::Result<()> {
    // Reject it: a terminal request cannot be revoked afterwards.
    app.post(format!("/adm/acesso-emergencial/{}/recusar", bg.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": bg.revision }))
        .await
        .assert_redirect();
    let rejected = BreakGlassRequest::find_or_fail(bg.id).await?;
    app.post(format!("/adm/acesso-emergencial/{}/revogar", bg.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": rejected.revision }))
        .await
        .assert_status(409);
    assert_eq!(BreakGlassRequest::find_or_fail(bg.id).await?.status, "rejected");
    Ok(())
}

/// Approves the single pending request for the firm and returns it in its approved state.
async fn approve_pending_grant(app: &Application, firm_id: i64, admin_a: &User) -> laravel::Result<BreakGlassRequest> {
    let second = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id) & BreakGlassRequest::status.eq("pending"))
        .first()
        .await?
        .unwrap();
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", second.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": second.revision }))
        .await
        .assert_redirect();
    let approved = BreakGlassRequest::find_or_fail(second.id).await?;
    assert_eq!(approved.status, "approved");
    Ok(approved)
}

async fn assert_stale_revision_refused(
    app: &Application,
    admin_a: &User,
    approved: &BreakGlassRequest,
) -> laravel::Result<()> {
    app.post(format!("/adm/acesso-emergencial/{}/revogar", approved.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": approved.revision - 1 }))
        .await
        .assert_status(409);
    assert_eq!(BreakGlassRequest::find_or_fail(approved.id).await?.status, "approved");
    Ok(())
}

async fn revoke_grant(
    app: &Application,
    admin_a: &User,
    approved: &BreakGlassRequest,
) -> laravel::Result<BreakGlassRequest> {
    app.post(format!("/adm/acesso-emergencial/{}/revogar", approved.id))
        .acting_as(admin_a)
        .json(json!({ "expected_revision": approved.revision }))
        .await
        .assert_redirect();
    let revoked = BreakGlassRequest::find_or_fail(approved.id).await?;
    assert_eq!(revoked.status, "revoked");
    Ok(revoked)
}

#[laravel::test]
async fn break_glass_revocation_checks_revision_and_rejects_terminal_replays(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;
    let conf_case = create_confidential_case(firm_a.id, &admin_a, "Caso Revogação BreakGlass").await?;
    request_break_glass(&app, &lawyer_2, &conf_case, "Acesso para revogação.").await;
    let bg = requester_break_glass(firm_a.id, &lawyer_2).await?;
    assert_rejected_grant_cannot_be_revoked(&app, &admin_a, &bg).await?;

    // A fresh approved grant: a stale revision is refused, the right one revokes, and a replay is refused.
    request_break_glass(&app, &lawyer_2, &conf_case, "Segundo acesso.").await;
    let approved = approve_pending_grant(&app, firm_a.id, &admin_a).await?;
    assert_stale_revision_refused(&app, &admin_a, &approved).await?;
    let revoked = revoke_grant(&app, &admin_a, &approved).await?;

    app.post(format!("/adm/acesso-emergencial/{}/revogar", revoked.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": revoked.revision }))
        .await
        .assert_status(409);

    Ok(())
}
