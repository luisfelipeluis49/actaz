//! The comarca of a deadline created from a publication (#430).
//!
//! Every date starts from availability on Thu 10/12/2026: publication Fri 11/12 (Art. 224 §2º CPC; Lei 11.419/2006,
//! Art. 4º §3º), counting from Mon 14/12 (Art. 224 §3º) in business days (Art. 219), suspended from 20/12 to 20/01
//! (Art. 220). So 14/12 (1), 15 (2), 16 (3), 17 (4), 18 (5), 21/01/2027 (6), 22 (7), and then:
//!   no unit:   25 (8), 26 (9), 27 (10), 28 (11), 29 (12), 01/02 (13), 02/02 (14), 03/02 (15)
//!   São Paulo: 25/01 is the city's anniversary (Art. 216 CPC; Lei Municipal 14.485/2007): 26 (8), 27 (9), 04/02 (15)
//!   Santos:    25 (8), 26/01 is the city's anniversary: 27 (9), 04/02 (15)

use app::models::calendar_entry::{AppliesTo, CalendarScope, EntryFields};
use app::models::{CalendarEntry, CourtUnit, Deadline, DeadlineReview, PublicationDeadline};
use app::support::deadlines::CalendarEntryType;
use laravel::model::{create, update};
use serde_json::Value;

use super::*;

const NO_UNIT: &str = "court_unit_not_chosen";
const EMPTY_UNIT: &str = "court_unit_without_calendar";

async fn unit(external_code: &str) -> laravel::Result<CourtUnit> {
    Ok(CourtUnit::query()
        .filter(CourtUnit::external_code.eq(external_code))
        .first()
        .await?
        .expect("seeded unit"))
}

pub(super) async fn court_ref(external_code: &str) -> laravel::Result<String> {
    Ok(format!("8.26/{}", unit(external_code).await?.id))
}

pub(super) async fn publication_from(w: &World, source_id: &str, organ: &str) -> laravel::Result<Publication> {
    create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: source_id,
        case_number: Some(CASE_NUMBER.to_string()),
        court_unit: Some(organ.to_string()),
        availability_date: date(2026, 12, 10),
        legal_case_id: Some(w.case_a.id),
        match_reason: Some("cnj_number".to_string()),
        status: "matched",
    })
    .await
}

async fn preview(app: &Application, w: &World, court: &str, length: u32) -> Value {
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date=2026-12-10&length={length}&unit=business_days&court_ref={court}",
        w.case_a.id
    );
    let response = app.get(url).acting_as(&w.admin_a).await;
    response.assert_ok();
    response.json()
}

