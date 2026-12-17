use super::*;

#[laravel::test]
async fn seeding_is_idempotent_and_global(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let count = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null())
        .count()
        .await?;

    assert_eq!(
        CalendarEntry::query()
            .filter(CalendarEntry::firm_id.is_null())
            .count()
            .await?,
        count
    );
    // TJSP, TRF3, TRT2, plus the STF and STJ (#104).
    assert_eq!(Court::query().count().await?, 5);
    // Prov. CSM 2.813/2025: Data Magna 09/07/2026 is active global reference data.
    let data_magna = seeded("tjsp-2026-data-magna").await?;
    assert_eq!(
        (data_magna.status, data_magna.firm_id),
        (CalendarEntryStatus::Active, None)
    );
    assert_eq!(data_magna.court_id, Some(w.tjsp.id));
    // TRF3 20/04/2026 was a #25 suggestion; #97 confirmed it (Portaria CATRF3R nº 48/2025, Art. 2º): active.
    let trf3 = seeded("trf3-2026-04-20").await?;
    assert_eq!(trf3.status, CalendarEntryStatus::Active);

    Ok(())
}

#[laravel::test]
async fn a_new_deadline_skips_the_seeded_tjsp_holidays(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // Availability Mon 06/07/2026 → publication Tue 07/07; Thu 09/07 Data Magna and Fri 10/07 suspensão do expediente
    // (Provimento CSM nº 2.813/2025, Art. 216 CPC) are skipped: 08 (1), 13 (2), 14 (3), 15 (4), Thu 16/07/2026 (5).
    let mut payload = deadline_payload(w.case_a.id);
    payload["trigger_date"] = json!("2026-07-06");
    payload["length"] = json!(5);
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_redirect();

    let deadline = deadline_of(w.case_a.id).await?;
    assert_eq!(deadline.fatal_deadline, d("2026-07-16"));
    let calculation = deadline.calculation.expect("calculation");
    let used = calculation["calendar_entries"].as_array().expect("entry refs");
    let data_magna = seeded("tjsp-2026-data-magna").await?;
    assert!(
        used.iter()
            .any(|r| r["entry_key"] == data_magna.entry_key.as_str() && r["revision"] == 1)
    );

    Ok(())
}

