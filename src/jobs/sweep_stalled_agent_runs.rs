//! Every-minute sweep of assistant runs whose job died (#393, ADR 0083). Marks them failed with the `timeout` code, so
//! no run stays in execution forever. Logs counts only. Idempotent.

use laravel::queue::{Queueable, job};

use crate::services::agent_run_control;

#[derive(Queueable)]
pub struct SweepStalledAgentRuns;

#[job(name = "agent_runtime.sweep_stalled", tries = 1)]
impl SweepStalledAgentRuns {
    pub async fn handle(self) -> laravel::Result<()> {
        let timed_out = agent_run_control::sweep_stalled_runs(laravel::now().timestamp()).await?;
        tracing::info!(timed_out, "stalled agent run sweep finished");
        Ok(())
    }
}
