use app::models::{Deadline, LegalCase};
use app::services::notifications::sweeps::{sweep_deadline_reminders, sweep_stranded_deadlines};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

use super::support::{World, counted, notices, page, world};

const KIND: &str = "deadline_needs_assignee";

/// The lawyer's deadline, in a case that was sealed without them.
async fn stranded(app: &Application) -> laravel::Result<(World, Deadline, LegalCase)> {
    let w = world(app).await?;
    let deadline = counted(app, &w, Some(&w.lawyer)).await?;
    let mut case = w.case.clone();
    case.seal(w.admin.id).await?;
    Ok((w, deadline, case))
}

#[laravel::test]
async fn a_deadline_whose_person_lost_access_comes_up_for_someone_else(app: Application) -> laravel::Result<()> {
    let (w, deadline, _) = stranded(&app).await?;
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 1)
        .equals("needs_assignee.nearest.0.id", deadline.id)
        .equals("deadlines.0.needs_assignee", true);
    app.get("/erp")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("deadlines.0.needs_assignee", true)
        .equals("deadlines_waiting", 1);
    app.get(page(&deadline))
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("deadline.needs_assignee", true);
    app.get("/erp/juridico/prazos")
        .acting_as(&w.lawyer)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 0);

    app.post(format!("{}/atribuicao", page(&deadline)))
        .acting_as(&w.admin)
        .form([("assignee_id", w.admin.id.to_string())])
        .await
        .assert_redirect_to(page(&deadline));
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 0);
    Ok(())
}

#[laravel::test]
async fn the_hourly_check_tells_who_can_act_once(app: Application) -> laravel::Result<()> {
    let (w, _, _) = stranded(&app).await?;
    sweep_stranded_deadlines().await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.admin, KIND).await?, 1);
    assert_eq!(notices(&w.lawyer, KIND).await?, 0, "who lost access hears nothing");
    Ok(())
}

#[laravel::test]
async fn reminders_go_to_someone_who_sees_the_case(app: Application) -> laravel::Result<()> {
    let (w, _, _) = stranded(&app).await?;
    // The fatal date itself, Tue 29/09/2026.
    let day = "2026-09-29T12:00:00Z".parse::<Timestamp>()?;
    app.travel_to(day);
    sweep_deadline_reminders(day).await?;
    assert_eq!(notices(&w.lawyer, "deadline_fatal_reminder").await?, 0);
    assert_eq!(notices(&w.admin, "deadline_fatal_reminder").await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_raised_level_strands_too_and_a_closed_deadline_does_not(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.admin, KIND).await?, 0, "the lawyer still sees the case");

    let mut case = w.case.clone();
    update!(case {
        confidentiality_level: "confidencial".to_string()
    })
    .await?;
    update!(deadline {
        cancelled_at: Some(laravel::now().timestamp())
    })
    .await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.admin, KIND).await?, 0, "a cancelled deadline needs nobody");

    update!(deadline {
        cancelled_at: None::<Timestamp>
    })
    .await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.admin, KIND).await?, 1);
    Ok(())
}
