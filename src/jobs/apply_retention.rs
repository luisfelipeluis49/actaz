//! Daily retention job (#105, ADR 0019). Applies the periods of `services::retention` and logs counts only, never
//! any content (sealed or not). Idempotent: a second run on the same day purges nothing.

use laravel::queue::{Queueable, job};

use crate::services::retention;

#[derive(Queueable)]
pub struct ApplyRetention;

#[job(name = "retention.apply", tries = 1)]
impl ApplyRetention {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = retention::purge(retention::today()?).await?;
        let oauth_states_swept = crate::services::connectors::oauth::sweep_expired_oauth_states().await?;
        let sessions_swept = crate::services::security_hardening::sweep_expired_sessions().await?;
        let login_attempts_swept = crate::services::security_hardening::sweep_login_attempts().await?;
        let recovery_mails_swept = crate::services::password_recovery::sweep_expired().await?;

        tracing::info!(
            publications_scrubbed = report.publications_scrubbed,
            revisions_deleted = report.revisions_deleted,
            reveal_logs_deleted = report.reveal_logs_deleted,
            views_deleted = report.views_deleted,
            domicilio_communications_deleted = report.domicilio_communications_deleted,
            domicilio_openings_deleted = report.domicilio_openings_deleted,
            domicilio_admin_logs_deleted = report.domicilio_admin_logs_deleted,
            vault_documents_erased = report.vault_documents_erased,
            signers_scrubbed = report.signers_scrubbed,
            watchlist_hits_purged = report.watchlist_hits_purged,
            consent_origins_erased = report.consent_origins_erased,
            oauth_states_swept,
            sessions_swept,
            login_attempts_swept,
            recovery_mails_swept,
            "retention run finished"
        );

        Ok(())
    }
}
