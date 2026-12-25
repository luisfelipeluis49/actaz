use std::cmp::Reverse;

use super::run_view::{run_item, run_items};
use super::*;
use crate::models::agent_runtime::{PROPOSAL_STATUS_PENDING, RUN_STATUS_RUNNING};
use crate::services::agent_run_control;

/// How many finished runs the panel lists at most. Unfinished runs are always listed and take these places first.
const PANEL_RUNS: usize = 12;

const UNFINISHED: [&str; 3] = [RUN_STATUS_QUEUED, RUN_STATUS_RUNNING, RUN_STATUS_AWAITING_APPROVAL];

struct PanelRuns {
    listed: Vec<AgentRun>,
    running: u64,
    waiting: u64,
}

/// The assistant panel of the ERP shell: the user's own runs and what waits for them.
pub async fn panel(
    Authenticated(user): Authenticated<User>,
    gemini: Section<Gemini>,
    client: Client,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::view_any, ctx.firm.id).await?;
    if client == Client::Page {
        return Ok(Redirect::to(BASE_PATH).into_response());
    }

    let runs = panel_runs(ctx.firm.id, user.id).await?;
    let ai_off = erp_ai_off_notice(&user, &gemini, &ctx.firm).await;
    let body = json!({
        "ai_enabled": ai_off.is_none(),
        "ai_off": ai_off,
        "counts": { "running": runs.running, "waiting": runs.waiting },
        "runs": Box::pin(run_items(&user, ctx.firm.id, runs.listed)).await?,
        "agent_types": agent_types(),
    });
    Ok(Json(body).into_response())
}

/// One of the user's own runs, for the panel to follow.
pub async fn show_run(
    Authenticated(user): Authenticated<User>,
    Params(run_id): Params<i64>,
    client: Client,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let run = find_own_run(ctx.firm.id, user.id, run_id).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, run.session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;
    if client == Client::Page {
        return Ok(session_page(session.id).into_response());
    }
    let item = Box::pin(run_item(&user, ctx.firm.id, run)).await?;
    Ok(Json(item).into_response())
}

fn own_runs(firm_id: i64, user_id: i64) -> db::Builder<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::user_id.eq(user_id))
        .order_by(AgentRun::id.desc())
}

/// Every unfinished run, then the finished ones that wait for a decision, then the latest others, newest first.
///
/// Nothing ends the wait for a decision, so of the finished runs that wait only the newest are listed; `waiting` counts
/// them all.
async fn panel_runs(firm_id: i64, user_id: i64) -> laravel::Result<PanelRuns> {
    let unfinished = own_runs(firm_id, user_id)
        .filter(AgentRun::status.is_in(UNFINISHED))
        .get()
        .await?;
    let undecided = undecided_runs(firm_id, user_id, &unfinished);
    let running = unfinished.iter().filter(|run| agent_run_control::can_stop(run)).count();
    let to_approve = unfinished.len() - running;
    let waiting = to_approve as u64 + undecided.count().await?;

    let mut listed = unfinished;
    listed.extend(undecided.limit(PANEL_RUNS as u64).get().await?);
    fill_with_latest(firm_id, user_id, &mut listed).await?;
    listed.sort_by_key(|run| Reverse(run.id));
    Ok(PanelRuns {
        listed,
        running: running as u64,
        waiting,
    })
}

/// Runs with a proposal still to decide, except the `unfinished` ones. These are excluded by id, not by status: a run
/// that ended after they were loaded would otherwise be listed and counted twice.
fn undecided_runs(firm_id: i64, user_id: i64, unfinished: &[AgentRun]) -> db::Builder<AgentRun> {
    let undecided = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::status.eq(PROPOSAL_STATUS_PENDING))
        .select_column(AgentProposal::run_id);
    own_runs(firm_id, user_id).filter(AgentRun::id.is_not_in(ids(unfinished)) & AgentRun::id.is_in(undecided))
}

/// Gives the places that are left to the latest finished runs.
async fn fill_with_latest(firm_id: i64, user_id: i64, listed: &mut Vec<AgentRun>) -> laravel::Result<()> {
    let free = PANEL_RUNS.saturating_sub(listed.len());
    if free == 0 {
        return Ok(());
    }
    let latest = own_runs(firm_id, user_id)
        .filter(AgentRun::id.is_not_in(ids(listed)))
        .limit(free as u64)
        .get()
        .await?;
    listed.extend(latest);
    Ok(())
}

fn ids(runs: &[AgentRun]) -> Vec<i64> {
    runs.iter().map(|run| run.id).collect()
}
