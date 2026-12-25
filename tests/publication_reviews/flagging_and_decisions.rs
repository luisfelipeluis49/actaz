use super::*;

// --- Flagging at import time -------------------------------------------------------------------------------------

#[laravel::test]
async fn a_cancelled_publication_flags_its_open_deadline_without_touching_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_hash = w.publication.content_sha256.clone();

    import(w.firm_a.id, vec![cancelled()]).await?;

    let review = pending(w.deadline.id).await?;
    assert_eq!(review.kind, KIND_CANCELLED);
    assert_eq!(review.status, "pending");
    assert_eq!(review.previous_sha256, original_hash);
    assert_eq!(review.current_sha256, stored(w.firm_a.id).await?.content_sha256);
    assert_ne!(review.previous_sha256, review.current_sha256);
    assert_eq!(review.fatal_deadline_before, w.deadline.fatal_deadline);

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(
        deadline.fatal_deadline, w.deadline.fatal_deadline,
        "never changed silently"
    );
    assert!(deadline.cancelled_at.is_none());
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_opened".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn changed_content_flags_the_deadline_as_changed(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    import(w.firm_a.id, vec![changed()]).await?;

    assert_eq!(pending(w.deadline.id).await?.kind, KIND_CHANGED);

    Ok(())
}

#[laravel::test]
async fn reimporting_while_pending_does_not_duplicate_and_a_cancellation_wins(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_hash = w.publication.content_sha256.clone();

    import(w.firm_a.id, vec![changed()]).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;

    let review = pending(w.deadline.id).await?;
    assert_eq!(review.kind, KIND_CANCELLED);
    assert_eq!(
        review.previous_sha256, original_hash,
        "keeps the hash the deadline came from"
    );
    assert_eq!(review.current_sha256, stored(w.firm_a.id).await?.content_sha256);

    Ok(())
}

#[laravel::test]
async fn closed_deadlines_are_not_flagged(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        completed_at: Some(laravel::now().timestamp())
    })
    .await?;

    import(w.firm_a.id, vec![cancelled()]).await?;

    assert!(reviews(w.deadline.id).await?.is_empty());

    Ok(())
}

// --- Decisions (state machine) -----------------------------------------------------------------------------------

#[laravel::test]
async fn keeping_leaves_the_deadline_as_it_was(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "keep"),
            ("reason", "Retificação só corrigiu o nome da parte."),
        ])
        .await
        .assert_redirect();

    let review = PublicationReview::find_or_fail(review.id).await?;
    assert_eq!(review.status, "kept");
    assert_eq!(review.decided_by_id, Some(w.admin_a.id));
    assert!(review.decided_at.is_some());
    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(deadline.fatal_deadline, w.deadline.fatal_deadline);
    assert_eq!(deadline.trigger_date, w.deadline.trigger_date);
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_kept".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn recalculating_reruns_the_engine_with_the_confirmed_trigger_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let new_trigger = date(2026, 12, 2);

    let fatal = previewed_fatal(&app, &w.admin_a, &review, new_trigger).await;
    assert_ne!(
        fatal,
        w.deadline.fatal_deadline.to_string(),
        "one more day of availability moves it"
    );

    recalculate_with_confirmed_date(&app, &w, &review, new_trigger, fatal.clone()).await?;

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(deadline.fatal_deadline.to_string(), fatal);
    assert_eq!(deadline.trigger_date, Some(new_trigger));
    assert_eq!(deadline.availability_date, Some(new_trigger));
    assert_eq!(deadline.length, w.deadline.length, "same rule");
    assert_eq!(deadline.unit, w.deadline.unit);
    assert_ne!(deadline.calculation, w.deadline.calculation, "new trail stored");

    let review = PublicationReview::find_or_fail(review.id).await?;
    assert_eq!(review.status, "recalculated");
    assert_eq!(review.trigger_date_after, Some(new_trigger));
    assert_eq!(review.fatal_deadline_after.map(|d| d.to_string()), Some(fatal));
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_recalculated".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn a_fatal_date_the_user_did_not_see_is_refused(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    let revision = shown_revision(&review).await?;
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "recalculate"),
            ("seen_revision", revision.as_str()),
            ("trigger_date", "2026-12-02"),
            ("confirmed_fatal_deadline", "2027-03-01"),
        ])
        .await
        .assert_invalid(&["trigger_date"]);
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "recalculate"), ("trigger_date", "2026-12-02")])
        .await
        .assert_invalid(&["trigger_date"]);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        w.deadline.fatal_deadline
    );

    Ok(())
}

