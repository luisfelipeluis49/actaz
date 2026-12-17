use super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{
    AgentPlanRevision, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, Firm, FirmUser, LegalCase,
    User,
};
use app::services::agent_runtime::{RuntimeBudgets, RuntimeLlmOverride, execute_run_with_budgets};
use app::services::agents::ToolCall;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

#[laravel::test(app = app_with_gemini)]
async fn plan_review_edit_reorder_approve_and_stale_revision_guard(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    // Turn off auto-run (default behavior for #53).
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let provider = Arc::new(ScriptedProvider::new([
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
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    // 1. Creating a session pauses at `aguardando_aprovacao` with zero subtask calls.
    app.post("/erp/juridico/agentes")
        .json(json!({ "prompt": "Analise o caso completo" }))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let session = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm.id) & AgentSession::user_id.eq(admin.id))
        .order_by(AgentSession::id.desc())
        .first()
        .await?
        .expect("session created");
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm.id) & AgentRun::session_id.eq(session.id))
        .first()
        .await?
        .expect("run created");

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

    // 2. Stale revision on edit is rejected with pt-BR message.
    app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
        .json(json!({
            "plan_revision": 0,
            "subtasks": [{ "agent_type": "processo", "objective": "Alteração obsoleta" }]
        }))
        .acting_as(&admin)
        .await
        .assert_unprocessable();
    let unchanged_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(unchanged_run.plan_revision, 1);

    // 3. Valid edit (reorder, edit objective, add subtask) bumps revision to 2 and records audit.
    app.put(format!("/erp/juridico/agentes/{}/runs/{}/plan", session.id, run.id))
        .json(json!({
            "plan_revision": 1,
            "subtasks": [
                { "agent_type": "prazos", "objective": "Objetivo editado prazos" },
                { "agent_type": "processo", "objective": "Objetivo editado processo" },
                { "agent_type": "documentos", "objective": "Objetivo adicionado documentos" }
            ]
        }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let edited_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(edited_run.plan_revision, 2);

    // 4. Stale approval (revision 1) is rejected and does not run.
    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_unprocessable();
    assert_eq!(provider.requests().len(), 1, "stale approval must not run subtasks");

    // 5. Valid approval (revision 2) runs the edited plan.
    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
        session.id, run.id
    ))
    .json(json!({ "plan_revision": 2 }))
    .acting_as(&admin)
    .await
    .assert_redirect();

    let completed_run = AgentRun::find(run.id).await?.unwrap();
    assert_eq!(completed_run.status, "completed");
    assert_eq!(completed_run.plan_revision, 3);
    assert_eq!(completed_run.plan_approved_by_id, Some(admin.id));

    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await?;
    assert_eq!(subtasks.len(), 3);
    assert_eq!(subtasks[0].agent_type, "prazos");
    assert_eq!(subtasks[0].objective_encrypted.as_str(), "Objetivo editado prazos");
    assert_eq!(subtasks[1].agent_type, "processo");
    assert_eq!(subtasks[2].agent_type, "documentos");

    let revisions = AgentPlanRevision::query()
        .filter(AgentPlanRevision::run_id.eq(run.id))
        .order_by(AgentPlanRevision::id.asc())
        .get()
        .await?;
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[0].action, "planned");
    assert_eq!(revisions[1].action, "edited");
    assert_eq!(revisions[2].action, "approved");

    // 6. Cancel flow on a new run.
    let cancel_provider = Arc::new(ScriptedProvider::new([completion(
        &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Checar" }] }).to_string(),
        vec![],
        25,
        "cancel-orch",
    )]));
    app.swap(RuntimeLlmOverride(Some(cancel_provider.clone())));
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .json(json!({ "prompt": "Segunda consulta para cancelar" }))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let second_run = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(second_run.status, "aguardando_aprovacao");

    app.post(format!(
        "/erp/juridico/agentes/{}/runs/{}/plan/cancelar",
        session.id, second_run.id
    ))
    .json(json!({ "plan_revision": 1 }))
    .acting_as(&admin)
    .await
    .assert_redirect();
    let cancelled_run = AgentRun::find(second_run.id).await?.unwrap();
    assert_eq!(cancelled_run.status, "cancelled");
    assert_eq!(cancelled_run.plan_cancelled_by_id, Some(admin.id));
    assert_eq!(cancel_provider.requests().len(), 1);

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn plan_review_cross_user_cross_firm_404_and_auto_run_setting(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, admin_profile) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_auto_run_read_only = false;
    update!(firm {
        public_site_identity: Some(identity.clone())
    })
    .await?;

    let peer = create!(User::factory() { name: "Colega".to_string() }).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: peer.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let other_firm = create!(Firm::factory() {}).await?;
    let outsider = create!(User::factory() { name: "Externo".to_string() }).await?;
    create!(FirmUser {
        firm_id: other_firm.id,
        user_id: outsider.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão privada".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "aguardando_aprovacao".to_string(),
        prompt_encrypted: "Teste".to_string(),
        plan_json_encrypted: Some(json!([{ "agent_type": "processo", "objective": "Ler" }]).to_string(),),
        plan_revision: 1,
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    for actor in [&peer, &outsider] {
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

        Box::pin(
            app.post(format!(
                "/erp/juridico/agentes/{}/runs/{}/plan/aprovar",
                session.id, run.id
            ))
            .json(json!({ "plan_revision": 1 }))
            .acting_as(actor)
            .into_future(),
        )
        .await
        .assert_not_found();

        Box::pin(
            app.post(format!(
                "/erp/juridico/agentes/{}/runs/{}/plan/cancelar",
                session.id, run.id
            ))
            .json(json!({ "plan_revision": 1 }))
            .acting_as(actor)
            .into_future(),
        )
        .await
        .assert_not_found();
    }

    // Non-admin user cannot change auto-run firm setting.
    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&collab)
            .into_future(),
    )
    .await
    .assert_forbidden();

    // Enabling without explicit confirmation is rejected (422).
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_unprocessable();

    // Admin enables auto-run with valid revision and explicit confirmation.
    Box::pin(
        app.post(format!("/adm/site-identity/{}/erp-ai-auto-run", firm.id))
            .json(json!({
                "action": "enable",
                "confirmed": true,
                "transfer_settings_revision": identity.transfer_settings_revision
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();

    let updated_firm = Firm::find(firm.id).await?.unwrap();
    let updated_identity = updated_firm.public_site_identity.unwrap();
    assert!(updated_identity.erp_ai_auto_run_read_only);
    assert!(updated_identity.erp_ai_auto_run_confirmed_on.is_some());
    assert_eq!(updated_identity.erp_ai_auto_run_confirmed_by, Some(admin.id));

    // Now a new run executes immediately in strictly read-only mode (no propose_* tools offered or accepted).
    let open_case = create!(LegalCase::factory() {
        firm_id: firm.id,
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
        completion(
            "",
            vec![ToolCall {
                id: "tc-prop".to_string(),
                name: "propose_case_task".to_string(),
                arguments: json!({ "legal_case_id": open_case.id, "title": "Não criar" }),
            }],
            20,
            "auto-sub-1",
        ),
        completion("Ok [sem fonte vinculada]", vec![], 20, "auto-sub-2"),
        completion("Resposta [sem fonte vinculada]", vec![], 20, "auto-synth"),
    ]));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    Box::pin(
        app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
            .json(json!({ "prompt": "Execução automática" }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();
    let mut latest = AgentRun::query()
        .filter(AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(latest.status, "completed");
    assert!(latest.plan_auto_approved);

    // Verify `propose_*` tools were omitted from subagent tool definitions and server-side denied.
    let sub_requests: Vec<_> = provider
        .requests()
        .into_iter()
        .filter(|r| !r.tools.is_empty())
        .collect();
    assert!(!sub_requests.is_empty());
    for req in sub_requests {
        assert!(
            req.tools.iter().all(|t| !t.name.starts_with("propose_")),
            "auto-run must omit propose_* tools from model"
        );
    }
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(latest.id))
            .count()
            .await?,
        0
    );
    let denied_call = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(latest.id) & AgentToolCall::tool_name.eq("propose_case_task"))
        .first()
        .await?
        .expect("denied tool call logged");
    assert_eq!(denied_call.outcome, "denied");

    // Re-executing an auto-approved run put back to `queued` still omits `propose_*` tools and denies proposals.
    update!(latest {
        status: "queued".to_string(),
    })
    .await?;
    let retry_provider = Arc::new(ScriptedProvider::new([
        completion(
            "",
            vec![ToolCall {
                id: "retry-prop".to_string(),
                name: "propose_case_task".to_string(),
                arguments: json!({ "legal_case_id": open_case.id, "title": "Não criar no retry" }),
            }],
            20,
            "retry-sub-1",
        ),
        completion("Ok [sem fonte vinculada]", vec![], 20, "retry-sub-2"),
        completion("Resposta retry [sem fonte vinculada]", vec![], 20, "retry-synth"),
    ]));
    let retried = execute_run_with_budgets(
        retry_provider.as_ref(),
        &admin,
        latest.clone(),
        RuntimeBudgets::default(),
    )
    .await?;
    assert_eq!(retried.status, "completed");
    for req in retry_provider.requests().into_iter().filter(|r| !r.tools.is_empty()) {
        assert!(
            req.tools.iter().all(|t| !t.name.starts_with("propose_")),
            "re-executed auto-run must still omit propose_* tools"
        );
    }
    assert_eq!(
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(latest.id))
            .count()
            .await?,
        0
    );

    Ok(())
}
