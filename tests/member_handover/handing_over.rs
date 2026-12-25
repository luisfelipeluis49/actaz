use app::models::{ActivityLog, Hearing, LegalCase};
use app::services::member_handover::HANDED_OVER;
use app::services::stagnation::last_movement_on;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{World, deadline_of, world};
use crate::common::members::member;

#[laravel::test]
async fn the_dialog_shows_the_open_work_and_who_may_take_it(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let seen = w.open_work(&app, &w.admin).await;
    seen.assert_ok()
        .assert_json_path("counts.cases", 1)
        .assert_json_path("counts.deadlines", 1)
        .assert_json_path("counts.tasks", 1)
        .assert_json_path("sees_all_cases", true);
    let people = seen.json()["successors"].clone();
    let ids: Vec<i64> = people
        .as_array()
        .expect("people")
        .iter()
        .filter_map(|person| person["user_id"].as_i64())
        .collect();
    assert!(ids.contains(&w.lawyer.id));
    assert!(!ids.contains(&w.leaver.id), "not the person who leaves");

    w.open_work(&app, &w.lawyer).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_removal_waits_for_an_answer_and_a_deadline_needs_a_person(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let to_lawyer = w.lawyer.id.to_string();
    let nobody = "ninguem".to_owned();
    w.remove(&app, &w.admin, &[]).await.assert_invalid(&["cases"]);
    w.remove(
        &app,
        &w.admin,
        &[("cases", to_lawyer.clone()), ("tasks", nobody.clone())],
    )
    .await
    .assert_invalid(&["deadlines"]);
    let without = [
        ("cases", nobody.clone()),
        ("deadlines", nobody.clone()),
        ("tasks", nobody),
    ];
    w.remove(&app, &w.admin, &without).await.assert_invalid(&["deadlines"]);

    assert!(w.still_a_member().await?);
    let legal_case = LegalCase::find_or_fail(w.legal_case.id).await?;
    assert_eq!(
        legal_case.responsible_user_id,
        Some(w.leaver.id),
        "nothing moved halfway"
    );
    assert_eq!(w.deadline_now().await?.assignee_id, Some(w.leaver.id));
    Ok(())
}

async fn history_names_the_people(app: &Application, w: &World) {
    let page = app
        .get(format!("/erp/juridico/cases/{}", w.legal_case.id))
        .acting_as(&w.admin)
        .await;
    page.assert_ok()
        .assert_inertia()
        .equals("activity.0.action", format!("legal_case.{HANDED_OVER}"))
        .equals("activity.0.person_name", json!(w.lawyer.name))
        .equals("activity.0.metadata.work", json!({ "deadlines": 1 }))
        .equals("activity.2.action", "legal_case.responsible_changed")
        .equals("activity.2.person_name", json!(w.lawyer.name));
    assert!(
        !page.text().contains("usuario_removido_"),
        "no technical name on a page"
    );
    assert!(page.text().contains("Usuário removido ("));
}

#[laravel::test]
async fn the_work_goes_over_and_the_history_of_the_case_says_it(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut answers = w.all_to(&w.lawyer);
    answers[2].1 = "ninguem".to_owned();
    w.remove(&app, &w.admin, &answers)
        .await
        .assert_redirect_to("/adm/users");

    assert!(!w.still_a_member().await?);
    assert_eq!(w.deadline_now().await?.assignee_id, Some(w.lawyer.id));
    let legal_case = LegalCase::find_or_fail(w.legal_case.id).await?;
    assert_eq!(legal_case.responsible_user_id, Some(w.lawyer.id));
    let tasks =
        db::query!("SELECT status, assignee_id FROM tasks WHERE legal_case_id = {w.legal_case.id} ORDER BY status")
            .select_as::<(String, Option<i64>)>()
            .await?;
    let expected = [("done".to_owned(), Some(w.leaver.id)), ("todo".to_owned(), None)];
    assert_eq!(tasks, expected, "finished work keeps its person");

    history_names_the_people(&app, &w).await;
    app.assert_database_has(
        "in_app_notifications",
        json!({ "user_id": w.lawyer.id, "kind": "work_handed_over" }),
    )
    .await;
    Ok(())
}

/// The numbers on the page are old when the button is pressed.
#[laravel::test]
async fn a_deadline_that_came_in_meanwhile_stops_the_removal(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    db::query!("UPDATE deadlines SET completed_at = now() WHERE id = {w.deadline.id}")
        .update()
        .await?;
    let answers = [("cases", w.lawyer.id.to_string()), ("tasks", w.lawyer.id.to_string())];
    let late = deadline_of(&w.legal_case, &w.leaver).await?;
    w.remove(&app, &w.admin, &answers).await.assert_invalid(&["deadlines"]);
    assert!(w.still_a_member().await?);

    // The other order: the person is gone, and the database takes no new deadline for them.
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    let refused = db::query!("UPDATE deadlines SET assignee_id = {w.leaver.id} WHERE id = {late.id}")
        .update()
        .await;
    assert!(refused.is_err(), "a removed person gets no deadline");
    Ok(())
}

#[laravel::test]
async fn only_an_active_member_with_the_right_profile_takes_over(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let stranger = create!(app::models::User::factory() {}).await?;
    let clerk = crate::common::members::member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    for person in [&stranger, &clerk, &w.leaver] {
        w.remove(&app, &w.admin, &w.all_to(person))
            .await
            .assert_invalid(&["cases"]);
    }
    let lawyer_membership = member(w.firm.id, w.lawyer.id).await?;
    db::query!("UPDATE firm_user SET active = false, status = 'suspenso' WHERE id = {lawyer_membership}")
        .update()
        .await?;
    w.remove(&app, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_invalid(&["cases"]);
    assert!(w.still_a_member().await?);
    Ok(())
}

/// A new responsible person is not movement of the case: the alert "sem movimentação" must not go away.
#[laravel::test]
async fn a_hand_over_is_not_movement_of_the_case(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    create!(Hearing::factory() {
        firm_id: w.firm.id,
        legal_case_id: w.legal_case.id,
        responsible_user_id: Some(w.leaver.id),
    })
    .await?;
    let old = laravel::now().timestamp() - (24 * 90).hours();
    let firm_id = w.firm.id;
    for query in [
        db::query!("UPDATE legal_cases SET created_at = {old}, updated_at = {old} WHERE firm_id = {firm_id}"),
        db::query!("UPDATE deadlines SET created_at = {old}, updated_at = {old} WHERE firm_id = {firm_id}"),
        db::query!("UPDATE tasks SET created_at = {old}, updated_at = {old} WHERE firm_id = {firm_id}"),
        db::query!("UPDATE hearings SET created_at = {old}, updated_at = {old} WHERE firm_id = {firm_id}"),
    ] {
        query.update().await?;
    }
    let now = laravel::now().timestamp();
    let before = last_movement_on(w.firm.id, w.legal_case.id, now).await?;

    let mut answers = w.all_to(&w.lawyer);
    answers.push(("agenda", w.lawyer.id.to_string()));
    w.remove(&app, &w.admin, &answers)
        .await
        .assert_redirect_to("/adm/users");

    let logged = ActivityLog::query()
        .filter(ActivityLog::action.eq(format!("deadline.{HANDED_OVER}")))
        .count()
        .await?;
    assert_eq!(logged, 1);
    assert_eq!(
        last_movement_on(w.firm.id, w.legal_case.id, laravel::now().timestamp()).await?,
        before
    );
    Ok(())
}
