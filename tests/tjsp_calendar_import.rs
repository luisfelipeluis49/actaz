//! TJSP calendar importer (#25; spike 0008 §2.1). Never calls TJSP: every request is faked from fixtures shaped like
//! the feed recorded in the spike, and stray requests fail.

use app::config::services::TjspCalendar;
use app::jobs::ImportTjspCalendar;
use app::models::calendar_entry::{AppliesTo, CalendarEntryStatus, CalendarScope};
use app::models::{CalendarEntry, Court};
use app::services::tjsp_calendar::{self, ImportReport, is_article_220_window, normalize, parse_date_range};
use app::support::deadlines::CalendarEntryType;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

fn fake_tjsp() -> client::HttpFake {
    client::fake()
        .with(
            "tjsp.jus.br/AutoComplete/ListarMunicipios",
            serde_json::from_str::<serde_json::Value>(include_str!("fixtures/tjsp/municipios.json")).unwrap(),
        )
        .with(
            "tjsp.jus.br/CanaisComunicacao/Feriados/PesquisarFeriados*",
            serde_json::from_str::<serde_json::Value>(include_str!("fixtures/tjsp/feriados_2026.json")).unwrap(),
        )
        .with(
            "tjsp.jus.br/CanaisComunicacao/Feriados/PesquisarSuspensoes*",
            serde_json::from_str::<serde_json::Value>(include_str!("fixtures/tjsp/suspensoes_2026.json")).unwrap(),
        )
        .prevent_stray_requests()
}

fn enabled() -> TjspCalendar {
    TjspCalendar {
        enabled: true,
        municipalities: Some(vec!["São Paulo".to_string()]),
    }
}

async fn tjsp_court() -> laravel::Result<Court> {
    Ok(Court::query()
        .filter(Court::acronym.eq("TJSP"))
        .first()
        .await?
        .expect("seeded TJSP"))
}

async fn imported(title_fragment: &str) -> laravel::Result<CalendarEntry> {
    let entries = CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq(tjsp_calendar::IMPORT_SOURCE))
        .get()
        .await?;
    Ok(entries
        .into_iter()
        .find(|e| e.title.contains(title_fragment))
        .unwrap_or_else(|| panic!("imported row containing {title_fragment}")))
}

#[test]
fn the_data_field_is_parsed_not_the_epoch() {
    // Spike 0008 §2.1: `DataFeriado` is a .NET /Date(ms)/ at 03:00 UTC; the `Data` text is the civil date.
    assert_eq!(parse_date_range("09/07/2026"), Some((d("2026-07-09"), d("2026-07-09"))));
    assert_eq!(
        parse_date_range("22/06/2026 a 26/06/2026"),
        Some((d("2026-06-22"), d("2026-06-26")))
    );
    assert_eq!(parse_date_range("31/02/2026"), None);
    assert_eq!(parse_date_range("26/06/2026 a 22/06/2026"), None);
    assert_eq!(normalize("Suspensão  dos   prazos"), "SUSPENSAO DOS PRAZOS");
}

#[test]
fn only_the_article_220_window_is_dropped() {
    // Art. 220 CPC / Res. CNJ 244/2016 Art. 3º: the engine already suspends counting 20/12–20/01.
    let suspension = normalize("SUSPENSÃO DOS PRAZOS PROCESSUAIS (ART. 220 DO CPC)");
    assert!(is_article_220_window(d("2026-01-07"), d("2026-01-20"), &suspension));
    // A closure of the court inside the window still matters for the publication date (Art. 224 §2º).
    let closure = normalize("SUSPENSÃO DO EXPEDIENTE NO FÓRUM");
    assert!(!is_article_220_window(d("2026-01-08"), d("2026-01-08"), &closure));
    assert!(!is_article_220_window(d("2026-01-21"), d("2026-01-22"), &suspension));
}

