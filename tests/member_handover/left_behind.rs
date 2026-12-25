//! Open work of a member who was removed before the hand-over existed.

use app::models::{Firm, LegalCase, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{World, world};
use crate::common::members::member_with_permissions;

/// Removed as in the old days: the cases, deadlines and tasks kept the person.
async fn removed_long_ago(w: &World) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_user SET active = false, status = 'removido', removed_at = now() WHERE id = {w.membership.id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn hand_over(app: &Application, w: &World, actor: &User, answers: &[(&str, String)]) -> TestResponse {
    app.post(format!("/adm/users/{}/trabalho", w.membership.id))
        .acting_as(actor)
        .form(answers.iter().map(|(kind, to)| (*kind, to.clone())).collect::<Vec<_>>())
        .await
}

async fn left_work_on_the_page(app: &Application, w: &World, viewer: &User) -> bool {
    let page = app.get("/adm/users").acting_as(viewer).await;
    let page = page.assert_ok().assert_inertia();
    let rows = page.prop("members").and_then(|rows| rows.as_array()).expect("members");
    let row = rows.iter().find(|row| row["id"] == json!(w.membership.id));
    row.expect("the removed member is listed")["left_work"] == json!(true)
}

#[laravel::test]
async fn the_team_page_shows_the_work_and_hands_it_over(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    assert!(!left_work_on_the_page(&app, &w, &w.admin).await, "still a member");
    removed_long_ago(&w).await?;
    assert!(left_work_on_the_page(&app, &w, &w.admin).await);
    w.open_work(&app, &w.admin)
        .await
        .assert_json_path("counts.deadlines", 1);

    hand_over(&app, &w, &w.admin, &[]).await.assert_invalid(&["cases"]);
    hand_over(&app, &w, &w.admin, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users")
        .assert_session_has("status", "Trabalho transferido.");
    assert_eq!(w.deadline_now().await?.assignee_id, Some(w.lawyer.id));
    let legal_case = LegalCase::find_or_fail(w.legal_case.id).await?;
    assert_eq!(legal_case.responsible_user_id, Some(w.lawyer.id));
    assert!(!left_work_on_the_page(&app, &w, &w.admin).await);
    Ok(())
}

/// The work of a member, of a stranger's firm, or without the right to manage the team, stays where it is.
#[laravel::test]
async fn only_an_administrator_and_only_the_work_of_somebody_who_left(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let answers = w.all_to(&w.lawyer);
    hand_over(&app, &w, &w.admin, &answers)
        .await
        .assert_invalid(&["member"]);
    removed_long_ago(&w).await?;
    hand_over(&app, &w, &w.lawyer, &answers).await.assert_forbidden();
    let elsewhere = create!(Firm::factory() {}).await?;
    let stranger = member_with_permissions(&elsewhere, &["adm.users.manage"]).await?;
    hand_over(&app, &w, &stranger, &answers).await.assert_not_found();
    assert_eq!(w.deadline_now().await?.assignee_id, Some(w.leaver.id));
    Ok(())
}

/// A manager who may not see the case learns nothing from the page.
#[laravel::test]
async fn hidden_work_is_not_announced(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let manager = member_with_permissions(&w.firm, &["adm.users.manage", "law.cases.view"]).await?;
    let mut legal_case = LegalCase::find_or_fail(w.legal_case.id).await?;
    legal_case.seal(w.leaver.id).await?;
    removed_long_ago(&w).await?;
    assert!(left_work_on_the_page(&app, &w, &w.admin).await);
    assert!(!left_work_on_the_page(&app, &w, &manager).await);
    Ok(())
}
