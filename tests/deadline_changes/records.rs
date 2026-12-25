//! The history of a deadline outside its page: key rotation, retention, and the decisions other modules wait for.

use app::models::calendar_entry::{AppliesTo, CalendarScope, EntryFields};
use app::models::{CalendarEntry, Deadline, DeadlineReview};
use app::services::retention;
use app::support::deadlines::CalendarEntryType;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db::query;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::{Date, date};

use super::support::{REASON, World, cancel, counted, history, new_date, set_date, world};

const PREVIOUS_KEY: &str = "test-only-old-key-for-crm-rotate";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn the_reasons_follow_a_new_app_key(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    cancel(&app, &w.admin, &deadline, "2026-09-29").await.assert_redirect();
    let old = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?.encrypt_string(REASON)?;
    query!("UPDATE deadline_changes SET reason_encrypted = {old} WHERE deadline_id = {deadline.id}")
        .update()
        .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let changes = history(&deadline).await?;
    let reason = changes[0].reason_encrypted.as_ref().expect("a reason");
    assert!(!reason.uses_previous_key());
    assert_eq!(reason.as_str(), REASON);
    Ok(())
}

#[laravel::test]
async fn the_reason_goes_with_an_archived_case_and_the_dates_stay(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    set_date(&app, &w.admin, &deadline, new_date()).await.assert_redirect();
    retention::purge(retention::today()?).await?;
    assert!(history(&deadline).await?[0].reason_encrypted.is_some());

    let mut case = w.case.clone();
    update!(case {
        status: "archived".to_string(),
        closed_on: Some(retention::today()?.checked_sub(5.years().days(1))?)
    })
    .await?;
    retention::purge(retention::today()?).await?;
    let change = &history(&deadline).await?[0];
    assert!(change.reason_encrypted.is_none());
    assert_eq!(change.previous_fatal_deadline, date(2026, 9, 29));
    assert_eq!(change.changed_by_id, Some(w.admin.id));
    Ok(())
}

/// A national closure on one day, entered by the firm.
async fn closure(w: &World, day: Date) -> laravel::Result<CalendarEntry> {
    CalendarEntry::create_for_firm(
        w.firm.id,
        &w.admin,
        EntryFields {
            scope: CalendarScope::National,
            segment: None,
            court_id: None,
            court_unit_id: None,
            applies_to: AppliesTo::All,
            entry_type: CalendarEntryType::Holiday,
            starts_on: day,
            ends_on: day,
            starts_at: None,
            ends_at: None,
            title: "Feriado de teste".to_string(),
            legal_basis: "Ato de teste".to_string(),
            source_url: None,
            civil_holiday: false,
        },
    )
    .await
}

async fn pending(deadline: &Deadline) -> laravel::Result<Vec<DeadlineReview>> {
    DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id) & DeadlineReview::status.eq("pending"))
        .get()
        .await
}

#[laravel::test]
async fn a_calendar_change_moves_no_date_of_a_decision(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    // Wed 16/09/2026 is inside the count of 15 business days: the proposal is one day later.
    closure(&w, date(2026, 9, 16)).await?;
    let proposals = pending(&deadline).await?;
    assert_eq!(proposals[0].proposed_fatal_deadline, date(2026, 9, 30));

    // The decision closes that proposal, and a later calendar change makes no new one.
    set_date(&app, &w.admin, &deadline, new_date()).await.assert_redirect();
    assert!(pending(&deadline).await?.is_empty());
    closure(&w, date(2026, 9, 17)).await?;
    assert!(pending(&deadline).await?.is_empty());
    assert_eq!(
        Deadline::find_or_fail(deadline.id).await?.fatal_deadline,
        date(2026, 10, 9)
    );
    Ok(())
}
