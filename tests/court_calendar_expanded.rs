//! Expanded court calendars (#102): TST 2026–2027, TJRJ/TJRS state civil holidays, TRT2 and TJSP municipal
//! holidays outside São Paulo capital, fórum-level closure isolation (#81 I9), DFORSP `jfsp-01` suggestion
//! behavior, and the yearly next-year calendar coverage refresh job.

use app::models::calendar_entry::CalendarEntryStatus;
use app::models::{CalendarEntry, CourtUnit, Firm, LegalCase, User};
use app::services::calendar_refresh::{
    CALENDAR_SUGGESTIONS_URL, NEXT_YEAR_MISSING_KIND, check_next_year_calendar_coverage,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

struct World {
    firm: Firm,
    admin: User,
    autonomous: User,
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
        title: "Processo de Teste Calendário Expandido",
        case_number: Some("0001000-11.2026.5.00.0001".to_string()),
    })
    .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let autonomous = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded autonomous lawyer");

    Ok(World {
        firm,
        admin,
        autonomous,
        case,
    })
}

async fn unit(external_code: &str) -> laravel::Result<CourtUnit> {
    Ok(CourtUnit::query()
        .filter(CourtUnit::external_code.eq(external_code))
        .first()
        .await?
        .unwrap_or_else(|| panic!("seeded unit {external_code}")))
}

async fn preview_procedural(
    app: &Application,
    w: &World,
    court_ref: &str,
    availability: &str,
    length: u32,
) -> serde_json::Value {
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date={availability}&length={length}&unit=business_days&soft_offset_days=0&court_ref={court_ref}",
        w.case.id
    );
    let response = app.get(url).acting_as(&w.admin).await;
    response.assert_ok();
    response.json()
}

async fn preview_extrajudicial(
    app: &Application,
    w: &World,
    court_ref: &str,
    trigger_date: &str,
    length: u32,
) -> serde_json::Value {
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=substantive&substantive_nature=extrajudicial&trigger_kind=manual&trigger_date={trigger_date}&length={length}&unit=days&soft_offset_days=0&court_ref={court_ref}",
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
async fn tst_2026_and_2027_calendars_are_complete_and_apply_acts_and_art_62(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // 2026 Corpus Christi (04/06) + ponto facultativo (05/06), Ato Conjunto TST.CSJT.GP 61/2025:
    // Availability Mon 01/06 → publication Tue 02/06: Wed 03 (1), Thu 04 & Fri 05 skipped, Mon 08 (2), Tue 09/06 (3).
    let june = preview_procedural(&app, &w, "5.00", "2026-06-01", 3).await;
    assert_eq!(fatal(&june), "2026-06-09");
    let june_warnings = warning_codes(&june);
    assert!(!june_warnings.iter().any(|c| c == "court_calendar_year_missing"));
    assert!(!june_warnings.iter().any(|c| c == "court_calendar_missing"));

    // 2026 Dia do Servidor moved to Fri 30/10 (Ato Conjunto 61/2025); Mon 02/11 is Finados:
    // Availability Tue 27/10 → publication Wed 28/10: Thu 29 (1), Fri 30 skipped, Mon 02/11 skipped, Tue 03/11 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, "5.00", "2026-10-27", 2).await),
        "2026-11-03"
    );

    // 2026 Art. 62 IV (11/08, applied by code) + Mon 10/08 bridge (Ato Conjunto 61/2025):
    // Availability Fri 07/08 → Mon 10/08 & Tue 11/08 skipped → publication Wed 12/08: Thu 13 (1), Fri 14/08 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, "5.00", "2026-08-07", 2).await),
        "2026-08-14"
    );

    // 2027 Ato Conjunto TST.CSJT.GP 82/2026 suspension 21–22/01/2027 → counting resumes Mon 25/01/2027:
    // Availability Mon 18/01 → publication Tue 19/01; 20/01 (Art. 220), 21–22/01 (82/2026) skipped → 25 (1), 26 (2), 27 (3).
    let jan_2027 = preview_procedural(&app, &w, "5.00", "2027-01-18", 3).await;
    assert_eq!(fatal(&jan_2027), "2027-01-27");
    assert!(
        !warning_codes(&jan_2027)
            .iter()
            .any(|c| c == "court_calendar_year_missing")
    );

    Ok(())
}

#[laravel::test]
async fn tst_2026_and_2027_bridge_mondays_extend_procedural_deadlines(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // 2026-04-20 (Mon before Tiradentes 21/04, Ato Conjunto TST.CSJT.GP nº 61/2025):
    // Availability Thu 16/04 → pub Fri 17/04: Sat 18, Sun 19, Mon 20 (ponto facultativo), Tue 21 (Tiradentes) skipped
    // → Wed 22 (1), Thu 23/04 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, "5.00", "2026-04-16", 2).await),
        "2026-04-23"
    );

    // 2027-09-06 (Mon before Independência 07/09, Ato Conjunto TST.CSJT.GP nº 63/2026):
    // Availability Thu 02/09 → pub Fri 03/09: Sat 04, Sun 05, Mon 06 (ponto facultativo), Tue 07 (Independência) skipped
    // → Wed 08 (1), Thu 09/09 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, "5.00", "2027-09-02", 2).await),
        "2027-09-09"
    );

    Ok(())
}

