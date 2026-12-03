//! #81 round 2 over HTTP and against the real seeds (#103, #104): deadlines counted back from a hearing (F4), the
//! court's local time for late filings (G1), the portal as a second channel (F3) and the STF/STJ calendars. Expected
//! dates were derived by hand from a printed calendar; the counting is in each comment.

use app::config::filesystems::FILING_PROOFS_DISK;
use app::models::court::{DEFAULT_TIME_ZONE, time_zone_for};
use app::models::deadline_workflow::{WorkflowStatus, filed_after};
use app::models::{
    ActivityLog, CalendarEntry, Court, CourtCalendarYear, CourtUnit, Deadline, Firm, FirmUser, Hearing, LegalCase,
    Profile, User,
};
use app::seeders;
use app::support::deadlines::CourtRef;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{self, date};

struct World {
    firm_a: Firm,
    admin: User,
    autonomous: User,
    collaborator: User,
    case_a: LegalCase,
    admin_b: User,
    case_b: LegalCase,
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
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
        title: "Ação de indenização",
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
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo B",
    })
    .await?;

    Ok(World {
        firm_a,
        admin: seeded_user("admin@gammarogoncalves.com.br").await?,
        autonomous: seeded_user("autonomo@gammarogoncalves.com.br").await?,
        collaborator: seeded_user("colaborador@gammarogoncalves.com.br").await?,
        case_a,
        admin_b,
        case_b,
    })
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn day(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

async fn hearing(firm_id: i64, case_id: i64, hearing_type: &str, starts_at: &str) -> Hearing {
    create!(Hearing::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        hearing_type: hearing_type,
        starts_at: instant(starts_at),
    })
    .await
    .expect("hearing")
}

fn preset_form(rule: &str, title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("rule", rule.to_string()),
        ("title", title.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

async fn only_deadline(case_id: i64) -> Deadline {
    let rows = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .get()
        .await
        .expect("deadlines");
    assert_eq!(rows.len(), 1, "exactly one deadline");
    rows.into_iter().next().unwrap()
}

// --- F4: presets counted back from a hearing ---------------------------------------------------------------------

#[laravel::test]
async fn an_instruction_hearing_creates_the_art_477_report_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    // Thu 18/03/2027 at 14h in São Paulo.
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_477_caput", "Perito: protocolo do laudo"))
        .await
        .assert_redirect()
        .assert_session_has("status", "Prazo da audiência cadastrado.");

    // Art. 477 caput, 20 business days before Thu 18/03/2027 at the TJSP (hearing day excluded): 17, 16, 15 (3),
    // 12, 11, 10, 09, 08 (8), 05, 04, 03, 02, 01 (13), Feb 26, 25, 24, 23, 22 (18), Fri 19 (19), Thu 18/02/2027 (20).
    // Internal target 2 business days earlier: Wed 17 (1), Tue 16/02/2027 (2).
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.title, "Perito: protocolo do laudo (Art. 477, caput, CPC)");
    assert_eq!(
        deadline.trigger_kind,
        Some(app::support::deadlines::TriggerKind::BackwardFromEvent)
    );
    assert_eq!(deadline.trigger_date, Some(date(2027, 3, 18)));
    assert_eq!(deadline.fatal_deadline, date(2027, 2, 18));
    assert_eq!(deadline.soft_deadline, date(2027, 2, 16));
    assert_eq!(deadline.length, Some(20));
    let calculation = deadline.calculation.clone().expect("calculation");
    assert_eq!(calculation["rule_version"], app::support::deadlines::RULE_VERSION);

    app.assert_database_has(
        "activity_log",
        json!({
            "action": "hearing.deadline_created",
            "subject_id": instruction.id,
            "metadata": {
                "legal_case_id": w.case_a.id,
                "deadline_id": deadline.id,
                "rule": "art_477_caput",
                "legal_basis": "Art. 477, caput, CPC",
            },
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn the_art_334_deadline_skips_the_recess_backwards(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    // Thu 28/01/2027 at 10h in São Paulo.
    let conciliation = hearing(w.firm_a.id, w.case_a.id, "conciliation", "2027-01-28T13:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", conciliation.id))
        .acting_as(&w.admin)
        .form(preset_form("art_334_5", "Réu: desinteresse na autocomposição"))
        .await
        .assert_redirect();

    // Art. 334 §5º, 10 business days before Thu 28/01/2027, TJSP (no unit, so no city holiday): Wed 27 (1), Tue 26
    // (2), Mon 25 (3), Fri 22 (4), Thu 21 (5); 20/01 back to 20/12 skipped (Art. 220 CPC; TJSP recess); Fri 18/12
    // (6), 17 (7), 16 (8), 15 (9), Mon 14/12/2026 (10). Gemini's example (in the City of São Paulo, which skips 25/01)
    // gives Fri 11/12/2026; tests/deadline_engine_round2.rs covers that variant.
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.fatal_deadline, date(2026, 12, 14));
    let warnings = deadline.calculation.expect("calculation")["warnings"].to_string();
    assert!(warnings.contains("backward_deadline"));

    Ok(())
}

#[laravel::test]
async fn a_preset_must_match_the_hearing_type_and_the_hearing_must_stand(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_334_5", "Réu"))
        .await
        .assert_invalid_messages(&[("rule", "não se aplica a este tipo de audiência")]);
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_999", "Qualquer"))
        .await
        .assert_invalid(&["rule"]);

    let mut cancelled = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-25T17:00:00Z").await;
    update!(cancelled { status: "cancelled" }).await?;
    app.post(format!("/erp/juridico/audiencias/{}/prazos", cancelled.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_invalid_messages(&[("rule", "cancelada")]);

    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_a.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn hearing_presets_need_permission_and_stay_in_the_firm(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let own = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;
    let foreign = hearing(w.case_b.firm_id, w.case_b.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .acting_as(&w.collaborator)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", foreign.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .acting_as(&w.admin_b)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_redirect();

    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_a.id))
            .count()
            .await?,
        0
    );
    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_b.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn a_sealed_cases_hearing_is_not_found_for_non_members(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Guarda do menor Joaquim",
        case_number: Some("0009999-11.2026.8.26.0100".to_string()),
    })
    .await?;
    sealed.seal(w.admin.id).await?;
    let instruction = hearing(w.firm_a.id, sealed.id, "instruction", "2027-03-18T17:00:00Z").await;

    // The autonomous lawyer may manage hearings but is not on the allow-list.
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.autonomous)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(sealed.id))
            .count()
            .await?,
        0
    );

    // A member creates it; the log carries ids and the citation, never the case text.
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Juntar AR da testemunha"))
        .await
        .assert_redirect();
    // Art. 455 §1º, 3 business days before Thu 18/03/2027: Wed 17 (1), Tue 16 (2), Mon 15/03/2027 (3).
    assert_eq!(only_deadline(sealed.id).await.fatal_deadline, date(2027, 3, 15));
    let logs = ActivityLog::query()
        .filter(ActivityLog::action.eq("hearing.deadline_created"))
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert!(!logs[0].metadata.to_string().contains("Joaquim"));

    Ok(())
}

