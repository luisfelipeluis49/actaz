use app::models::{EXPORT_DATA_PERMISSION, FirmSecurityPolicy, FirmUser, UserTwoFactor};
use app::services::member_removal;
use app::services::security_hardening::compute_totp_code;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{grant_permission_to_user, setup_fixture};

#[laravel::test]
async fn two_factor_enrol_login_recovery_rotation_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;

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
    let (_firm_a, _firm_b, _admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;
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
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;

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
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;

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
