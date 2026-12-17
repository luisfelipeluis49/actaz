use app::models::{BreakGlassRequest, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, UserTwoFactor};
use app::services::security_hardening::compute_totp_code;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{grant_permission_to_user, setup_fixture};

#[laravel::test]
async fn security_routes_enforce_active_membership_and_start_2fa_rejects_active_2fa(
    app: Application,
) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;

    // Enrol 2FA on lawyer_1.
    app.post("/seguranca/2fa/iniciar")
        .acting_as(&lawyer_1)
        .form(vec![("current_password", "password")])
        .await
        .assert_redirect();
    let tfa_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(tfa_row.totp_secret_encrypted.as_str(), step).unwrap();
    app.post("/seguranca/2fa/confirmar")
        .acting_as(&lawyer_1)
        .form(vec![("code", code)])
        .await
        .assert_redirect();

    // Calling /seguranca/2fa/iniciar again when already enabled returns 409.
    app.post("/seguranca/2fa/iniciar")
        .acting_as(&lawyer_1)
        .form(vec![("current_password", "password")])
        .await
        .assert_status(409);

    // Suspended member cannot call POST /seguranca/senha or GET /seguranca/2fa (403).
    let m1 = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/adm/users/{}/suspender", m1.id))
        .acting_as(&admin_a)
        .json(json!({ "revision": m1.revision, "reason": "Suspensão de teste" }))
        .await
        .assert_redirect();

    app.get("/seguranca/2fa").acting_as(&lawyer_1).await.assert_status(403);
    app.post("/seguranca/senha")
        .acting_as(&lawyer_1)
        .form(vec![("current_password", "password"), ("new_password", "NewPass123")])
        .await
        .assert_status(403);

    // Break-glass suspension revocation: approve break-glass for lawyer_2, then suspend lawyer_2 -> revoked!
    let conf_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Suspensão BreakGlass",
        responsible_user_id: admin_a.id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
    })
    .await?;
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", conf_case.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Acesso antes da suspensão.")])
        .await
        .assert_redirect();
    let bg = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_a.id) & BreakGlassRequest::requester_user_id.eq(lawyer_2.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", bg.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": bg.revision }))
        .await
        .assert_redirect();

    let m2 = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(lawyer_2.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/adm/users/{}/suspender", m2.id))
        .acting_as(&admin_a)
        .json(json!({ "revision": m2.revision, "reason": "Suspensão de teste" }))
        .await
        .assert_redirect();

    let bg_after = BreakGlassRequest::find_or_fail(bg.id).await?;
    assert_eq!(bg_after.status, "revoked");

    // Reactivate lawyer_2: prior break-glass grant stays revoked!
    let m2_susp = FirmUser::find_or_fail(m2.id).await?;
    app.post(format!("/adm/users/{}/reativar", m2.id))
        .acting_as(&admin_a)
        .json(json!({ "revision": m2_susp.revision }))
        .await
        .assert_redirect();
    app.get(format!("/erp/juridico/cases/{}", conf_case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_status(404);

    // Newly guarded bulk exports (finance_books, timesheets, client_funds) require `exportar.dados`.
    grant_permission_to_user(firm_a.id, lawyer_2.id, "finance.view").await?;
    app.get("/erp/financeiro/valores-de-terceiros/prestacoes.csv")
        .acting_as(&lawyer_2)
        .await
        .assert_status(403);
    app.get("/erp/financeiro/exportacao/arquivos/readme?from=2026-12&until=2026-12")
        .acting_as(&lawyer_2)
        .await
        .assert_status(403);
    app.get(format!("/erp/horas/relatorio.csv?case_id={}", conf_case.id))
        .acting_as(&lawyer_2)
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn break_glass_revocation_checks_revision_and_rejects_terminal_replays(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _lawyer_1, lawyer_2, _admin_b) = setup_fixture().await?;
    let conf_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Revogação BreakGlass",
        responsible_user_id: admin_a.id,
        confidentiality_level: LEVEL_CONFIDENCIAL.to_string(),
    })
    .await?;
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", conf_case.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Acesso para revogação.")])
        .await
        .assert_redirect();
    let bg = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_a.id) & BreakGlassRequest::requester_user_id.eq(lawyer_2.id))
        .first()
        .await?
        .unwrap();

    // Reject it: a terminal request cannot be revoked afterwards.
    app.post(format!("/adm/acesso-emergencial/{}/recusar", bg.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": bg.revision }))
        .await
        .assert_redirect();
    let rejected = BreakGlassRequest::find_or_fail(bg.id).await?;
    app.post(format!("/adm/acesso-emergencial/{}/revogar", bg.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": rejected.revision }))
        .await
        .assert_status(409);
    assert_eq!(BreakGlassRequest::find_or_fail(bg.id).await?.status, "rejected");

    // A fresh approved grant: a stale revision is refused, the right one revokes, and a replay is refused.
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", conf_case.id))
        .acting_as(&lawyer_2)
        .form(vec![("justification", "Segundo acesso.")])
        .await
        .assert_redirect();
    let second = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_a.id) & BreakGlassRequest::status.eq("pending"))
        .first()
        .await?
        .unwrap();
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", second.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": second.revision }))
        .await
        .assert_redirect();
    let approved = BreakGlassRequest::find_or_fail(second.id).await?;
    assert_eq!(approved.status, "approved");

    app.post(format!("/adm/acesso-emergencial/{}/revogar", second.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": approved.revision - 1 }))
        .await
        .assert_status(409);
    assert_eq!(BreakGlassRequest::find_or_fail(second.id).await?.status, "approved");

    app.post(format!("/adm/acesso-emergencial/{}/revogar", second.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": approved.revision }))
        .await
        .assert_redirect();
    let revoked = BreakGlassRequest::find_or_fail(second.id).await?;
    assert_eq!(revoked.status, "revoked");

    app.post(format!("/adm/acesso-emergencial/{}/revogar", second.id))
        .acting_as(&admin_a)
        .json(json!({ "expected_revision": revoked.revision }))
        .await
        .assert_status(409);

    Ok(())
}