// --- G1: the court's local time ------------------------------------------------------------------------------------

#[laravel::test]
async fn time_zones_come_from_the_unit_then_the_court_then_sao_paulo(app: Application) -> laravel::Result<()> {
    world(&app).await?;
    let ms = CourtUnit::query()
        .filter(CourtUnit::external_code.eq("trf3-turma-ms"))
        .first()
        .await?
        .expect("seeded unit");
    assert_eq!(ms.time_zone.as_deref(), Some("America/Campo_Grande"));

    let ms_ref = CourtRef::parse(&format!("4.03/{}", ms.id)).expect("court ref");
    assert_eq!(time_zone_for(&ms_ref).await?, "America/Campo_Grande");
    assert_eq!(
        time_zone_for(&CourtRef::parse("4.03").unwrap()).await?,
        "America/Sao_Paulo"
    );
    // A court with no row (TJAC) falls back to São Paulo; so does an invalid zone.
    assert_eq!(
        time_zone_for(&CourtRef::parse("8.01").unwrap()).await?,
        DEFAULT_TIME_ZONE
    );
    let mut tjsp = Court::query()
        .filter(Court::segment.eq(8) & Court::tribunal_code.eq(26))
        .first()
        .await?
        .expect("TJSP");
    assert_eq!(tjsp.time_zone.as_deref(), Some("America/Sao_Paulo"));
    update!(tjsp {
        time_zone: Some("Mars/Olympus_Mons".to_string())
    })
    .await?;
    assert_eq!(
        time_zone_for(&CourtRef::parse("8.26").unwrap()).await?,
        DEFAULT_TIME_ZONE
    );

    // CPC Art. 213 parágrafo único: 00h30 of Tue 16/03/2027 in São Paulo is 23h30 of Mon 15/03 in Campo Grande.
    let filed = instant("2027-03-16T03:30:00Z");
    assert!(!filed_after(filed, day("2027-03-15"), "America/Campo_Grande")?);
    assert!(filed_after(filed, day("2027-03-15"), "America/Sao_Paulo")?);
    Ok(())
}

