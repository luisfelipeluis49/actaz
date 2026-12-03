//! Court calendar (#25): pages, permissions, tenancy, and the "never silently change a fatal date" rule.
//! Dates were derived by hand; statutory text and sources are in docs/domain/court-calendar.md.

use app::models::calendar_entry::{AppliesTo, CalendarEntryStatus, CalendarScope, EntryFields};
use app::models::{CalendarEntry, Court, Deadline, DeadlineReview, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::support::deadlines::CalendarEntryType;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

struct World {
    firm_a: Firm,
    admin_a: User,
    supervised_a: User,
    collaborator_a: User,
    case_a: LegalCase,
    admin_b: User,
    firm_b: Firm,
    tjsp: Court,
}

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let tjsp = Court::query()
        .filter(Court::segment.eq(8) & Court::tribunal_code.eq(26))
        .first()
        .await?
        .expect("seeded TJSP");

    Ok(World {
        firm_a,
        admin_a: user("admin@gammarogoncalves.com.br").await?,
        supervised_a: user("supervisionado@gammarogoncalves.com.br").await?,
        collaborator_a: user("colaborador@gammarogoncalves.com.br").await?,
        case_a,
        admin_b,
        firm_b,
        tjsp,
    })
}

/// A firm closure on Tue 15/09/2026 at TJSP, as the form sends it.
fn holiday_payload(w: &World) -> serde_json::Value {
    json!({
        "scope": "tribunal",
        "segment": null,
        "court_id": w.tjsp.id,
        "court_unit_id": null,
        "applies_to": "all",
        "entry_type": "no_court_business",
        "starts_on": "2026-09-15",
        "ends_on": "2026-09-15",
        "starts_time": null,
        "ends_time": null,
        "title": "Fechamento do fórum por obras",
        "legal_basis": "Comunicado de teste nº 1/2026",
        "source_url": "https://www.tjsp.jus.br/Comunicado/1",
        "change_reason": null,
    })
}

/// Availability Fri 04/09/2026, 15 business days, TJSP (8.26): publication Tue 08/09 and fatal Tue 29/09/2026
/// (Art. 219, Art. 224 §§2º–3º CPC; no TJSP day in between under Provimento CSM nº 2.813/2025). With a closure on
/// Tue 15/09 (Art. 216 CPC) that day is skipped and the 15th business day becomes Wed 30/09/2026.
fn deadline_payload(case_id: i64) -> serde_json::Value {
    json!({
        "legal_case_id": case_id,
        "title": "Contestação",
        "kind": "procedural",
        "trigger_kind": "availability",
        "trigger_date": "2026-09-04",
        "length": 15,
        "unit": "business_days",
        "doubled_reason": null,
        "assignee_id": null,
        "court_ref": "8.26",
        "soft_offset_days": 2,
    })
}

async fn deadline_of(case_id: i64) -> laravel::Result<Deadline> {
    Ok(Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .first()
        .await?
        .expect("stored deadline"))
}

async fn firm_entry(firm_id: i64) -> laravel::Result<CalendarEntry> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(firm_id) & CalendarEntry::is_current.eq(true))
        .first()
        .await?
        .expect("firm entry"))
}

async fn seeded(key: &str) -> laravel::Result<CalendarEntry> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq("seed") & CalendarEntry::import_external_id.eq(key))
        .first()
        .await?
        .expect("seeded entry"))
}

#[laravel::test]
async fn seeding_is_idempotent_and_global(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let count = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null())
        .count()
        .await?;

    app.seed(seeders::database).await;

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
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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
    let w = world(&app).await?;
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
    let w = world(&app).await?;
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
    let w = world(&app).await?;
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
    let w = world(&app).await?;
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
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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

#[laravel::test]
async fn suggestions_are_approved_or_rejected_per_firm(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    // Portaria CATRF3R nº 53/2026 (Torre Sul only) stays a suggestion (#97).
    let trf3 = seeded("trf3-2026-03-02").await?;
    let cnj = seeded("cnj-portaria-551-2026").await?;

    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Calendar/Suggestions")
        // 3 before #104, plus the STF's five 2027 Art. 62 days, suggestions until the STF publishes its 2027 act.
        .has_count("suggestions", 8);

    let mut payload = holiday_payload(&w);
    payload["court_id"] = json!(trf3.court_id);
    payload["starts_on"] = json!("2026-03-02");
    payload["ends_on"] = json!("2026-03-02");
    payload["title"] = json!("Suspensão na Torre Sul (conferido)");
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
    app.post(format!("/erp/juridico/calendario/sugestoes/{}/rejeicao", cnj.id))
        .acting_as(&w.admin_a)
        .json(json!({ "reason": "Aguardando confirmação do alcance (TODO(legal) L9)" }))
        .await
        .assert_redirect();

    let approved = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(w.firm_a.id) & CalendarEntry::status.eq(CalendarEntryStatus::Active))
        .first()
        .await?
        .expect("approved entry");
    assert_eq!(approved.import_external_id.as_deref(), Some("trf3-2026-03-02"));
    assert_eq!(approved.title, "Suspensão na Torre Sul (conferido)");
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

    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("suggestions", 6);
    app.get("/erp/juridico/calendario/sugestoes")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("suggestions", 8);

    Ok(())
}

fn tjsp_closure(court_id: i64, title: &str) -> EntryFields {
    EntryFields {
        scope: CalendarScope::Tribunal,
        segment: None,
        court_id: Some(court_id),
        court_unit_id: None,
        applies_to: AppliesTo::All,
        entry_type: CalendarEntryType::NoCourtBusiness,
        starts_on: d("2026-09-15"),
        ends_on: d("2026-09-15"),
        starts_at: None,
        ends_at: None,
        title: title.to_string(),
        legal_basis: "Comunicado de teste nº 2/2026".to_string(),
        source_url: Some("https://www.tjsp.jus.br/Comunicado/2".to_string()),
        civil_holiday: false,
    }
}

#[laravel::test]
async fn unit_entries_apply_only_to_that_unit_and_its_descendants(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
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

#[laravel::test]
async fn outage_entries_record_their_details_and_extend_only_when_they_qualify(
    app: Application,
) -> laravel::Result<()> {
    // #98 item 6 (Res. CNJ 185/2013 Art. 11). Deadline: fatal Tue 29/09/2026 (see deadline_payload).
    let w = world(&app).await?;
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

    // 45 minutes at 14h on the end day: stored, but it does not qualify, so no recalculation is proposed.
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(outage_payload(&w, Some(45), false))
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
            .filter(DeadlineReview::deadline_id.eq(deadline.id))
            .count()
            .await?,
        0
    );

    // Revised to add an outage between 23h and 24h: it qualifies, so a review proposes Wed 30/09/2026.
    let entry = firm_entry(w.firm_a.id).await?;
    let mut revised = outage_payload(&w, Some(45), true);
    revised["change_reason"] = json!("Certidão de indisponibilidade 23h15–23h30");
    app.put(format!("/erp/juridico/calendario/{}", entry.id))
        .acting_as(&w.admin_a)
        .json(revised)
        .await
        .assert_redirect();
    let review = DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id) & DeadlineReview::status.eq("pending"))
        .first()
        .await?
        .expect("pending review");
    assert_eq!(review.proposed_fatal_deadline, d("2026-09-30"));

    // Revoking copies the outage details into the new revision.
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
