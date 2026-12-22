//! Stopping a run by hand and ending runs whose job died (#393, ADR 0083).

use super::interruption::{InterruptedProvider, Meanwhile, app_with_waiting_jobs, case_session, execute};
use super::seed::{Asks, BASE, ask, install_planner, panel, seed_proposal, seed_run, seed_subtask, send};
use super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai, setup_firm_and_admin};
use app::jobs::{RunAgentSession, SweepStalledAgentRuns};
use app::models::{ActivityLog, AgentRun, AgentSubtask, AgentToolCall, User};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, ToSpan};
use serde_json::{Value, json};

async fn steps(run_id: i64) -> laravel::Result<Vec<AgentSubtask>> {
    AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run_id))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await
}

async fn stop(app: &Application, user: &User, (session_id, run_id): (i64, i64)) -> TestResponse {
    let path = format!("{BASE}/{session_id}/runs/{run_id}/parar");
    send(app, user, ("POST", &path), json!({}), Asks::Json).await
}

#[laravel::test(app = app_with_waiting_jobs)]
async fn a_queued_run_is_stopped_before_its_job_starts(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let provider = install_planner(&app, 1);
    let created = ask(&app, &admin, BASE, "Resuma o dia", Asks::Json).await;
    created
        .assert_status(201)
        .assert_json_path("run.status", "queued")
        .assert_json_path("run.can_stop", true);
    let run_id = created.json()["run"]["id"].as_i64().unwrap();
    let ids = (created.json()["run"]["session_id"].as_i64().unwrap(), run_id);

    let stopped = stop(&app, &admin, ids).await;
    stopped
        .assert_ok()
        .assert_json_path("run.status", "cancelled")
        .assert_json_path("run.can_stop", false)
        .assert_json_path("run.error_code", Value::Null);
    assert!(stopped.json()["run"]["finished_at"].is_string());

    // The job starts later and finds nothing to do.
    let job = RunAgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        run_id,
    };
    app.job(job).await.assert_succeeded();
    assert!(provider.requests().is_empty());
    assert_eq!(AgentRun::find_or_fail(run_id).await?.status, "cancelled");

    stop(&app, &admin, ids).await.assert_status(422);
    assert_one_stop_logged(firm.id, admin.id, run_id).await
}

