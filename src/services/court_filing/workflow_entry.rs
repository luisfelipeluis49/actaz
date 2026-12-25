//! The ways into a filing attempt: claim the package, then run it with its time limits (#212, #457).

use std::time::Duration;

use crate::models::{FilingPackage, LegalCase, User};
use crate::services::court_filing::departure::PREPARATION_TIMEOUT_SECS;
use crate::services::court_filing::workflow_claim::prepare_filing_request;
use crate::services::court_filing::workflow_outcome::SubmitOutcome;
use crate::services::court_filing::workflow_protocol::validate_filed_at;
use crate::services::court_filing::workflow_storage::{ReceiptStorage, VaultReceiptStorage};
use crate::services::court_filing::workflow_submit::run_claimed_submission;
use crate::services::court_filing::{CourtFiler, ManualReceiptInput};

/// Longest wait for the court, counted from the moment the request leaves. Well below
/// `STALE_SUBMITTING_MINUTES` (5 min = 300 s), so a stalled call hands off cleanly instead of racing the sweep.
pub const SUBMIT_TIMEOUT_SECS: u64 = 90;

/// Upper bound for uploading the court's receipt object to storage after a valid protocol is saved.
pub const RECEIPT_STORAGE_TIMEOUT_SECS: u64 = 30;

#[derive(Clone, Copy, Debug)]
pub struct SubmitLimits {
    /// Until the request leaves. Running out means that nothing was sent.
    pub preparation: Duration,
    /// From there until the answer. Running out means "check the court".
    pub answer: Duration,
    pub storage: Duration,
}

impl Default for SubmitLimits {
    fn default() -> Self {
        Self {
            preparation: Duration::from_secs(PREPARATION_TIMEOUT_SECS),
            answer: Duration::from_secs(SUBMIT_TIMEOUT_SECS),
            storage: Duration::from_secs(RECEIPT_STORAGE_TIMEOUT_SECS),
        }
    }
}

pub async fn submit_filing(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
) -> laravel::Result<SubmitOutcome> {
    let limits = SubmitLimits::default();
    submit_filing_with_limits(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        limits,
    )
    .await
}

pub async fn submit_filing_with_timeout(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
) -> laravel::Result<SubmitOutcome> {
    let limits = SubmitLimits {
        answer: submit_timeout,
        ..SubmitLimits::default()
    };
    submit_filing_with_limits(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        limits,
    )
    .await
}

pub async fn submit_filing_with_limits(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    limits: SubmitLimits,
) -> laravel::Result<SubmitOutcome> {
    let storage = &VaultReceiptStorage;
    claim_and_run(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        limits,
        storage,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn submit_filing_with_storage(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    submit_timeout: Duration,
    storage_timeout: Duration,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    let limits = SubmitLimits {
        answer: submit_timeout,
        storage: storage_timeout,
        ..SubmitLimits::default()
    };
    claim_and_run(
        package,
        legal_case,
        actor,
        expected_revision,
        manual_receipt,
        filer,
        limits,
        storage,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn claim_and_run(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    expected_revision: i64,
    manual_receipt: Option<ManualReceiptInput>,
    filer: &dyn CourtFiler,
    limits: SubmitLimits,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    if let Some(ref receipt) = manual_receipt {
        validate_filed_at(receipt.filed_at)?;
    }
    let claimed = prepare_filing_request(
        package,
        actor,
        expected_revision,
        filer.channel(),
        filer.credential_id(),
        manual_receipt,
    )
    .await?;
    run_claimed_submission(package, legal_case, actor, claimed, filer, limits, storage).await
}
