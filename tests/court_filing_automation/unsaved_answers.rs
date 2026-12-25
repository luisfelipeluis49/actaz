//! A court answered and the database refused to record it (#457): the lawyer sees the number, and the sweep
//! records it later, once, even when the page was closed.

use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::jobs::SweepStalledFilingSubmissions;
use app::models::{ActivityLog, FilingAttempt, FilingPackage};
use app::services::court_filing::{
    BoxFuture, CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult, PJE_MNI_CHANNEL, SubmitOutcome,
    UnsavedAnswer, other_court_numbers, parse_mni_datetime, recover_unsaved_answers, submit_filing,
    submit_filing_detached,
};
use laravel::db;
use laravel::storage;
use laravel::stream::TryStreamExt;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

use super::{AutoFilingFixture, minimal_pdf, prepare_confirmed_package, setup_fixture};

const AWAY: i64 = 1_000_000_000;

/// While the court answers, the package moves out of reach, so neither of the two writes finds it.
struct RowOutOfReach {
    package_id: i64,
    answer: Result<&'static str, CourtFilerError>,
    entered: Option<Arc<Notify>>,
}

impl CourtFiler for RowOutOfReach {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(async move {
            if let Some(entered) = &self.entered {
                entered.notify_one();
                tokio::task::yield_now().await;
            }
            move_package(self.package_id, AWAY).await.expect("move the row away");
            let protocol = self.answer.clone()?;
            Ok(FilingSubmissionResult {
                protocol_number: protocol.to_owned(),
                // In whole seconds, as a court answers.
                filed_at: parse_mni_datetime("20260115235000").expect("date"),
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_owned(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

async fn move_package(id: i64, by: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM filing_package_attachments WHERE filing_package_id = {id}")
        .delete()
        .await?;
    db::query!("UPDATE filing_packages SET id = id + {by} WHERE id = {id}")
        .update()
        .await?;
    Ok(())
}

async fn waiting_files() -> laravel::Result<Vec<String>> {
    storage::disk(VAULT_DISK)?
        .files("court-filing/unsaved-answers")
        .try_collect()
        .await
}

async fn attempts_of(package_id: i64) -> laravel::Result<Vec<FilingAttempt>> {
    FilingAttempt::query()
        .filter(FilingAttempt::filing_package_id.eq(package_id))
        .order_by(FilingAttempt::id.asc())
        .get()
        .await
}

async fn send_out_of_reach(
    fx: &AutoFilingFixture,
    answer: Result<&'static str, CourtFilerError>,
) -> laravel::Result<(i64, UnsavedAnswer)> {
    let pkg = prepare_confirmed_package(fx, &fx.lawyer, "Database away").await?;
    let filer = RowOutOfReach {
        package_id: pkg.id,
        answer,
        entered: None,
    };
    let outcome = submit_filing(&pkg, &fx.legal_case, &fx.lawyer, pkg.revision, None, &filer).await?;
    let SubmitOutcome::AnswerNotSaved(unsaved) = outcome else {
        panic!("the answer must come back to the page");
    };
    Ok((pkg.id, unsaved))
}

#[laravel::test]
async fn an_accepted_number_waits_encrypted_and_is_recorded_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let fx = setup_fixture(false).await?;
    let (id, unsaved) = send_out_of_reach(&fx, Ok("PROT-WAITS-1")).await?;
    assert_eq!(unsaved.protocol_number.as_deref(), Some("PROT-WAITS-1"));
    assert!(unsaved.kept_on_disk);
    assert!(unsaved.accepted && unsaved.may_have_been_sent);

    let files = waiting_files().await?;
    let [path] = files.as_slice() else {
        panic!("one answer waits, not {files:?}");
    };
    let sealed = storage::disk(VAULT_DISK)?.get(path).await?;
    assert!(
        !String::from_utf8_lossy(&sealed).contains("PROT-WAITS-1"),
        "encrypted on the disk"
    );

    move_package(id + AWAY, -AWAY).await?;
    // The job of every minute, not only the function it calls.
    app.job(SweepStalledFilingSubmissions).await.assert_succeeded();
    assert!(waiting_files().await?.is_empty());
    // The same file seen twice, as when the delete failed after the write.
    storage::disk(VAULT_DISK)?.put(path, sealed).await?;
    recover_unsaved_answers().await?;

    let attempts = attempts_of(id).await?;
    assert_eq!(attempts.len(), 1, "recorded once");
    assert_eq!(attempts[0].court_numbers(), ["PROT-WAITS-1"]);
    assert!(unsaved.filed_at.is_some());
    assert_eq!(
        attempts[0].court_filed_at, unsaved.filed_at,
        "the time of the court waits too"
    );
    let package = FilingPackage::find_or_fail(id).await?;
    assert_eq!(package.status, "handoff_required", "a person still checks the court");
    assert_eq!(package.protocol_number_text().as_deref(), Some("PROT-WAITS-1"));
    assert!(other_court_numbers(&package, &attempts).is_empty());
    Ok(())
}

#[laravel::test]
async fn an_unclear_answer_keeps_both_numbers_and_stays_unconfirmed(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let fx = setup_fixture(false).await?;
    let unclear = CourtFilerError::handoff_with_protocol(
        "mni_rejected_by_court",
        "PROT-MAYBE-1".to_owned(),
        true,
        Some("PROT-MAYBE-2".to_owned()),
    );
    let (id, unsaved) = send_out_of_reach(&fx, Err(unclear)).await?;
    assert!(unsaved.may_have_been_sent && !unsaved.accepted);
    assert_eq!(unsaved.secondary_protocol.as_deref(), Some("PROT-MAYBE-2"));

    move_package(id + AWAY, -AWAY).await?;
    assert_eq!(recover_unsaved_answers().await?, 1);
    let package = FilingPackage::find_or_fail(id).await?;
    assert_eq!(package.status, "handoff_required");
    assert!(package.protocol_unconfirmed);
    assert_eq!(
        attempts_of(id).await?[0].court_numbers(),
        ["PROT-MAYBE-1", "PROT-MAYBE-2"]
    );
    Ok(())
}

async fn assert_no_number_to_keep(error: CourtFilerError, may_have_been_sent: bool) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let fx = setup_fixture(false).await?;
    let (_, unsaved) = send_out_of_reach(&fx, Err(error)).await?;
    assert_eq!(unsaved.may_have_been_sent, may_have_been_sent);
    assert!(!unsaved.kept_on_disk);
    assert!(waiting_files().await?.is_empty(), "there is no number to keep");
    Ok(())
}

/// The page asks the lawyer to file by hand when the number does not show up, so this order is expected.
#[laravel::test]
async fn a_package_filed_by_hand_stays_filed_when_the_answer_is_recorded(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let fx = setup_fixture(false).await?;
    let unclear = CourtFilerError::handoff_with_protocol(
        "mni_rejected_by_court",
        "PROT-MAYBE-1".to_owned(),
        true,
        Some("PROT-MAYBE-2".to_owned()),
    );
    let (id, unsaved) = send_out_of_reach(&fx, Err(unclear)).await?;
    assert!(unsaved.kept_on_disk);
    move_package(id + AWAY, -AWAY).await?;
    let by_hand = laravel::crypt::encrypt_string("PROT-HAND-9")?;
    db::query!(
        "UPDATE filing_packages SET status = 'filed', protocol_number_encrypted = {by_hand}, filed_at = NOW()
         WHERE id = {id}"
    )
    .update()
    .await?;

    assert_eq!(recover_unsaved_answers().await?, 1);
    let package = FilingPackage::find_or_fail(id).await?;
    assert_eq!(package.status, "filed");
    assert_eq!(package.protocol_number_text().as_deref(), Some("PROT-HAND-9"));
    assert!(!package.handoff_requires_court_check);
    let attempts = attempts_of(id).await?;
    assert_eq!(attempts[0].court_numbers(), ["PROT-MAYBE-1", "PROT-MAYBE-2"]);
    assert_eq!(
        other_court_numbers(&package, &attempts),
        ["PROT-MAYBE-1", "PROT-MAYBE-2"],
        "the page still warns about the other numbers"
    );
    Ok(())
}

#[laravel::test]
async fn a_doubtful_send_without_a_number_still_reads_as_doubtful(_app: Application) -> laravel::Result<()> {
    assert_no_number_to_keep(CourtFilerError::handoff("submit_timeout"), true).await
}

#[laravel::test]
async fn a_send_that_never_left_reads_as_nothing_sent(_app: Application) -> laravel::Result<()> {
    assert_no_number_to_keep(CourtFilerError::failure("mni_server_busy", true), false).await
}

async fn wait_for_a_file() -> laravel::Result<()> {
    for _ in 0..200 {
        if !waiting_files().await?.is_empty() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the number must reach the disk");
}

#[laravel::test]
async fn the_number_survives_a_closed_page_and_an_erased_case(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let fx = setup_fixture(false).await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Closed page").await?;
    let entered = Arc::new(Notify::new());
    let filer = Arc::new(RowOutOfReach {
        package_id: pkg.id,
        answer: Ok("PROT-CLOSED-1"),
        entered: Some(entered.clone()),
    });
    let (legal_case, lawyer) = (fx.legal_case.clone(), fx.lawyer.clone());
    let mut page = Box::pin(submit_filing_detached(
        pkg.clone(),
        legal_case,
        lawyer,
        pkg.revision,
        None,
        filer,
    ));
    tokio::select! {
        _ = &mut page => panic!("the page closes before the answer"),
        () = entered.notified() => {}
    }
    drop(page);
    wait_for_a_file().await?;

    // The case never comes back: only a hash of the number stays.
    recover_unsaved_answers().await?;
    assert!(waiting_files().await?.is_empty());
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("filing_package.answer_without_package"))
        .first()
        .await?
        .expect("activity");
    assert!(log.metadata["protocol_sha256"].is_string());
    assert!(!log.metadata.to_string().contains("PROT-CLOSED-1"));
    Ok(())
}