#[laravel::test]
async fn reseeding_keeps_zones_and_entries_without_duplicates(app: Application) -> laravel::Result<()> {
    world(&app).await?;
    let entries = CalendarEntry::query().count().await?;
    let years = CourtCalendarYear::query().count().await?;
    let courts = Court::query().count().await?;
    app.seed(seeders::database).await;
    assert_eq!(CalendarEntry::query().count().await?, entries);
    assert_eq!(CourtCalendarYear::query().count().await?, years);
    assert_eq!(Court::query().count().await?, courts);
    for (segment, acronym) in [(1, "STF"), (3, "STJ")] {
        let court = Court::query()
            .filter(Court::segment.eq(segment) & Court::tribunal_code.eq(0))
            .first()
            .await?
            .unwrap_or_else(|| panic!("{acronym} seeded"));
        assert_eq!(court.acronym, acronym);
        assert_eq!(court.time_zone.as_deref(), Some("America/Sao_Paulo"));
    }
    Ok(())
}

#[laravel::test]
async fn a_filing_in_campo_grande_is_read_in_campo_grande_time(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(FILING_PROOFS_DISK)?;
    let ms = CourtUnit::query()
        .filter(CourtUnit::external_code.eq("trf3-turma-ms"))
        .first()
        .await?
        .expect("seeded unit");
    // Fatal Mon 15/06/2026 at the TRF3's Turma Regional in Campo Grande (UTC−4); filed at 00h30 of Tue 16/06 São
    // Paulo time (the form's wall clock), i.e. 23h30 of 15/06 in Campo Grande: on time (CPC Art. 213 p.u.).
    let deadline = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        assignee_id: Some(w.admin.id),
        workflow_status: Some(WorkflowStatus::InProgress),
        soft_deadline: date(2026, 6, 12),
        fatal_deadline: date(2026, 6, 15),
        court_ref: Some(format!("4.03/{}", ms.id)),
    })
    .await?;

    let proof = Attachment::from_data(
        b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n".to_vec(),
        "recibo.pdf",
    );
    app.post(format!("/erp/juridico/prazos/{}/protocolo", deadline.id))
        .acting_as(&w.admin)
        .form([
            ("protocol_number", "PJE-2026-000777".to_string()),
            ("filed_at", "2026-06-16T00:30".to_string()),
        ])
        .attach("proof", proof)
        .await
        .assert_redirect()
        .assert_session_missing("warning");

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.filed") & ActivityLog::subject_id.eq(deadline.id))
        .first()
        .await?
        .expect("filing logged");
    assert_eq!(log.metadata["after_fatal_deadline"], false);
    assert_eq!(log.metadata["time_zone"], "America/Campo_Grande");
    Ok(())
}

// --- F3: the portal as a second channel ----------------------------------------------------------------------------

#[laravel::test]
async fn a_deadline_with_a_portal_intimation_keeps_the_earlier_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    // Gemini's F3 example at the TJSP, 15 days. DJEN: available Mon 08/03/2027 → published Tue 09/03 → Thu 01/04/2027
    // (25 and 26/03 skipped). Portal: sent 08/03, tacit Thu 18/03 → Mon 12/04/2027. The DJEN date is kept. Gemini
    // gives 31/03 and 09/04, without the TJSP's Quinta-feira Santa (25/03).
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form([
            ("legal_case_id", w.case_a.id.to_string()),
            ("title", "Contestação".to_string()),
            ("kind", "procedural".to_string()),
            ("trigger_kind", "availability".to_string()),
            ("trigger_date", "2027-03-08".to_string()),
            ("alternate_trigger_kind", "tacit_electronic".to_string()),
            ("alternate_trigger_date", "2027-03-08".to_string()),
            ("length", "15".to_string()),
            ("unit", "business_days".to_string()),
            ("soft_offset_days", "0".to_string()),
        ])
        .await
        .assert_redirect();

    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.fatal_deadline, date(2027, 4, 1));
    assert_eq!(
        deadline.trigger_kind,
        Some(app::support::deadlines::TriggerKind::Availability)
    );
    assert_eq!(
        deadline.alternate_trigger_kind,
        Some(app::support::deadlines::TriggerKind::TacitElectronic)
    );
    assert_eq!(deadline.alternate_trigger_date, Some(date(2027, 3, 8)));
    let calculation = deadline.calculation.expect("calculation");
    assert_eq!(calculation["channels"]["adopted"], "primary");
    assert_eq!(calculation["channels"]["alternate_fatal_date"], "2027-04-12");

    // A portal alternate needs a gazette primary trigger.
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form([
            ("legal_case_id", w.case_a.id.to_string()),
            ("title", "Réplica".to_string()),
            ("kind", "procedural".to_string()),
            ("trigger_kind", "intimation".to_string()),
            ("trigger_date", "2027-03-08".to_string()),
            ("alternate_trigger_kind", "tacit_electronic".to_string()),
            ("alternate_trigger_date", "2027-03-08".to_string()),
            ("length", "15".to_string()),
            ("unit", "business_days".to_string()),
            ("soft_offset_days", "0".to_string()),
        ])
        .await
        .assert_invalid(&["alternate_trigger_kind"]);
    Ok(())
}

