use app::models::{Deadline, DeadlineChangeKind};
use laravel::testing::prelude::*;
use laravel::time::civil::date;

use super::support::{
    assert_reason_is_only_in_the_history, cancel, correct, correction, counted, history, notices, page, world,
};

#[laravel::test]
async fn a_cancelled_deadline_leaves_the_lists_and_keeps_its_record(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    cancel(&app, &w.admin, &deadline, "2026-09-29")
        .await
        .assert_redirect_to(page(&deadline));

    let now = Deadline::find_or_fail(deadline.id).await?;
    assert!(now.cancelled_at.is_some());
    assert_eq!(
        (now.cancelled_by_id, now.fatal_deadline),
        (Some(w.admin.id), date(2026, 9, 29))
    );
    let changes = history(&deadline).await?;
    assert_eq!((changes.len(), changes[0].kind), (1, DeadlineChangeKind::Cancelled));
    assert_reason_is_only_in_the_history(&deadline).await?;
    assert_eq!(notices(&w.lawyer, "deadline_cancelled").await?, 1);

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 0);
    app.get(page(&deadline))
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("abilities.change", false)
        .equals("changes.0.kind", "cancelled");

    correct(&app, &w.admin, &deadline, correction(&w))
        .await
        .assert_invalid(&["workflow"]);
    cancel(&app, &w.admin, &deadline, "2026-09-29")
        .await
        .assert_invalid(&["workflow"]);
    Ok(())
}

#[laravel::test]
async fn a_stale_screen_cancels_nothing(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    cancel(&app, &w.admin, &deadline, "2026-09-28")
        .await
        .assert_invalid_messages(&[("workflow", "A data deste prazo mudou")]);
    assert!(Deadline::find_or_fail(deadline.id).await?.cancelled_at.is_none());
    Ok(())
}