#[laravel::test]
async fn tjrj_and_tjrs_state_civil_holidays_extend_extrajudicial_deadlines(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // RJ São Jorge (Thu 23/04/2026, Lei Estadual RJ 5.198/2008, civil_holiday = true):
    // 1 calendar day from Wed 22/04 lands on 23/04 → extends to Fri 24/04 in TJRJ, stays 23/04 in TJSP.
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, "8.19", "2026-04-22", 1).await),
        "2026-04-24"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, "8.26", "2026-04-22", 1).await),
        "2026-04-23"
    );

    // RS Revolução Farroupilha (Mon 20/09/2027, Constituição RS Art. 6º & Lei Estadual RS 9.093/1995, civil_holiday = true):
    // 1 calendar day from Sun 19/09 lands on Mon 20/09 → extends to Tue 21/09 in TJRS, stays 20/09 in TJSP.
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, "8.21", "2027-09-19", 1).await),
        "2027-09-21"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, "8.26", "2027-09-19", 1).await),
        "2027-09-20"
    );

    // 2026-09-20 is also seeded as a civil holiday on TJRS (falls on Sunday in 2026).
    let rs_2026 = CalendarEntry::query()
        .filter(CalendarEntry::import_external_id.eq("tjrs-2026-farroupilha") & CalendarEntry::is_current.eq(true))
        .first()
        .await?
        .expect("seeded tjrs-2026-farroupilha");
    assert!(rs_2026.is_civil_holiday());

    Ok(())
}

#[laravel::test]
async fn trt2_santos_municipal_holidays_are_isolated_and_civil(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let santos = unit("trt2-santos").await?;
    let sao_paulo = unit("trt2-sao-paulo").await?;

    // Santos anniversary Mon 26/01/2026: availability Thu 22/01 → pub Fri 23/01:
    // In Santos: 26/01 skipped → 27 (1), Wed 28/01 (2). In São Paulo: 26 (1), Tue 27/01 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", santos.id), "2026-01-22", 2).await),
        "2026-01-28"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", sao_paulo.id), "2026-01-22", 2).await),
        "2026-01-27"
    );
    // Extrajudicial deadline landing on Mon 26/01/2026 extends in Santos (civil_holiday = true), not in São Paulo.
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("5.02/{}", santos.id), "2026-01-25", 1).await),
        "2026-01-27"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("5.02/{}", sao_paulo.id), "2026-01-25", 1).await),
        "2026-01-26"
    );

    // Santos N. Sra. do Monte Serrat Tue 08/09/2026 (Mon 07/09 national holiday):
    // Availability Thu 03/09 → pub Fri 04/09: Santos skips 07 & 08 → 09 (1), Thu 10/09 (2); SP → Wed 09/09 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", santos.id), "2026-09-03", 2).await),
        "2026-09-10"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", sao_paulo.id), "2026-09-03", 2).await),
        "2026-09-09"
    );

    Ok(())
}

#[laravel::test]
async fn trt2_santo_andre_and_guarulhos_holidays_stay_isolated(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sao_paulo = unit("trt2-sao-paulo").await?;
    let santo_andre = unit("trt2-santo-andre").await?;
    let guarulhos = unit("trt2-guarulhos").await?;

    // Santo André anniversary Wed 08/04/2026 and Guarulhos Tue 08/12/2026 isolation:
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", santo_andre.id), "2026-04-06", 2).await),
        "2026-04-10"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("5.02/{}", sao_paulo.id), "2026-04-06", 2).await),
        "2026-04-09"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("5.02/{}", guarulhos.id), "2026-12-07", 1).await),
        "2026-12-09"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("5.02/{}", sao_paulo.id), "2026-12-07", 1).await),
        "2026-12-08"
    );

    Ok(())
}

#[laravel::test]
async fn tjsp_comarca_civil_holidays_stay_scoped_to_their_comarca(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let guarulhos = unit("tjsp-guarulhos").await?;
    let campinas = unit("tjsp-campinas").await?;

    // Tue 08/12/2026 is a verified civil holiday in Guarulhos (extends extrajudicial), whereas statewide TJSP 08/12
    // is Dia da Justiça (court-only) and Campinas 08/12 stays civil_holiday = false until its municipal law is verified.
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("8.26/{}", guarulhos.id), "2026-12-07", 1).await),
        "2026-12-09"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, &format!("8.26/{}", campinas.id), "2026-12-07", 1).await),
        "2026-12-08"
    );
    assert_eq!(
        fatal(&preview_extrajudicial(&app, &w, "8.26", "2026-12-07", 1).await),
        "2026-12-08"
    );

    Ok(())
}

