//! Recalculations proposed after a calendar change, for a member who may not see the case (#399).

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{CaseMember, Deadline, DeadlineReview, LegalCase, User};
use app::support::deadlines::{LengthUnit, TriggerKind};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil;

use super::support::world;
use crate::common::members::member_with_permissions;
use crate::common::parse::date;

const PAGE: &str = "/erp/juridico/prazos";
const STORED: &str = "2027-03-10";
const PROPOSED: &str = "2027-03-11";
const SEALED_DEADLINE: &str = "Impugnação ao exame de DNA";

/// A pending recalculation of an open case and one of a sealed case.
struct Recalculations {
    /// Sealed the case, so is on its list.
    admin: User,
    /// May see and manage cases, but is not on the list of the sealed one.
    colleague: User,
    open: DeadlineReview,
    sealed: DeadlineReview,
    sealed_case: LegalCase,
}

async fn recalculations() -> laravel::Result<Recalculations> {
    let w = world().await?;
    let colleague = member_with_permissions(&w.firm_a, &["law.cases.view", "law.cases.manage"]).await?;
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Investigação de paternidade",
    })
    .await?;
    sealed_case.seal(w.admin_a.id).await?;

    Ok(Recalculations {
        open: recalculation(&w.case_a, "Réplica").await?,
        sealed: recalculation(&sealed_case, SEALED_DEADLINE).await?,
        admin: w.admin_a,
        colleague,
        sealed_case,
    })
}

/// A deadline of the case with a pending proposal to move its fatal date. The proposal is what the engine counts: 5
/// business days from the publication on Thu 04/03/2027 end on Thu 11/03 (5, 8, 9, 10, 11), and the internal date is 2
/// business days before.
async fn recalculation(case: &LegalCase, title: &str) -> laravel::Result<DeadlineReview> {
    let deadline = create!(Deadline::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        title: title,
        trigger_kind: Some(TriggerKind::Publication),
        trigger_date: Some(date("2027-03-04")),
        length: Some(5),
        unit: Some(LengthUnit::BusinessDays),
        soft_offset_days: 2,
        soft_deadline: date("2027-03-08"),
        fatal_deadline: date(STORED),
    })
    .await?;
    create!(DeadlineReview {
        firm_id: case.firm_id,
        deadline_id: deadline.id,
        status: "pending".to_string(),
        previous_fatal_deadline: deadline.fatal_deadline,
        proposed_fatal_deadline: date(PROPOSED),
        previous_soft_deadline: deadline.soft_deadline,
        proposed_soft_deadline: date("2027-03-09"),
        reason: "Calendário forense: nova entrada".to_string(),
        proposed_calculation: json!({}),
    })
    .await
}

async fn decide(app: &Application, user: &User, review: &DeadlineReview, action: &str) -> TestResponse {
    app.post(format!("{PAGE}/revisoes/{}/{action}", review.id))
        .acting_as(user)
        .await
}

/// The status of the recalculation and the fatal date its deadline has now.
async fn outcome(review: &DeadlineReview) -> laravel::Result<(String, civil::Date)> {
    let deadline = Deadline::find_or_fail(review.deadline_id).await?;
    Ok((
        DeadlineReview::find_or_fail(review.id).await?.status,
        deadline.fatal_deadline,
    ))
}

#[laravel::test]
async fn only_recalculations_of_cases_the_viewer_may_see_are_listed(app: Application) -> laravel::Result<()> {
    let w = recalculations().await?;

    let page = app.get(PAGE).acting_as(&w.colleague).await;
    assert!(!page.text().contains(SEALED_DEADLINE));
    page.assert_ok()
        .assert_inertia()
        .has_count("reviews", 1)
        .first("reviews", |row| row.equals("id", w.open.id).etc());

    CaseMember::add(
        w.sealed_case.firm_id,
        w.sealed_case.id,
        w.colleague.id,
        Some(w.admin.id),
    )
    .await?;
    for user in [&w.colleague, &w.admin] {
        app.get(PAGE)
            .acting_as(user)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("reviews", 2)
            .equals("reviews.1.id", w.sealed.id)
            .equals("reviews.1.deadline_title", SEALED_DEADLINE)
            .equals("reviews.1.case_label", "Investigação de paternidade")
            .equals("reviews.1.proposed_fatal_deadline", PROPOSED);
    }
    Ok(())
}

#[laravel::test]
async fn a_recalculation_is_decided_only_by_who_may_see_its_case(app: Application) -> laravel::Result<()> {
    let w = recalculations().await?;
    let undecided = ("pending".to_string(), date(STORED));

    for action in ["aceite", "descarte"] {
        decide(&app, &w.colleague, &w.sealed, action).await.assert_not_found();
        assert_eq!(outcome(&w.sealed).await?, undecided, "{action}");
    }

    CaseMember::add(
        w.sealed_case.firm_id,
        w.sealed_case.id,
        w.colleague.id,
        Some(w.admin.id),
    )
    .await?;
    let other = recalculation(&w.sealed_case, SEALED_DEADLINE).await?;
    decide(&app, &w.colleague, &w.sealed, "aceite").await.assert_redirect();
    decide(&app, &w.colleague, &other, "descarte").await.assert_redirect();

    assert_eq!(outcome(&w.sealed).await?, ("accepted".to_string(), date(PROPOSED)));
    assert_eq!(outcome(&other).await?, ("dismissed".to_string(), date(STORED)));
    Ok(())
}

#[laravel::test]
async fn a_recalculation_of_a_deadline_already_met_is_listed_until_dismissed(app: Application) -> laravel::Result<()> {
    let w = recalculations().await?;
    let mut deadline = Deadline::find_or_fail(w.open.deadline_id).await?;
    update!(deadline {
        completed_at: Some(laravel::now().timestamp()),
    })
    .await?;

    for (action, listed) in [("aceite", 1), ("descarte", 0)] {
        let decision = decide(&app, &w.colleague, &w.open, action).await;
        match action {
            "aceite" => decision.assert_invalid(&["review"]),
            _ => decision.assert_redirect(),
        };
        app.get(PAGE)
            .acting_as(&w.colleague)
            .await
            .assert_inertia()
            .has_count("reviews", listed);
    }
    Ok(())
}

#[laravel::test]
async fn a_recalculation_waits_while_a_filing_is_checked(app: Application) -> laravel::Result<()> {
    let w = recalculations().await?;
    let mut deadline = Deadline::find_or_fail(w.open.deadline_id).await?;
    update!(deadline {
        workflow_status: Some(WorkflowStatus::Filed)
    })
    .await?;
    app.get(PAGE)
        .acting_as(&w.colleague)
        .await
        .assert_inertia()
        .equals("reviews.0.awaits_check", true);
    for action in ["aceite", "descarte"] {
        decide(&app, &w.colleague, &w.open, action)
            .await
            .assert_invalid(&["review"]);
        assert_eq!(outcome(&w.open).await?, ("pending".to_string(), date(STORED)));
    }

    // The filing was returned: the new date matters again and was not lost.
    update!(deadline {
        workflow_status: Some(WorkflowStatus::InProgress)
    })
    .await?;
    decide(&app, &w.colleague, &w.open, "aceite").await.assert_redirect();
    assert_eq!(outcome(&w.open).await?, ("accepted".to_string(), date(PROPOSED)));
    Ok(())
}
