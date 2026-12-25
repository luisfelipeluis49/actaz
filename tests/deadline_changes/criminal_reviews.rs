//! The two reviews that change the date of a criminal deadline without the form: the changed publication and the changed
//! calendar (#519). Both count with CPP art. 798 and with the answer about art. 798-A that the deadline has.

use app::models::Deadline;
use app::support::deadlines::RecessRule;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use serde_json::Value;

use super::publication_decisions::{decide, path};
use super::support::{World, closure, facts, flagged, proposals, with, world};

/// Counted in days from a publication, with the answer about art. 798-A when the form asks for it.
async fn criminal(
    app: &Application,
    w: &World,
    (published, days): (&str, &str),
    answer: Option<&str>,
) -> laravel::Result<Deadline> {
    let mut case = w.case.clone();
    update!(case {
        practice_area: Some("direito-penal".to_string())
    })
    .await?;
    let mut form = facts(w.case.id);
    for (name, value) in [
        ("kind", "criminal"),
        ("trigger_kind", "publication"),
        ("trigger_date", published),
        ("length", days),
        ("unit", "days"),
    ] {
        form = with(form, name, value);
    }
    if let Some(rule) = answer {
        form = with(form, "recess_rule", rule);
    }
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    Deadline::query().first_or_fail().await
}

/// The publication changed and the lawyer counts again from `published`: what the page shows is what it stores.
async fn counted_again(
    app: &Application,
    w: &World,
    deadline: &Deadline,
    (published, fatal): (&str, &str),
) -> laravel::Result<Deadline> {
    let review = flagged(w, deadline).await?;
    let preview: Value = app
        .get(format!("{}/calculo?trigger_date={published}", path(&review)))
        .acting_as(&w.admin)
        .await
        .json();
    assert_eq!(preview["calculation"]["fatal_date"], fatal);
    let form = [
        ("decision", "recalculate"),
        ("trigger_date", published),
        ("confirmed_fatal_deadline", fatal),
        ("seen_revision", &deadline.revision()),
    ]
    .map(|(field, value)| (field, value.to_string()));
    decide(app, &w.admin, &review, form.to_vec())
        .await
        .assert_redirect_to(path(&review));
    Deadline::find_or_fail(deadline.id).await
}

fn stored(deadline: &Deadline) -> (&str, Option<RecessRule>, Date) {
    (deadline.kind.as_str(), deadline.recess_rule, deadline.fatal_deadline)
}

fn unanswered(deadline: &Deadline) -> bool {
    let calculation = deadline.calculation.as_ref().expect("a stored count");
    calculation["warnings"]
        .as_array()
        .is_some_and(|all| all.iter().any(|w| w["code"] == "criminal_recess_unanswered"))
}

/// Accused in custody, published Mon 14/12/2026: 15 to 24/12. Published Fri 11/12 instead: Mon 14 to Wed 23/12.
#[laravel::test]
async fn a_changed_publication_keeps_the_answer_about_custody(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = criminal(&app, &w, ("2026-12-14", "10"), Some("custody")).await?;
    let custody = Some(RecessRule::Custody);
    assert_eq!(stored(&deadline), ("criminal", custody, date(2026, 12, 24)));
    let again = counted_again(&app, &w, &deadline, ("2026-12-11", "2026-12-23")).await?;
    assert_eq!(stored(&again), ("criminal", custody, date(2026, 12, 23)));
    assert!(!unanswered(&again));
    Ok(())
}

/// No exception, published Thu 10/12/2026: 11 to 19/12 are nine days, and the tenth is Thu 21/01/2027.
#[laravel::test]
async fn a_changed_publication_keeps_the_suspension(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = criminal(&app, &w, ("2026-12-14", "10"), Some("suspended")).await?;
    let again = counted_again(&app, &w, &deadline, ("2026-12-10", "2027-01-21")).await?;
    let suspended = Some(RecessRule::Suspended);
    assert_eq!(stored(&again), ("criminal", suspended, date(2027, 1, 21)));
    Ok(())
}

/// Published Mon 01/02/2027: 02 to 11/02, so nobody was asked about 20/12 to 20/01. Published Mon 14/12/2026 instead, the
/// time meets those days. The review has no question for it: it stores the earlier date, 15 to 24/12, with the warning.
#[laravel::test]
async fn without_an_answer_the_review_stores_the_earlier_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = criminal(&app, &w, ("2027-02-01", "10"), None).await?;
    assert_eq!(stored(&deadline), ("criminal", None, date(2027, 2, 11)));
    let again = counted_again(&app, &w, &deadline, ("2026-12-14", "2026-12-24")).await?;
    assert_eq!(stored(&again), ("criminal", None, date(2026, 12, 24)));
    assert!(
        unanswered(&again),
        "the page of the deadline says that the answer is missing"
    );
    Ok(())
}

/// Accused in custody, published Mon 14/12/2026, 38 days: 15 to 31/12 are 17, and Thu 21/01/2027 is the 38th. A day
/// without court work inside the time changes nothing; on the last day it moves the end to Fri 22/01 (CPP art. 798 §3º).
#[laravel::test]
async fn a_changed_calendar_moves_only_the_last_day(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = criminal(&app, &w, ("2026-12-14", "38"), Some("custody")).await?;
    assert_eq!(deadline.fatal_deadline, date(2027, 1, 21));
    closure(&w, date(2026, 12, 16)).await?;
    assert!(proposals(&deadline).await?.is_empty());

    closure(&w, date(2027, 1, 21)).await?;
    let proposed = proposals(&deadline).await?;
    assert_eq!(proposed.len(), 1);
    assert_eq!(proposed[0].proposed_fatal_deadline, date(2027, 1, 22));
    app.post(format!("/erp/juridico/prazos/revisoes/{}/aceite", proposed[0].id))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    let accepted = Deadline::find_or_fail(deadline.id).await?;
    let custody = Some(RecessRule::Custody);
    assert_eq!(stored(&accepted), ("criminal", custody, date(2027, 1, 22)));
    Ok(())
}
