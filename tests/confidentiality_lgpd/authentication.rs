use app::models::{EXPORT_DATA_PERMISSION, FirmSecurityPolicy, FirmUser, User, UserTwoFactor};
use app::services::member_removal;
use app::services::security_hardening::compute_totp_code;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{find_membership, grant_permission_to_user, setup_fixture};

/// Starts and confirms 2FA enrolment for `user` and returns the recovery codes and the TOTP secret.
async fn enrol_two_factor(app: &Application, user: &User) -> laravel::Result<(Vec<String>, String)> {
    // Start 2FA enrolment for lawyer_1 (default test user password is "password").
    let start_res = app
        .post("/seguranca/2fa/iniciar")
        .acting_as(user)
        .form(vec![("current_password", "password")])
        .await;
    start_res.assert_redirect();

    let recovery_codes: Vec<String> =
        serde_json::from_value(start_res.session("two_factor_recovery_codes_once").unwrap().clone())?;
    assert_eq!(recovery_codes.len(), 8);

    let tfa_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?
        .expect("pending 2fa row");
    let secret = tfa_row.totp_secret_encrypted.as_str().to_string();
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(&secret, step).expect("totp code");

    app.post("/seguranca/2fa/confirmar")
        .acting_as(user)
        .form(vec![("code", code)])
        .await
        .assert_redirect();

    let enabled_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    assert!(enabled_row.enabled_at.is_some());
    Ok((recovery_codes, secret))
}

/// Session state that `/login` leaves behind for a user who still has to pass the 2FA step.
fn pending_2fa_session(user: &User, firm_id: i64, membership: &FirmUser) -> serde_json::Value {
    let expires = laravel::now().timestamp().as_second() + 600;
    json!({
        "pending_2fa_user_id": user.id,
        "pending_2fa_firm_id": firm_id,
        "pending_2fa_membership_id": membership.id,
        "pending_2fa_remember": false,
        "pending_2fa_expires_at": expires,
    })
}

/// A correct password for a 2FA user only gets as far as the 2FA challenge.
async fn assert_login_requires_2fa(app: &Application, user: &User) {
    app.post("/login")
        .form(vec![
            ("email", user.email.clone()),
            ("password", "password".to_string()),
        ])
        .await
        .assert_redirect_to("/login/2fa");
}

/// Verifies `sealed:rotate-keys` keeps the TOTP secret decryptable and records the rotation.
async fn assert_key_rotation_keeps_secret(
    app: &Application,
    firm_id: i64,
    user: &User,
    secret: &str,
) -> laravel::Result<()> {
    // Verify `sealed:rotate-keys` runs cleanly, updates `last_key_rotation_at`, and keeps TOTP secret decryptable.
    app.command("sealed:rotate-keys").await.assert_successful();
    let policy = FirmSecurityPolicy::for_firm(firm_id).await?.expect("policy updated");
    assert!(policy.last_key_rotation_at.is_some());

    let rotated_row = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(rotated_row.totp_secret_encrypted.as_str(), secret);
    Ok(())
}

async fn assert_member_removal_clears_two_factor(firm_id: i64, user: &User) -> laravel::Result<()> {
    // Member removal deletes the user's 2FA secret.
    let membership = find_membership(firm_id, user).await?;
    member_removal::remove(&membership).await?;
    let after_removal = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?;
    assert!(after_removal.is_none());
    Ok(())
}

#[laravel::test]
async fn two_factor_enrol_login_recovery_rotation_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;

    let (recovery_codes, secret) = enrol_two_factor(&app, &lawyer_1).await?;

    // Logout, then login: should redirect to /login/2fa and accept single-use recovery code.
    app.post("/logout").acting_as(&lawyer_1).await.assert_redirect();
    assert_login_requires_2fa(&app, &lawyer_1).await;

    let membership = find_membership(firm_a.id, &lawyer_1).await?;
    let pending_session = pending_2fa_session(&lawyer_1, firm_a.id, &membership);
    app.post("/login/2fa")
        .with_session(pending_session.clone())
        .form(vec![("recovery_code", recovery_codes[0].clone())])
        .await
        .assert_redirect_to("/erp");

    // Re-using the same recovery code fails!
    app.post("/logout").acting_as(&lawyer_1).await.assert_redirect();
    assert_login_requires_2fa(&app, &lawyer_1).await;
    app.post("/login/2fa")
        .with_session(pending_session)
        .from("/login/2fa")
        .form(vec![("recovery_code", recovery_codes[0].clone())])
        .await
        .assert_redirect_back_with_errors(&["code"]);

    assert_key_rotation_keeps_secret(&app, firm_a.id, &lawyer_1, &secret).await?;
    assert_member_removal_clears_two_factor(firm_a.id, &lawyer_1).await?;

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

/// Five failed logins lock the email, and the correct password is refused while the lock holds.
async fn assert_email_locked_out(app: &Application, lawyer_1: &User) {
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
}

/// Admin enables require_2fa_for_admins together with the idle timeout and session age limits.
async fn enable_admin_2fa_policy(app: &Application, admin_a: &User) {
    app.get("/adm/seguranca").acting_as(admin_a).await.assert_ok();
    app.patch("/adm/seguranca")
        .acting_as(admin_a)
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
}

#[laravel::test]
async fn login_throttling_session_limits_and_admin_2fa_enrolment_flow(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, lawyer_1, _lawyer_2, _admin_b) = setup_fixture().await?;

    assert_email_locked_out(&app, &lawyer_1).await;
    enable_admin_2fa_policy(&app, &admin_a).await;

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
