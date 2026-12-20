//! Court calendar reference data for 2026–2027 (#97): TRF3 and TRT2 seeds, and the "calendar not configured"
//! warnings for 2027. Dates were derived by hand; sources are listed in docs/domain/court-calendar.md §8.

use app::models::calendar_entry::{AppliesTo, CalendarEntryStatus, CalendarScope, EntryFields, insert_revision};
use app::models::{CalendarEntry, Court, CourtUnit, Firm, LegalCase, User};
use app::seeders;
use app::support::deadlines::CalendarEntryType;
use laravel::model::create;
use laravel::testing::prelude::*;

struct World {
    admin: User,
    case: LegalCase,
}

async fn world() -> laravel::Result<World> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação Previdenciária",
        case_number: Some("5000001-34.2026.4.03.6100".to_string()),
    })
    .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");

    Ok(World { admin, case })
}

async fn unit(external_code: &str) -> laravel::Result<CourtUnit> {
    Ok(CourtUnit::query()
        .filter(CourtUnit::external_code.eq(external_code))
        .first()
        .await?
        .expect("seeded unit"))
}

/// Preview of a procedural deadline counted in business days from an availability date (Art. 224 §§2º–3º CPC).
async fn preview(app: &Application, w: &World, court_ref: &str, availability: &str, length: u32) -> serde_json::Value {
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date={availability}&length={length}&unit=business_days&soft_offset_days=0&court_ref={court_ref}",
        w.case.id
    );
    let response = app.get(url).acting_as(&w.admin).await;
    response.assert_ok();
    response.json()
}

fn fatal(preview: &serde_json::Value) -> &str {
    preview["calculation"]["fatal_date"].as_str().expect("fatal date")
}

