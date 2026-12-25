use app::models::{Deadline, DeadlineChangeKind, DeadlineReview};
use app::support::deadlines::HandBasis;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::{Value, json};

use super::support::{
    assert_reason_is_only_in_the_history, correct, correction, counted, history, new_date, notices, page, set_date,
    with, world,
};

#[laravel::test]
async fn the_date_of_a_decision_takes_the_place_of_the_counted_one(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    set_date(&app, &w.admin, &deadline, new_date())
        .await
        .assert_redirect_to(page(&deadline));

    // Two business days before Fri 09/10/2026 is Wed 07/10.
    let now = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(
        (now.fatal_deadline, now.soft_deadline),
        (date(2026, 10, 9), date(2026, 10, 7))
    );
    assert_eq!(now.hand_basis, Some(HandBasis::JudgeExtension));
    let trail = now.calculation.as_ref().expect("a trail")["trail"].to_string();
    assert!(
        trail.contains("Art. 139, VI e parágrafo único, CPC"),
        "the ground is in the trail"
    );
    assert!(
        trail.contains("vencimento anterior"),
        "the count that no longer rules stays"
    );
    let changes = history(&deadline).await?;
    assert_eq!((changes.len(), changes[0].kind), (1, DeadlineChangeKind::DateSet));
    assert_reason_is_only_in_the_history(&deadline).await?;
    assert_eq!(notices(&w.lawyer, "deadline_changed").await?, 1);
    Ok(())
}

#[laravel::test]
async fn the_agenda_and_the_start_page_show_the_new_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    set_date(&app, &w.admin, &deadline, new_date()).await.assert_redirect();
    app.get("/erp")
        .acting_as(&w.lawyer)
        .await
        .assert_inertia()
        .equals("deadlines.0.id", deadline.id)
        .equals("deadlines.0.fatal_date", "2026-10-09")
        .equals("deadlines.0.needs_assignee", false);
    let agenda = app
        .get("/erp/juridico/agenda?view=list&from=2026-10-09&to=2026-10-09")
        .acting_as(&w.admin)
        .await;
    assert!(agenda.text().contains("Contestação"));
    let before = app
        .get("/erp/juridico/agenda?view=list&from=2026-09-29&to=2026-09-29")
        .acting_as(&w.admin)
        .await;
    assert!(!before.text().contains("Contestação"), "nothing stays on the old day");
    Ok(())
}

#[laravel::test]
async fn impossible_dates_are_refused(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    for (field, value, error) in [
        ("fatal_deadline", "2026-08-31", "fatal_deadline"),
        ("fatal_deadline", "2026-09-29", "fatal_deadline"),
        ("fatal_deadline", "2062-10-09", "fatal_deadline"),
        ("basis", "", "basis"),
        ("reason", "ok", "reason"),
        ("current_fatal_deadline", "2026-09-28", "workflow"),
    ] {
        let form = with(new_date(), field, value);
        set_date(&app, &w.admin, &deadline, form).await.assert_invalid(&[error]);
    }
    assert!(history(&deadline).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_preview_shows_the_internal_date_and_stores_nothing(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let preview = |query: &str| format!("{}/data?{query}", page(&deadline));
    // Mon 12/10/2026 is a national holiday: the date stays, with a warning.
    let answer = app
        .get(preview("fatal_deadline=2026-10-12&basis=other&soft_offset_days=2"))
        .acting_as(&w.admin)
        .await;
    answer.assert_ok();
    let body: Value = answer.json();
    assert_eq!(body["calculation"]["fatal_date"], "2026-10-12");
    assert_eq!(body["calculation"]["soft_date"], "2026-10-08");
    assert!(
        body["calculation"]["warnings"]
            .to_string()
            .contains("hand_date_without_court_work")
    );

    let unfinished: Value = app.get(preview("basis=other")).acting_as(&w.admin).await.json();
    assert_eq!(unfinished, json!({ "ready": false }));
    assert_eq!(
        Deadline::find_or_fail(deadline.id).await?.fatal_deadline,
        date(2026, 9, 29)
    );
    Ok(())
}

#[laravel::test]
async fn a_correction_replaces_the_date_set_by_hand(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    set_date(&app, &w.admin, &deadline, new_date()).await.assert_redirect();
    let form = with(correction(&w), "current_fatal_deadline", "2026-10-09");
    correct(&app, &w.admin, &deadline, form)
        .await
        .assert_redirect_to(page(&deadline));

    let now = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!((now.fatal_deadline, now.hand_basis), (date(2026, 9, 22), None));
    assert_eq!(history(&deadline).await?.len(), 2);
    assert_eq!(DeadlineReview::query().count().await?, 0);
    Ok(())
}
