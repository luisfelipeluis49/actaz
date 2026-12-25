use super::{app_with_gemini, enable_erp_ai, seeded_user, setup_firm_and_admin};
use crate::common::site_identity::current_form;
use app::models::{AgentSession, Firm, FirmUser, LegalCase, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A user without `agentes.usar` gets 403 on index, create, show, and runs.
async fn assert_collaborator_forbidden(app: &Application, firm_id: i64) -> laravel::Result<()> {
    let collaborator = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let existing_session = create!(AgentSession {
        firm_id: firm_id,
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
    Ok(())
}

/// Admin sees "not configured" when GEMINI_API_KEY/PAID_SERVICES/opt-in are off, and posting is refused.
async fn assert_gate_closed_for_admin(app: &Application, admin: &User) {
    let res = app.get("/erp/juridico/agentes").acting_as(admin).await;
    res.assert_ok().assert_header("cache-control", "private, no-store");
    let page = res.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["ai_enabled"], json!(false));

    // Posting while gate is off returns 422 without touching provider.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Resuma o processo" }))
        .acting_as(admin)
        .await
        .assert_unprocessable();
}

/// Stale revision guard on /adm/site-identity/{firm_id}/erp-ai, then revision 1 enables it.
async fn enable_erp_ai_with_revision_guard(app: &Application, firm_id: i64, admin: &User) {
    app.patch(format!("/adm/site-identity/{firm_id}"))
        .json(
            current_form(
                &format!("/adm/site-identity/{firm_id}"),
                json!({
                    "responsible_name": "Responsável",
                    "registrations": "SP 12345",
                    "revocation_email": "privacidade@example.test",
                    "transfer_mechanism": "anpd_standard_contractual_clauses",
                    "transfer_destination_countries": "Estados Unidos"
                }),
            )
            .await,
        )
        .acting_as(admin)
        .await
        .assert_redirect();

    // Stale revision guard on /adm/site-identity/{firm_id}/erp-ai mentions "IA no ERP".
    let stale_res = app
        .post(format!("/adm/site-identity/{firm_id}/erp-ai"))
        .json(json!({ "action": "enable", "transfer_settings_revision": 0 }))
        .acting_as(admin)
        .await;
    stale_res.assert_unprocessable();
    assert!(stale_res.text().contains("IA no ERP"));

    // Revision 1 succeeds.
    app.post(format!("/adm/site-identity/{firm_id}/erp-ai"))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(admin)
        .await
        .assert_redirect();
}

/// Saving site identity (non-transfer fields) and toggling website assistant cannot alter erp_ai_* fields.
async fn assert_site_identity_edits_keep_erp_ai(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let id_before = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert!(id_before.erp_ai_is_enabled());

    app.patch(format!("/adm/site-identity/{firm_id}"))
        .json(
            current_form(
                &format!("/adm/site-identity/{firm_id}"),
                json!({
                    "responsible_name": "Novo Responsável",
                    "registrations": "SP 12345",
                    "revocation_email": "privacidade@example.test",
                    "transfer_mechanism": "anpd_standard_contractual_clauses",
                    "transfer_destination_countries": "Estados Unidos"
                }),
            )
            .await,
        )
        .acting_as(admin)
        .await
        .assert_redirect();
    app.post(format!("/adm/site-identity/{firm_id}/website-assistant"))
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .acting_as(admin)
        .await
        .assert_redirect();
    let id_after = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert_eq!(id_after.erp_ai_enabled, id_before.erp_ai_enabled);
    assert_eq!(id_after.erp_ai_confirmed_on, id_before.erp_ai_confirmed_on);
    assert_eq!(id_after.erp_ai_confirmed_by, id_before.erp_ai_confirmed_by);
    Ok(())
}

#[laravel::test]
async fn gate_rbac_and_opt_in_flow_enforce_prerequisites(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    assert_collaborator_forbidden(&app, firm.id).await?;
    assert_gate_closed_for_admin(&app, &admin).await;
    enable_erp_ai_with_revision_guard(&app, firm.id, &admin).await;
    assert_site_identity_edits_keep_erp_ai(&app, firm.id, &admin).await?;

    // Changing transfer settings while IA no ERP is enabled is rejected.
    app.patch(format!("/adm/site-identity/{}", firm.id))
        .json(
            current_form(
                &format!("/adm/site-identity/{}", firm.id),
                json!({
                    "transfer_mechanism": "anpd_standard_contractual_clauses",
                    "transfer_destination_countries": "Brasil"
                }),
            )
            .await,
        )
        .acting_as(&admin)
        .await
        .assert_unprocessable();

    Ok(())
}

async fn member_with_profile(firm_id: i64, profile_id: i64) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok(user)
}

#[laravel::test(app = app_with_gemini)]
async fn tenant_isolation_and_private_sessions_return_404(app: Application) -> laravel::Result<()> {
    let (mut firm_a, admin_a, admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm_a, &admin_a).await?;

    // Second user in firm_a with `agentes.usar`.
    let other_user_a = member_with_profile(firm_a.id, admin_profile.id).await?;

    // Firm B user.
    let firm_b = create!(Firm::factory() {}).await?;
    let admin_b = member_with_profile(firm_b.id, admin_profile.id).await?;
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

    // Same-firm other admin and cross-firm admin cannot view or post runs to admin_a's session -> 404.
    for intruder in [&other_user_a, &admin_b] {
        assert_session_hidden(&app, session_a.id, intruder).await;
    }

    // admin_a cannot link firm_b's case -> 404.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o processo", "legal_case_id": case_b.id }))
        .acting_as(&admin_a)
        .await
        .assert_not_found();

    Ok(())
}

async fn assert_session_hidden(app: &Application, session_id: i64, intruder: &User) {
    app.get(format!("/erp/juridico/agentes/{session_id}"))
        .acting_as(intruder)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/agentes/{session_id}/runs"))
        .json(json!({ "prompt": "Tentativa indevida" }))
        .acting_as(intruder)
        .await
        .assert_not_found();
}
