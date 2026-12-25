//! An administrator, or whoever runs the server, switches off a lost second factor (#519, ADR 0062).

use app::models::{Firm, User, UserTwoFactor};
use app::services::security_hardening::{compute_totp_code, generate_totp_secret, user_has_enabled_2fa};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, add_member, member, seeded_firm, seeded_profile, seeded_user};

struct World {
    firm: Firm,
    admin: User,
    lawyer: User,
    lawyer_membership: i64,
}

/// The lawyer uses the second factor and is signed in somewhere.
async fn world() -> laravel::Result<World> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    protect(&lawyer).await?;
    db::query!(
        "INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('lost-phone', {lawyer.id}, 'x', now())"
    )
    .statement()
    .await?;
    db::query!("UPDATE users SET remember_token = 'lost-phone' WHERE id = {lawyer.id}")
        .update()
        .await?;
    let lawyer_membership = member(firm.id, lawyer.id).await?;
    Ok(World {
        firm,
        admin,
        lawyer,
        lawyer_membership,
    })
}

/// Turns the second factor on, and returns the key.
async fn protect(user: &User) -> laravel::Result<String> {
    let secret = generate_totp_secret();
    let now = laravel::now().timestamp();
    create!(UserTwoFactor {
        user_id: user.id,
        totp_secret_encrypted: secret.clone(),
        recovery_codes_hashes_encrypted: "[]".to_owned(),
        enabled_at: Some(now),
        failed_attempts: 0,
        created_at: now,
        updated_at: now,
    })
    .await?;
    Ok(secret)
}

impl World {
    async fn reset(&self, app: &Application, member_id: i64, password: &str, code: &str) -> TestResponse {
        app.post(format!("/adm/users/{member_id}/verificacao"))
            .acting_as(&self.admin)
            .form([
                ("reason", "Perdeu o celular"),
                ("current_password", password),
                ("code", code),
            ])
            .await
    }

    async fn assert_still_protected(&self) -> laravel::Result<()> {
        assert!(user_has_enabled_2fa(self.lawyer.id).await?);
        assert_eq!(self.sessions().await?, Some(1));
        Ok(())
    }

    async fn sessions(&self) -> laravel::Result<Option<i64>> {
        db::query!("SELECT count(*) FROM sessions WHERE user_id = {self.lawyer.id}")
            .scalar::<i64>()
            .await
    }
}

