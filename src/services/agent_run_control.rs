//! Ending assistant runs from outside the runner (#393, ADR 0083): a stop by the user, a job that died, an erasure.
//!
//! Every close asks for an unfinished run, and the runner's own final writes ask for `running` as well: whoever comes
//! first wins, so a late result never brings a closed run back.

use laravel::db::{self, Transaction};
use laravel::model::update;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::json;

use crate::models::agent_runtime::{
    PROPOSAL_STATUS_PENDING, PROPOSAL_STATUS_REJECTED, RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_CANCELLED,
    RUN_STATUS_QUEUED, RUN_STATUS_RUNNING, SUBTASK_STATUS_FAILED, SUBTASK_STATUS_QUEUED, SUBTASK_STATUS_RUNNING,
};
use crate::models::{AgentProposal, AgentRun, AgentSubtask, record_activity};
use crate::services::crm_funnel;

/// How long the `agent_runtime.run` job may live. A run still `running` after that has lost its job.
pub const RUN_JOB_LIFETIME: SignedDuration = SignedDuration::from_mins(2);

const STOPPED_SUBTASK: &str = "Interrompido pelo usuário.";
const TIMED_OUT_SUBTASK: &str = "Tempo limite excedido.";
const ERASED_SUBTASK: &str = "Conteúdo eliminado.";

pub fn can_stop(run: &AgentRun) -> bool {
    matches!(run.status.as_str(), RUN_STATUS_QUEUED | RUN_STATUS_RUNNING)
}

/// Whether the run's job died. Counted from `updated_at`, set when the job took the run: `started_at` keeps the first
/// planning time, which may be days old on a run whose plan was approved later.
pub fn is_stalled(run: &AgentRun, now: Timestamp) -> bool {
    run.status == RUN_STATUS_RUNNING && run.updated_at < now - RUN_JOB_LIFETIME
}

/// Cancels a queued or running run of this user and closes its open subtasks; `false` when there was nothing to stop.
pub async fn stop_run(firm_id: i64, user_id: i64, run_id: i64) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        let stopped = tx
            .query(
                "UPDATE agent_runs SET status = 'cancelled', finished_at = $4, updated_at = $4
                 WHERE firm_id = $1 AND user_id = $2 AND id = $3 AND status IN ('queued', 'running')",
            )
            .bind(firm_id)
            .bind(user_id)
            .bind(run_id)
            .bind(now)
            .update()
            .await?;
        if stopped == 0 {
            return Ok(false);
        }
        close_open_subtasks(&[run_id], STOPPED_SUBTASK, now).await?;
        record_activity(
            Some(firm_id),
            Some(user_id),
            "agent_run.stopped",
            Some("agent_run"),
            Some(run_id),
            json!({ "run_id": run_id }),
        )
        .await?;
        Ok(true)
    })
    .await
}

/// Marks every run whose job died as failed with the `timeout` code; returns how many there were. A run that somebody
/// else is closing right now is left to them.
pub async fn sweep_stalled_runs(now: Timestamp) -> laravel::Result<usize> {
    let cutoff = now - RUN_JOB_LIFETIME;
    db::transaction(async |tx| {
        let run_ids = tx
            .query(
                "UPDATE agent_runs SET status = 'failed', error_code = 'timeout', finished_at = $1, updated_at = $1
                 WHERE id IN (
                     SELECT id FROM agent_runs WHERE status = 'running' AND updated_at < $2
                     ORDER BY id FOR UPDATE SKIP LOCKED
                 )
                 RETURNING id",
            )
            .bind(now)
            .bind(cutoff)
            .select_as::<i64>()
            .await?;
        close_open_subtasks(&run_ids, TIMED_OUT_SUBTASK, now).await?;
        Ok(run_ids.len())
    })
    .await
}

/// Ends runs whose content is being erased: unfinished ones are cancelled and undecided proposals rejected, so a late
/// result is not written back and nothing erased can be approved.
pub(crate) async fn close_erased_runs(firm_id: i64, run_ids: &[i64]) -> laravel::Result<()> {
    if run_ids.is_empty() {
        return Ok(());
    }
    let now = laravel::now().timestamp();
    let unfinished = [RUN_STATUS_QUEUED, RUN_STATUS_RUNNING, RUN_STATUS_AWAITING_APPROVAL];
    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::id.is_in(run_ids) & AgentRun::status.is_in(unfinished));
    update!(runs {
        status: RUN_STATUS_CANCELLED.to_string(),
        finished_at: Some(now),
    })
    .await?;
    close_open_subtasks(run_ids, ERASED_SUBTASK, now).await?;
    let undecided = AgentProposal::query().filter(
        AgentProposal::firm_id.eq(firm_id)
            & AgentProposal::run_id.is_in(run_ids)
            & AgentProposal::status.eq(PROPOSAL_STATUS_PENDING),
    );
    update!(undecided {
        status: PROPOSAL_STATUS_REJECTED.to_string(),
        decided_at: Some(now),
    })
    .await?;
    Ok(())
}

/// The text an erasure has meanwhile left in the run, to be stored instead of what a model or tool call delivers late;
/// `None` when the result may be stored as it is.
///
/// `contact_id` is the contact the run was about when the call started. The run stays locked until the caller's
/// transaction ends, so an erasure that comes later finds the new row (order: `crm_retention::hold_contact`).
pub(crate) async fn erased_placeholder(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    run_id: i64,
    contact_id: Option<i64>,
) -> laravel::Result<Option<String>> {
    if contact_id.is_none() {
        return Ok(None);
    }
    crm_funnel::hold_firm(tx, firm_id).await?;
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::id.eq(run_id))
        .shared_lock()
        .first_or_fail()
        .await?;
    // Only an erasure cuts the link; a merge moves it to the contact that stays.
    Ok(run
        .contact_id
        .is_none()
        .then(|| run.prompt_encrypted.exported("agent_runs", run.id).unwrap_or_default()))
}

/// Closes the steps still open in `run_ids`, runs the caller has just ended in the same transaction.
async fn close_open_subtasks(run_ids: &[i64], message: &str, now: Timestamp) -> laravel::Result<()> {
    if run_ids.is_empty() {
        return Ok(());
    }
    let open = AgentSubtask::query().filter(
        AgentSubtask::run_id.is_in(run_ids)
            & AgentSubtask::status.is_in([SUBTASK_STATUS_QUEUED, SUBTASK_STATUS_RUNNING]),
    );
    update!(open {
        status: SUBTASK_STATUS_FAILED.to_string(),
        error_message: Some(message.to_string()),
        finished_at: Some(now),
        updated_at: now,
    })
    .await?;
    Ok(())
}
