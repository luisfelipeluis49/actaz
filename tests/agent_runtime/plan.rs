use super::{ScriptedProvider, app_with_gemini, completion, disable_auto_run, enable_erp_ai, setup_firm_and_admin};
use crate::common::encrypted::text;
use app::models::{
    AgentPlanRevision, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, Firm, FirmUser, LegalCase,
    User,
};
use app::services::agent_runtime::{RuntimeBudgets, RuntimeLlmOverride, execute_run_with_budgets};
use app::services::agents::{AgentCompletion, LlmError, ToolCall};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

fn plan_provider() -> Arc<ScriptedProvider> {
    Arc::new(ScriptedProvider::new([
        completion(
            &json!({
                "subtasks": [
                    { "agent_type": "processo", "objective": "Objetivo original 1" },
                    { "agent_type": "prazos", "objective": "Objetivo original 2" }
                ]
            })
            .to_string(),
            vec![],
            40,
            "plan-orch-1",
        ),
        // Subtask 1 (after reorder + edit: prazos first)
        completion("Prazos verificados [sem fonte vinculada]", vec![], 20, "sub-1"),
        // Subtask 2 (processo second)
        completion("Processo verificado [sem fonte vinculada]", vec![], 20, "sub-2"),
        // Subtask 3 (added documentos)
        completion("Documentos verificados [sem fonte vinculada]", vec![], 20, "sub-3"),
        // Synthesiser
        completion("Síntese final [sem fonte vinculada]", vec![], 30, "synth-1"),
    ]))
}

async fn post_plan_action(
    app: &Application,
    actor: &User,
    (session_id, run_id): (i64, i64),
    action: &str,
    plan_revision: i64,
) -> laravel::testing::TestResponse {
    app.post(format!(
        "/erp/juridico/agentes/{session_id}/runs/{run_id}/plan/{action}"
    ))
    .json(json!({ "plan_revision": plan_revision }))
    .header("x-inertia", "true")
    .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
    .acting_as(actor)
    .await
}

async fn newest_session_and_run(firm_id: i64, user_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id) & AgentSession::user_id.eq(user_id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .expect("session created");
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .expect("run created");
    Ok((session, run))
}

/// Creating a session pauses at `aguardando_aprovacao` with zero subtask calls.
async fn start_paused_run(
    app: &Application,
    firm: &Firm,
    admin: &User,
    provider: &ScriptedProvider,
) -> laravel::Result<(AgentSession, AgentRun)> {
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o caso completo" }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();

    let (session, run) = newest_session_and_run(firm.id, admin.id).await?;
    assert_eq!(run.status, "aguardando_aprovacao");
    assert_eq!(run.plan_revision, 1);
    assert_eq!(
        provider.requests().len(),
        1,
        "only orchestrator may run before approval"
    );
    assert_eq!(
        AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run.id))
            .count()
            .await?,
        0
    );
    Ok((session, run))
}

/// A stale revision on edit is rejected, then a valid edit (reorder, edit objective, add subtask) bumps the revision.
async fn edit_plan(app: &Application, admin: &User, session: &AgentSession, run: &AgentRun) -> laravel::Result<()> {
    let url = format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id);
    app.put(url.clone())
        .json(json!({
            "plan_revision": 0,
            "subtasks": [{ "agent_type": "processo", "objective": "Alteração obsoleta" }]
        }))
        .acting_as(admin)
        .await
        .assert_unprocessable();
    let unchanged_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(unchanged_run.plan_revision, 1);

    app.put(url)
        .json(json!({
            "plan_revision": 1,
            "subtasks": [
                { "agent_type": "prazos", "objective": "Objetivo editado prazos" },
                { "agent_type": "processo", "objective": "Objetivo editado processo" },
                { "agent_type": "documentos", "objective": "Objetivo adicionado documentos" }
            ]
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();
    let edited_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(edited_run.plan_revision, 2);
    Ok(())
}

async fn assert_edited_plan_executed(run_id: i64, admin: &User) -> laravel::Result<()> {
    let completed_run = AgentRun::find(run_id).await?.unwrap();
    assert_eq!(completed_run.status, "completed");
    assert_eq!(completed_run.plan_revision, 3);
    assert_eq!(completed_run.plan_approved_by_id, Some(admin.id));

    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run_id))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await?;
    assert_eq!(subtasks.len(), 3);
    assert_eq!(subtasks[0].agent_type, "prazos");
    assert_eq!(text(&subtasks[0].objective_encrypted), "Objetivo editado prazos");
    assert_eq!(subtasks[1].agent_type, "processo");
    assert_eq!(subtasks[2].agent_type, "documentos");

    let revisions = AgentPlanRevision::query()
        .filter(AgentPlanRevision::run_id.eq(run_id))
        .order_by(AgentPlanRevision::id.asc())
        .get()
        .await?;
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[0].action, "planned");
    assert_eq!(revisions[1].action, "edited");
    assert_eq!(revisions[2].action, "approved");
    Ok(())
}

