use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct SweepClientFundDeadlines;

#[job(name = "finance.client_fund_deadlines.sweep", tries = 1)]
impl SweepClientFundDeadlines {
    pub async fn handle(self) -> laravel::Result<()> {
        let created = crate::services::client_funds::sweep_critical_tasks().await?;
        tracing::info!(tasks_created = created, "client fund deadline sweep finished");
        Ok(())
    }
}