// --- #104: STF and STJ seeds ---------------------------------------------------------------------------------------

async fn preview(app: &Application, w: &World, query: &str) -> serde_json::Value {
    let response = app
        .get(format!(
            "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&unit=business_days&soft_offset_days=0&{query}",
            w.case_a.id
        ))
        .acting_as(&w.admin)
        .await;
    response.assert_ok();
    response.json()
}

fn fatal(preview: &serde_json::Value) -> String {
    preview["calculation"]["fatal_date"]
        .as_str()
        .unwrap_or_else(|| panic!("no fatal date: {preview}"))
        .to_string()
}

fn codes(preview: &serde_json::Value) -> Vec<String> {
    preview["calculation"]["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|w| w["code"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[laravel::test]
async fn stf_seeds_suspend_deadlines_in_july_and_january(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    // "DJ do dia" Tue 29/06/2027 at the STF, 5 days: Wed 30/06 (1), Thu 01/07 (2); 02–31/07 férias (RISTF arts. 78
    // and 105, seeded from the Regiment: the 2027 act is not out); Mon 02/08 (3), 03 (4), Wed 04/08/2027 (5).
    let july = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2027-06-29&length=5",
    )
    .await;
    assert_eq!(fatal(&july), "2027-08-04");
    let july_codes = codes(&july);
    assert!(july_codes.contains(&"stf_collective_vacation".to_string()));
    assert!(july_codes.contains(&"stf_dj_do_dia".to_string()));

    // July 2026 (Portaria STF 124/2026): published Tue 30/06/2026, 5 days: Wed 01/07 (1); 02–31/07 suspended;
    // Mon 03/08 (2), 04 (3), 05 (4), Thu 06/08/2026 (5).
    let july_2026 = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-06-30&length=5",
    )
    .await;
    assert_eq!(fatal(&july_2026), "2026-08-06");

    // Published Fri 18/12/2026, 5 days: recess 20/12–06/01, férias 07–31/01 (Art. 220 CPC to 20/01 as well);
    // Mon 01/02 (1), 02 (2), 03 (3), 04 (4), Fri 05/02/2027 (5).
    let january = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-12-18&length=5",
    )
    .await;
    assert_eq!(fatal(&january), "2027-02-05");

    // 2026 STF closures (Portaria GDG 189/2025): published Tue 31/03/2026, 3 days: 01–03/04 Semana Santa skipped;
    // Mon 06 (1), Tue 07 (2), Wed 08/04/2026 (3). The national calendar alone gives Fri 03/04/2026.
    let easter = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-03-31&length=3",
    )
    .await;
    assert_eq!(fatal(&easter), "2026-04-08");

    // 2027 at the STF: no act yet, but Lei 5.010/1966 Art. 62 applies by code since rule 2026-12-04.7 (H4).
    // Published Tue 23/03/2027, 3 days: Wed 24–Fri 26 (Art. 62 II, Semana Santa) skipped; Mon 29 (1), Tue 30 (2),
    // Wed 31/03/2027 (3).
    let holy_week = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2027-03-23&length=3",
    )
    .await;
    assert_eq!(fatal(&holy_week), "2027-03-31");

    // Gemini's H2, against the seeds: published Tue 09/03/2027, 15 days → 10–12 (3), 15–19 (8), 22–23 (10), 24–26
    // skipped, 29–31 (13), 01/04 (14), Fri 02/04/2027 (15).
    let h2 = preview(
        &app,
        &w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2027-03-09&length=15",
    )
    .await;
    assert_eq!(fatal(&h2), "2027-04-02");
    let stf_suggestions = CalendarEntry::query()
        .filter(CalendarEntry::status.eq(app::models::calendar_entry::CalendarEntryStatus::Suggested))
        .filter(CalendarEntry::title.eq("Semana Santa") & CalendarEntry::starts_on.eq(day("2027-03-24")))
        .count()
        .await?;
    assert_eq!(
        stf_suggestions, 0,
        "Art. 62 days are applied by code, not seeded as suggestions"
    );
    Ok(())
}