#[laravel::test]
async fn municipal_corrections_and_conservative_flags_are_seeded(_: Application) -> laravel::Result<()> {
    let find = |key: &'static str| async move {
        CalendarEntry::query()
            .filter(CalendarEntry::import_external_id.eq(key) & CalendarEntry::is_current.eq(true))
            .first()
            .await
            .expect("query")
            .unwrap_or_else(|| panic!("seeded entry {key}"))
    };

    // Cotia N. Sra. do Monte Serrat is 09-08 under Lei Municipal nº 1.484/2009 (civil_holiday = true).
    let cotia = find("trt2-2026-cotia-monte-serrat").await;
    assert_eq!(cotia.starts_on.to_string(), "2026-09-08");
    assert!(cotia.is_civil_holiday());
    assert!(cotia.legal_basis.contains("1.484/2009"));

    // Guarujá 06-30, Poá 06-24 and TRF1 2026 Corpus Christi stay Suggested (civil_holiday = false).
    for key in [
        "trt2-2026-guaruja-emancipacao",
        "trt2-2026-poa-sao-joao",
        "trf1-2026-corpus-christi",
    ] {
        let row = find(key).await;
        assert_eq!(row.status, CalendarEntryStatus::Suggested, "{key}");
        assert!(!row.is_civil_holiday(), "{key}");
    }

    // Corpus Christi civil_holiday is true only on verified municipalities, false on unverified ones.
    assert!(find("trt2-2026-guarulhos-corpus-christi").await.is_civil_holiday());
    assert!(!find("trt2-2026-sao-caetano-corpus-christi").await.is_civil_holiday());

    Ok(())
}

#[laravel::test]
async fn forum_level_closure_is_isolated_and_dforsp_2027_stays_suggested(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let torre_sul = unit("trf3-sede-torre-sul").await?;
    let sede = unit("trf3-sede-sp").await?;
    let jfsp = unit("jfsp").await?;
    let jfsp_01 = unit("jfsp-01").await?;

    // #81 I9: Portaria CATRF3R 53/2026 (Mon 02/03/2026) applies ONLY to trf3-sede-torre-sul, never parent or JFSP.
    // Availability Thu 26/02 → pub Fri 27/02: Torre Sul skips 02/03 → 03 (1), Wed 04/03 (2); Sede & JFSP → Tue 03/03 (2).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("4.03/{}", torre_sul.id), "2026-02-26", 2).await),
        "2026-03-04"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("4.03/{}", sede.id), "2026-02-26", 2).await),
        "2026-03-03"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("4.03/{}", jfsp.id), "2026-02-26", 2).await),
        "2026-03-03"
    );

    // DFORSP jfsp-01: Mon 25/01/2027 stays Suggested until Portaria DFORSP 2027 is published, so it does NOT extend.
    // Availability Thu 21/01 → pub Fri 22/01: Mon 25 (1), Tue 26/01 (2) in jfsp-01 (whereas trf3-sede-sp lands on 27/01).
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("4.03/{}", jfsp_01.id), "2027-01-21", 2).await),
        "2027-01-26"
    );
    assert_eq!(
        fatal(&preview_procedural(&app, &w, &format!("4.03/{}", sede.id), "2027-01-21", 2).await),
        "2027-01-27"
    );

    Ok(())
}

#[laravel::test]
async fn yearly_calendar_refresh_notifies_managers_idempotently(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let today: Date = "2027-11-15".parse().expect("valid date");

    // 2028 has no court_calendar_years rows yet, so TJSP, TRF3 and TRT2 are flagged for 2028.
    let first = check_next_year_calendar_coverage(today).await?;
    assert_eq!(first.next_year, 2028);
    assert_eq!(first.notifications_sent, 1);

    // Second run on the same year is idempotent (deduped per firm, user, next_year).
    let second = check_next_year_calendar_coverage(today).await?;
    assert_eq!(second.notifications_sent, 0);

    let rows = db::query!(
        "SELECT user_id, kind, link_url, body FROM in_app_notifications
         WHERE firm_id = {w.firm.id} AND kind = {NEXT_YEAR_MISSING_KIND}"
    )
    .select_as::<(i64, String, Option<String>, String)>()
    .await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, w.admin.id);
    assert_ne!(rows[0].0, w.autonomous.id);
    assert_eq!(rows[0].1, NEXT_YEAR_MISSING_KIND);
    assert_eq!(rows[0].2.as_deref(), Some(CALENDAR_SUGGESTIONS_URL));
    assert!(rows[0].3.contains("2028"));
    assert!(rows[0].3.contains("DFORSP"));

    Ok(())
}
