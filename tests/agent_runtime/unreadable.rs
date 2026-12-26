//! Runs of the assistant with a text that no key opens (#519): the lists open, the run says why it stops, and the AI
//! gets none of it.

use std::sync::Arc;

use app::models::{AgentRun, User};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use laravel::db;
use laravel::testing::prelude::*;

use super::seed::{Links, seed_run, seed_session};
use super::{ScriptedProvider, app_with_gemini, enable_erp_ai, setup_firm_and_admin};
use crate::common::encrypted::{PLACEHOLDER, assert_opens, lose, stored};

const AGENTS: &str = "/erp/juridico/agentes";

async fn desk() -> laravel::Result<(User, AgentRun)> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let links = Links {
        case_id: None,
        contact_id: None,
    };
    let session = seed_session(firm.id, admin.id, links).await?;
    let run = seed_run(&session, "queued").await?;
    seed_session(firm.id, admin.id, links).await?;
    Ok((admin, run))
}

#[laravel::test(app = app_with_gemini)]
async fn a_run_without_its_question_stops_and_asks_no_model(_: Application) -> laravel::Result<()> {
    let (admin, run) = desk().await?;
    lose("agent_runs", "prompt_encrypted", run.id).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    let provider = Arc::new(ScriptedProvider::new([]));

    let ended = execute_run_with_budgets(provider.as_ref(), &admin, run, RuntimeBudgets::default()).await?;

    assert_eq!(ended.status, "failed");
    assert_eq!(ended.error_code.as_deref(), Some("unreadable_prompt"));
    assert!(provider.requests().is_empty());
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_conversations_open_and_a_lost_plan_is_not_carried_out(app: Application) -> laravel::Result<()> {
    let (admin, run) = desk().await?;
    lose("agent_sessions", "title_encrypted", run.session_id).await?;
    let plan = lose("agent_runs", "plan_json_encrypted", run.id).await?;
    lose("agent_runs", "answer_encrypted", run.id).await?;
    db::query!("UPDATE agent_runs SET status = 'aguardando_aprovacao' WHERE id = {run.id}")
        .update()
        .await?;

    assert_opens(&app, &admin, AGENTS, "Conversa de teste").await;
    let page = app.get(format!("{AGENTS}/{}", run.session_id)).acting_as(&admin).await;
    page.assert_ok();
    assert!(page.text().contains(PLACEHOLDER));
    app.get(format!("{AGENTS}/{}/auditoria", run.session_id))
        .acting_as(&admin)
        .await
        .assert_ok();
    app.post(format!("{AGENTS}/{}/runs/{}/plan/aprovar", run.session_id, run.id))
        .acting_as(&admin)
        .header("accept", "application/json")
        .json(serde_json::json!({}))
        .await
        .assert_status(422);
    assert_eq!(stored("agent_runs", "plan_json_encrypted", run.id).await?, Some(plan));
    Ok(())
}
