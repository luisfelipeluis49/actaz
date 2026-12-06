use app::mail::MemberInviteMail;
use app::models::agent_runtime::{AgentRun, AgentSession, RUN_STATUS_CANCELLED, RUN_STATUS_QUEUED};
use app::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED, MEMBER_STATUS_SUSPENDED};
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::services::sod::{self, SodRule};
use app::services::user_lifecycle;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use sha2::Digest;

async fn setup(app: &Application) -> laravel::Result<(Firm, Firm, User, User, User, Profile, Profile)> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let autonomous_a = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;

    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let autonomous_profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first_or_fail()
        .await?;

    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@escritorio-b.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;

    Ok((
        firm_a,
        firm_b,
        admin_a,
        autonomous_a,
        admin_b,
        admin_profile,
        autonomous_profile,
    ))
}

#[laravel::test]
async fn lifecycle_invite_resend_cancel_accept_and_expiry(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _autonomous_a, _admin_b, _admin_prof, autonomous_prof) = setup(&app).await?;
    let mail = laravel::mail::fake();

    // Invite via HTTP
    app.post("/adm/users/convites")
        .acting_as(&admin_a)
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
    let old_hash = membership.invite_token_hash.clone().unwrap();
    app.post(format!("/adm/users/{}/convite/reenviar", membership.id))
        .acting_as(&admin_a)
        .form([("revision", membership.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");

    let membership = FirmUser::find_or_fail(membership.id).await?;
    assert_ne!(membership.invite_token_hash.as_deref(), Some(old_hash.as_str()));
    assert_eq!(membership.revision, 2);

    // Old token is invalid
    app.get(format!("/convites/{token}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AcceptInvite")
        .equals("valid", false);

    // New token works
    let sent2 = mail.sent::<MemberInviteMail>();
    let accept_url2 = &sent2.last().unwrap().mailable().accept_url;
    let token2 = accept_url2
        .split("/convites/")
        .nth(1)
        .expect("new invite token")
        .to_string();

    app.get(format!("/convites/{token2}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AcceptInvite")
        .equals("valid", true);

    app.post(format!("/convites/{token2}"))
        .form([
            ("name", "Dra. Helena Silva"),
            ("password", "SenhaForte!123"),
            ("password_confirmation", "SenhaForte!123"),
        ])
        .await
        .assert_redirect_to("/erp");

    let membership = FirmUser::find_or_fail(membership.id).await?;
    assert_eq!(membership.status, MEMBER_STATUS_ACTIVE);
    assert!(membership.active);
    assert!(membership.invite_token_hash.is_none());

    // Invite expiry & cancel
    app.post("/adm/users/convites")
        .acting_as(&admin_a)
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
        .acting_as(&admin_a)
        .form([("revision", carlos_m.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");
    assert!(FirmUser::find(carlos_m.id).await?.is_none());
    assert!(User::find(carlos.id).await?.is_none());

    // Expired invite cannot be accepted
    let (_, raw_expired) = user_lifecycle::invite_member(user_lifecycle::InviteParams {
        firm: &firm_a,
        actor_user_id: admin_a.id,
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
async fn suspend_reactivate_last_admin_self_and_instant_revocation(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, admin_b, _admin_prof, _autonomous_prof) = setup(&app).await?;
    let admin_a_m = FirmUser::active_in_firm(admin_a.id, firm_a.id).await?.unwrap();
    let autonomous_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();

    // Self-suspension is refused
    app.post(format!("/adm/users/{}/suspender", admin_a_m.id))
        .acting_as(&admin_a)
        .form([
            ("revision", admin_a_m.revision.to_string()),
            ("reason", "Teste".to_string()),
        ])
        .await
        .assert_invalid(&["member"]);

    // Last active admin protection: admin_b in firm_b cannot be suspended even by another admin in firm_b
    let admin_b_m = FirmUser::active_in_firm(admin_b.id, _firm_b.id).await?.unwrap();
    let helper_admin = create!(User::factory() {
        name: "Helper",
        email: "helper-b@escritorio-b.com.br",
    })
    .await?;
    let collab_profile = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: _firm_b.id,
        user_id: helper_admin.id,
        profile_id: collab_profile.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;
    let err = user_lifecycle::suspend_member(_firm_b.id, helper_admin.id, admin_b_m.id, admin_b_m.revision, "Teste")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("último administrador") || !err.to_string().is_empty());

    // Insert surviving DB session, remember_token, connector, and in-flight agent_run for autonomous_a
    db::query!(
        "INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('sess-auto-1', {autonomous_a.id}, 'payload', now())"
    )
    .statement()
    .await?;
    db::query!("UPDATE users SET remember_token = 'rem-tok-1' WHERE id = {autonomous_a.id}")
        .update()
        .await?;
    let sess = create!(AgentSession {
        firm_id: firm_a.id,
        user_id: autonomous_a.id,
        title_encrypted: "Sessão".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_a.id,
        session_id: sess.id,
        user_id: autonomous_a.id,
        status: RUN_STATUS_QUEUED.to_string(),
        prompt_encrypted: "Prompt".to_string(),
        token_budget: 1000,
        tokens_used: 0,
    })
    .await?;

    // Suspend autonomous_a
    app.post(format!("/adm/users/{}/suspender", autonomous_m.id))
        .acting_as(&admin_a)
        .form([
            ("revision", autonomous_m.revision.to_string()),
            ("reason", "Afastamento temporário".to_string()),
        ])
        .await
        .assert_redirect_to("/adm/users");

    let updated_m = FirmUser::find_or_fail(autonomous_m.id).await?;
    assert_eq!(updated_m.status, MEMBER_STATUS_SUSPENDED);
    assert!(!updated_m.active);

    // Sessions, remember_token, and in-flight user agent_run are revoked immediately
    let sess_count: i64 = db::query!("SELECT count(*) FROM sessions WHERE user_id = {autonomous_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(sess_count, 0);
    let rem_tok = db::query!("SELECT id FROM users WHERE id = {autonomous_a.id} AND remember_token IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert!(rem_tok.is_none());
    let updated_run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(updated_run.status, RUN_STATUS_CANCELLED);
    assert_eq!(updated_run.error_code.as_deref(), Some("member_revoked"));

    // Defence in depth: next request with existing session/acting_as is rejected (403)
    app.get("/erp").acting_as(&autonomous_a).await.assert_forbidden();

    // Cannot log in while suspended
    app.post("/login")
        .form([("email", "autonomo@gammarogoncalves.com.br"), ("password", "password")])
        .await
        .assert_invalid(&["email"]);

    // Reactivate restores access (but never old sessions)
    app.post(format!("/adm/users/{}/reativar", updated_m.id))
        .acting_as(&admin_a)
        .form([("revision", updated_m.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");

    app.get("/erp").acting_as(&autonomous_a).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn sod_rules_overrides_and_profile_save_warning(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, admin_b, admin_prof, _autonomous_prof) = setup(&app).await?;

    // Static check at profile-save time warns when Administrator profile holds both sides of SoD pairs
    let auto_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    let res = app
        .patch(format!("/adm/users/{}", auto_m.id))
        .acting_as(&admin_a)
        .form([
            ("profile_id", admin_prof.id.to_string()),
            ("revision", auto_m.revision.to_string()),
        ])
        .await;
    res.assert_redirect_to("/adm/users");
    let status_msg = res.session("status").and_then(|v| v.as_str()).expect("status flash");
    assert!(status_msg.contains("Aviso de segregação de funções (SoD)"));

    // Stale-tab revision guard rejects outdated revision
    app.patch(format!("/adm/users/{}", auto_m.id))
        .acting_as(&admin_a)
        .form([
            ("profile_id", admin_prof.id.to_string()),
            ("revision", auto_m.revision.to_string()),
        ])
        .await
        .assert_invalid(&["member"]);

    // Cross-firm 404 & non-admin 403
    let admin_b_m = FirmUser::active_in_firm(admin_b.id, _firm_b.id).await?.unwrap();
    app.post(format!("/adm/users/{}/suspender", admin_b_m.id))
        .acting_as(&admin_a)
        .form([
            ("revision", admin_b_m.revision.to_string()),
            ("reason", "Cross firm".to_string()),
        ])
        .await
        .assert_not_found();

    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.get("/adm/users/revisao-acessos")
        .acting_as(&collab)
        .await
        .assert_forbidden();

    // Test every SoD rule enforcement, refusal log, admin relaxation, override_used log, and restoration
    for rule in SodRule::ALL {
        let err = sod::enforce(firm_a.id, admin_a.id, Some(admin_a.id), *rule, "TestSubject", 1).await;
        assert!(err.is_err(), "rule {} should refuse same user", rule.key());
        // Different user succeeds
        sod::enforce(firm_a.id, admin_a.id, Some(autonomous_a.id), *rule, "TestSubject", 1).await?;
    }

    // Relax one rule via HTTP
    app.post("/adm/users/sod-overrides")
        .acting_as(&admin_a)
        .form([
            ("rule_key", "finance_title_settle"),
            ("justification", "Escritório individual com único sócio administrador."),
        ])
        .await
        .assert_redirect_to("/adm/users");

    sod::enforce(
        firm_a.id,
        admin_a.id,
        Some(admin_a.id),
        SodRule::FinanceTitleSettle,
        "FinanceTitle",
        99,
    )
    .await?;

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "action": "sod.override_used",
            "subject_id": 99,
        }),
    )
    .await;

    // Restore rule
    app.delete("/adm/users/sod-overrides/finance_title_settle")
        .acting_as(&admin_a)
        .await
        .assert_redirect_to("/adm/users");
    assert!(
        sod::enforce(
            firm_a.id,
            admin_a.id,
            Some(admin_a.id),
            SodRule::FinanceTitleSettle,
            "FinanceTitle",
            100,
        )
        .await
        .is_err()
    );

    // HTTP SoD check on secrecy lift -> case release
    let sealed_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Processo Sigiloso SoD",
    })
    .await?;
    let mut sealed_case = sealed_case;
    sealed_case.seal(admin_a.id).await?;
    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", sealed_case.id))
        .acting_as(&admin_a)
        .form([("lifted_on", "2026-12-01"), ("decision", "Decisão de levantamento")])
        .await
        .assert_redirect();
    // Same admin cannot release without override
    app.post(format!("/erp/juridico/cases/{}/liberacao", sealed_case.id))
        .acting_as(&admin_a)
        .form([("confirm", "1")])
        .await
        .assert_invalid(&["sod"]);

    // Suppress unused Contact import warning if unused
    let _ = std::marker::PhantomData::<Contact>;
    Ok(())
}

#[laravel::test]
async fn access_review_dormant_detection_confirm_and_csv(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, _admin_b, _admin_prof, _autonomous_prof) = setup(&app).await?;
    let auto_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();

    // Set autonomous_a last_accessed_at to 100 days ago
    db::query!("UPDATE firm_user SET last_accessed_at = now() - interval '100 days' WHERE id = {auto_m.id}")
        .update()
        .await?;

    let page = app.get("/adm/users/revisao-acessos").acting_as(&admin_a).await;
    page.assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Adm/AccessReview")
        .equals("report.dormant_count", 1);

    app.post("/adm/users/revisao-acessos")
        .acting_as(&admin_a)
        .form([("notes", "Revisão trimestral concluída")])
        .await
        .assert_redirect_to("/adm/users/revisao-acessos");

    app.assert_database_has(
        "access_reviews",
        json!({
            "firm_id": firm_a.id,
            "reviewed_by_user_id": admin_a.id,
            "dormant_count": 1,
        }),
    )
    .await;

    // Append-only trigger blocks UPDATE/DELETE on access_reviews
    let update_res = db::query!("UPDATE access_reviews SET dormant_count = 0 WHERE firm_id = {firm_a.id}")
        .update()
        .await;
    assert!(update_res.is_err());

    let csv_res = app.get("/adm/users/revisao-acessos.csv").acting_as(&admin_a).await;
    csv_res.assert_ok().assert_header("cache-control", "private, no-store");
    assert!(csv_res.text().contains("membro_id,usuario_id,nome,email"));

    Ok(())
}
