use super::setup;
use app::mail::MemberInviteMail;
use app::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED};
use app::models::{Firm, FirmUser, Profile, User};
use app::services::user_lifecycle;
use laravel::db;
use laravel::testing::prelude::*;
use sha2::Digest;

#[laravel::test]
async fn lifecycle_invite_resend_cancel_accept_and_expiry(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _autonomous_a, _admin_b, _admin_prof, autonomous_prof) = setup().await?;
    let mail = laravel::mail::fake();

    let membership = invite_helena_pending(&app, &admin_a, &firm_a, &autonomous_prof).await?;

    // Extract raw token from mailed invite link
    let sent = mail.sent::<MemberInviteMail>();
    assert!(!sent.is_empty());
    let accept_url = &sent.last().unwrap().mailable().accept_url;
    let token = accept_url
        .split("/convites/")
        .nth(1)
        .expect("invite token in email")
        .to_string();

    // Resend rotates token hash and bumps revision
    let membership = resend_invite(&app, &admin_a, &membership).await?;

    // Old token is invalid
    assert_old_token_is_invalid(&app, &token).await;

    // New token works
    let sent2 = mail.sent::<MemberInviteMail>();
    let accept_url2 = &sent2.last().unwrap().mailable().accept_url;
    let token2 = accept_url2
        .split("/convites/")
        .nth(1)
        .expect("new invite token")
        .to_string();
    accept_rotated_invite(&app, &token2, membership.id).await?;

    assert_cancel_removes_invite(&app, &admin_a, &firm_a, &autonomous_prof).await?;
    assert_expired_invite_is_refused(&app, &admin_a, &firm_a, &autonomous_prof).await?;
    Ok(())
}

async fn invite_helena_pending(
    app: &Application,
    admin_a: &User,
    firm_a: &Firm,
    autonomous_prof: &Profile,
) -> laravel::Result<FirmUser> {
    // Invite via HTTP
    app.post("/adm/users/convites")
        .acting_as(admin_a)
        .form([
            ("name", "Dra. Helena"),
            ("email", "helena@exemplo.com.br"),
            ("profile_id", &autonomous_prof.id.to_string()),
        ])
        .await
        .assert_redirect_to("/adm/users");

    let invitee = User::query()
        .filter(User::email.eq("helena@exemplo.com.br"))
        .first_or_fail()
        .await?;
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(invitee.id))
        .first_or_fail()
        .await?;
    assert_eq!(membership.status, MEMBER_STATUS_INVITED);
    assert!(!membership.active);
    assert!(membership.invite_token_hash.is_some());

    // Invited user cannot log in yet
    app.post("/login")
        .form([("email", "helena@exemplo.com.br"), ("password", "password")])
        .await
        .assert_invalid(&["email"]);
    Ok(membership)
}

