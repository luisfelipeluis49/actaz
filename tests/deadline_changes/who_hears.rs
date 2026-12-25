//! A notice about a deadline always reaches someone who can take it or give it to someone (#519, ADR 0097).

use app::models::{Deadline, FirmUser, User};
use app::services::deadline_assignees::recipients;
use app::services::notifications::sweeps::{sweep_deadline_reminders, sweep_stranded_deadlines};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::date;

use super::support::{World, closure, counted, flagged, notices, page, world};
use crate::common::members::member_with_permissions;

const NEEDS_SOMEONE: &str = "deadline_needs_assignee";

/// Gives `user` the profile of a member who only reads cases.
async fn only_reads(w: &World, user: &User) -> laravel::Result<()> {
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    let profile_id = membership(w, &reader).await?.profile_id;
    let mut member = membership(w, user).await?;
    update!(member { profile_id: profile_id }).await
}

async fn membership(w: &World, user: &User) -> laravel::Result<FirmUser> {
    FirmUser::query()
        .filter(FirmUser::firm_id.eq(w.firm.id) & FirmUser::user_id.eq(user.id))
        .first_or_fail()
        .await
}

async fn lawyer_of_the_case(w: &World, user: &User) -> laravel::Result<()> {
    let mut case = w.case.clone();
    update!(case {
        responsible_user_id: Some(user.id)
    })
    .await
}

async fn heard(w: &World, deadline: &Deadline) -> laravel::Result<Vec<i64>> {
    let case = app::models::LegalCase::find_or_fail(w.case.id).await?;
    recipients(&Deadline::find_or_fail(deadline.id).await?, &case).await
}

#[laravel::test]
async fn a_lawyer_who_may_no_longer_work_never_hears_it_alone(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_of_the_case(&w, &w.lawyer).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    assert_eq!(heard(&w, &deadline).await?, [w.lawyer.id]);

    // They still see the case, and are its lawyer, but can neither do the work nor give it to someone.
    only_reads(&w, &w.lawyer).await?;
    assert_eq!(heard(&w, &deadline).await?, [w.lawyer.id, w.admin.id]);

    let day = "2026-09-29T12:00:00Z".parse::<Timestamp>()?;
    app.travel_to(day);
    sweep_deadline_reminders(day).await?;
    sweep_stranded_deadlines().await?;
    for person in [&w.lawyer, &w.admin] {
        assert_eq!(notices(person, "deadline_fatal_reminder").await?, 1);
        assert_eq!(notices(person, NEEDS_SOMEONE).await?, 1);
    }
    Ok(())
}

/// A changed publication and a changed calendar are questions about the date: they need someone who can decide.
#[laravel::test]
async fn an_open_question_about_the_date_reaches_someone_who_can_decide(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_of_the_case(&w, &w.lawyer).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    only_reads(&w, &w.lawyer).await?;
    flagged(&w, &deadline).await?;
    closure(&w, date(2026, 9, 16)).await?;
    for kind in ["publication_review", "calendar_proposal"] {
        for person in [&w.lawyer, &w.admin] {
            assert_eq!(notices(person, kind).await?, 1, "{kind}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn an_assistant_in_charge_of_the_case_does_not_stand_in(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let assistant = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    lawyer_of_the_case(&w, &assistant).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    only_reads(&w, &w.lawyer).await?;
    assert_eq!(heard(&w, &deadline).await?, [w.lawyer.id, w.admin.id]);
    Ok(())
}

#[laravel::test]
async fn a_deadline_without_anybody_waits_for_a_person_too(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_of_the_case(&w, &w.lawyer).await?;
    let deadline = counted(&app, &w, None).await?;
    app.get("/erp/juridico/prazos?needs_assignee=true")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 1)
        .equals("deadlines.0.id", deadline.id)
        .equals("deadlines.0.needs_assignee", true);
    app.get("/erp")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("deadlines_waiting", 1);

    sweep_stranded_deadlines().await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.lawyer, NEEDS_SOMEONE).await?, 1, "the lawyer can take it");
    assert_eq!(notices(&w.admin, NEEDS_SOMEONE).await?, 0);

    app.post(format!("{}/atribuicao", page(&deadline)))
        .acting_as(&w.admin)
        .form([("assignee_id", w.lawyer.id.to_string())])
        .await
        .assert_redirect_to(page(&deadline));
    app.get("/erp/juridico/prazos?needs_assignee=true")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 0)
        .has_count("deadlines", 0);
    Ok(())
}

#[laravel::test]
async fn a_long_list_names_the_nearest_five_and_counts_them_all(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for _ in 0..7 {
        counted(&app, &w, None).await?;
    }
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("needs_assignee.total", 7)
        .has_count("needs_assignee.nearest", 5);
    app.get("/erp")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("deadlines", 6)
        .equals("deadlines_waiting", 7);
    Ok(())
}

#[laravel::test]
async fn the_people_of_a_hearing_follow_one_rule(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let outside = member_with_permissions(&w.firm, &[]).await?;
    let people = app
        .get(format!(
            "/erp/juridico/prazos/responsaveis?legal_case_id={}&purpose=court_event",
            w.case.id
        ))
        .acting_as(&w.admin)
        .await
        .json();
    let offered = |user: &User| {
        people["eligible"]
            .as_array()
            .is_some_and(|all| all.iter().any(|p| p["id"] == user.id))
    };
    for (user, allowed) in [(&w.lawyer, true), (&outside, false)] {
        assert_eq!(offered(user), allowed);
        assert_eq!(
            app::http::handlers::law::court_events::ensure_responsible(&w.case, Some(user.id), None)
                .await
                .is_ok(),
            allowed
        );
    }
    Ok(())
}

/// Nobody in the firm can take it: the managers of the team hear that somebody needs access, and not which case it is.
#[laravel::test]
async fn when_nobody_can_take_it_the_managers_hear_it_without_the_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    lawyer_of_the_case(&w, &w.lawyer).await?;
    counted(&app, &w, None).await?;
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    let profile_id = membership(&w, &reader).await?.profile_id;
    db::query!("UPDATE firm_user SET profile_id = {profile_id} WHERE firm_id = {w.firm.id}")
        .update()
        .await?;
    let manager = member_with_permissions(&w.firm, &["adm.users.manage"]).await?;
    sweep_stranded_deadlines().await?;
    sweep_stranded_deadlines().await?;
    assert_eq!(notices(&w.lawyer, NEEDS_SOMEONE).await?, 1);
    let heard = db::query!(
        "SELECT body, link_url FROM in_app_notifications WHERE user_id = {manager.id} AND kind = {NEEDS_SOMEONE}"
    )
    .select_as::<(String, Option<String>)>()
    .await?;
    assert_eq!(heard.len(), 1);
    assert!(heard[0].0.contains("acesso restrito"), "{}", heard[0].0);
    assert_eq!(heard[0].1, None);
    Ok(())
}