#[laravel::test]
async fn stf_portal_triggers_need_the_personal_intimation_prerogative(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let base = "court_ref=1.00&trigger_kind=intimation&trigger_date=2027-03-09&length=5";
    let refused = preview(&app, &w, base).await;
    assert!(
        refused["error"]
            .as_str()
            .is_some_and(|e| e.contains("Res. STF 700/2020")),
        "{refused}"
    );

    let allowed = preview(&app, &w, &format!("{base}&personal_intimation=1")).await;
    // Intimation Tue 09/03/2027: 10 (1), 11 (2), 12 (3), 15 (4), Tue 16/03/2027 (5).
    assert_eq!(fatal(&allowed), "2027-03-16");
    assert!(codes(&allowed).contains(&"stf_personal_intimation".to_string()));
    Ok(())
}

#[laravel::test]
async fn stj_seeds_add_corpus_christi_and_the_ferias(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    // Published Tue 25/05/2027 at the STJ, 3 days: Wed 26 (1); Thu 27/05 Corpus Christi (STJ calendar) skipped;
    // Fri 28 (2), Mon 31/05/2027 (3). The calendar year is complete, so no "calendar missing" warning.
    let corpus = preview(
        &app,
        &w,
        "court_ref=3.00&trigger_kind=publication&trigger_date=2027-05-25&length=3",
    )
    .await;
    assert_eq!(fatal(&corpus), "2027-05-31");
    assert!(!codes(&corpus).iter().any(|c| c.starts_with("court_calendar")));

    // July 2026 (Portaria STJ/GP 455/2026): published Tue 30/06/2026, 5 days → Thu 06/08/2026.
    let july = preview(
        &app,
        &w,
        "court_ref=3.00&trigger_kind=publication&trigger_date=2026-06-30&length=5",
    )
    .await;
    assert_eq!(fatal(&july), "2026-08-06");
    assert!(codes(&july).contains(&"stj_collective_vacation".to_string()));
    Ok(())
}

#[laravel::test]
async fn a_new_closure_before_a_hearing_proposes_an_earlier_backward_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_477_caput", "Perito: protocolo do laudo"))
        .await
        .assert_redirect();
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.fatal_deadline, date(2027, 2, 18));

    // The window of a backward deadline runs from the fatal date to the hearing. A TJSP closure on Mon 01/03/2027
    // inside it: 17, 16, 15 (3), 12–08 (8), 05, 04, 03, 02 (12); 01/03 skipped; Feb 26–22 (17), 19 (18), 18 (19),
    // Wed 17/02/2027 (20). Earlier, so a review must be proposed (never applied silently).
    let tjsp = Court::query()
        .filter(Court::segment.eq(8) & Court::tribunal_code.eq(26))
        .first()
        .await?
        .expect("TJSP");
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin)
        .json(json!({
            "scope": "tribunal",
            "segment": null,
            "court_id": tjsp.id,
            "court_unit_id": null,
            "applies_to": "all",
            "entry_type": "no_court_business",
            "starts_on": "2027-03-01",
            "ends_on": "2027-03-01",
            "starts_time": null,
            "ends_time": null,
            "title": "Fechamento do fórum por obras",
            "legal_basis": "Comunicado de teste nº 1/2027",
            "source_url": "https://www.tjsp.jus.br/Comunicado/1",
            "change_reason": null,
        }))
        .await
        .assert_redirect();

    assert_eq!(only_deadline(w.case_a.id).await.fatal_deadline, date(2027, 2, 18));
    let review = app::models::DeadlineReview::query()
        .filter(app::models::DeadlineReview::deadline_id.eq(deadline.id))
        .first()
        .await?
        .expect("pending review for the backward deadline");
    assert_eq!(review.status, "pending");
    assert_eq!(review.proposed_fatal_deadline, date(2027, 2, 17));
    Ok(())
}
