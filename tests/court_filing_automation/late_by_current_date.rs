//! Whether a filing sent by the system was late is judged by the date in force when the receipt is stored, not by the
//! one read when the package left (#519).

use std::time::Duration;

use app::models::{ActivityLog, Deadline, LegalCase, User};
use app::services::court_filing::{
    BoxFuture, FilingSubmissionResult, ReceiptStorage, SubmitOutcome, VaultReceiptStorage, submit_filing_with_storage,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};

use super::review_round3_recovery::{StubOkFiler, create_in_progress_deadline, prepare_confirmed_deadline_package};
use super::setup_fixture;

/// Somebody changes the date of the deadline while the receipt is on its way to the vault.
struct DateChangesMeanwhile(Date);

impl ReceiptStorage for DateChangesMeanwhile {
    fn store_filing_receipt<'a>(
        &'a self,
        firm_id: i64,
        deadline_id: Option<i64>,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<(Option<i64>, Option<i64>)>> {
        Box::pin(async move {
            let mut deadline = Deadline::find_or_fail(deadline_id.expect("a linked deadline")).await?;
            update!(deadline { fatal_deadline: self.0 }).await?;
            VaultReceiptStorage
                .store_filing_receipt(firm_id, deadline_id, legal_case, actor, result, upload_timeout)
                .await
        })
    }

    fn store_late_reply_vault_receipt<'a>(
        &'a self,
        legal_case: &'a LegalCase,
        actor: &'a User,
        result: &'a FilingSubmissionResult,
        upload_timeout: Duration,
    ) -> BoxFuture<'a, laravel::Result<i64>> {
        VaultReceiptStorage.store_late_reply_vault_receipt(legal_case, actor, result, upload_timeout)
    }
}

/// Files a deadline of `before` whose date becomes `after` on the way; whether the log calls it late.
async fn logged_as_late(before: Date, after: Date) -> laravel::Result<bool> {
    let fx = setup_fixture(false).await?;
    let mut deadline = create_in_progress_deadline(fx.firm.id, fx.legal_case.id).await?;
    update!(deadline { fatal_deadline: before }).await?;
    let package = prepare_confirmed_deadline_package(&fx, deadline.id).await?;
    let outcome = submit_filing_with_storage(
        &package,
        &fx.legal_case,
        &fx.lawyer,
        package.revision,
        None,
        &StubOkFiler {
            protocol: "PROT-DATE-519",
        },
        Duration::from_secs(10),
        Duration::from_secs(5),
        &DateChangesMeanwhile(after),
    )
    .await?;
    assert!(matches!(outcome, SubmitOutcome::Filed { .. }));
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.filed") & ActivityLog::subject_id.eq(deadline.id))
        .first_or_fail()
        .await?;
    Ok(log.metadata["after_fatal_deadline"] == true)
}

/// Dates far on both sides of today, whenever the test runs.
const PASSED: Date = date(2020, 1, 7);
const AHEAD: Date = date(2090, 1, 10);

#[laravel::test]
async fn a_filing_is_in_time_when_the_judge_gave_more_time_meanwhile(_app: Application) -> laravel::Result<()> {
    assert!(!logged_as_late(PASSED, AHEAD).await?);
    Ok(())
}

#[laravel::test]
async fn a_filing_is_late_when_the_date_became_earlier_meanwhile(_app: Application) -> laravel::Result<()> {
    assert!(logged_as_late(AHEAD, PASSED).await?);
    Ok(())
}