/// The stop is logged once, with ids only.
async fn assert_one_stop_logged(firm_id: i64, user_id: i64, run_id: i64) -> laravel::Result<()> {
    let logged = ActivityLog::query()
        .filter(ActivityLog::action.eq("agent_run.stopped") & ActivityLog::subject_id.eq(run_id))
        .get()
        .await?;
    assert_eq!(logged.len(), 1);
    assert_eq!((logged[0].firm_id, logged[0].user_id), (Some(firm_id), Some(user_id)));
    assert_eq!(logged[0].metadata, json!({ "run_id": run_id }));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_stop_during_any_stage_ends_the_run_there(_: Application) -> laravel::Result<()> {
    let (admin, case, session) = case_session().await?;
    // During the plan, the step's first answer (its tool must not run any more), the step's report, the synthesis.
    let stages = [
        (1, None, 0),
        (2, Some("failed"), 0),
        (3, Some("failed"), 1),
        (4, Some("done"), 1),
    ];
    for (during_call, step, tools_run) in stages {
        let run = seed_run(&session, "queued").await?;
        let provider = InterruptedProvider::new(&run, case.id, during_call, Meanwhile::UserStops);
        let (ended, calls) = execute(&provider, &admin).await?;

        assert_eq!(calls, during_call, "no model call after the stop");
        assert_eq!(
            (ended.status.as_str(), &ended.error_code),
            ("cancelled", &None),
            "call {during_call}"
        );
        assert!(ended.answer_encrypted.is_none() && ended.citations_json_encrypted.is_none());
        assert!(ended.finished_at.is_some());
        let steps = steps(run.id).await?;
        let states: Vec<&str> = steps.iter().map(|s| s.status.as_str()).collect();
        assert_eq!(states, Vec::from_iter(step), "call {during_call}");
        if step == Some("failed") {
            assert_eq!(steps[0].error_message.as_deref(), Some("Interrompido pelo usuário."));
            assert!(steps[0].output_encrypted.is_none());
        }
        let tool_calls = AgentToolCall::query().filter(AgentToolCall::run_id.eq(run.id));
        assert_eq!(tool_calls.count().await?, tools_run, "call {during_call}");
        assert_one_stop_logged(run.firm_id, run.user_id, run.id).await?;
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn steps_still_waiting_for_a_place_never_start_after_a_stop(_: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let run = seed_run(&session, "queued").await?;
    let step = json!({ "agent_type": "processo", "objective": "Consultar o processo" });
    let plan = json!({ "subtasks": [step, step, step] }).to_string();
    let provider = InterruptedProvider {
        script: ScriptedProvider::new([completion(&plan, vec![], 10, "plan")]),
        during_call: 2,
        run: run.clone(),
        meanwhile: Meanwhile::UserStops,
    };
    let one_at_a_time = RuntimeBudgets {
        max_concurrent_subtasks: 1,
        ..RuntimeBudgets::default()
    };

    let ended = Box::pin(execute_run_with_budgets(&provider, &admin, run, one_at_a_time)).await?;
    assert_eq!(ended.status, "cancelled");
    assert_eq!(provider.script.requests().len(), 2, "the plan and the first step");
    let steps = steps(ended.id).await?;
    assert_eq!(steps.len(), 3);
    assert!(steps.iter().all(|s| s.status == "failed" && s.finished_at.is_some()));
    assert_eq!(steps.iter().filter(|s| s.started_at.is_some()).count(), 1);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_stopped_run_keeps_its_recorded_proposals_open_for_a_decision(app: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let run = seed_run(&session, "running").await?;
    let proposal = seed_proposal(&run, "Memória registrada antes da parada").await?;

    stop(&app, &admin, (session.id, run.id)).await.assert_ok();
    assert_eq!(
        panel(&app, &admin).await["counts"],
        json!({ "running": 0, "waiting": 1 })
    );
    let path = format!("{BASE}/{}/propostas/{}/aprovar", session.id, proposal.id);
    let approved = send(&app, &admin, ("POST", &path), json!({}), Asks::Json).await;
    approved
        .assert_ok()
        .assert_json_path("run.status", "cancelled")
        .assert_json_path("run.proposals.0.status", "approved");
    Ok(())
}

/// `status`, `stalled` and `can_stop` of the run in the panel.
async fn shown_state(app: &Application, user: &User, run: &AgentRun) -> Value {
    let listed = panel(app, user).await;
    let runs = listed["runs"].as_array().unwrap();
    let shown = runs.iter().find(|r| r["id"] == run.id).expect("listed");
    json!([shown["status"], shown["stalled"], shown["can_stop"]])
}

#[laravel::test(app = app_with_gemini)]
async fn the_sweep_fails_a_run_whose_job_died_and_closes_its_steps(app: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let dead = seed_run(&session, "running").await?;
    for status in ["done", "running", "queued"] {
        seed_subtask(&dead, status).await?;
    }
    assert_eq!(shown_state(&app, &admin, &dead).await, json!(["running", false, true]));
    app.travel(3.minutes());
    assert_eq!(shown_state(&app, &admin, &dead).await, json!(["running", true, true]));

    app.job(SweepStalledAgentRuns).await.assert_succeeded();
    assert_eq!(shown_state(&app, &admin, &dead).await, json!(["failed", false, false]));
    let ended = AgentRun::find_or_fail(dead.id).await?;
    assert_eq!(ended.error_code.as_deref(), Some("timeout"));
    assert!(ended.finished_at.is_some());
    let steps = steps(dead.id).await?;
    let states: Vec<&str> = steps.iter().map(|s| s.status.as_str()).collect();
    assert_eq!(states, ["done", "failed", "failed"]);
    assert_eq!(steps[1].error_message.as_deref(), Some("Tempo limite excedido."));
    app.travel_back();
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_sweep_leaves_runs_alone_that_wait_or_just_started(app: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let queued = seed_run(&session, "queued").await?;
    let waiting = seed_run(&session, "aguardando_aprovacao").await?;
    let finished = seed_run(&session, "completed").await?;
    app.travel(3.minutes());
    let alive = seed_run(&session, "running").await?;

    app.job(SweepStalledAgentRuns).await.assert_succeeded();
    for (run, can_stop) in [(&queued, true), (&waiting, false), (&finished, false), (&alive, true)] {
        let untouched = json!([run.status, false, can_stop]);
        assert_eq!(shown_state(&app, &admin, run).await, untouched);
    }
    app.travel_back();
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_result_that_comes_after_the_sweep_is_not_stored(_: Application) -> laravel::Result<()> {
    let (admin, case, session) = case_session().await?;
    let run = seed_run(&session, "queued").await?;
    let later = Meanwhile::SweepPasses(SignedDuration::from_mins(3));
    let provider = InterruptedProvider::new(&run, case.id, 4, later);
    let (ended, calls) = execute(&provider, &admin).await?;

    assert_eq!(calls, 4);
    assert_eq!(
        (ended.status.as_str(), ended.error_code.as_deref()),
        ("failed", Some("timeout"))
    );
    assert!(ended.answer_encrypted.is_none());
    Ok(())
}

/// A plan may wait for days: the job's life starts when it takes the run, and so does the time shown.
#[laravel::test(app = app_with_gemini)]
async fn a_plan_approved_days_later_is_not_taken_for_a_dead_job(app: Application) -> laravel::Result<()> {
    let (admin, case, session) = case_session().await?;
    let mut run = seed_run(&session, "queued").await?;
    let (planned_at, approved_at) = (laravel::now().timestamp() - 48.hours(), laravel::now().timestamp());
    update!(run {
        started_at: Some(planned_at),
        plan_approved_at: Some(approved_at),
        plan_approved_by_id: Some(admin.id),
    })
    .await?;

    // The plan is already approved, so the synthesis is the last of three calls.
    let step = InterruptedProvider::new(&run, case.id, 0, Meanwhile::UserStops).script;
    step.responses.lock().unwrap().pop_front();
    let now = Meanwhile::SweepPasses(SignedDuration::ZERO);
    let provider = InterruptedProvider {
        script: step,
        during_call: 3,
        run,
        meanwhile: now,
    };
    let (ended, calls) = execute(&provider, &admin).await?;
    assert_eq!((ended.status.as_str(), calls), ("completed", 3));

    let shown = panel(&app, &admin).await["runs"][0].clone();
    assert_eq!(shown["started_at"], json!(ended.plan_approved_at));
    Ok(())
}