#[laravel::test]
async fn cancelling_requires_a_reason_and_closes_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    assert_reason_is_required(&app, &w, &review).await;

    cancel_with_reason(&app, &w, &review).await?;

    assert_cancelled_leaves_open_list(&app, &w).await;

    assert_cancelled_is_closed_to_workflow(&app, &w).await;
    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert!(
        deadline
            .clone()
            .mark_completed(&w.admin_a)
            .await?
            .completed_at
            .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn a_decided_review_cannot_be_decided_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "keep")])
        .await
        .assert_redirect();
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel"), ("reason", "Mudei de ideia.")])
        .await
        .assert_invalid_messages(&[("decision", "Esta revisão já foi decidida.")]);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "kept");
    assert!(Deadline::find_or_fail(w.deadline.id).await?.cancelled_at.is_none());

    // A later change opens a fresh review: the decided one stays as history.
    import(w.firm_a.id, vec![original()]).await?;
    let all = reviews(w.deadline.id).await?;
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].status, "pending");

    Ok(())
}

#[laravel::test]
async fn a_deadline_closed_meanwhile_can_only_be_kept(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        completed_at: Some(laravel::now().timestamp())
    })
    .await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel"), ("reason", "Cancelada.")])
        .await
        .assert_invalid(&["decision"]);
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "keep")])
        .await
        .assert_redirect();

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "kept");

    Ok(())
}

#[laravel::test]
async fn a_publication_decision_supersedes_a_pending_calendar_review(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let calendar_review = create!(DeadlineReview {
        firm_id: w.firm_a.id,
        deadline_id: w.deadline.id,
        status: "pending".to_string(),
        previous_fatal_deadline: w.deadline.fatal_deadline,
        proposed_fatal_deadline: w.deadline.fatal_deadline,
        previous_soft_deadline: w.deadline.soft_deadline,
        proposed_soft_deadline: w.deadline.soft_deadline,
        reason: "Calendário forense".to_string(),
        proposed_calculation: serde_json::json!({}),
    })
    .await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "cancel".to_string()),
            ("seen_revision", shown_revision(&review).await?),
            ("reason", "Publicação cancelada.".to_string()),
        ])
        .await
        .assert_redirect();

    assert_eq!(
        DeadlineReview::find_or_fail(calendar_review.id).await?.status,
        "superseded"
    );

    Ok(())
}

/// Cancelling the deadline on its own page answers the open question about its publication too (#519, ADR 0097).
#[laravel::test]
async fn cancelling_the_deadline_closes_its_pending_review(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    app.post(format!("/erp/juridico/prazos/{}/cancelamento", w.deadline.id))
        .acting_as(&w.admin_a)
        .form([
            ("seen_revision", Deadline::find_or_fail(w.deadline.id).await?.revision()),
            ("reason", "Publicação cancelada pelo tribunal.".to_string()),
        ])
        .await
        .assert_redirect();
    assert!(Deadline::find_or_fail(w.deadline.id).await?.cancelled_at.is_some());
    assert_ne!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    Ok(())
}

async fn recalculate_with_confirmed_date(
    app: &Application,
    w: &World,
    review: &PublicationReview,
    new_trigger: Date,
    fatal: String,
) -> laravel::Result<()> {
    app.post(decision_path(review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "recalculate".to_string()),
            ("trigger_date", new_trigger.to_string()),
            ("confirmed_fatal_deadline", fatal),
            ("seen_revision", shown_revision(review).await?),
        ])
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_reason_is_required(app: &Application, w: &World, review: &PublicationReview) {
    app.post(decision_path(review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do cancelamento do prazo.")]);
}

async fn cancel_with_reason(app: &Application, w: &World, review: &PublicationReview) -> laravel::Result<()> {
    app.post(decision_path(review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "cancel".to_string()),
            ("seen_revision", shown_revision(review).await?),
            ("reason", "Publicação cancelada pelo tribunal.".to_string()),
        ])
        .await
        .assert_redirect();

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert!(deadline.cancelled_at.is_some());
    assert_eq!(deadline.cancelled_by_id, Some(w.admin_a.id));
    assert_eq!(
        deadline.cancellation_reason.as_deref(),
        Some("Publicação cancelada pelo tribunal.")
    );
    assert!(deadline.completed_at.is_none());
    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "cancelled");

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.cancelled") & ActivityLog::subject_id.eq(w.deadline.id))
        .first()
        .await?
        .expect("logged");
    assert!(
        !log.metadata.to_string().contains("tribunal"),
        "free-text reason is not logged"
    );
    Ok(())
}

async fn assert_cancelled_leaves_open_list(app: &Application, w: &World) {
    // A cancelled deadline is closed: gone from the open list.
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 0)
        .has_count("publication_reviews", 0);
}

async fn assert_cancelled_is_closed_to_workflow(app: &Application, w: &World) {
    // ...and closed to the #29 workflow: it can't be started, filed or completed any more.
    app.post(format!("/erp/juridico/prazos/{}/inicio", w.deadline.id))
        .acting_as(&w.admin_a)
        .await
        .assert_invalid_messages(&[("workflow", "Este prazo foi cancelado e não admite mais andamento.")]);
    app.get(format!("/erp/juridico/prazos/{}", w.deadline.id))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies::<Option<String>>("deadline.cancelled_on", |on| on.is_some())
        .equals("abilities.assign", false)
        .equals("abilities.start", false)
        .equals("abilities.file", false)
        .equals("abilities.check", false);
}
