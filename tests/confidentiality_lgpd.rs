use app::models::{
    BreakGlassRequest, CONFIDENTIAL_VIEW_ALL_PERMISSION, ConfidentialAccessLog, EXPORT_DATA_PERMISSION, Firm,
    FirmSecurityPolicy, FirmUser, InAppNotification, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LGPD_MANAGE_PERMISSION,
    LegalCase, Permission, Profile, ProfilePermission, SecurityIncident, User, UserTwoFactor,
};
use app::seeders;
use app::services::agent_runtime::case_context::{CaseAccess, resolve_case};
use app::services::member_removal;
use app::services::security_hardening::compute_totp_code;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn ensure_permission(key: &str, area: &str, desc: &str) -> laravel::Result<Permission> {
    if let Some(p) = Permission::query().filter(Permission::key.eq(key)).first().await? {
        return Ok(p);
    }
    create!(Permission {
        key,
        area,
        description: desc,
    })
    .await
}

async fn grant_permission_to_user(firm_id: i64, user_id: i64, perm_key: &str) -> laravel::Result<()> {
    let perm = ensure_permission(perm_key, "law", perm_key).await?;
    let profile = create!(Profile::factory() {
        name: format!("Custom_{}_{}", user_id, perm_key),
        label_pt: "Custom",
    })
    .await?;
    create!(ProfilePermission {
        profile_id: profile.id,
        permission_id: perm.id,
    })
    .await?;
    // Also copy law.cases.view and law.vault.view so the user can reach case/vault routes.
    for base in [
        "law.cases.view",
        "law.cases.manage",
        "law.vault.view",
        "crm.contacts.view",
        "finance.view",
    ] {
        if let Some(bp) = Permission::query().filter(Permission::key.eq(base)).first().await? {
            let exists = ProfilePermission::query()
                .filter(ProfilePermission::profile_id.eq(profile.id) & ProfilePermission::permission_id.eq(bp.id))
                .first()
                .await?;
            if exists.is_none() {
                create!(ProfilePermission {
                    profile_id: profile.id,
                    permission_id: bp.id,
                })
                .await?;
            }
        }
    }
    db::query!("UPDATE firm_user SET profile_id = {profile.id} WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .update()
        .await?;
    Ok(())
}

async fn setup_fixture(app: &Application) -> laravel::Result<(Firm, Firm, User, User, User, User)> {
    app.seed(seeders::database).await;
    let firm_a = create!(Firm::factory() {
        name: "Escritório Alpha",
        slug: "alpha-74",
        domain: "alpha-74.test",
    })
    .await?;
    let firm_b = create!(Firm::factory() {
        name: "Escritório Beta",
        slug: "beta-74",
    })
    .await?;

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .unwrap();
    let lawyer_profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .unwrap();

    let admin_a = create!(User::factory() {
        name: "Admin Alpha",
        email: "admin-a-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let lawyer_1 = create!(User::factory() {
        name: "Advogada Um",
        email: "lawyer1-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: lawyer_1.id,
        profile_id: lawyer_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let lawyer_2 = create!(User::factory() {
        name: "Advogado Dois",
        email: "lawyer2-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: lawyer_2.id,
        profile_id: lawyer_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    let admin_b = create!(User::factory() {
        name: "Admin Beta",
        email: "admin-b-74@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok((firm_a, firm_b, admin_a, lawyer_1, lawyer_2, admin_b))
}

#[laravel::test]
async fn confidentiality_levels_visibility_lowering_and_sealed_isolation(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture(&app).await?;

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
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture(&app).await?;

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
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, admin_b) = setup_fixture(&app).await?;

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

#[laravel::test]
async fn two_factor_enrol_login_recovery_rotation_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture(&app).await?;

    // Start 2FA enrolment for lawyer_1 (default test user password is "password").
    let start_res = app
        .post("/seguranca/2fa/iniciar")
        .acting_as(&lawyer_1)
        .form(vec![("current_password", "password")])
        .await;
    start_res.assert_redirect();

    let recovery_codes: Vec<String> =
        serde_json::from_value(start_res.session("two_factor_recovery_codes_once").unwrap().clone())?;
    assert_eq!(recovery_codes.len(), 8);

    let tfa_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .expect("pending 2fa row");
    let secret = tfa_row.totp_secret_encrypted.as_str().to_string();
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(&secret, step).expect("totp code");

    app.post("/seguranca/2fa/confirmar")
        .acting_as(&lawyer_1)
        .form(vec![("code", code)])
        .await
        .assert_redirect();

    let enabled_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    assert!(enabled_row.enabled_at.is_some());

    // Logout, then login: should redirect to /login/2fa and accept single-use recovery code.
    app.post("/logout").acting_as(&lawyer_1).await.assert_redirect();

    let login_res = app
        .post("/login")
        .form(vec![
            ("email", lawyer_1.email.clone()),
            ("password", "password".to_string()),
        ])
        .await;
    login_res.assert_redirect_to("/login/2fa");

    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    let expires = laravel::now().timestamp().as_second() + 600;
    let pending_session = json!({
        "pending_2fa_user_id": lawyer_1.id,
        "pending_2fa_firm_id": firm_a.id,
        "pending_2fa_membership_id": membership.id,
        "pending_2fa_remember": false,
        "pending_2fa_expires_at": expires,
    });

    app.post("/login/2fa")
        .with_session(pending_session.clone())
        .form(vec![("recovery_code", recovery_codes[0].clone())])
        .await
        .assert_redirect_to("/erp");

    // Re-using the same recovery code fails!
    app.post("/logout").acting_as(&lawyer_1).await.assert_redirect();
    app.post("/login")
        .form(vec![
            ("email", lawyer_1.email.clone()),
            ("password", "password".to_string()),
        ])
        .await
        .assert_redirect_to("/login/2fa");
    app.post("/login/2fa")
        .with_session(pending_session)
        .from("/login/2fa")
        .form(vec![("recovery_code", recovery_codes[0].clone())])
        .await
        .assert_redirect_back_with_errors(&["code"]);

    // Verify `sealed:rotate-keys` runs cleanly, updates `last_key_rotation_at`, and keeps TOTP secret decryptable.
    app.command("sealed:rotate-keys").await.assert_successful();
    let policy = FirmSecurityPolicy::for_firm(firm_a.id).await?.expect("policy updated");
    assert!(policy.last_key_rotation_at.is_some());

    let rotated_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(rotated_row.totp_secret_encrypted.as_str(), secret);

    // Member removal deletes the user's 2FA secret.
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(lawyer_1.id))
        .first()
        .await?
        .unwrap();
    member_removal::remove(&membership).await?;
    let after_removal = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(lawyer_1.id))
        .first()
        .await?;
    assert!(after_removal.is_none());

    // Ensure admin_a still has access.
    app.get("/adm/seguranca/postura").acting_as(&admin_a).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn login_lockout_is_per_client_so_a_stranger_cannot_lock_the_owner_out(app: Application) -> laravel::Result<()> {
    let (_firm_a, _firm_b, _admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture(&app).await?;
    let attacker = std::net::Ipv4Addr::new(203, 0, 113, 9);
    let owner = std::net::Ipv4Addr::new(198, 51, 100, 4);

    for _ in 0..6 {
        app.post("/login")
            .with_ip(attacker)
            .from("/login")
            .form(vec![
                ("email", lawyer_1.email.clone()),
                ("password", "wrong-pass".to_string()),
            ])
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }
    // The attacker is locked, even with the right password.
    app.post("/login")
        .with_ip(attacker)
        .from("/login")
        .form(vec![
            ("email", lawyer_1.email.clone()),
            ("password", "password".to_string()),
        ])
        .await
        .assert_redirect_back_with_errors(&["email"]);
    // The owner, from another address, still signs in.
    app.post("/login")
        .with_ip(owner)
        .from("/login")
        .form(vec![
            ("email", lawyer_1.email.clone()),
            ("password", "password".to_string()),
        ])
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn login_throttling_session_limits_and_admin_2fa_enrolment_flow(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture(&app).await?;

    // 5 failed logins lock out the email.
    for _ in 0..5 {
        app.post("/login")
            .from("/login")
            .form(vec![
                ("email", lawyer_1.email.clone()),
                ("password", "wrong-pass".to_string()),
            ])
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }
    // Even with correct password, locked out!
    app.post("/login")
        .from("/login")
        .form(vec![
            ("email", lawyer_1.email.clone()),
            ("password", "password".to_string()),
        ])
        .await
        .assert_redirect_back_with_errors(&["email"]);

    // Admin enables require_2fa_for_admins + idle timeout.
    app.get("/adm/seguranca").acting_as(&admin_a).await.assert_ok();
    app.patch("/adm/seguranca")
        .acting_as(&admin_a)
        .json(json!({
            "expected_revision": 1,
            "default_case_confidentiality_level": "confidencial",
            "default_vault_confidentiality_level": "normal",
            "idle_timeout_minutes": 10,
            "max_session_age_hours": 24,
            "require_2fa_for_admins": true,
            "min_password_length": 8,
            "require_password_complexity": false,
            "anpd_notification_deadline_text": "3 dias úteis (prazo referencial)"
        }))
        .await
        .assert_redirect();

    // Admin without 2FA is NOT locked out — redirected to /seguranca/2fa to enrol.
    app.get("/erp")
        .acting_as(&admin_a)
        .await
        .assert_redirect_to("/seguranca/2fa");
    app.get("/seguranca/2fa").acting_as(&admin_a).await.assert_ok();

    let _ = firm_a;
    Ok(())
}

#[laravel::test]
async fn export_guard_permission_rate_limit_and_formula_neutralization(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture(&app).await?;

    // Lawyer without `exportar.dados` gets 403 on bulk export.
    app.get("/erp/crm/contacts.csv")
        .acting_as(&lawyer_1)
        .await
        .assert_status(403);

    // Grant `exportar.dados` to lawyer_1, create a contact with formula injection payload.
    grant_permission_to_user(firm_a.id, lawyer_1.id, EXPORT_DATA_PERMISSION).await?;
    create!(app::models::Contact::factory() {
        firm_id: firm_a.id,
        name: "=CMD('calc')",
    })
    .await?;

    let csv_res = app.get("/erp/crm/contacts.csv").acting_as(&lawyer_1).await;
    csv_res.assert_ok();
    assert!(csv_res.text().contains("'=CMD('calc')"));

    // Rate limit: 10 per minute -> 11th request returns 429.
    for _ in 0..9 {
        app.get("/erp/crm/contacts.csv").acting_as(&lawyer_1).await.assert_ok();
    }
    app.get("/erp/crm/contacts.csv")
        .acting_as(&lawyer_1)
        .await
        .assert_status(429);

    let _ = admin_a;
    Ok(())
}

#[laravel::test]
async fn security_incidents_governance_and_posture(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, admin_b) = setup_fixture(&app).await?;

    // Non-admin/non-lgpd.gerir gets 403.
    app.get("/adm/incidentes").acting_as(&lawyer_1).await.assert_status(403);
    app.get("/adm/lgpd/governanca")
        .acting_as(&lawyer_1)
        .await
        .assert_status(403);

    // Create incident.
    app.post("/adm/incidentes")
        .acting_as(&admin_a)
        .json(json!({
            "title": "Acesso não autorizado em estação",
            "incident_type": "acesso_indevido",
            "detected_at": "2026-12-06T12:00:00Z",
            "systems_affected": "Estação local",
            "data_categories_affected": "Dados cadastrais",
            "estimated_subjects_count": 12,
            "severity": "alto",
            "relevant_risk": true,
            "containment_measures": "Sessões revogadas e senha redefinida."
        }))
        .await
        .assert_redirect();

    let inc = SecurityIncident::query()
        .filter(SecurityIncident::firm_id.eq(firm_a.id))
        .first()
        .await?
        .expect("incident created");
    assert!(inc.anpd_deadline_at.is_some());

    // Cross-firm admin gets 404.
    app.get(format!("/adm/incidentes/{}", inc.id))
        .acting_as(&admin_b)
        .await
        .assert_status(404);

    // Append-only trigger rejects UPDATE/DELETE on security_incident_events.
    assert!(
        db::query!("UPDATE security_incident_events SET event_type = 'tampered' WHERE incident_id = {inc.id}")
            .update()
            .await
            .is_err()
    );

    // Governance: set DPO contact and verify it appears on public `/privacidade`.
    app.get("/adm/lgpd/governanca").acting_as(&admin_a).await.assert_ok();
    app.patch("/adm/lgpd/governanca")
        .acting_as(&admin_a)
        .json(json!({
            "expected_revision": 1,
            "dpo_name": "Dra. Clara Encarregada",
            "dpo_email": "dpo@alpha-74.test",
            "dpo_phone": "+55 11 99999-0000",
            "ripd_version": "v1.0",
            "ripd_date": "2026-12-06",
            "last_reviewed_on": "2026-12-06"
        }))
        .await
        .assert_redirect();

    let priv_res = app.get("/privacidade").header("host", "alpha-74.test").await;
    priv_res.assert_ok();
    assert!(priv_res.text().contains("Dra. Clara Encarregada"));

    // Security posture page renders without exposing secrets.
    let posture = app.get("/adm/seguranca/postura").acting_as(&admin_a).await;
    posture.assert_ok();
    assert!(!posture.text().contains("totp_secret"));

    let _ = LGPD_MANAGE_PERMISSION;
    Ok(())
}

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_and_agent_tools_enforce_document_confidentiality_and_exclude_sigiloso(
    app: Application,
) -> laravel::Result<()> {
    use app::models::firm::WebsiteTransferMechanism;
    use app::services::agent_runtime::registry::SubagentType;
    use app::services::agent_runtime::tools::execute_tool;
    use app::services::agents::{FakeLlmProvider, ToolCall};
    use app::services::rag::{self, SearchFilters};
    use laravel::model::update;

    let (mut firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture(&app).await?;
    let mut identity = firm_a.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(admin_a.id);
    update!(firm_a {
        public_site_identity: Some(identity),
    })
    .await?;

    let normal_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Normal com Docs",
        responsible_user_id: lawyer_1.id,
        confidentiality_level: LEVEL_NORMAL.to_string(),
    })
    .await?;

    let mut normal_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Normal",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;
    let mut conf_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Confidencial",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;
    let mut sig_doc = vault::store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc Sigiloso",
            kind: "contract",
            legal_case_id: Some(normal_case.id),
            contact_id: None,
            uploaded_by_id: Some(lawyer_1.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%test".to_vec(),
    )
    .await?;

    update!(normal_doc {
        transcript_encrypted: Some("Texto publico do contrato".to_string()),
    })
    .await?;
    update!(conf_doc {
        transcript_encrypted: Some("Texto confidencial restrito".to_string()),
    })
    .await?;
    update!(sig_doc {
        transcript_encrypted: Some("Texto sigiloso proibido".to_string()),
    })
    .await?;

    let conf_id = conf_doc.id;
    let sig_id = sig_doc.id;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = {conf_id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = {sig_id}")
        .update()
        .await?;

    let provider = FakeLlmProvider;
    let model = "text-embedding-004";
    let call = ToolCall {
        id: "call-1".to_string(),
        name: "list_case_documents".to_string(),
        arguments: json!({ "case_id": normal_case.id }),
    };

    let session = create!(app::models::AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: Some(normal_case.id),
        title_encrypted: "Sessão teste".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let run = create!(app::models::AgentRun {
        firm_id: firm_a.id,
        session_id: session.id,
        user_id: admin_a.id,
        legal_case_id: Some(normal_case.id),
        status: "running".to_string(),
        prompt_encrypted: "Listar documentos".to_string(),
        token_budget: 10000,
        tokens_used: 0,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let subtask = create!(app::models::AgentSubtask {
        firm_id: firm_a.id,
        run_id: run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Listar".to_string(),
        steps_used: 0,
        tokens_used: 0,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;

    // Agent tool `list_case_documents`: lawyer_2 (not uploader/team) sees only Doc Normal (not Confidencial, never Sigiloso).
    let out_l2 = execute_tool(
        &lawyer_2,
        firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(normal_case.id),
        &provider,
        model,
        &call,
    )
    .await?;
    let txt_l2 = out_l2.result.to_string();
    assert!(txt_l2.contains("Doc Normal"));
    assert!(!txt_l2.contains("Doc Confidencial"));
    assert!(!txt_l2.contains("Doc Sigiloso"));

    // Admin sees Normal and Confidencial, but NEVER Sigiloso in agent output.
    let out_admin = execute_tool(
        &admin_a,
        firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(normal_case.id),
        &provider,
        model,
        &call,
    )
    .await?;
    let txt_admin = out_admin.result.to_string();
    assert!(txt_admin.contains("Doc Normal"));
    assert!(txt_admin.contains("Doc Confidencial"));
    assert!(!txt_admin.contains("Doc Sigiloso"));

    // RAG indexing: sigiloso returns 0 chunks and indexes nothing; normal & confidencial index.
    assert_eq!(
        rag::index_vault_document(firm_a.id, normal_doc.id, &provider, model, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_a.id, conf_id, &provider, model, 1536).await?,
        1
    );
    assert_eq!(
        rag::index_vault_document(firm_a.id, sig_id, &provider, model, 1536).await?,
        0
    );

    // RAG search as lawyer_2: only sees Doc Normal, never Doc Confidencial or Doc Sigiloso.
    let hits_l2 = rag::search(
        &lawyer_2,
        firm_a.id,
        &provider,
        model,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_l2.iter().any(|h| h.source_id == normal_doc.id));
    assert!(!hits_l2.iter().any(|h| h.source_id == conf_id));
    assert!(!hits_l2.iter().any(|h| h.source_id == sig_id));

    // RAG search as admin_a: sees Doc Normal & Doc Confidencial, never Doc Sigiloso.
    let hits_admin = rag::search(
        &admin_a,
        firm_a.id,
        &provider,
        model,
        1536,
        "texto",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_admin.iter().any(|h| h.source_id == normal_doc.id));
    assert!(hits_admin.iter().any(|h| h.source_id == conf_id));
    assert!(!hits_admin.iter().any(|h| h.source_id == sig_id));

    Ok(())
}

#[laravel::test]
async fn security_routes_enforce_active_membership_and_start_2fa_rejects_active_2fa(
    app: Application,
) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, lawyer_2, _admin_b) = setup_fixture(&app).await?;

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
    let (firm_a, _firm_b, admin_a, _lawyer_1, lawyer_2, _admin_b) = setup_fixture(&app).await?;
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
