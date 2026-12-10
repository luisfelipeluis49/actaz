//! Daily expiration and obligation alerts (#68, ADR 0067). Creates the due in-app notifications for open obligations.
//! Idempotent and atomic per obligation: a retry or a second worker finds the claim and sends nothing. Logs counts only.

use laravel::queue::{Queueable, job};

use crate::services::document_obligations;

#[derive(Queueable)]
pub struct SweepDocumentObligations;

#[job(name = "document_obligations.sweep", tries = 1)]
impl SweepDocumentObligations {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = Box::pin(document_obligations::sweep(laravel::now().timestamp())).await?;

        // Signature requests stuck in `sending` (#67): marked failed so the member can create a new one.
        let stale_signatures = Box::pin(crate::services::signing::sweep_stale_sending()).await?;

        tracing::info!(
            stale_signatures,
            claimed = report.claimed,
            notified = report.notified,
            "document obligation sweep finished"
        );

        Ok(())
    }
}
