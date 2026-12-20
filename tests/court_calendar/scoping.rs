use super::*;

async fn assert_suggestions_listed_for_admin_a(app: &Application, w: &World, expected: usize) {
    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Calendar/Suggestions")
        .has_count("suggestions", expected);
}

/// Supervisors cannot approve a suggestion; an administrator's approval stores a firm-owned entry.
async fn approve_trf3_suggestion(app: &Application, w: &World, trf3: &CalendarEntry) {
    let mut payload = holiday_payload(w);
    payload["court_id"] = json!(trf3.court_id);
    payload["starts_on"] = json!("2027-01-25");
    payload["ends_on"] = json!("2027-01-25");
    payload["title"] = json!("Aniversário de São Paulo — JFSP 2027 (conferido)");
    app.post(format!("/erp/juridico/calendario/sugestoes/{}/aprovacao", trf3.id))
        .acting_as(&w.supervised_a)
        .json(payload.clone())
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/calendario/sugestoes/{}/aprovacao", trf3.id))
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_redirect();
}

async fn assert_trf3_approved(app: &Application, w: &World, trf3: &CalendarEntry) -> laravel::Result<()> {
    let approved = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(w.firm_a.id) & CalendarEntry::status.eq(CalendarEntryStatus::Active))
        .first()
        .await?
        .expect("approved entry");
    assert_eq!(
        approved.import_external_id.as_deref(),
        Some("trf3-2027-jfsp-sp-aniversario")
    );
    assert_eq!(approved.title, "Aniversário de São Paulo — JFSP 2027 (conferido)");
    // The global suggestion is untouched for every other firm.
    assert_eq!(
        CalendarEntry::find_or_fail(trf3.id).await?.status,
        CalendarEntryStatus::Suggested
    );
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": w.firm_a.id, "action": "calendar_entry.suggestion_approved", "subject_id": approved.id }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn suggestions_are_approved_or_rejected_per_firm(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    // JFSP 1ª Subseção 25/01/2027 stays a suggestion until Portaria DFORSP 2027 is published (#97, #102).
    let trf3 = seeded("trf3-2027-jfsp-sp-aniversario").await?;
    let cnj = seeded("cnj-portaria-551-2026").await?;
    let initial = app::models::calendar_entry::pending_suggestions(w.firm_a.id)
        .await?
        .len();
    assert!(initial >= 2, "seeded global suggestions should exist");

    assert_suggestions_listed_for_admin_a(&app, &w, initial).await;
    approve_trf3_suggestion(&app, &w, &trf3).await;
    app.post(format!("/erp/juridico/calendario/sugestoes/{}/rejeicao", cnj.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "Aguardando confirmação do alcance (TODO(legal) L9)" }))
        .await
        .assert_redirect();
    assert_trf3_approved(&app, &w, &trf3).await?;

    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("suggestions", initial - 2);
    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("suggestions", initial);

    Ok(())
}

#[laravel::test]
async fn unit_entries_apply_only_to_that_unit_and_its_descendants(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let comarca = app::models::CourtUnit::query()
        .filter(app::models::CourtUnit::external_code.eq("7066"))
        .first()
        .await?
        .expect("seeded Comarca de São Paulo");
    let foro = create!(app::models::CourtUnit {
        court_id: w.tjsp.id,
        parent_id: Some(comarca.id),
        kind: "foro_regional".to_string(),
        name: "Foro Regional I — Santana".to_string(),
    })
    .await?;
    let mut fields = tjsp_closure(w.tjsp.id, "Fechamento da comarca");
    fields.scope = CalendarScope::Unit;
    fields.court_unit_id = Some(comarca.id);
    CalendarEntry::create_for_firm(w.firm_a.id, &w.admin_a, fields).await?;

    // Same scenario as deadline_payload: 29/09/2026 without the closure, 30/09/2026 with it (Art. 216 CPC).
    let preview = |court_ref: String| {
        format!(
            "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date=2026-09-04&length=15&unit=business_days&soft_offset_days=2&court_ref={court_ref}",
            w.case_a.id
        )
    };
    for (court_ref, fatal) in [
        ("8.26".to_string(), "2026-09-29"),
        (format!("8.26/{}", comarca.id), "2026-09-30"),
        (format!("8.26/{}", foro.id), "2026-09-30"),
    ] {
        app.get(preview(court_ref))
            .acting_as(&w.admin_a)
            .await
            .assert_ok()
            .assert_json_path("calculation.fatal_date", fatal);
    }

    Ok(())
}