#[laravel::test]
async fn import_creates_global_suggestions_and_dedupes(_: Application) -> laravel::Result<()> {
    let http = fake_tjsp();
    let tjsp = tjsp_court().await?;
    // Start from an empty calendar: tests run on the seeded database.
    CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq("seed"))
        .delete()
        .await?;

    let first = tjsp_calendar::import(&enabled(), &[2026]).await?;

    // 5 holiday rows (one repeated) + 6 suspension rows (recess repeated, Art. 220 window, invalid date).
    assert_eq!(
        first,
        ImportReport {
            created: 7,
            duplicates: 2,
            art_220_dropped: 1,
            unparseable: 1,
        }
    );
    http.assert_sent(|request| {
        request.url().contains("PesquisarFeriados")
            && request.url().contains("codigoMunicipio=7066")
            && request.url().contains("ano=2026")
    });

    assert_all_global_suggestions_without_the_article_220_window().await?;
    assert_imported_entries(tjsp.id).await?;

    // Re-running is idempotent.
    let second = tjsp_calendar::import(&enabled(), &[2026]).await?;
    assert_eq!(second.created, 0);
    assert_eq!(second.duplicates, 9);

    Ok(())
}

async fn assert_all_global_suggestions_without_the_article_220_window() -> laravel::Result<()> {
    let all = CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq(tjsp_calendar::IMPORT_SOURCE))
        .get()
        .await?;
    assert!(
        all.iter()
            .all(|e| e.status == CalendarEntryStatus::Suggested && e.firm_id.is_none())
    );
    assert!(!all.iter().any(|e| e.starts_on == d("2026-01-07")));
    Ok(())
}

async fn assert_imported_entries(tjsp_id: i64) -> laravel::Result<()> {
    let data_magna = imported("DATA MAGNA").await?;
    assert_eq!(
        data_magna.starts_on,
        d("2026-07-09"),
        "the Data text wins over a bogus epoch"
    );
    assert_eq!(data_magna.scope, CalendarScope::Tribunal);
    assert_eq!(data_magna.court_id, Some(tjsp_id));

    let municipal = imported("FUNDAÇÃO DA CIDADE").await?;
    assert_eq!(municipal.scope, CalendarScope::Unit);
    assert!(municipal.court_unit_id.is_some());

    let santana = imported("SANTANA").await?;
    assert_eq!(santana.entry_type, CalendarEntryType::DeadlineSuspension);
    assert_eq!((santana.starts_on, santana.ends_on), (d("2026-06-22"), d("2026-06-26")));
    assert_eq!(santana.applies_to, AppliesTo::All);

    let recess = imported("RECESSO").await?;
    assert_eq!(recess.entry_type, CalendarEntryType::Recess);

    let cnj = imported("551/2026").await?;
    assert_eq!(cnj.scope, CalendarScope::National);
    assert_eq!(cnj.court_id, None);
    Ok(())
}

#[laravel::test]
async fn rows_already_seeded_as_active_are_not_suggested_again(_: Application) -> laravel::Result<()> {
    let _http = fake_tjsp();

    let report = tjsp_calendar::import(&enabled(), &[2026]).await?;

    // Seeded as active (spike 0008 §8): Carnaval 16/02, Data Magna 09/07, Dia do Servidor 30/10, the 01–06/01 recess
    // and São Paulo's 25/01. Only the CC 466/2026 vara suspension and the CNJ act remain to be suggested.
    assert_eq!(report.created, 2);
    let suggested_data_magna = CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq(tjsp_calendar::IMPORT_SOURCE))
        .filter(CalendarEntry::starts_on.eq(d("2026-07-09")))
        .first()
        .await?;
    assert!(suggested_data_magna.is_none());

    Ok(())
}

#[laravel::test]
async fn the_job_does_nothing_while_disabled(app: Application) -> laravel::Result<()> {
    // TJSP_CALENDAR_IMPORT_ENABLED defaults to false.
    let http = client::fake().prevent_stray_requests();
    tjsp_court().await?;

    app.job(ImportTjspCalendar).await.assert_succeeded();

    http.assert_nothing_sent();
    Ok(())
}
