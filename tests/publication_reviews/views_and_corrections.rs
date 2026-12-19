use super::*;

// --- Where it shows ----------------------------------------------------------------------------------------------

#[laravel::test]
async fn pending_reviews_show_on_prazos_the_case_page_and_the_agenda(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    assert_prazos_lists_review(&app, &w, &review).await;

    assert_case_and_agenda_show_review(&app, &w, &review).await;

    assert_review_page_shows_pending(&app, &w, &review).await;

    Ok(())
}

// --- Permissions, tenants, sealed cases --------------------------------------------------------------------------

#[laravel::test]
async fn viewers_see_reviews_but_only_case_managers_decide(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;

    app.get(review_path(&review))
        .acting_as(&collaborator)
        .await
        .assert_inertia()
        .equals("can_decide", false);
    app.post(decision_path(&review))
        .acting_as(&collaborator)
        .form([("decision", "keep")])
        .await
        .assert_forbidden();
    app.get(format!("{}/calculo?trigger_date=2026-12-02", review_path(&review)))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");

    Ok(())
}

#[laravel::test]
async fn other_firms_never_see_or_decide_a_review(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_b)
        .await
        .assert_not_found();
    app.get(format!("{}/calculo?trigger_date=2026-12-02", review_path(&review)))
        .acting_as(&w.admin_b)
        .await
        .assert_not_found();
    app.post(decision_path(&review))
        .acting_as(&w.admin_b)
        .form([("decision", "cancel"), ("reason", "x")])
        .await
        .assert_not_found();
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("publication_reviews", 0);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    assert!(Deadline::find_or_fail(w.deadline.id).await?.cancelled_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_sealed_case_review_is_flagged_but_hidden_from_non_members(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    case.seal(w.admin_a.id).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let outsider = user("autonomo@gammarogoncalves.com.br").await?;

    app.get(review_path(&review))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.post(decision_path(&review))
        .acting_as(&outsider)
        .form([("decision", "keep")])
        .await
        .assert_not_found();
    app.get("/erp/juridico/prazos")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("publication_reviews", 0);

    // Members see the real CNJ number (decrypted through `LegalCase::text`).
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("publication_reviews.0.case_label", CASE_NUMBER);

    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("deadline") & ActivityLog::subject_id.eq(w.deadline.id))
        .get()
        .await?;
    assert!(logs.iter().all(|l| !l.metadata.to_string().contains("1000123")));

    Ok(())
}

#[laravel::test]
async fn the_dashboard_counts_the_assignees_pending_reviews(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;

    app.get("/erp")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Dashboard")
        .equals("publication_ops.my_pending_reviews", 1)
        .equals("publication_ops.my_reviews.0.id", review.id);
    app.get("/erp")
        .acting_as(&collaborator)
        .await
        .assert_inertia()
        .equals("publication_ops.my_pending_reviews", 0);
    app.get("/erp")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .equals("publication_ops.my_pending_reviews", 0);

    Ok(())
}

// --- #107, #81 round 2 G4/G5 --------------------------------------------------------------------------------------

#[laravel::test]
async fn a_corrected_communication_keeps_the_original_date_and_offers_the_corrected_one(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_fatal = w.deadline.fatal_deadline;

    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let offered = previewed_fatal(&app, &w.admin_a, &review, date(2026, 12, 2)).await;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadline.fatal_deadline", original_fatal.to_string())
        .equals("correction.trigger_date", "2026-12-02")
        .equals("correction.from_new_availability", true)
        .equals("correction.fatal_deadline", offered.clone())
        .equals("suggested_trigger_date", "2026-12-02");

    // The original (earlier) date stays active until the lawyer decides.
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        original_fatal
    );
    assert!(offered > original_fatal.to_string());
    Ok(())
}

#[laravel::test]
async fn a_cancelled_communication_offers_no_corrected_date_and_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;

    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("review.kind", KIND_CANCELLED)
        .equals("correction", Value::Null);
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        w.deadline.fatal_deadline
    );
    Ok(())
}

#[laravel::test]
async fn only_availability_triggered_deadlines_get_a_corrected_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut deadline = w.deadline.clone();
    update!(deadline {
        trigger_kind: Some(app::support::deadlines::TriggerKind::Manual),
    })
    .await?;

    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("review.kind", KIND_CHANGED)
        .equals("correction", Value::Null);
    Ok(())
}

async fn assert_prazos_lists_review(app: &Application, w: &World, review: &PublicationReview) {
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Law/Deadlines/Index")
        .has_count("publication_reviews", 1)
        .equals("publication_reviews.0.id", review.id)
        .equals("publication_reviews.0.deadline_id", w.deadline.id)
        .equals("publication_reviews.0.kind", "cancelled")
        .equals("publication_reviews.0.case_label", CASE_NUMBER);
}

async fn assert_case_and_agenda_show_review(app: &Application, w: &World, review: &PublicationReview) {
    app.get(format!("/erp/juridico/cases/{}", w.case_a.id))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadlines.0.publication_review_id", review.id);

    let fatal = w.deadline.fatal_deadline;
    app.get(format!("/erp/juridico/agenda?view=list&from={fatal}&to={fatal}"))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            items
                .iter()
                .any(|i| i["kind"] == "deadline" && i["publication_review_id"] == review.id)
        });
}

async fn assert_review_page_shows_pending(app: &Application, w: &World, review: &PublicationReview) {
    app.get(review_path(review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Law/PublicationReviews/Show")
        .equals("review.status", "pending")
        .equals("deadline.id", w.deadline.id)
        .equals("legal_case.case_number", CASE_NUMBER)
        .equals("can_decide", true);
}
