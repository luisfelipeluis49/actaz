use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, DeadlineChangeKind, LegalCase};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

use super::support::{
    LAWYER, REASON, World, assert_reason_is_only_in_the_history, correct, correction, counted, history, notices, page,
    with, world,
};
use crate::common::members::member_with_permissions;

#[laravel::test]
async fn a_correction_counts_again_and_keeps_the_old_dates(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    assert_eq!(deadline.fatal_deadline, date(2026, 9, 29));

    // Published Tue 08/09; days 1 to 10 are 09, 10, 11, 14, 15, 16, 17, 18, 21 and 22/09 (Arts. 219 and 224 CPC).
    correct(&app, &w.admin, &deadline, correction(&w))
        .await
        .assert_redirect_to(page(&deadline));

    let now = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(
        (now.fatal_deadline, now.soft_deadline),
        (date(2026, 9, 22), date(2026, 9, 18))
    );
    assert_eq!((now.length, now.assignee_id), (Some(10), Some(w.lawyer.id)));
    let changes = history(&deadline).await?;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, DeadlineChangeKind::Corrected);
    assert_eq!(changes[0].previous_fatal_deadline, date(2026, 9, 29));
    assert_eq!(changes[0].fatal_deadline, date(2026, 9, 22));
    assert_eq!(changes[0].changed_by_id, Some(w.admin.id));
    assert_eq!(changes[0].reason().as_deref(), Some(REASON));
    assert_reason_is_only_in_the_history(&deadline).await?;
    assert_eq!(notices(&w.lawyer, "deadline_changed").await?, 1);
    assert_page_shows_the_change(&app, &w, &deadline).await;
    Ok(())
}

async fn assert_page_shows_the_change(app: &Application, w: &World, deadline: &Deadline) {
    app.get(page(deadline))
        .acting_as(&w.lawyer)
        .await
        .assert_inertia()
        .equals("deadline.fatal_deadline", "2026-09-22")
        .equals("changes.0.previous_fatal_deadline", "2026-09-29")
        .equals("changes.0.changed_by_name", w.admin.name.as_str())
        .equals("changes.0.reason", REASON);
}

#[laravel::test]
async fn the_form_holds_the_stored_facts(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    app.get(format!("{}/correcao", page(&deadline)))
        .acting_as(&w.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Deadlines/Correct")
        .equals("facts.trigger_date", "2026-09-04")
        .equals("facts.length", 15)
        .equals("current.fatal_deadline", "2026-09-29")
        .equals("current.revision", deadline.revision().as_str())
        .equals("refusal", Value::Null)
        .equals("legal_case.id", w.case.id);
    Ok(())
}

#[laravel::test]
async fn a_correction_needs_a_reason_the_date_on_screen_and_a_change(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let refused = [
        (with(correction(&w), "reason", ""), "reason"),
        // The preview showed another date than the engine gives now.
        (
            with(correction(&w), "confirmed_fatal_deadline", "2026-09-23"),
            "confirmed_fatal_deadline",
        ),
        // Someone else changed it after this person opened the page.
        (with(correction(&w), "seen_revision", "of-an-older-page"), "workflow"),
        // The same facts again.
        (
            with(
                with(correction(&w), "length", "15"),
                "confirmed_fatal_deadline",
                "2026-09-29",
            ),
            "workflow",
        ),
    ];
    for (form, field) in refused {
        correct(&app, &w.admin, &deadline, form).await.assert_invalid(&[field]);
    }
    assert_eq!(
        Deadline::find_or_fail(deadline.id).await?.fatal_deadline,
        date(2026, 9, 29)
    );
    assert!(history(&deadline).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_deadline_never_moves_to_another_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let other = create!(LegalCase::factory() {
        firm_id: w.firm.id,
    })
    .await?;
    let moved = with(correction(&w), "legal_case_id", &other.id.to_string());
    correct(&app, &w.admin, &deadline, moved)
        .await
        .assert_invalid_messages(&[("legal_case_id", "Um prazo não muda de processo")]);
    assert_eq!(Deadline::find_or_fail(deadline.id).await?.legal_case_id, w.case.id);
    Ok(())
}

#[laravel::test]
async fn a_filed_or_completed_deadline_does_not_change(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for status in [WorkflowStatus::Filed, WorkflowStatus::Completed] {
        let mut deadline = counted(&app, &w, Some(&w.lawyer)).await?;
        update!(deadline {
            workflow_status: Some(status)
        })
        .await?;
        correct(&app, &w.admin, &deadline, correction(&w))
            .await
            .assert_invalid(&["workflow"]);
        assert!(history(&deadline).await?.is_empty());
        app.get(page(&deadline))
            .acting_as(&w.admin)
            .await
            .assert_inertia()
            .equals("abilities.change", false);
    }
    Ok(())
}

#[laravel::test]
async fn only_who_works_on_the_case_corrects_its_deadlines(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    correct(&app, &reader, &deadline, correction(&w))
        .await
        .assert_forbidden();

    let mut case = w.case.clone();
    case.seal(w.admin.id).await?;
    let outside = member_with_permissions(&w.firm, &LAWYER).await?;
    correct(&app, &outside, &deadline, correction(&w))
        .await
        .assert_not_found();
    app.get(format!("{}/correcao", page(&deadline)))
        .acting_as(&outside)
        .await
        .assert_not_found();
    assert!(history(&deadline).await?.is_empty());
    Ok(())
}