fn has_warning(calculation: &Value, code: &str) -> bool {
    calculation["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .any(|warning| warning["code"] == code)
}

fn skips(calculation: &Value, day: &str) -> bool {
    calculation["trail"]
        .as_array()
        .expect("trail")
        .iter()
        .any(|step| step["date"] == day && step["kind"] == "skipped")
}

#[laravel::test]
async fn each_comarca_gives_its_own_fatal_date(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sao_paulo = court_ref("7066").await?;
    let santos = court_ref("tjsp-santos").await?;

    for (length, none, in_sao_paulo, in_santos) in [
        (8, "2027-01-25", "2027-01-26", "2027-01-25"),
        (9, "2027-01-26", "2027-01-27", "2027-01-27"),
        (15, "2027-02-03", "2027-02-04", "2027-02-04"),
    ] {
        for (court, fatal) in [("8.26", none), (&sao_paulo, in_sao_paulo), (&santos, in_santos)] {
            let calculation = &preview(&app, &w, court, length).await["calculation"];
            assert_eq!(calculation["fatal_date"], fatal, "{court}, {length} days");
            assert_eq!(has_warning(calculation, NO_UNIT), court == "8.26", "{court}");
        }
    }
    assert!(skips(
        &preview(&app, &w, &sao_paulo, 9).await["calculation"],
        "2027-01-25"
    ));
    assert!(skips(&preview(&app, &w, &santos, 9).await["calculation"], "2027-01-26"));

    Ok(())
}

/// The Santos federal subseção (`jfsp-02`) is seeded with no day of its own, so choosing it counts no city holiday.
#[laravel::test]
async fn a_unit_without_its_own_calendar_says_so(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let empty = format!("4.03/{}", unit("jfsp-02").await?.id);

    let calculation = &preview(&app, &w, &empty, 9).await["calculation"];
    assert!(has_warning(calculation, EMPTY_UNIT));
    assert!(!has_warning(calculation, NO_UNIT));

    let santos = court_ref("tjsp-santos").await?;
    let calculation = &preview(&app, &w, &santos, 9).await["calculation"];
    assert!(!has_warning(calculation, EMPTY_UNIT));

    Ok(())
}

/// The São Paulo federal subseção (`jfsp-01`) has its 2026 anniversary on file, but 2027's is only a suggestion. A
/// deadline that ends in 2026 is covered; one that reaches 2027 says that year is not.
#[laravel::test]
async fn a_holiday_of_another_year_does_not_cover_the_calculation(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let sao_paulo = format!("4.03/{}", unit("jfsp-01").await?.id);

    let calculation = &preview(&app, &w, &sao_paulo, 3).await["calculation"];
    assert_eq!(calculation["fatal_date"], "2026-12-16");
    assert!(!has_warning(calculation, EMPTY_UNIT));

    let calculation = &preview(&app, &w, &sao_paulo, 9).await["calculation"];
    let warnings = calculation["warnings"].as_array().expect("warnings");
    let missing = warnings.iter().find(|warning| warning["code"] == EMPTY_UNIT);
    let message = missing.expect("2027 is missing")["message"].as_str().unwrap();
    assert!(message.contains("para 2027:"), "{message}");

    Ok(())
}

/// Entries limited to electronic or physical records are not applied, so they cover nothing.
#[laravel::test]
async fn a_holiday_that_is_not_applied_does_not_cover_the_unit(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let unit = tjrj_unit().await?;
    for year in [2026, 2027] {
        create!(CalendarEntry::factory() {
            firm_id: Some(w.firm_a.id),
            scope: CalendarScope::Unit,
            court_id: Some(unit.court_id),
            court_unit_id: Some(unit.id),
            applies_to: AppliesTo::Electronic,
            starts_on: date(year, 6, 29),
            ends_on: date(year, 6, 29),
        })
        .await?;
    }

    let chosen = &preview(&app, &w, &format!("8.19/{}", unit.id), 9).await["calculation"];
    assert!(has_warning(chosen, EMPTY_UNIT));
    let bare = &preview(&app, &w, "8.19", 9).await["calculation"];
    assert!(!has_warning(bare, NO_UNIT));

    Ok(())
}

/// Counting back from a hearing, a missing holiday makes the date later than the real one: the warning says so.
#[laravel::test]
async fn counting_backwards_the_warning_says_the_date_may_be_late(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=backward_from_event&trigger_date=2027-02-10&length=5&unit=business_days&court_ref=8.26",
        w.case_a.id
    );
    let response = app.get(url).acting_as(&w.admin_a).await;
    let preview: Value = response.json();
    let warning = preview["calculation"]["warnings"]
        .as_array()
        .and_then(|all| all.iter().find(|warning| warning["code"] == NO_UNIT))
        .expect("warning");
    assert!(warning["message"].as_str().unwrap().contains("MAIS TARDE"));

    Ok(())
}

/// Files a deadline of `length` business days from the publication, choosing `court` when given.
pub(super) async fn file(
    app: &Application,
    w: &World,
    publication: &Publication,
    length: u32,
    court: Option<&str>,
) -> Deadline {
    let mut form = deadline_form();
    form.retain(|(key, _)| *key != "length");
    form.push(("length", length.to_string()));
    if let Some(court) = court {
        form.push(("court_ref", court.to_string()));
    }
    app.post(format!("{}/prazos", path(publication)))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::publication_id.eq(publication.id))
        .first()
        .await
        .expect("query")
        .expect("link");
    Deadline::find_or_fail(link.deadline_id).await.expect("deadline")
}

#[laravel::test]
async fn saving_keeps_the_chosen_unit_and_never_adds_one(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let santos = court_ref("tjsp-santos").await?;

    let first = publication_from(&w, "900000101", "Comarca de Santos").await?;
    let chosen = file(&app, &w, &first, 9, Some(&santos)).await;
    assert_eq!(chosen.court_ref.as_deref(), Some(santos.as_str()));
    assert_eq!(chosen.fatal_deadline, date(2027, 1, 27));
    assert!(!has_warning(&chosen.calculation.expect("trace"), NO_UNIT));

    // The organ names a unit, but the lawyer left the field empty: the server does not fill it in.
    let second = publication_from(&w, "900000102", "Comarca de Santos").await?;
    let empty = file(&app, &w, &second, 9, None).await;
    assert_eq!(empty.court_ref.as_deref(), Some("8.26"));
    assert_eq!(empty.fatal_deadline, date(2027, 1, 26));
    assert!(has_warning(&empty.calculation.expect("trace"), NO_UNIT));

    Ok(())
}

