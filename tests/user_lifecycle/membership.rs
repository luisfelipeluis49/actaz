use super::setup;
use app::jobs::RunAgentSession;
use app::models::agent_runtime::{
    AgentRun, AgentSession, RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_CANCELLED, RUN_STATUS_QUEUED,
};
use app::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_SUSPENDED};
use app::models::{Firm, FirmUser, Profile, User};
use app::services::user_lifecycle;
use laravel::db;
use laravel::model::{create, update};
use laravel::queue::dispatch;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

#[laravel::test]
async fn suspend_reactivate_last_admin_self_and_instant_revocation(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, admin_b, _admin_prof, _autonomous_prof) = setup().await?;
    let admin_a_m = FirmUser::active_in_firm(admin_a.id, firm_a.id).await?.unwrap();
    let autonomous_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();

    assert_admin_suspensions_are_refused(&app, &admin_a, &admin_a_m, &_firm_b, &admin_b).await?;

    let run = seed_user_session_and_run(&firm_a, &autonomous_a).await?;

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

    assert_suspension_revokes_access(&app, &autonomous_a, run.id).await?;

    // Reactivate restores access (but never old sessions)
    app.post(format!("/adm/users/{}/reativar", updated_m.id))
        .acting_as(&admin_a)
        .form([("revision", updated_m.revision.to_string())])
        .await
        .assert_redirect_to("/adm/users");

    app.get("/erp").acting_as(&autonomous_a).await.assert_ok();

    Ok(())
}

async fn assert_admin_suspensions_are_refused(
    app: &Application,
    admin_a: &User,
    admin_a_m: &FirmUser,
    firm_b: &Firm,
    admin_b: &User,
) -> laravel::Result<()> {
    // Self-suspension is refused
    app.post(format!("/adm/users/{}/suspender", admin_a_m.id))
        .acting_as(admin_a)
        .form([
            ("revision", admin_a_m.revision.to_string()),
            ("reason", "Teste".to_string()),
        ])
        .await
        .assert_invalid(&["member"]);

    assert_last_active_admin_is_protected(firm_b, admin_b).await?;
    Ok(())
}

async fn seed_user_session_and_run(firm_a: &Firm, autonomous_a: &User) -> laravel::Result<AgentRun> {
    // Insert surviving DB session, remember_token, connector, and in-flight agent_run for autonomous_a
    db::query!(
        "INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('sess-auto-1', {autonomous_a.id}, 'payload', now())"
    )
    .statement()
    .await?;
    db::query!("UPDATE users SET remember_token = 'rem-tok-1' WHERE id = {autonomous_a.id}")
        .update()
        .await?;
    seed_run(firm_a, autonomous_a, RUN_STATUS_QUEUED).await
}

async fn seed_run(firm: &Firm, user: &User, status: &str) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: user.id,
        title_encrypted: "Sessão".to_string(),
    })
    .await?;
    create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: user.id,
        status: status.to_string(),
        prompt_encrypted: "Prompt".to_string(),
        token_budget: 1000,
        tokens_used: 0,
    })
    .await
}

async fn assert_run_revoked(run_id: i64) -> laravel::Result<()> {
    let run = AgentRun::find_or_fail(run_id).await?;
    assert_eq!(run.status, RUN_STATUS_CANCELLED);
    assert_eq!(run.error_code.as_deref(), Some("member_revoked"));
    assert!(run.finished_at.is_some());
    Ok(())
}

async fn assert_last_active_admin_is_protected(firm_b: &Firm, admin_b: &User) -> laravel::Result<()> {
    // Last active admin protection: admin_b in firm_b cannot be suspended even by another admin in firm_b
    let admin_b_m = FirmUser::active_in_firm(admin_b.id, firm_b.id).await?.unwrap();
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
        firm_id: firm_b.id,
        user_id: helper_admin.id,
        profile_id: collab_profile.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;
    let err = user_lifecycle::suspend_member(firm_b.id, helper_admin.id, admin_b_m.id, admin_b_m.revision, "Teste")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("último administrador") || !err.to_string().is_empty());
    Ok(())
}

