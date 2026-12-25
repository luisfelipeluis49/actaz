//! A review of a filed deadline waits for the double check, a recalculation takes the place of a date set by hand, and
//! a publication whose only deadline was cancelled by hand goes back to the inbox (#519, ADR 0097).

use app::models::deadline_workflow::WorkflowStatus;
use app::support::deadlines::HandBasis;

use super::*;

const NEW_TRIGGER: Date = date(2026, 12, 2);

async fn put(deadline: &mut Deadline, status: WorkflowStatus) -> laravel::Result<()> {
    update!(deadline {
        workflow_status: Some(status)
    })
    .await
}

/// The three decisions a person can send.
async fn decisions(
    app: &Application,
    w: &World,
    review: &PublicationReview,
) -> laravel::Result<Vec<Vec<(&'static str, String)>>> {
    let fatal = previewed_fatal(app, &w.admin_a, review, NEW_TRIGGER).await;
    let revision = shown_revision(review).await?;
    let seen = || ("seen_revision", revision.clone());
    let reason = || ("reason", "Conferido com a certidão do cartório.".to_string());
    Ok(vec![
        vec![("decision", "keep".to_string()), reason()],
        vec![
            ("decision", "recalculate".to_string()),
            ("trigger_date", NEW_TRIGGER.to_string()),
            ("confirmed_fatal_deadline", fatal),
            seen(),
            reason(),
        ],
        vec![("decision", "cancel".to_string()), seen(), reason()],
    ])
}

#[laravel::test]
async fn a_review_waits_while_a_filing_is_checked(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let sent = decisions(&app, &w, &review).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    put(&mut deadline, WorkflowStatus::Filed).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadline.awaits_check", true);
    for form in &sent {
        app.post(decision_path(&review))
            .acting_as(&w.admin_a)
            .form(form.clone())
            .await
            .assert_invalid(&["decision"]);
    }
    let waiting = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(
        (waiting.fatal_deadline, waiting.cancelled_at),
        (w.deadline.fatal_deadline, None)
    );
    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");

    // The filing was returned: the review is still there and can be decided.
    put(&mut deadline, WorkflowStatus::InProgress).await?;
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form(sent[1].clone())
        .await
        .assert_redirect();
    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "recalculated");
    Ok(())
}

#[laravel::test]
async fn a_recalculation_says_that_it_replaces_the_date_set_by_hand(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        hand_basis: Some(HandBasis::JudgeExtension),
        fatal_deadline: date(2027, 3, 1),
        soft_deadline: date(2027, 2, 25),
    })
    .await?;
    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadline.set_by_hand", true);

    let sent = decisions(&app, &w, &review).await?;
    let counted = previewed_fatal(&app, &w.admin_a, &review, NEW_TRIGGER).await;
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form(sent[1].clone())
        .await
        .assert_redirect();
    let now = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(now.hand_basis, None);
    assert_eq!(now.fatal_deadline.to_string(), counted);
    Ok(())
}

async fn cancel_by_hand(app: &Application, w: &World, deadline_id: i64) -> laravel::Result<()> {
    let page = format!("/erp/juridico/prazos/{deadline_id}");
    let revision = Deadline::find_or_fail(deadline_id).await?.revision();
    app.post(format!("{page}/cancelamento"))
        .acting_as(&w.admin_a)
        .from(&page)
        .form([
            ("reason", "Contado no processo errado.".to_string()),
            ("seen_revision", revision),
        ])
        .await
        .assert_redirect_to(page);
    Ok(())
}

#[laravel::test]
async fn a_publication_without_a_deadline_goes_back_to_the_inbox(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    assert_eq!(w.publication.status, "processed");
    let second = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
    })
    .await?;
    create!(PublicationDeadline {
        firm_id: w.firm_a.id,
        publication_id: w.publication.id,
        deadline_id: second.id,
    })
    .await?;

    cancel_by_hand(&app, &w, w.deadline.id).await?;
    assert_eq!(
        stored(w.firm_a.id).await?.status,
        "processed",
        "the second deadline still runs"
    );
    cancel_by_hand(&app, &w, second.id).await?;
    assert_eq!(stored(w.firm_a.id).await?.status, "matched");
    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.reopened", "subject_id": w.publication.id }),
    )
    .await;
    Ok(())
}