pub(super) async fn court_units(app: &Application, w: &World, publication: &Publication) -> Value {
    let page = app.get(path(publication)).acting_as(&w.admin_a).await;
    page.assert_ok().assert_inertia().page().props["court_units"].clone()
}

#[laravel::test]
async fn only_the_exact_name_of_one_unit_fills_it_in(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let santos = court_ref("tjsp-santos").await?;

    let exact = publication_from(&w, "900000103", "  COMARCA DE  SANTOS ").await?;
    let units = court_units(&app, &w, &exact).await;
    assert_eq!(units["court"], "8.26");
    assert_eq!(units["suggested"]["code"], santos.as_str());
    let offered = units["units"].as_array().expect("units");
    assert!(
        offered
            .iter()
            .all(|unit| unit["code"].as_str().unwrap().starts_with("8.26/"))
    );

    // Partial names, and the case number's origin code (0100), say nothing about the unit.
    for (source_id, organ) in [("900000104", "1ª Vara Cível de Santos"), ("900000105", "Santos")] {
        let publication = publication_from(&w, source_id, organ).await?;
        assert!(
            court_units(&app, &w, &publication).await["suggested"].is_null(),
            "{organ}"
        );
    }

    // A second unit with the same name, as the TJSP import may create beside a seeded one: ambiguous.
    let seeded = unit("tjsp-santos").await?;
    create!(CourtUnit {
        court_id: seeded.court_id,
        kind: "comarca".to_string(),
        name: seeded.name.clone(),
    })
    .await?;
    assert!(court_units(&app, &w, &exact).await["suggested"].is_null());

    Ok(())
}

/// The comarca of the case fills the field in, but not for an organ of the tribunal, which sits elsewhere (#519).
#[laravel::test]
async fn the_comarca_of_the_case_fills_it_in_for_the_first_instance(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut case = w.case_a.clone();
    update!(case {
        district: Some("Santos".to_string())
    })
    .await?;
    let santos = court_ref("tjsp-santos").await?;
    for (source_id, organ, filled) in [
        ("900000107", "1ª Vara Cível", true),
        ("900000108", "3ª Câmara", false),
        ("900000109", "Turma Recursal do Juizado Especial Cível", false),
        ("900000110", "Secretaria Judiciária", false),
    ] {
        let publication = publication_from(&w, source_id, organ).await?;
        let suggested = court_units(&app, &w, &publication).await["suggested"].clone();
        assert_eq!(suggested["code"] == santos.as_str(), filled, "{organ}");
        assert!(suggested["organ"].is_null());
    }
    Ok(())
}

#[laravel::test]
async fn a_unit_of_another_court_is_rejected(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let publication = publication_from(&w, "900000106", "Comarca de Santos").await?;
    let labour = unit("trt2-santos").await?.id;
    let mut inactive = unit("tjsp-santos").await?;
    update!(inactive { active: false }).await?;

    for court in [
        format!("8.26/{labour}"),
        format!("5.02/{labour}"),
        format!("8.26/{}", inactive.id),
        "8.26/999999".to_string(),
        "comarca".to_string(),
    ] {
        let mut form = deadline_form();
        form.push(("court_ref", court.clone()));
        app.post(format!("{}/prazos", path(&publication)))
            .acting_as(&w.admin_a)
            .form(form)
            .await
            .assert_invalid_messages(&[("court_ref", "tribunal deste processo")]);
    }
    assert_eq!(Deadline::query().count().await?, 0);

    Ok(())
}

/// A unit holiday of one firm, in both years of the window, on TJRJ (8.19), which has no global unit calendar.
async fn firm_unit_holidays(firm_id: i64, unit: &CourtUnit) -> laravel::Result<()> {
    for day in [date(2026, 6, 29), date(2027, 1, 20)] {
        create!(CalendarEntry::factory() {
            firm_id: Some(firm_id),
            scope: CalendarScope::Unit,
            court_id: Some(unit.court_id),
            court_unit_id: Some(unit.id),
            starts_on: day,
            ends_on: day,
        })
        .await?;
    }
    Ok(())
}

async fn tjrj_unit() -> laravel::Result<CourtUnit> {
    let tjrj = app::models::Court::query()
        .filter(app::models::Court::segment.eq(8) & app::models::Court::tribunal_code.eq(19))
        .first()
        .await?
        .expect("seeded TJRJ");
    create!(CourtUnit {
        court_id: tjrj.id,
        kind: "comarca".to_string(),
        name: "Comarca de Exemplo".to_string(),
    })
    .await
}

