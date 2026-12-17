use super::{app_with_gemini, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{AgentSession, Firm, FirmUser, LegalCase, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn gate_rbac_and_opt_in_flow_enforce_prerequisites(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    // User without `agentes.usar` gets 403 on index, create, show, and runs.
    let existing_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: collaborator.id,
        legal_case_id: None,
        title_encrypted: "Sessão".to_string(),
    })
    .await?;
    app.get("/erp/juridico/agentes")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.get(format!("/erp/juridico/agentes/{}", existing_session.id))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/agentes/{}/runs", existing_session.id))
        .json(json!({ "prompt": "Nova pergunta" }))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    // Admin sees "not configured" when GEMINI_API_KEY/PAID_SERVICES/opt-in are off.
    let res = app.get("/erp/juridico/agentes").acting_as(&admin).await;
    res.assert_ok().assert_header("cache-control", "private, no-store");
    let page = res.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["ai_enabled"], json!(false));

    // Posting while gate is off returns 422 without touching provider.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    // Stale revision guard on /adm/site-identity/{firm_id}/erp-ai.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Estados Unidos"
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    // Stale revision guard on /adm/site-identity/{firm_id}/erp-ai mentions "IA no ERP".
    let stale_res = app
        .post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 0 }))
        .acting_as(&admin)
        .await;
    stale_res.assert_unprocessable();
    assert!(stale_res.text().contains("IA no ERP"));

    // Revision 1 succeeds.
    app.post(format!("/adm/site-identity/{}/erp-ai", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let updated_firm = Firm::find_or_fail(firm.id).await?;
    let id_before = updated_firm.public_site_identity.clone().unwrap();
    assert!(id_before.erp_ai_is_enabled());

    // Saving site identity (non-transfer fields) and toggling website assistant cannot alter erp_ai_* fields.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "responsible_name": "Novo Responsável",
            "registrations": "SP 12345",
            "revocation_email": "privacidade@example.test",
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Estados Unidos"
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.post(format!("/adm/site-identity/{}/website-assistant", firm.id))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let id_after = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert_eq!(id_after.erp_ai_enabled, id_before.erp_ai_enabled);
    assert_eq!(id_after.erp_ai_confirmed_on, id_before.erp_ai_confirmed_on);
    assert_eq!(id_after.erp_ai_confirmed_by, id_before.erp_ai_confirmed_by);

    // Changing transfer settings while IA no ERP is enabled is rejected.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(json!({
            "transfer_mechanism": "anpd_standard_contractual_clauses",
            "transfer_destination_countries": "Brasil"
        }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn tenant_isolation_and_private_sessions_return_404(app: Application) -> laravel::Result<()> {
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm_a, &admin_a).await?;

    // Second user in firm_a with `agentes.usar`.
    let other_user_a = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: other_user_a.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    // Firm B user.
    let firm_b = create!(Firm::factory() {}).await?;
    let admin_b = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso Secreto B".to_string(),
    })
    .await?;

    let session_a = create!(AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: None,
        title_encrypted: "Sessão privada do admin A".to_string(),
    })
    .await?;

    // Same-firm other admin cannot view or post runs to admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&other_user_a)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/agentes/{}/runs", session_a.id))
        .json(json!({ "prompt": "Tentativa indevida" }))
        .acting_as(&other_user_a)
        .await
        .assert_not_found();

    // Cross-firm admin cannot view or post runs to admin_a's session -> 404.
    app.get(format!("/erp/juridico/agentes/{}", session_a.id))
        .acting_as(&admin_b)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/agentes/{}/runs", session_a.id))
        .json(json!({ "prompt": "Tentativa cross-firm" }))
        .acting_as(&admin_b)
        .await
        .assert_not_found();

    // admin_a cannot link firm_b's case -> 404.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o processo", "legal_case_id": case_b.id }))
        .acting_as(&admin_a)
        .await
        .assert_not_found();

    Ok(())
}
