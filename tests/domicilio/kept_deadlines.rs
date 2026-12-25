//! A ciência in the portal for an act whose deadline has a date set by hand or is filed: one deadline, the same date,
//! and somebody hears of it (#519, ADR 0097).

use app::models::DeadlineChange;
use app::models::deadline_workflow::WorkflowStatus;
use app::support::deadlines::HandBasis;

use super::opening_and_retention::seed_djen_deadline;
use super::*;

const TOLD: &str = "deadline_portal_kept";

async fn notices(user_id: i64, kind: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT count(*) FROM in_app_notifications WHERE user_id = {user_id} AND kind = {kind}")
            .scalar::<i64>()
            .await?
            .unwrap_or_default(),
    )
}

/// The intimation of the DJEN act, opened in the portal on Mon 08/03/2027: its own count ends on Wed 31/03.
async fn open_the_same_act(app: &Application, w: &World) {
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();
}

/// One deadline, with the date and the state of before, linked to the communication, and one notice to its lawyer.
async fn assert_kept(w: &World, before: &Deadline) -> laravel::Result<()> {
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1, "no second deadline for the same act");
    let now = &rows[0];
    assert_eq!(
        (now.id, now.fatal_deadline, now.soft_deadline, now.workflow()),
        (
            before.id,
            before.fatal_deadline,
            before.soft_deadline,
            before.workflow()
        )
    );
    assert_eq!(now.hand_basis, before.hand_basis);
    assert_eq!(communication("C-1").await.deadline_id, Some(before.id));
    assert_eq!(communication("C-1").await.outcome, OUTCOME_DEADLINE);
    assert_eq!(notices(w.autonomous.id, TOLD).await?, 1);
    let changes = DeadlineChange::all_for(now).await?;
    assert_eq!(changes.len(), 1, "the history says that the portal date came");
    assert_eq!(changes[0].previous_fatal_deadline, changes[0].fatal_deadline);
    let body = db::query!("SELECT body FROM in_app_notifications WHERE kind = {TOLD}")
        .scalar::<String>()
        .await?
        .expect("a notice");
    assert!(
        body.contains("31/03/2027"),
        "it names the date the portal would give: {body}"
    );
    Ok(())
}

#[laravel::test]
async fn a_date_set_by_hand_stays_and_gets_no_twin(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let mut deadline = seed_djen_deadline(&w).await?;
    update!(deadline {
        hand_basis: Some(HandBasis::JudgeExtension),
        fatal_deadline: date(2027, 4, 20),
        soft_deadline: date(2027, 4, 16),
    })
    .await?;
    open_the_same_act(&app, &w).await;
    assert_kept(&w, &deadline).await
}

#[laravel::test]
async fn a_filed_deadline_keeps_its_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let mut deadline = seed_djen_deadline(&w).await?;
    update!(deadline {
        workflow_status: Some(WorkflowStatus::Filed)
    })
    .await?;
    open_the_same_act(&app, &w).await;
    assert_kept(&w, &deadline).await
}

/// The date in force is earlier than what both channels count now (such as after a refused proposal of the calendar):
/// the portal date gives no day more, and a person hears of it.
#[laravel::test]
async fn an_earlier_date_in_force_is_not_moved_later(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let mut deadline = seed_djen_deadline(&w).await?;
    update!(deadline {
        fatal_deadline: date(2027, 3, 30),
        soft_deadline: date(2027, 3, 24),
    })
    .await?;
    open_the_same_act(&app, &w).await;
    assert_kept(&w, &deadline).await
}

#[laravel::test]
async fn a_new_deadline_without_a_lawyer_is_announced_at_once(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        responsible_user_id: None::<i64>
    })
    .await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    open_the_same_act(&app, &w).await;
    let rows = deadlines(w.case_a.id).await;
    assert_eq!((rows.len(), rows[0].assignee_id), (1, None));
    assert_eq!(notices(w.admin.id, "deadline_needs_assignee").await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_cancelled_deadline_is_marked_in_the_list(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    open_the_same_act(&app, &w).await;
    let list = async |cancelled: bool| {
        app.get("/erp/juridico/domicilio")
            .acting_as(&w.admin)
            .await
            .assert_inertia()
            .equals("communications.0.deadline_cancelled", cancelled);
    };
    list(false).await;
    let mut deadline = deadlines(w.case_a.id).await.remove(0);
    update!(deadline {
        cancelled_at: Some(laravel::now().timestamp())
    })
    .await?;
    list(true).await;
    Ok(())
}