#[laravel::test]
async fn an_administrator_resets_the_second_factor_of_a_member(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    w.reset(&app, w.lawyer_membership, "password", "")
        .await
        .assert_redirect_to("/adm/users");

    assert!(!user_has_enabled_2fa(w.lawyer.id).await?);
    assert_eq!(w.sessions().await?, Some(0), "whoever holds the lost phone is out");
    assert!(User::find_or_fail(w.lawyer.id).await?.remember_token.is_none());
    app.assert_database_has(
        "activity_log",
        json!({ "action": "auth.2fa_reset", "firm_id": w.firm.id, "user_id": w.admin.id, "subject_id": w.lawyer.id }),
    )
    .await;
    app.assert_database_has(
        "mail_outbox",
        json!({ "category": "two_factor_reset", "recipient_user_id": w.lawyer.id }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn a_stolen_session_of_an_administrator_is_not_enough(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    w.reset(&app, w.lawyer_membership, "errada", "")
        .await
        .assert_invalid(&["current_password"]);
    w.assert_still_protected().await?;

    let secret = protect(&w.admin).await?;
    for code in ["", "000000"] {
        w.reset(&app, w.lawyer_membership, "password", code)
            .await
            .assert_invalid(&["code"]);
    }
    w.assert_still_protected().await?;

    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(&secret, step).expect("code");
    w.reset(&app, w.lawyer_membership, "password", &code)
        .await
        .assert_redirect_to("/adm/users");
    assert!(!user_has_enabled_2fa(w.lawyer.id).await?);
    Ok(())
}

/// Guessing the administrator's password here is locked like on the login page.
#[laravel::test]
async fn wrong_passwords_lock_the_form(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    for _ in 0..5 {
        w.reset(&app, w.lawyer_membership, "errada", "").await;
    }
    w.reset(&app, w.lawyer_membership, "password", "")
        .await
        .assert_invalid(&["current_password"]);
    w.assert_still_protected().await
}

/// One firm must not weaken a login that also opens another firm, and must not learn that the other one exists.
#[laravel::test]
async fn a_person_of_two_firms_keeps_the_second_factor(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let other = create!(Firm::factory() { name: "Escritório Vizinho" }).await?;
    add_member(&other, &w.lawyer, seeded_profile("AutonomousLawyer").await?.id).await?;
    for status in ["ativo", "suspenso"] {
        let active = status == "ativo";
        db::query!("UPDATE firm_user SET active = {active}, status = {status} WHERE firm_id = {other.id}")
            .update()
            .await?;
        let refused = w.reset(&app, w.lawyer_membership, "password", "").await;
        refused.assert_invalid(&["member"]);
        assert!(!refused.text().contains("Vizinho") && !refused.text().contains("outro escritório"));
        w.assert_still_protected().await?;
    }

    db::query!(
        "UPDATE firm_user SET active = false, status = 'removido', removed_at = now() WHERE firm_id = {other.id}"
    )
    .update()
    .await?;
    w.reset(&app, w.lawyer_membership, "password", "")
        .await
        .assert_redirect_to("/adm/users");
    Ok(())
}

#[laravel::test]
async fn nobody_resets_their_own_or_a_strangers(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    protect(&w.admin).await?;
    let own = member(w.firm.id, w.admin.id).await?;
    w.reset(&app, own, "password", "").await.assert_invalid(&["member"]);
    assert!(user_has_enabled_2fa(w.admin.id).await?);

    let other = create!(Firm::factory() {}).await?;
    let stranger = create!(User::factory() {}).await?;
    add_member(&other, &stranger, seeded_profile("AutonomousLawyer").await?.id).await?;
    protect(&stranger).await?;
    let foreign = member(other.id, stranger.id).await?;
    w.reset(&app, foreign, "password", "").await.assert_not_found();
    assert!(user_has_enabled_2fa(stranger.id).await?);

    app.post(format!("/adm/users/{own}/verificacao"))
        .acting_as(&w.lawyer)
        .form([("reason", "x"), ("current_password", "password")])
        .await
        .assert_forbidden();
    Ok(())
}

/// The way out for a firm whose only administrator lost everything.
#[laravel::test]
async fn the_server_command_resets_the_only_administrator(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    protect(&w.admin).await?;
    let command = |email: &'static str| ["user:reset-2fa", "--email", email, "--reason", "Conferido por telefone"];
    app.command_args(command("ninguem@example.test")).await.assert_failed();
    app.command_args(command(ADMIN_EMAIL)).await.assert_successful();
    assert!(!user_has_enabled_2fa(w.admin.id).await?);
    assert!(user_has_enabled_2fa(w.lawyer.id).await?, "only the person named");
    app.assert_database_has(
        "mail_outbox",
        json!({ "category": "two_factor_reset", "recipient_user_id": w.admin.id }),
    )
    .await;
    Ok(())
}

/// Every firm whose member became easier to break into finds it in its own log.
#[laravel::test]
async fn the_server_command_is_logged_in_every_firm_of_the_person(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let second = create!(Firm::factory() {}).await?;
    let left = create!(Firm::factory() {}).await?;
    let profile_id = seeded_profile("AutonomousLawyer").await?.id;
    for firm in [&second, &left] {
        add_member(firm, &w.lawyer, profile_id).await?;
    }
    db::query!(
        "UPDATE firm_user SET active = false, status = 'removido', removed_at = now() WHERE firm_id = {left.id}"
    )
    .update()
    .await?;
    app.command_args(["user:reset-2fa", "--email", LAWYER_EMAIL, "--reason", "Conferido"])
        .await
        .assert_successful();
    let logged = db::query!("SELECT firm_id FROM activity_log WHERE action = 'auth.2fa_reset' ORDER BY firm_id")
        .select_as::<i64>()
        .await?;
    assert_eq!(logged, [w.firm.id, second.id]);
    Ok(())
}

/// A person who cannot sign in, or has no second factor, is no target.
#[laravel::test]
async fn only_an_active_member_with_a_second_factor_is_a_target(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let id = w.lawyer_membership;
    for status in ["suspenso", "removido"] {
        db::query!(
            "UPDATE firm_user SET active = false, status = {status},
                 removed_at = CASE WHEN {status} = 'removido' THEN now() END WHERE id = {id}"
        )
        .update()
        .await?;
        w.reset(&app, id, "password", "").await.assert_invalid(&["member"]);
        w.assert_still_protected().await?;
    }
    db::query!("UPDATE firm_user SET active = true, status = 'ativo', removed_at = NULL WHERE id = {id}")
        .update()
        .await?;
    db::query!("DELETE FROM user_two_factor WHERE user_id = {w.lawyer.id}")
        .delete()
        .await?;
    w.reset(&app, id, "password", "").await.assert_invalid(&["member"]);
    let logged = db::query!("SELECT count(*) FROM activity_log WHERE action = 'auth.2fa_reset'")
        .scalar::<i64>()
        .await?;
    assert_eq!(logged, Some(0));
    Ok(())
}

/// Anybody can be invited anywhere. If that counted, a stranger could keep a firm from helping its own member.
#[laravel::test]
async fn an_invitation_of_another_firm_does_not_count(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let other = create!(Firm::factory() {}).await?;
    add_member(&other, &w.lawyer, seeded_profile("AutonomousLawyer").await?.id).await?;
    db::query!("UPDATE firm_user SET active = false, status = 'convidado' WHERE firm_id = {other.id}")
        .update()
        .await?;
    w.reset(&app, w.lawyer_membership, "password", "")
        .await
        .assert_redirect_to("/adm/users");
    assert!(!user_has_enabled_2fa(w.lawyer.id).await?);
    Ok(())
}

/// Somebody looked over the administrator's shoulder: the code that was used is worth nothing.
#[laravel::test]
async fn a_code_of_the_administrator_works_once(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let secret = protect(&w.admin).await?;
    let step = (laravel::now().timestamp().as_second() / 30) as u64;
    let code = compute_totp_code(&secret, step).expect("code");
    w.reset(&app, w.lawyer_membership, "password", &code)
        .await
        .assert_redirect_to("/adm/users");
    protect(&w.lawyer).await?;
    w.reset(&app, w.lawyer_membership, "password", &code)
        .await
        .assert_invalid(&["code"]);
    assert!(user_has_enabled_2fa(w.lawyer.id).await?);
    Ok(())
}