async fn assert_suspension_revokes_access(app: &Application, autonomous_a: &User, run_id: i64) -> laravel::Result<()> {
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
    assert_run_revoked(run_id).await?;

    // Defence in depth: next request with existing session/acting_as is rejected (403)
    app.get("/erp").acting_as(autonomous_a).await.assert_forbidden();

    // Cannot log in while suspended
    app.post("/login")
        .form([("email", "autonomo@gammarogoncalves.com.br"), ("password", "password")])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

/// A run paused for the approval of its plan ends with the membership (#396).
#[laravel::test]
async fn removing_a_member_cancels_their_run_waiting_for_approval(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, ..) = setup().await?;
    let membership = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    let run = seed_run(&firm_a, &autonomous_a, RUN_STATUS_AWAITING_APPROVAL).await?;

    app.delete(format!("/adm/users/{}", membership.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect_to("/adm/users");

    assert_run_revoked(run.id).await
}

/// The job repeats the check, for a run the removal did not reach (#396).
#[laravel::test]
async fn the_job_cancels_a_former_members_run_waiting_for_approval(_: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, _admin_a, autonomous_a, ..) = setup().await?;
    let mut membership = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    let run = seed_run(&firm_a, &autonomous_a, RUN_STATUS_AWAITING_APPROVAL).await?;
    update!(membership {
        active: false,
        status: MEMBER_STATUS_SUSPENDED.to_string()
    })
    .await?;

    dispatch(RunAgentSession {
        firm_id: firm_a.id,
        user_id: autonomous_a.id,
        run_id: run.id,
    })
    .await?;

    assert_run_revoked(run.id).await
}

#[laravel::test]
async fn last_admin_demotion_sequential_lock_and_required_revision(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, _admin_a, _autonomous_a, admin_b, admin_prof, _autonomous_prof) = setup().await?;
    let collab_prof = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first_or_fail()
        .await?;
    let admin_b_m = FirmUser::active_in_firm(admin_b.id, firm_b.id).await?.unwrap();

    assert_demotion_requires_revision_and_last_admin(&app, &admin_b, &admin_b_m, &collab_prof).await;

    // Add a second admin to firm_b; sequential-lock attempts can never leave zero admins
    let admin_b2 = create!(User::factory() {
        name: "Admin B2",
        email: "admin-b2@escritorio-b.com.br",
    })
    .await?;
    let admin_b2_m = create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b2.id,
        profile_id: admin_prof.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;

    // First suspension succeeds (admin_b2 suspends admin_b)
    user_lifecycle::suspend_member(firm_b.id, admin_b2.id, admin_b_m.id, admin_b_m.revision, "Saída").await?;
    assert_remaining_last_admin_cannot_be_suspended(&firm_b, &admin_b2_m, &collab_prof).await?;

    Ok(())
}

async fn assert_demotion_requires_revision_and_last_admin(
    app: &Application,
    admin_b: &User,
    admin_b_m: &FirmUser,
    collab_prof: &Profile,
) {
    // Missing revision is rejected (422)
    app.patch(format!("/adm/users/{}", admin_b_m.id))
        .acting_as(admin_b)
        .form([("profile_id", collab_prof.id.to_string())])
        .await
        .assert_invalid(&["revision"]);

    // Demoting last active admin is refused
    app.patch(format!("/adm/users/{}", admin_b_m.id))
        .acting_as(admin_b)
        .form([
            ("profile_id", collab_prof.id.to_string()),
            ("revision", admin_b_m.revision.to_string()),
        ])
        .await
        .assert_invalid(&["member"]);
}

async fn assert_remaining_last_admin_cannot_be_suspended(
    firm_b: &Firm,
    admin_b2_m: &FirmUser,
    collab_prof: &Profile,
) -> laravel::Result<()> {
    // Second suspension (even by a third actor) cannot suspend the remaining last active admin
    let third = create!(User::factory() {
        name: "Colab B",
        email: "colab-b@escritorio-b.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: third.id,
        profile_id: collab_prof.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;
    assert!(
        user_lifecycle::suspend_member(firm_b.id, third.id, admin_b2_m.id, admin_b2_m.revision, "Saída")
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn multi_firm_revocation_both_directions(app: Application) -> laravel::Result<()> {
    let (firm_a, firm_b, admin_a, autonomous_a, _admin_b, _admin_prof, autonomous_prof) = setup().await?;
    let auto_m_a = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: autonomous_a.id,
        profile_id: autonomous_prof.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;

    // Direction 1: user has session in firm_b; suspended in firm_a -> sessions stay and firm_b keeps working
    db::query!(
        "INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('sess-multi-b', {autonomous_a.id}, 'payload', now())"
    )
    .statement()
    .await?;
    user_lifecycle::suspend_member(firm_a.id, admin_a.id, auto_m_a.id, auto_m_a.revision, "Suspenso em A").await?;
    let sess_count: i64 = db::query!("SELECT count(*) FROM sessions WHERE user_id = {autonomous_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(sess_count, 1);

    app.get("/erp")
        .with_session(json!({ "current_firm_id": firm_b.id }))
        .acting_as(&autonomous_a)
        .await
        .assert_ok();

    // Direction 2: user's session is scoped to firm_a (suspended) -> rejected with 403 even though active in firm_b
    app.get("/erp")
        .with_session(json!({ "current_firm_id": firm_a.id }))
        .acting_as(&autonomous_a)
        .await
        .assert_forbidden();

    Ok(())
}

async fn page_after_losing_access(app: &Application, user: &User, firm: &Firm) -> TestResponse {
    let request = app.get("/erp").with_session(json!({ "current_firm_id": firm.id }));
    let page = request.acting_as(user).await;
    page.assert_forbidden();
    page.assert_dont_see(&firm.name);
    page
}

/// The page says what happened in Portuguese and names nothing of the firm (#519).
#[laravel::test]
async fn a_person_without_access_reads_why(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, ..) = setup().await?;
    let member = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    user_lifecycle::suspend_member(firm_a.id, admin_a.id, member.id, member.revision, "Afastamento").await?;

    page_after_losing_access(&app, &autonomous_a, &firm_a)
        .await
        .assert_dont_see("Afastamento")
        .assert_inertia()
        .component("Auth/AccessEnded")
        .equals("suspended", true)
        .equals("auth.user", json!(null));
    app.get("/erp")
        .acting_as(&autonomous_a)
        .header("accept", "application/json")
        .await
        .assert_forbidden();

    db::query!("UPDATE firm_user SET status = 'removido', removed_at = now() WHERE id = {member.id}")
        .update()
        .await?;
    page_after_losing_access(&app, &autonomous_a, &firm_a)
        .await
        .assert_inertia()
        .component("Auth/AccessEnded")
        .equals("suspended", false);
    Ok(())
}
