//! Disconnect-safe detached submission runner for automated court filing (#457).
//!
//! Runs the claim transaction synchronously inside the request so validation / lock / secrecy /
//! opt-in errors answer immediately (422/403/409). Once claimed, spawns the court send and reply
//! recording on an independent task (`laravel::task::background` in server/worker processes so
//! graceful shutdown waits, or `laravel::task::spawn` in tests so the test DB context stays
//! attached). Dropping the HTTP handler future on client disconnect never cancels the send or
//! loses the court's reply, and never triggers a second send.

use std::sync::Arc;
use std::time::Duration;

use crate::models::{FilingPackage, LegalCase, User};
use crate::services::court_filing::workflow_claim::prepare_filing_request;
use crate::services::court_filing::workflow_errors::revert_submitting_status;
use crate::services::court_filing::workflow_protocol::validate_filed_at;
use crate::services::court_filing::workflow_storage::{ReceiptStorage, VaultReceiptStorage};
use crate::services::court_filing::workflow_submit::{
    RECEIPT_STORAGE_TIMEOUT_SECS, SUBMIT_TIMEOUT_SECS, SubmitOutcome, run_claimed_submission,
};
use crate::services::court_filing::{CourtFiler, ManualReceiptInput};

pub struct DetachedStorageConfig {
    pub submit_timeout: Duration,
    pub storage_timeout: Duration,
    pub storage: Arc<dyn ReceiptStorage>,
}

pub async fn submit_filing_detached(
    package: FilingPackage,
    legal_case: LegalCase,
    actor: User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: Arc<dyn CourtFiler>,
) -> laravel::Result<SubmitOutcome> {
    submit_filing_detached_with_storage(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        DetachedStorageConfig {
            submit_timeout: Duration::from_secs(SUBMIT_TIMEOUT_SECS),
            storage_timeout: Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
            storage: Arc::new(VaultReceiptStorage),
        },
    )
    .await
}

pub async fn submit_filing_detached_with_storage(
    package: FilingPackage,
    legal_case: LegalCase,
    actor: User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: Arc<dyn CourtFiler>,
    config: DetachedStorageConfig,
) -> laravel::Result<SubmitOutcome> {
    if let Some(ref receipt) = manual_receipt {
        validate_filed_at(receipt.filed_at)?;
    }
    let claimed = prepare_filing_request(
        &package,
        &actor,
        expected_revision,
        filer.channel(),
        filer.credential_id(),
        manual_receipt,
    )
    .await?;
    let revert = (
        package.firm_id,
        package.id,
        claimed.claimed_revision,
        claimed.previous_status.clone(),
    );
    let rx = match launch_detached_submission(package, legal_case, actor, claimed, filer, config) {
        Ok(rx) => rx,
        Err(err) => {
            let _ = revert_submitting_status(revert.0, revert.1, revert.2, &revert.3).await;
            return Err(err);
        }
    };
    await_detached_outcome(revert.1, rx).await
}

pub async fn await_detached_outcome(
    package_id: i64,
    rx: tokio::sync::oneshot::Receiver<laravel::Result<SubmitOutcome>>,
) -> laravel::Result<SubmitOutcome> {
    rx.await.map_err(|_| {
        tracing::error!(package_id, "detached court filing task panicked");
        laravel::abort_with(
            500,
            "A tarefa de protocolo foi interrompida inesperadamente. A petição pode ter sido protocolada no tribunal; confira nos autos antes de tentar enviar novamente.",
        )
    })?
}

/// Drop guard living inside the detached task itself so a panic or abrupt cancellation logs
/// `package_id` even after the HTTP request future has already disconnected (#457).
struct DetachedTaskPanicGuard {
    package_id: i64,
    completed: bool,
}

impl Drop for DetachedTaskPanicGuard {
    fn drop(&mut self) {
        if !self.completed {
            tracing::error!(
                package_id = self.package_id,
                "detached court filing task terminated abnormally"
            );
        }
    }
}

fn launch_detached_submission(
    package: FilingPackage,
    legal_case: LegalCase,
    actor: User,
    claimed: crate::services::court_filing::workflow_claim::ClaimedSubmission,
    filer: Arc<dyn CourtFiler>,
    config: DetachedStorageConfig,
) -> laravel::Result<tokio::sync::oneshot::Receiver<laravel::Result<SubmitOutcome>>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let package_id = package.id;
    let work = async move {
        let mut panic_guard = DetachedTaskPanicGuard {
            package_id,
            completed: false,
        };
        let out = run_claimed_submission(
            &package,
            &legal_case,
            &actor,
            claimed,
            filer.as_ref(),
            config.submit_timeout,
            config.storage_timeout,
            config.storage.as_ref(),
        )
        .await;
        panic_guard.completed = true;
        let failed = out.is_err();
        let receiver_dropped = tx.send(out).is_err();
        if failed {
            tracing::error!(package_id, receiver_dropped, "detached court filing failed");
        }
    };
    spawn_disconnect_safe_with_mode(laravel::foundation::host().is_some(), work)?;
    Ok(rx)
}

/// Spawns a disconnect-safe task using `laravel::task::background` in production hosts (so
/// graceful shutdown waits for in-flight court calls) or `laravel::task::spawn` in tests.
pub fn spawn_disconnect_safe_with_mode(
    use_background: bool,
    future: impl std::future::Future<Output = ()> + Send + 'static,
) -> laravel::Result<()> {
    if use_background {
        laravel::task::background(async move {
            future.await;
            Ok(())
        })?;
        return Ok(());
    }
    drop(laravel::task::spawn(future));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_task_panic_guard_handles_completed_and_abnormal_drops() {
        let mut normal = DetachedTaskPanicGuard {
            package_id: 101,
            completed: false,
        };
        normal.completed = true;
        drop(normal);

        let abnormal = DetachedTaskPanicGuard {
            package_id: 202,
            completed: false,
        };
        drop(abnormal);
    }
}
