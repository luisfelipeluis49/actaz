use super::support::{World, codes, day, fatal, hearing, only_deadline, preset_form, preview, world};
use app::models::{CalendarEntry, Court};
use laravel::testing::prelude::*;
use laravel::time::civil::date;

async fn assert_stf_july_and_january_vacations(app: &Application, w: &World) {
    // "DJ do dia" Tue 29/06/2027 at the STF, 5 days: Wed 30/06 (1), Thu 01/07 (2); 02–31/07 férias (RISTF arts. 78
    // and 105, seeded from the Regiment: the 2027 act is not out); Mon 02/08 (3), 03 (4), Wed 04/08/2027 (5).
    let july = preview(
        app,
        w,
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
        app,
        w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-06-30&length=5",
    )
    .await;
    assert_eq!(fatal(&july_2026), "2026-08-06");

    // Published Fri 18/12/2026, 5 days: recess 20/12–06/01, férias 07–31/01 (Art. 220 CPC to 20/01 as well);
    // Mon 01/02 (1), 02 (2), 03 (3), 04 (4), Fri 05/02/2027 (5).
    let january = preview(
        app,
        w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-12-18&length=5",
    )
    .await;
    assert_eq!(fatal(&january), "2027-02-05");
}

async fn assert_stf_holy_week_closures(app: &Application, w: &World) {
    // 2026 STF closures (Portaria GDG 189/2025): published Tue 31/03/2026, 3 days: 01–03/04 Semana Santa skipped;
    // Mon 06 (1), Tue 07 (2), Wed 08/04/2026 (3). The national calendar alone gives Fri 03/04/2026.
    let easter = preview(
        app,
        w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2026-03-31&length=3",
    )
    .await;
    assert_eq!(fatal(&easter), "2026-04-08");

    // 2027 at the STF: no act yet, but Lei 5.010/1966 Art. 62 applies by code since rule 2026-12-04.7 (H4).
    // Published Tue 23/03/2027, 3 days: Wed 24–Fri 26 (Art. 62 II, Semana Santa) skipped; Mon 29 (1), Tue 30 (2),
    // Wed 31/03/2027 (3).
    let holy_week = preview(
        app,
        w,
        "court_ref=1.00&trigger_kind=publication&trigger_date=2027-03-23&length=3",
    )
    .await;
    assert_eq!(fatal(&holy_week), "2027-03-31");
}

async fn assert_h2_and_no_seeded_art_62_suggestions(app: &Application, w: &World) -> laravel::Result<()> {
    // Gemini's H2, against the seeds: published Tue 09/03/2027, 15 days → 10–12 (3), 15–19 (8), 22–23 (10), 24–26
    // skipped, 29–31 (13), 01/04 (14), Fri 02/04/2027 (15).
    let h2 = preview(
        app,
        w,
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
async fn stf_seeds_suspend_deadlines_in_july_and_january(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    assert_stf_july_and_january_vacations(&app, &w).await;
    assert_stf_holy_week_closures(&app, &w).await;
    assert_h2_and_no_seeded_art_62_suggestions(&app, &w).await?;
    Ok(())
}

#[laravel::test]
async fn stf_portal_triggers_need_the_personal_intimation_prerogative(app: Application) -> laravel::Result<()> {
    let w = world().await?;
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
    let w = world().await?;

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
    let w = world().await?;
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_477_caput", "Perito: protocolo do laudo"))
        .await
        .assert_redirect();
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.fatal_deadline, date(2027, 2, 18));

    close_tjsp_on_2027_03_01(&app, &w).await?;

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

/// The window of a backward deadline runs from the fatal date to the hearing. A TJSP closure on Mon 01/03/2027
/// inside it: 17, 16, 15 (3), 12–08 (8), 05, 04, 03, 02 (12); 01/03 skipped; Feb 26–22 (17), 19 (18), 18 (19),
/// Wed 17/02/2027 (20). Earlier, so a review must be proposed (never applied silently).
async fn close_tjsp_on_2027_03_01(app: &Application, w: &World) -> laravel::Result<()> {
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
    Ok(())
}