fn outage_payload(w: &World, minutes: Option<i32>, late_night: bool) -> serde_json::Value {
    let mut payload = holiday_payload(w);
    payload["entry_type"] = json!("system_unavailability");
    payload["starts_on"] = json!("2026-09-29");
    payload["ends_on"] = json!("2026-09-29");
    payload["starts_time"] = json!("14:00");
    payload["ends_time"] = json!("14:45");
    payload["title"] = json!("eproc indisponível");
    payload["outage_daytime_minutes"] = json!(minutes);
    payload["outage_late_night"] = json!(late_night);
    payload["outage_extension_granted"] = json!(false);
    payload
}

/// Stores a 45-minute daytime outage, which does not qualify, so no recalculation review is created.
async fn assert_daytime_outage_stored_without_review(
    app: &Application,
    w: &World,
    deadline_id: i64,
) -> laravel::Result<()> {
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(outage_payload(w, Some(45), false))
        .await
        .assert_redirect();
    app.assert_database_has(
        "calendar_entries",
        json!({
            "firm_id": w.firm_a.id,
            "entry_type": "system_unavailability",
            "outage_daytime_minutes": 45,
            "outage_late_night": false,
            "outage_extension_granted": false,
        }),
    )
    .await;
    assert_eq!(
        DeadlineReview::query()
            .filter(DeadlineReview::deadline_id.eq(deadline_id))
            .count()
            .await?,
        0
    );
    Ok(())
}

/// Revising the outage to a late-night one qualifies it, so a pending review proposes Wed 30/09/2026.
async fn revise_to_late_night_outage(app: &Application, w: &World, deadline_id: i64) -> laravel::Result<()> {
    let entry = firm_entry(w.firm_a.id).await?;
    let mut revised = outage_payload(w, Some(45), true);
    revised["change_reason"] = json!("Certidão de indisponibilidade 23h15–23h30");
    app.put(format!("/erp/juridico/calendario/{}", entry.id))
        .acting_as(&w.admin_a)
        .json(revised)
        .await
        .assert_redirect();
    let review = DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline_id) & DeadlineReview::status.eq("pending"))
        .first()
        .await?
        .expect("pending review");
    assert_eq!(review.proposed_fatal_deadline, d("2026-09-30"));
    Ok(())
}

/// Revoking an outage entry copies its outage details into the new revision.
async fn assert_revocation_keeps_outage_details(app: &Application, w: &World) -> laravel::Result<()> {
    let current = firm_entry(w.firm_a.id).await?;
    assert_eq!(current.outage_late_night, Some(true));
    app.post(format!("/erp/juridico/calendario/{}/revogacao", current.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "Lançada em duplicidade" }))
        .await
        .assert_redirect();
    let revoked = firm_entry(w.firm_a.id).await?;
    assert_eq!(revoked.outage_daytime_minutes, Some(45));
    assert_eq!(revoked.outage_late_night, Some(true));
    Ok(())
}

#[laravel::test]
async fn outage_entries_record_their_details_and_extend_only_when_they_qualify(
    app: Application,
) -> laravel::Result<()> {
    // #98 item 6 (Res. CNJ 185/2013 Art. 11). Deadline: fatal Tue 29/09/2026 (see deadline_payload).
    let w = world().await?;
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(deadline_payload(w.case_a.id))
        .await
        .assert_redirect();
    let deadline = deadline_of(w.case_a.id).await?;
    assert_eq!(deadline.fatal_deadline, d("2026-09-29"));

    // The minutes are required for an outage entry.
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(outage_payload(&w, None, false))
        .await
        .assert_invalid(&["outage_daytime_minutes"]);

    assert_daytime_outage_stored_without_review(&app, &w, deadline.id).await?;
    revise_to_late_night_outage(&app, &w, deadline.id).await?;
    assert_revocation_keeps_outage_details(&app, &w).await?;

    Ok(())
}