#[laravel::test]
async fn another_firms_data_is_never_seen(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut form = deadline_form();
    form.push(("court_ref", court_ref("tjsp-santos").await?));
    app.post(format!("{}/prazos", path(&w.publication_b)))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_not_found();
    app.get(path(&w.publication_b))
        .acting_as(&w.admin_a)
        .await
        .assert_not_found();

    let unit = tjrj_unit().await?;
    let chosen = format!("8.19/{}", unit.id);
    firm_unit_holidays(w.case_b.firm_id, &unit).await?;
    let ours = &preview(&app, &w, "8.19", 9).await["calculation"];
    assert!(!has_warning(ours, NO_UNIT), "another firm's unit calendar");
    assert!(has_warning(
        &preview(&app, &w, &chosen, 9).await["calculation"],
        EMPTY_UNIT
    ));

    firm_unit_holidays(w.firm_a.id, &unit).await?;
    assert!(has_warning(&preview(&app, &w, "8.19", 9).await["calculation"], NO_UNIT));
    assert!(!has_warning(
        &preview(&app, &w, &chosen, 9).await["calculation"],
        EMPTY_UNIT
    ));

    Ok(())
}

#[laravel::test]
async fn a_sealed_case_stays_closed_outside_its_allow_list(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let publication = publication_from(&w, "900000107", "Comarca de Santos").await?;
    let outsider = create!(User::factory() { email: "associado@gammarogoncalves.com.br" }).await?;
    let lawyer = app::models::Profile::query()
        .filter(app::models::Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .expect("seeded profile");
    create!(FirmUser {
        firm_id: w.firm_a.id,
        user_id: outsider.id,
        profile_id: lawyer.id,
        active: true,
    })
    .await?;
    let mut sealed = w.case_a.clone();
    sealed.seal(w.admin_a.id).await?;

    app.get(path(&publication))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.post(format!("{}/prazos", path(&publication)))
        .acting_as(&outsider)
        .form(deadline_form())
        .await
        .assert_not_found();
    // The people on the allow-list get the same suggestion as on any case.
    let units = court_units(&app, &w, &publication).await;
    assert_eq!(units["suggested"]["code"], court_ref("tjsp-santos").await?.as_str());

    Ok(())
}

/// A firm closure of the Santos comarca on 27/01/2027, the ninth day.
async fn santos_closure(w: &World) -> laravel::Result<CalendarEntry> {
    let santos = unit("tjsp-santos").await?;
    let day = date(2027, 1, 27);
    CalendarEntry::create_for_firm(
        w.firm_a.id,
        &w.admin_a,
        EntryFields {
            scope: CalendarScope::Unit,
            segment: None,
            court_id: Some(santos.court_id),
            court_unit_id: Some(santos.id),
            applies_to: AppliesTo::All,
            entry_type: CalendarEntryType::Holiday,
            starts_on: day,
            ends_on: day,
            starts_at: None,
            ends_at: None,
            title: "Feriado de teste".to_string(),
            legal_basis: "Ato de teste".to_string(),
            source_url: None,
            civil_holiday: false,
        },
    )
    .await
}

async fn pending_reviews(deadline: &Deadline) -> laravel::Result<Vec<DeadlineReview>> {
    DeadlineReview::query()
        .filter(DeadlineReview::deadline_id.eq(deadline.id) & DeadlineReview::status.eq("pending"))
        .get()
        .await
}

/// With the unit, its new holiday proposes a later date and its revocation withdraws it. Without a unit neither
/// touches the deadline, whose stored trace keeps the warning.
#[laravel::test]
async fn a_calendar_change_reaches_only_the_deadline_with_that_unit(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let santos = court_ref("tjsp-santos").await?;
    let first = publication_from(&w, "900000108", "Comarca de Santos").await?;
    let with_unit = file(&app, &w, &first, 9, Some(&santos)).await;
    let second = publication_from(&w, "900000109", "Comarca de Santos").await?;
    let without = file(&app, &w, &second, 9, None).await;

    let closure = santos_closure(&w).await?;

    let proposals = pending_reviews(&with_unit).await?;
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].proposed_fatal_deadline, date(2027, 1, 28));
    assert!(pending_reviews(&without).await?.is_empty());

    closure.revoke(&w.admin_a, "Ato revogado".to_string()).await?;

    assert!(pending_reviews(&with_unit).await?.is_empty());
    assert!(pending_reviews(&without).await?.is_empty());
    let stored = Deadline::find_or_fail(without.id).await?;
    assert_eq!(stored.fatal_deadline, date(2027, 1, 26));
    assert!(has_warning(&stored.calculation.expect("trace"), NO_UNIT));

    Ok(())
}
