//! A review of a publication decides about the deadline the lawyer had on screen, never about one that somebody changed
//! meanwhile (#519, ADR 0097).

use app::models::{Deadline, PublicationReview, User};
use app::support::deadlines::HandBasis;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

use super::support::{World, counted, flagged, new_date, set_date, with, world};

const CHANGED: &str = "Este prazo mudou enquanto você preenchia";

pub(super) fn path(review: &PublicationReview) -> String {
    format!("/erp/juridico/prazos/revisoes-publicacao/{}", review.id)
}

/// 15 business days from Fri 04/09/2026, the count of before: fatal Tue 29/09.
pub(super) fn recalculate() -> Vec<(&'static str, String)> {
    [
        ("decision", "recalculate"),
        ("trigger_date", "2026-09-04"),
        ("confirmed_fatal_deadline", "2026-09-29"),
    ]
    .map(|(field, value)| (field, value.to_string()))
    .to_vec()
}

fn cancel() -> Vec<(&'static str, String)> {
    [("decision", "cancel"), ("reason", "Publicação sem efeito.")]
        .map(|(field, value)| (field, value.to_string()))
        .to_vec()
}

pub(super) async fn decide(
    app: &Application,
    user: &User,
    review: &PublicationReview,
    form: Vec<(&'static str, String)>,
) -> TestResponse {
    app.post(format!("{}/decisao", path(review)))
        .acting_as(user)
        .from(&path(review))
        .form(form)
        .await
}

/// The judge gives less time than the count: Tue 22/09/2026.
async fn judge_sets_an_earlier_date(app: &Application, w: &World, deadline: &Deadline) {
    set_date(
        app,
        &w.admin,
        deadline,
        with(new_date(), "fatal_deadline", "2026-09-22"),
    )
    .await
    .assert_redirect();
}

#[laravel::test]
async fn an_old_review_page_does_not_replace_the_date_of_a_judge(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    let review = flagged(&w, &deadline).await?;
    let page = app.get(path(&review)).acting_as(&w.lawyer).await;
    page.assert_ok()
        .assert_inertia()
        .equals("deadline.fatal_deadline", "2026-09-29")
        .equals("deadline.revision", deadline.revision());
    judge_sets_an_earlier_date(&app, &w, &deadline).await;

    for form in [recalculate(), cancel()] {
        // As the old page sends it, pressed twice; and a form that says nothing about what it was opened on.
        let old = with(form.clone(), "seen_revision", &deadline.revision());
        for sent in [old.clone(), old, form] {
            decide(&app, &w.lawyer, &review, sent)
                .await
                .assert_invalid_messages(&[("decision", CHANGED)]);
        }
    }
    let kept = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(kept.fatal_deadline, date(2026, 9, 22));
    assert_eq!(kept.hand_basis, Some(HandBasis::JudgeExtension));
    assert!(kept.cancelled_at.is_none());
    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    Ok(())
}

#[laravel::test]
async fn the_preview_shows_the_date_of_the_judge_and_a_fresh_page_may_replace_it(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    let review = flagged(&w, &deadline).await?;
    judge_sets_an_earlier_date(&app, &w, &deadline).await;
    let now = Deadline::find_or_fail(deadline.id).await?;

    let preview: Value = app
        .get(format!("{}/calculo?trigger_date=2026-09-04", path(&review)))
        .acting_as(&w.lawyer)
        .await
        .json();
    assert_eq!(preview["calculation"]["fatal_date"], "2026-09-29");
    assert_eq!(
        preview["current"],
        json!({ "fatal_deadline": "2026-09-22", "hand_basis": "judge_extension", "revision": now.revision() })
    );

    decide(
        &app,
        &w.lawyer,
        &review,
        with(recalculate(), "seen_revision", &now.revision()),
    )
    .await
    .assert_redirect_to(path(&review));
    let recalculated = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(
        (recalculated.fatal_deadline, recalculated.hand_basis),
        (date(2026, 9, 29), None)
    );
    Ok(())
}

/// "Manter" changes nothing, so it needs no revision.
#[laravel::test]
async fn keeping_works_from_an_old_page(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    let review = flagged(&w, &deadline).await?;
    judge_sets_an_earlier_date(&app, &w, &deadline).await;
    decide(&app, &w.lawyer, &review, vec![("decision", "keep".to_string())])
        .await
        .assert_redirect_to(path(&review));
    assert_eq!(
        Deadline::find_or_fail(deadline.id).await?.fatal_deadline,
        date(2026, 9, 22)
    );
    Ok(())
}