fn warning_codes(preview: &serde_json::Value) -> Vec<String> {
    preview["calculation"]["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|w| w["code"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[laravel::test]
async fn a_2027_trf3_deadline_skips_holy_week_and_the_corpus_christi_bridge(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // Availability Mon 22/03/2027 → publication Tue 23/03. Wed 24 and Thu 25/03 (Portarias CATRF3R 59/2026 and CJF3R
    // 867/2026, "Feriado Legal"; Lei 5.010/1966 Art. 62 II) and Fri 26/03 are skipped: 29 (1), 30 (2), 31 (3),
    // 01/04 (4), Fri 02/04/2027 (5).
    assert_eq!(fatal(&preview(&app, &w, "4.03", "2027-03-22", 5).await), "2027-04-02");

    // Availability Mon 24/05/2027 → publication Tue 25/05. Wed 26 (1); Thu 27/05 Corpus Christi (Art. 1º) and Fri
    // 28/05 without business (Art. 2º) are skipped: 31 (2), 01/06 (3), 02 (4), Thu 03/06/2027 (5). Without the seeds
    // it would be Tue 01/06/2027.
    let may = preview(&app, &w, "4.03", "2027-05-24", 5).await;
    assert_eq!(fatal(&may), "2027-06-03");

    Ok(())
}

#[laravel::test]
async fn trf3_unit_days_stay_on_their_unit(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sede = unit("trf3-sede-sp").await?;
    let ms = unit("trf3-turma-ms").await?;

    // Thu 26/08/2027 is Campo Grande's anniversary only for the MS regional panel (Portaria CATRF3R nº 59/2026).
    // Availability Mon 23/08 → publication Tue 24/08: 25 (1), 26 (2), Fri 27/08/2027 (3) court-wide; at the MS panel
    // 26/08 is skipped and the third day is Mon 30/08/2027.
    assert_eq!(fatal(&preview(&app, &w, "4.03", "2027-08-23", 3).await), "2027-08-27");
    assert_eq!(
        fatal(&preview(&app, &w, &format!("4.03/{}", sede.id), "2027-08-23", 3).await),
        "2027-08-27"
    );
    assert_eq!(
        fatal(&preview(&app, &w, &format!("4.03/{}", ms.id), "2027-08-23", 3).await),
        "2027-08-30"
    );

    // Mon 25/01/2027 (São Paulo's anniversary) applies at the seat only: availability Thu 21/01 → publication Fri
    // 22/01: Mon 25 (1), Tue 26/01/2027 (2) court-wide; at the seat 25/01 is skipped → Wed 27/01/2027.
    assert_eq!(fatal(&preview(&app, &w, "4.03", "2027-01-21", 2).await), "2027-01-26");
    assert_eq!(
        fatal(&preview(&app, &w, &format!("4.03/{}", sede.id), "2027-01-21", 2).await),
        "2027-01-27"
    );

    Ok(())
}

#[laravel::test]
async fn a_2027_trt2_deadline_follows_its_portaria(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sao_paulo = unit("trt2-sao-paulo").await?;

    // Lei 5.010/1966 Art. 62 is not applied by code to J = 5; only Portaria GP nº 19/2026 makes 24–28/03/2027
    // (Semana Santa) non-business days at TRT2. Availability Mon 22/03 → publication Tue 23/03: 29 (1), 30 (2),
    // 31 (3), 01/04 (4), Fri 02/04/2027 (5). Without the seed it would be Tue 30/03/2027.
    assert_eq!(fatal(&preview(&app, &w, "5.02", "2027-03-22", 5).await), "2027-04-02");

    // Portaria GP/CR nº 30/2026: deadlines suspended on 21–22/01/2027, counting resumes on 25/01, and on 26/01 in
    // the city of São Paulo (municipal holiday on 25/01). Availability Mon 18/01 → publication Tue 19/01; 20/01 is in
    // the Art. 220 CPC window. Court-wide: 25 (1) … Fri 29/01/2027 (5). In São Paulo: 26 (1) … Mon 01/02/2027 (5).
    assert_eq!(fatal(&preview(&app, &w, "5.02", "2027-01-18", 5).await), "2027-01-29");
    assert_eq!(
        fatal(&preview(&app, &w, &format!("5.02/{}", sao_paulo.id), "2027-01-18", 5).await),
        "2027-02-01"
    );

    Ok(())
}

#[laravel::test]
async fn the_not_configured_warning_is_gone_for_2027_at_the_three_courts(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    for court in ["8.26", "4.03", "5.02"] {
        let codes = warning_codes(&preview(&app, &w, court, "2027-05-24", 5).await);
        assert!(
            !codes
                .iter()
                .any(|c| c == "court_calendar_missing" || c == "court_calendar_year_missing"),
            "{court}: {codes:?}"
        );

        // No court has a complete 2028 yet, so a deadline that reaches it still names the missing year.
        let codes = warning_codes(&preview(&app, &w, court, "2027-12-10", 30).await);
        assert!(
            codes.iter().any(|c| c == "court_calendar_year_missing"),
            "{court}: {codes:?}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn sao_paulo_city_holidays_are_covered_at_the_three_courts(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let comarca = unit("7066").await?;
    let trt2_sp = unit("trt2-sao-paulo").await?;
    let sede = unit("trf3-sede-sp").await?;

    // Lei Municipal 14.485/2007, Art. 10: 25/01, Good Friday and Corpus Christi. Availability Mon 24/05/2027 →
    // publication Tue 25/05: Wed 26 (1); Thu 27/05 Corpus Christi and Fri 28/05 (closed at all three courts) are
    // skipped: Mon 31/05/2027 (2).
    for court_ref in [
        format!("8.26/{}", comarca.id),
        format!("4.03/{}", sede.id),
        format!("5.02/{}", trt2_sp.id),
    ] {
        assert_eq!(
            fatal(&preview(&app, &w, &court_ref, "2027-05-24", 2).await),
            "2027-05-31",
            "{court_ref}"
        );
        // 25/01/2027: availability Thu 21/01 → publication Fri 22/01 (TRT2: deadlines suspended 21–22/01). Mon
        // 25/01 is skipped in the city at every court.
        let january = preview(&app, &w, &court_ref, "2027-01-21", 1).await;
        assert_ne!(fatal(&january), "2027-01-25", "{court_ref}");
    }
    // Good Friday 26/03/2027: Provimento CSM 2.850/2026 (TJSP), Lei 5.010/1966 Art. 62 II (TRF3), Portaria GP nº
    // 19/2026 (TRT2). Availability Wed 24/03 at TJSP → publication Thu 25/03 is a holiday too (Endoenças), so
    // publication is Mon 29/03 and the first day Tue 30/03/2027.
    assert_eq!(
        fatal(&preview(&app, &w, &format!("8.26/{}", comarca.id), "2027-03-24", 1).await),
        "2027-03-30"
    );

    Ok(())
}

/// The #25 suggestion for TRF3 20/04/2026, which the 2026 seed stored as unconfirmed.
fn trf3_2026_04_20_suggestion(court_id: i64) -> EntryFields {
    EntryFields {
        scope: CalendarScope::Tribunal,
        segment: None,
        court_id: Some(court_id),
        court_unit_id: None,
        applies_to: AppliesTo::All,
        entry_type: CalendarEntryType::NoCourtBusiness,
        starts_on: "2026-04-20".parse().expect("date"),
        ends_on: "2026-04-20".parse().expect("date"),
        starts_at: None,
        ends_at: None,
        title: "Sem expediente forense".to_string(),
        legal_basis: "Portaria CATRF3R nº 48/2025. Não confirmado".to_string(),
        source_url: Some("https://www.trf3.jus.br/seju/calendario-dos-feriados".to_string()),
        civil_holiday: false,
    }
}

/// Drops the seeded TRF3 20/04 row and stores the #25 suggestion in its place.
async fn store_trf3_suggestion_for_25() -> laravel::Result<CalendarEntry> {
    let trf3 = Court::query()
        .filter(Court::acronym.eq("TRF3"))
        .first()
        .await?
        .expect("seeded TRF3");
    CalendarEntry::query()
        .filter(CalendarEntry::import_external_id.eq("trf3-2026-04-20"))
        .delete()
        .await?;
    insert_revision(
        "trf3-2026-04-20-key".to_string(),
        1,
        None,
        trf3_2026_04_20_suggestion(trf3.id),
        CalendarEntryStatus::Suggested,
        None,
        None,
        Some(("seed".to_string(), "trf3-2026-04-20".to_string())),
    )
    .await
}

async fn assert_trf3_revisions_after_reseed(old: &CalendarEntry) -> laravel::Result<()> {
    let rows = CalendarEntry::query()
        .filter(CalendarEntry::entry_key.eq("trf3-2026-04-20-key"))
        .order_by(CalendarEntry::revision.asc())
        .get()
        .await?;
    assert_eq!(rows.len(), 2, "re-seeding twice adds one revision only");
    assert_eq!(rows[0].id, old.id);
    assert!(!rows[0].is_current);
    assert_eq!(rows[0].status, CalendarEntryStatus::Suggested);
    assert!(rows[1].is_current);
    assert_eq!(rows[1].status, CalendarEntryStatus::Active);
    assert!(rows[1].legal_basis.contains("Art. 2º"));
    assert!(rows[1].change_reason.as_deref().is_some_and(|r| r.contains("#97")));
    Ok(())
}

#[laravel::test]
async fn reseeding_turns_the_25_suggestions_into_revisions(_: Application) -> laravel::Result<()> {
    // The #25 seed stored TRF3 20/04/2026 as an unconfirmed suggestion. Re-seeding after #97 appends an active
    // revision with the same entry key; the suggestion stays as revision 1.
    // Tests start from the seeded database: drop the seeded TRF3 20/04 row to stand in for the #25 state.
    let old = store_trf3_suggestion_for_25().await?;

    seeders::court_calendar::seed().await?;
    seeders::court_calendar::seed().await?;

    assert_trf3_revisions_after_reseed(&old).await?;
    assert_eq!(
        Court::query().count().await?,
        18,
        "TJSP, TRF3, TRT2, STF, STJ (#104), TST, TSE, STM and 10 regional/state courts (#102)"
    );

    Ok(())
}

/// The current revision of a seeded row, identified by its import key.
async fn current_seed(key: &'static str) -> laravel::Result<CalendarEntry> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::import_external_id.eq(key) & CalendarEntry::is_current.eq(true))
        .first()
        .await?
        .unwrap_or_else(|| panic!("seeded {key}")))
}

#[laravel::test]
async fn seeded_state_and_city_holidays_are_civil_and_old_rows_get_a_revision(_: Application) -> laravel::Result<()> {
    // Data Magna (Lei estadual SP 9.497/1997) and São Paulo's municipal holidays (Lei municipal 14.485/2007) are civil.
    for key in [
        "tjsp-2026-data-magna",
        "trt2-2027-data-magna",
        "tjsp-2027-sp-aniversario",
        "tjsp-2026-sp-corpus-christi",
        "tjsp-2027-sp-sexta-paixao",
        "trf3-2027-sede-09-07",
    ] {
        assert!(current_seed(key).await?.is_civil_holiday(), "{key} is civil");
    }
    // Statewide Corpus Christi varies by city (Lei 9.093/1995, Art. 2º): court-only.
    assert!(!current_seed("tjsp-2026-corpus-christi").await?.is_civil_holiday());

    // A database seeded before the flag: the current row loses it, and re-seeding appends one marking revision.
    let mut row = current_seed("tjsp-2026-data-magna").await?;
    let key = row.entry_key.clone();
    laravel::model::update!(row { civil_holiday: None }).await?;
    assert!(!current_seed("tjsp-2026-data-magna").await?.is_civil_holiday());
    seeders::court_calendar::seed().await?;
    seeders::court_calendar::seed().await?;
    let rows = CalendarEntry::query()
        .filter(CalendarEntry::entry_key.eq(key))
        .order_by(CalendarEntry::revision.asc())
        .get()
        .await?;
    assert_eq!(rows.len(), 2, "one marking revision only");
    assert!(rows[1].is_current && rows[1].is_civil_holiday());
    assert!(
        rows[1]
            .change_reason
            .as_deref()
            .is_some_and(|r| r.contains("feriado civil"))
    );

    Ok(())
}