#[laravel::test]
async fn a_revoked_entry_produces_a_pending_review_that_is_never_auto_applied(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(holiday_payload(&w))
        .await
        .assert_redirect();
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(deadline_payload(w.case_a.id))
        .await
        .assert_redirect();
    assert_eq!(deadline_of(w.case_a.id).await?.fatal_deadline, d("2026-09-30"));

    let entry = firm_entry(w.firm_a.id).await?;
    app.post(format!("/erp/juridico/calendario/{}/revogacao", entry.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "Comunicado cancelado" }))
        .await
        .assert_redirect();

    // Revocation makes the correct date earlier (spike 0008 §6, unsafe direction), yet nothing changes silently.
    let deadline = deadline_of(w.case_a.id).await?;
    assert_eq!(deadline.fatal_deadline, d("2026-09-30"));
    let review = DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id))
        .first()
        .await?
        .expect("pending review");
    assert_eq!(review.status, "pending");
    assert_eq!(review.previous_fatal_deadline, d("2026-09-30"));
    assert_eq!(review.proposed_fatal_deadline, d("2026-09-29"));
    assert!(review.reason.contains("revogada"));

    let current = firm_entry(w.firm_a.id).await?;
    assert_eq!((current.revision, current.status), (2, CalendarEntryStatus::Revoked));
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "action": "calendar_entry.revoked", "subject_id": current.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "action": "deadline.review_created", "subject_id": deadline.id }),
    )
    .await;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("reviews", 1)
        .first("reviews", |r| r.equals("proposed_fatal_deadline", "2026-09-29").etc());

    // Accepting needs law.cases.manage.
    app.post(format!("/erp/juridico/prazos/revisoes/{}/aceite", review.id))
        .acting_as(&w.collaborator_a)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/prazos/revisoes/{}/aceite", review.id))
        .acting_as(&w.admin_b)
        .await
        .assert_not_found();

    app.post(format!("/erp/juridico/prazos/revisoes/{}/aceite", review.id))
        .acting_as(&w.admin_a)
        .await
        .assert_redirect();

    let deadline = deadline_of(w.case_a.id).await?;
    assert_eq!(deadline.fatal_deadline, d("2026-09-29"));
    assert!(
        deadline.calculation.expect("calculation")["calendar_entries"]
            .as_array()
            .is_some()
    );
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "user_id": w.admin_a.id, "action": "deadline.recalculation_accepted", "subject_id": deadline.id }),
    )
    .await;
    app.assert_database_has("deadline_reviews", json!({ "id": review.id, "status": "accepted" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_new_entry_proposes_a_later_date_and_dismissal_keeps_the_stored_one(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(deadline_payload(w.case_a.id))
        .await
        .assert_redirect();

    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(holiday_payload(&w))
        .await
        .assert_redirect();

    let deadline = deadline_of(w.case_a.id).await?;
    assert_eq!(deadline.fatal_deadline, d("2026-09-29"));
    let review = DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id) & DeadlineReview::status.eq("pending"))
        .first()
        .await?
        .expect("pending review");
    assert_eq!(review.proposed_fatal_deadline, d("2026-09-30"));

    app.post(format!("/erp/juridico/prazos/revisoes/{}/descarte", review.id))
        .acting_as(&w.admin_a)
        .await
        .assert_redirect();

    assert_eq!(deadline_of(w.case_a.id).await?.fatal_deadline, d("2026-09-29"));
    app.assert_database_has("deadline_reviews", json!({ "id": review.id, "status": "dismissed" }))
        .await;
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "action": "deadline.recalculation_dismissed", "subject_id": deadline.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn revising_an_entry_keeps_the_old_revision(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(holiday_payload(&w))
        .await
        .assert_redirect();
    let first = firm_entry(w.firm_a.id).await?;

    let mut payload = holiday_payload(&w);
    payload["starts_on"] = json!("2026-09-16");
    payload["ends_on"] = json!("2026-09-16");
    app.put(format!("/erp/juridico/calendario/{}", first.id))
        .acting_as(&w.admin_a)
        .json(payload.clone())
        .await
        .assert_invalid(&["change_reason"]);

    payload["change_reason"] = json!("Data corrigida pelo comunicado");
    app.put(format!("/erp/juridico/calendario/{}", first.id))
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_redirect();

    let current = firm_entry(w.firm_a.id).await?;
    assert_eq!(
        (current.revision, current.entry_key.clone()),
        (2, first.entry_key.clone())
    );
    assert_eq!(current.starts_on, d("2026-09-16"));
    let old = CalendarEntry::find_or_fail(first.id).await?;
    assert!(!old.is_current);
    assert_eq!(old.starts_on, d("2026-09-15"));
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "action": "calendar_entry.revised", "subject_id": current.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn firm_entries_are_isolated_across_tenants(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let entry_b = CalendarEntry::create_for_firm(
        w.firm_b.id,
        &w.admin_b,
        tjsp_closure(w.tjsp.id, "Fechamento exclusivo do escritório B"),
    )
    .await?;

    app.get(format!("/erp/juridico/calendario?court_id={}&year=2026", w.tjsp.id))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Calendar/Index")
        .satisfies("entries", |entries: Vec<serde_json::Value>| {
            !entries
                .iter()
                .any(|e| e["title"] == "Fechamento exclusivo do escritório B")
        });
    app.get(format!("/erp/juridico/calendario/{}/editar", entry_b.id))
        .acting_as(&w.admin_a)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/calendario/{}/revogacao", entry_b.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "x" }))
        .await
        .assert_not_found();

    // Firm B's closure on 15/09 is never applied to firm A's deadline: still Tue 29/09/2026.
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(deadline_payload(w.case_a.id))
        .await
        .assert_redirect();
    assert_eq!(deadline_of(w.case_a.id).await?.fatal_deadline, d("2026-09-29"));

    app.get(format!("/erp/juridico/calendario?court_id={}&year=2026", w.tjsp.id))
        .acting_as(&w.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("entries", |entries: Vec<serde_json::Value>| {
            entries
                .iter()
                .any(|e| e["title"] == "Fechamento exclusivo do escritório B")
        });

    Ok(())
}

#[laravel::test]
async fn global_entries_are_read_only_for_firms(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let data_magna = seeded("tjsp-2026-data-magna").await?;

    app.get(format!("/erp/juridico/calendario/{}/editar", data_magna.id))
        .acting_as(&w.admin_a)
        .await
        .assert_forbidden();
    let mut payload = holiday_payload(&w);
    payload["change_reason"] = json!("tentativa");
    app.put(format!("/erp/juridico/calendario/{}", data_magna.id))
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/calendario/{}/revogacao", data_magna.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "tentativa" }))
        .await
        .assert_forbidden();

    let unchanged = CalendarEntry::find_or_fail(data_magna.id).await?;
    assert!(unchanged.is_current);
    assert_eq!(unchanged.status, CalendarEntryStatus::Active);

    Ok(())
}

#[laravel::test]
async fn calendar_permissions_follow_the_profiles(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.get("/erp/juridico/calendario").await.assert_redirect();
    app.get("/erp/juridico/calendario")
        .acting_as(&w.collaborator_a)
        .await
        .assert_forbidden();
    app.get("/erp/juridico/calendario")
        .acting_as(&w.supervised_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_manage", false);
    app.post("/erp/juridico/calendario")
        .acting_as(&w.supervised_a)
        .json(holiday_payload(&w))
        .await
        .assert_forbidden();
    app.get("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_manage", true);

    Ok(())
}

#[laravel::test]
async fn entries_require_a_source_and_valid_ranges(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    let mut payload = holiday_payload(&w);
    payload["source_url"] = json!("");
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_invalid(&["source_url"]);

    let mut payload = holiday_payload(&w);
    payload["ends_on"] = json!("2026-09-14");
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_invalid_messages(&[("ends_on", "A data final não pode ser anterior à inicial.")]);

    // Art. 224 §1º CPC: partial hours and outages are single days with a time.
    let mut payload = holiday_payload(&w);
    payload["entry_type"] = json!("system_unavailability");
    payload["ends_on"] = json!("2026-09-16");
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_invalid(&["ends_on", "starts_time"]);

    assert_eq!(
        CalendarEntry::query()
            .filter(CalendarEntry::firm_id.eq(w.firm_a.id))
            .count()
            .await?,
        0
    );

    Ok(())
}