async fn resend_invite(app: &Application, admin_a: &User, membership: &FirmUser) -> laravel::Result<FirmUser> {
    let old_hash = membership.invite_token_hash.clone().unwrap();
    app.post(format!("/adm/users/{}/convite/reenviar", membership.id))
        .acting_as(admin_a)
        .form([("revision", membership.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");

    let membership = FirmUser::find_or_fail(membership.id).await?;
    assert_ne!(membership.invite_token_hash.as_deref(), Some(old_hash.as_str()));
    assert_eq!(membership.revision, 2);
    Ok(membership)
}

async fn assert_old_token_is_invalid(app: &Application, token: &str) {
    app.get(format!("/convites/{token}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AcceptInvite")
        .equals("valid", false);
}

async fn accept_rotated_invite(app: &Application, token2: &str, membership_id: i64) -> laravel::Result<()> {
    app.get(format!("/convites/{token2}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AcceptInvite")
        .equals("valid", true)
        .equals("invitee_name", "Dra. Helena");

    app.post(format!("/convites/{token2}"))
        .form([
            ("name", "Dra. Helena Silva"),
            ("password", "SenhaForte!123"),
            ("password_confirmation", "SenhaForte!123"),
        ])
        .await
        .assert_redirect_to("/erp");

    let membership = FirmUser::find_or_fail(membership_id).await?;
    assert_eq!(membership.status, MEMBER_STATUS_ACTIVE);
    assert!(membership.active);
    assert!(membership.invite_token_hash.is_none());
    Ok(())
}

async fn assert_cancel_removes_invite(
    app: &Application,
    admin_a: &User,
    firm_a: &Firm,
    autonomous_prof: &Profile,
) -> laravel::Result<()> {
    // Invite expiry & cancel
    app.post("/adm/users/convites")
        .acting_as(admin_a)
        .form([
            ("name", "Dr. Carlos"),
            ("email", "carlos@exemplo.com.br"),
            ("profile_id", &autonomous_prof.id.to_string()),
        ])
        .await
        .assert_redirect_to("/adm/users");
    let carlos = User::query()
        .filter(User::email.eq("carlos@exemplo.com.br"))
        .first_or_fail()
        .await?;
    let carlos_m = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(carlos.id))
        .first_or_fail()
        .await?;

    // Cancel removes pending invite and unverified orphan user
    app.delete(format!("/adm/users/{}/convite", carlos_m.id))
        .acting_as(admin_a)
        .form([("revision", carlos_m.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");
    assert!(FirmUser::find(carlos_m.id).await?.is_none());
    assert!(User::find(carlos.id).await?.is_none());
    Ok(())
}

async fn assert_expired_invite_is_refused(
    app: &Application,
    admin_a: &User,
    firm_a: &Firm,
    autonomous_prof: &Profile,
) -> laravel::Result<()> {
    // Expired invite cannot be accepted
    let (_, raw_expired) = user_lifecycle::invite_member(user_lifecycle::InviteParams {
        firm: firm_a,
        actor_user_id: Some(admin_a.id),
        name: "Expirado",
        email: "expirado@exemplo.com.br",
        profile_id: autonomous_prof.id,
        supervision_kind: None,
        supervisor_membership_id: None,
        base_origin: "http://localhost",
    })
    .await?;
    let exp_hash = hex::encode(sha2::Sha256::digest(raw_expired.as_bytes()));
    db::query!(
        "UPDATE firm_user SET invite_expires_at = now() - interval '1 day' WHERE invite_token_hash = {exp_hash}"
    )
    .update()
    .await?;
    app.post(format!("/convites/{raw_expired}"))
        .form([
            ("name", "Expirado"),
            ("password", "SenhaForte!123"),
            ("password_confirmation", "SenhaForte!123"),
        ])
        .await
        .assert_invalid(&["token"]);
    Ok(())
}

#[laravel::test]
async fn existing_account_invite_prevents_takeover_and_throttles(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, _admin_a, autonomous_a, admin_b, _admin_prof, autonomous_prof) = setup().await?;
    let mail = laravel::mail::fake();

    // Invite existing verified user (autonomous_a) to firm_b
    app.post("/adm/users/convites")
        .acting_as(&admin_b)
        .form([
            ("name", "Nome Atacante".to_string()),
            ("email", autonomous_a.email.clone()),
            ("profile_id", autonomous_prof.id.to_string()),
        ])
        .await
        .assert_redirect_to("/adm/users");

    let sent = mail.sent::<MemberInviteMail>();
    let accept_url = &sent.last().unwrap().mailable().accept_url;
    let token = accept_url.split("/convites/").nth(1).unwrap().to_string();

    assert_invite_masks_existing_email(&app, &token).await;
    assert_takeover_attempts_are_refused(&app, &token).await;
    assert_victim_accepts_with_current_password(&app, &token, &firm_b, &autonomous_a).await?;
    assert_invite_endpoint_is_throttled(&app).await;
    Ok(())
}

async fn assert_invite_masks_existing_email(app: &Application, token: &str) {
    // GET /convites/{token} masks email and does not reveal existing user's full email/name
    let show_res = app.get(format!("/convites/{token}")).await;
    show_res
        .assert_ok()
        .assert_inertia()
        .component("Auth/AcceptInvite")
        .equals("is_existing_user", true)
        .equals("masked_email", "a***@gammarogoncalves.com.br");
    assert!(!show_res.text().contains("autonomo@gammarogoncalves.com.br"));
}

async fn assert_takeover_attempts_are_refused(app: &Application, token: &str) {
    // Attacker trying to set a new password or supply wrong current_password is refused; victim's password unchanged
    app.post(format!("/convites/{token}"))
        .form([
            ("name", "Hacked"),
            ("password", "NewAttackerPass!123"),
            ("password_confirmation", "NewAttackerPass!123"),
        ])
        .await
        .assert_invalid(&["current_password"]);

    app.post(format!("/convites/{token}"))
        .form([("current_password", "wrong-password")])
        .await
        .assert_invalid(&["current_password"]);
}

async fn assert_victim_accepts_with_current_password(
    app: &Application,
    token: &str,
    firm_b: &Firm,
    autonomous_a: &User,
) -> laravel::Result<()> {
    // Victim can still log in with original password
    app.post("/login")
        .form([("email", autonomous_a.email.as_str()), ("password", "password")])
        .await
        .assert_redirect();

    // Victim accepts using their current_password; name & password remain unchanged
    app.post(format!("/convites/{token}"))
        .form([("current_password", "password")])
        .await
        .assert_redirect_to("/erp");

    let membership_b = FirmUser::active_in_firm(autonomous_a.id, firm_b.id).await?;
    assert!(membership_b.is_some());
    let reloaded = User::find_or_fail(autonomous_a.id).await?;
    assert_eq!(reloaded.name, autonomous_a.name);
    Ok(())
}

async fn assert_invite_endpoint_is_throttled(app: &Application) {
    // Rate limit on /convites/{token} (per_minute(10))
    for _ in 0..8 {
        let _ = app.get("/convites/rate-limit-probe").await;
    }
    let throttled = app.get("/convites/rate-limit-probe").await;
    throttled.assert_status(429);
}

async fn invite_token_for(
    app: &Application,
    admin: &User,
    invitee: &User,
    profile: &Profile,
) -> laravel::Result<String> {
    let mail = laravel::mail::fake();
    app.post("/adm/users/convites")
        .acting_as(admin)
        .form([
            ("name", "Convidado".to_string()),
            ("email", invitee.email.clone()),
            ("profile_id", profile.id.to_string()),
        ])
        .await
        .assert_redirect_to("/adm/users");
    let sent = mail.sent::<MemberInviteMail>();
    let accept_url = &sent.last().unwrap().mailable().accept_url;
    Ok(accept_url.split("/convites/").nth(1).unwrap().to_string())
}

#[laravel::test]
async fn existing_account_invite_accept_honours_the_login_lockout(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, _admin_a, autonomous_a, admin_b, _admin_prof, autonomous_prof) = setup().await?;
    let token = invite_token_for(&app, &admin_b, &autonomous_a, &autonomous_prof).await?;

    // Five wrong passwords lock this client out for the account; the right password is then refused too.
    for _ in 0..5 {
        app.post(format!("/convites/{token}"))
            .form([("current_password", "wrong-password")])
            .await
            .assert_invalid(&["current_password"]);
    }
    app.post(format!("/convites/{token}"))
        .form([("current_password", "password")])
        .await
        .assert_invalid(&["current_password"]);
    let still_invited = FirmUser::active_in_firm(autonomous_a.id, firm_b.id).await?;
    assert!(still_invited.is_none());

    Ok(())
}

#[laravel::test]
async fn existing_account_invite_accept_goes_through_the_two_factor_challenge(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, _admin_a, autonomous_a, admin_b, _admin_prof, autonomous_prof) = setup().await?;
    let token = invite_token_for(&app, &admin_b, &autonomous_a, &autonomous_prof).await?;

    // The invitee has 2FA enabled.
    app.post("/seguranca/2fa/iniciar")
        .acting_as(&autonomous_a)
        .form([("current_password", "password")])
        .await
        .assert_redirect();
    let row = app::models::UserTwoFactor::query()
        .filter(app::models::UserTwoFactor::user_id.eq(autonomous_a.id))
        .first()
        .await?
        .expect("pending 2fa row");
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = app::services::security_hardening::compute_totp_code(row.totp_secret_encrypted.as_str(), step)
        .expect("totp code");
    app.post("/seguranca/2fa/confirmar")
        .acting_as(&autonomous_a)
        .form([("code", code)])
        .await
        .assert_redirect();

    let res = app
        .post(format!("/convites/{token}"))
        .form([("current_password", "password")])
        .await;
    res.assert_redirect_to("/login/2fa");
    assert_eq!(
        res.session("pending_2fa_user_id").and_then(|v| v.as_i64()),
        Some(autonomous_a.id)
    );
    assert!(res.session("current_firm_id").is_none());
    assert!(FirmUser::active_in_firm(autonomous_a.id, firm_b.id).await?.is_some());

    Ok(())
}
