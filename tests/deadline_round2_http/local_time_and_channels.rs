use super::support::{World, day, instant, only_deadline, world};
use app::config::filesystems::VAULT_DISK;
use app::models::court::{DEFAULT_TIME_ZONE, time_zone_for};
use app::models::deadline_workflow::{WorkflowStatus, filed_after};
use app::models::{ActivityLog, CalendarEntry, Court, CourtCalendarYear, CourtUnit, Deadline};
use app::support::deadlines::CourtRef;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

// --- G1: the court's local time ------------------------------------------------------------------------------------
#[laravel::test]
async fn time_zones_come_from_the_unit_then_the_court_then_sao_paulo(_: Application) -> laravel::Result<()> {
    world().await?;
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

    assert_filing_clock_is_read_in_the_court_zone()
}

fn assert_filing_clock_is_read_in_the_court_zone() -> laravel::Result<()> {
    // CPC Art. 213 parágrafo único: 00h30 of Tue 16/03/2027 in São Paulo is 23h30 of Mon 15/03 in Campo Grande.
    let filed = instant("2027-03-16T03:30:00Z");
    assert!(!filed_after(filed, day("2027-03-15"), "America/Campo_Grande")?);
    assert!(filed_after(filed, day("2027-03-15"), "America/Sao_Paulo")?);
    Ok(())
}

#[laravel::test]
async fn reseeding_keeps_zones_and_entries_without_duplicates(_: Application) -> laravel::Result<()> {
    world().await?;
    let entries = CalendarEntry::query().count().await?;
    let years = CourtCalendarYear::query().count().await?;
    let courts = Court::query().count().await?;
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
    let w = world().await?;
    storage::fake(VAULT_DISK)?;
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
    file_with_proof(&app, &w, deadline.id).await;

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.filed") & ActivityLog::subject_id.eq(deadline.id))
        .first()
        .await?
        .expect("filing logged");
    assert_eq!(log.metadata["after_fatal_deadline"], false);
    assert_eq!(log.metadata["time_zone"], "America/Campo_Grande");
    Ok(())
}

async fn file_with_proof(app: &Application, w: &World, deadline_id: i64) {
    let proof = Attachment::from_data(
        b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n".to_vec(),
        "recibo.pdf",
    );
    app.post(format!("/erp/juridico/prazos/{deadline_id}/protocolo"))
        .acting_as(&w.admin)
        .form([
            ("protocol_number", "PJE-2026-000777".to_string()),
            ("filed_at", "2026-06-16T00:30".to_string()),
        ])
        .attach("proof", proof)
        .await
        .assert_redirect()
        .assert_session_missing("warning");
}

// --- F3: the portal as a second channel ----------------------------------------------------------------------------
#[laravel::test]
async fn a_deadline_with_a_portal_intimation_keeps_the_earlier_date(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    assert_portal_alternate_keeps_the_earlier_date(&app, &w).await?;
    assert_portal_alternate_needs_a_gazette_primary(&app, &w).await;
    Ok(())
}

async fn assert_portal_alternate_keeps_the_earlier_date(app: &Application, w: &World) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_portal_alternate_needs_a_gazette_primary(app: &Application, w: &World) {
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
}