async fn assert_cancel_flow(app: &Application, admin: &User, session: &AgentSession) -> laravel::Result<()> {
    let cancel_provider = Arc::new(ScriptedProvider::new([completion(
        &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Checar" }] }).to_string(),
        vec![],
        25,
        "cancel-orch",
    )]));
    app.swap(RuntimeLlmOverride(Some(cancel_provider.clone())));
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .json(json!({ "prompt": "Segunda consulta para cancelar" }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .acting_as(admin)
        .await
        .assert_redirect();
    let second_run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(second_run.status, "aguardando_aprovacao");

    post_plan_action(app, admin, (session.id, second_run.id), "cancelar", 1)
        .await
        .assert_redirect();
    let cancelled_run = AgentRun::find(second_run.id).await?.unwrap();
    assert_eq!(cancelled_run.status, "cancelled");
    assert_eq!(cancelled_run.plan_cancelled_by_id, Some(admin.id));
    assert_eq!(cancel_provider.requests().len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn plan_review_edit_reorder_approve_and_stale_revision_guard(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _profile) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    // Turn off auto-run (default behavior for #53).
    disable_auto_run(&mut firm).await?;

    let provider = plan_provider();
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let (session, run) = start_paused_run(&app, &firm, &admin, &provider).await?;
    edit_plan(&app, &admin, &session, &run).await?;
    let ids = (session.id, run.id);

    // Stale approval (revision 1) is rejected and does not run.
    post_plan_action(&app, &admin, ids, "aprovar", 1)
        .await
        .assert_unprocessable();
    assert_eq!(provider.requests().len(), 1, "stale approval must not run subtasks");

    // Valid approval (revision 2) runs the edited plan.
    post_plan_action(&app, &admin, ids, "aprovar", 2)
        .await
        .assert_redirect();
    assert_edited_plan_executed(run.id, &admin).await?;

    assert_cancel_flow(&app, &admin, &session).await
}

async fn member_of(firm_id: i64, profile_id: i64, name: &str) -> laravel::Result<User> {
    let user = create!(User::factory() { name: name.to_string() }).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok(user)
}

async fn create_pending_plan_run(firm_id: i64, admin_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: admin_id,
        legal_case_id: None,
        title_encrypted: "Sessão privada".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: admin_id,
        legal_case_id: None,
        status: "aguardando_aprovacao".to_string(),
        prompt_encrypted: "Teste".to_string(),
        plan_json_encrypted: Some(json!([{ "agent_type": "processo", "objective": "Ler" }]).to_string(),),
        plan_revision: 1,
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    Ok((session, run))
}

async fn assert_plan_actions_not_found(app: &Application, actor: &User, session: &AgentSession, run: &AgentRun) {
    Box::pin(
        app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
            .json(json!({
                "plan_revision": 1,
                "subtasks": [{ "agent_type": "processo", "objective": "Invasão" }]
            }))
            .acting_as(actor)
            .into_future(),
    )
    .await
    .assert_not_found();

    for action in ["aprovar", "cancelar"] {
        Box::pin(post_plan_action(app, actor, (session.id, run.id), action, 1))
            .await
            .assert_not_found();
    }
}

fn auto_run_body(revision: impl serde::Serialize, confirmed: bool) -> serde_json::Value {
    let mut body = json!({ "action": "enable", "transfer_settings_revision": revision });
    if confirmed {
        body["confirmed"] = json!(true);
    }
    body
}

async fn post_auto_run(
    app: &Application,
    firm_id: i64,
    actor: &User,
    body: serde_json::Value,
) -> laravel::testing::TestResponse {
    Box::pin(
        app.post(format!("/adm/site-identity/{firm_id}/erp-ai-auto-run"))
            .json(body)
            .acting_as(actor)
            .into_future(),
    )
    .await
}

/// A non-admin cannot change the setting, enabling needs confirmation, and an admin enables it.
async fn enable_auto_run_as_admin(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    let revision = firm
        .public_site_identity
        .clone()
        .unwrap_or_default()
        .transfer_settings_revision;
    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");
    post_auto_run(app, firm.id, &collab, auto_run_body(revision, false))
        .await
        .assert_forbidden();
    // Enabling without explicit confirmation is rejected (422).
    post_auto_run(app, firm.id, admin, auto_run_body(revision, false))
        .await
        .assert_unprocessable();
    post_auto_run(app, firm.id, admin, auto_run_body(revision, true))
        .await
        .assert_redirect();

    let updated_firm = Firm::find(firm.id).await?.unwrap();
    let updated_identity = updated_firm.public_site_identity.unwrap();
    assert!(updated_identity.erp_ai_auto_run_read_only);
    assert!(updated_identity.erp_ai_auto_run_confirmed_on.is_some());
    assert_eq!(updated_identity.erp_ai_auto_run_confirmed_by, Some(admin.id));
    Ok(())
}

fn propose_task_completion(
    call_id: &str,
    case_id: i64,
    title: &str,
    request_id: &str,
) -> Result<AgentCompletion, LlmError> {
    completion(
        "",
        vec![ToolCall {
            id: call_id.to_string(),
            name: "propose_case_task".to_string(),
            arguments: json!({ "legal_case_id": case_id, "title": title }),
        }],
        20,
        request_id,
    )
}

fn assert_no_propose_tools(provider: &ScriptedProvider, message: &str) {
    for req in provider.requests().into_iter().filter(|r| !r.tools.is_empty()) {
        assert!(req.tools.iter().all(|t| !t.name.starts_with("propose_")), "{message}");
    }
}

async fn assert_no_proposals(run_id: i64) -> laravel::Result<()> {
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(run_id))
            .count()
            .await?,
        0
    );
    Ok(())
}

async fn run_auto_prompt(app: &Application, admin: &User, session_id: i64) -> laravel::Result<AgentRun> {
    Box::pin(
        app.post(format!("/erp/juridico/agentes/{session_id}/runs"))
            .json(json!({ "prompt": "Execução automática" }))
            .header("x-inertia", "true")
            .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
            .acting_as(admin)
            .into_future(),
    )
    .await
    .assert_redirect();
    let latest = AgentRun::query()
        .filter(AgentRun::session_id.eq(session_id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(latest.status, "completed");
    assert!(latest.plan_auto_approved);
    Ok(latest)
}

/// A new run executes immediately in strictly read-only mode (no propose_* tools offered or accepted).
async fn assert_auto_run_is_read_only(
    app: &Application,
    firm_id: i64,
    admin: &User,
    session_id: i64,
) -> laravel::Result<(AgentRun, i64)> {
    let open_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Caso Auto Run".to_string(),
    })
    .await?;
    let provider = Arc::new(ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Ler" }] }).to_string(),
            vec![],
            20,
            "auto-orch",
        ),
        // Even if the model tries to invoke `propose_case_task`, it is rejected server-side.
        propose_task_completion("tc-prop", open_case.id, "Não criar", "auto-sub-1"),
        completion("Ok [sem fonte vinculada]", vec![], 20, "auto-sub-2"),
        completion("Resposta [sem fonte vinculada]", vec![], 20, "auto-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let latest = run_auto_prompt(app, admin, session_id).await?;

    // Verify `propose_*` tools were omitted from subagent tool definitions and server-side denied.
    assert!(provider.requests().iter().any(|r| !r.tools.is_empty()));
    assert_no_propose_tools(&provider, "auto-run must omit propose_* tools from model");
    assert_no_proposals(latest.id).await?;
    let denied_call = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(latest.id) & AgentToolCall::tool_name.eq("propose_case_task"))
        .first()
        .await?
        .expect("denied tool call logged");
    assert_eq!(denied_call.outcome, "denied");
    Ok((latest, open_case.id))
}

/// Re-executing an auto-approved run put back to `queued` still omits `propose_*` tools and denies proposals.
async fn assert_retry_stays_read_only(admin: &User, mut latest: AgentRun, case_id: i64) -> laravel::Result<()> {
    update!(latest {
        status: "queued".to_string(),
    })
    .await?;
    let retry_provider = Arc::new(ScriptedProvider::new([
        propose_task_completion("retry-prop", case_id, "Não criar no retry", "retry-sub-1"),
        completion("Ok [sem fonte vinculada]", vec![], 20, "retry-sub-2"),
        completion("Resposta retry [sem fonte vinculada]", vec![], 20, "retry-synth"),
    ]));
    let run_id = latest.id;
    let retried = execute_run_with_budgets(retry_provider.as_ref(), admin, latest, RuntimeBudgets::default()).await?;
    assert_eq!(retried.status, "completed");
    assert_no_propose_tools(&retry_provider, "re-executed auto-run must still omit propose_* tools");
    assert_no_proposals(run_id).await
}

#[laravel::test(app = app_with_gemini)]
async fn plan_review_cross_user_cross_firm_404_and_auto_run_setting(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;

    let peer = member_of(firm.id, admin_profile.id, "Colega").await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let outsider = member_of(other_firm.id, admin_profile.id, "Externo").await?;
    let (session, run) = create_pending_plan_run(firm.id, admin.id).await?;

    for actor in [&peer, &outsider] {
        assert_plan_actions_not_found(&app, actor, &session, &run).await;
    }

    enable_auto_run_as_admin(&app, &firm, &admin).await?;
    let (latest, case_id) = assert_auto_run_is_read_only(&app, firm.id, &admin, session.id).await?;
    assert_retry_stays_read_only(&admin, latest, case_id).await
}
