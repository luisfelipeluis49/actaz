//! Which court holds a criminal deadline (#519). A city or state holiday of the wrong court gives a date that is too
//! late, so each test shows both dates.
//!
//! - Published Thu 21/01/2027, five days, 22 to Tue 26/01. That day is a holiday in Santos: Wed 27/01 there only.
//! - Published Wed 07/07/2027, two days, 08 and Fri 09/07. That day is a holiday in the state of São Paulo: Mon 12/07 at
//!   the TJSP, but not at the STJ in Brasília.

use app::models::ActivityLog;
use laravel::model::update;

use super::*;

pub(super) const IN_SANTOS: &str = "2027-01-27";
pub(super) const AT_THE_SEAT: &str = "2027-01-26";

pub(super) async fn five_days(app: &Application, w: &World) -> Value {
    let form = and(facts(&w.criminal, "2027-01-21", CRIMINAL), "length", "5");
    preview(app, &w.admin, &form).await["fatal_date"].clone()
}

/// In the first instance in Santos, whatever the test did to the case before.
pub(super) async fn answered_santos(w: &World) -> laravel::Result<()> {
    let mut case = w.criminal.clone();
    update!(case {
        district: Some("Santos".to_string()),
        state: Some("SP".to_string()),
        court: Some("TJSP".to_string()),
        instance: Some("first".to_string()),
        phase: Some("knowledge".to_string()),
        court_unit: Some("1ª Vara Criminal".to_string()),
        calendar_ref: Some(unit_code("tjsp-santos").await?)
    })
    .await
}

pub(super) type Change = (&'static str, &'static str);

/// Saves the case form with one field changed.
pub(super) async fn save_case(app: &Application, w: &World, change: Change) {
    let page = format!("/erp/juridico/cases/{}", w.criminal.id);
    let fields = [
        ("title", "Processo penal"),
        ("case_type", "judicial"),
        ("status", "active"),
        ("case_number", NUMBER),
        ("practice_area", "direito-penal"),
        ("district", "Santos"),
        ("state", "SP"),
        ("court", "TJSP"),
        ("instance", "first"),
        ("phase", "knowledge"),
        ("court_unit", "1ª Vara Criminal"),
    ];
    let mut form: Form = fields.map(|(name, value)| (name, value.to_string())).to_vec();
    form = and(form, change.0, change.1);
    app.put(&page)
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to(&page);
}

pub(super) async fn answer(w: &World) -> laravel::Result<Option<String>> {
    Ok(LegalCase::find_or_fail(w.criminal.id).await?.calendar_ref)
}

/// The answer was Santos, and then the case went up on appeal: the câmara sits in São Paulo.
#[laravel::test]
async fn an_appeal_leaves_the_comarca(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    answered_santos(&w).await?;
    assert_eq!(five_days(&app, &w).await, IN_SANTOS);
    save_case(&app, &w, ("phase", "appeal")).await;
    assert_eq!(answer(&w).await?, None);
    assert_eq!(five_days(&app, &w).await, AT_THE_SEAT);
    Ok(())
}

#[laravel::test]
async fn every_move_forgets_the_answer(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for still_there in [
        ("title", "Outro título"),
        ("phase", "enforcement"),
        ("court_unit", "2ª Vara Criminal"),
    ] {
        answered_santos(&w).await?;
        save_case(&app, &w, still_there).await;
        assert!(answer(&w).await?.is_some(), "{still_there:?}");
    }
    for moved in [
        ("instance", "second"),
        ("phase", "appeal"),
        ("court_unit", "3ª Câmara de Direito Criminal"),
        ("district", "Campinas"),
        ("state", "RJ"),
        ("court", "STJ"),
        ("case_number", "0004321-65.2026.8.19.0001"),
    ] {
        answered_santos(&w).await?;
        save_case(&app, &w, moved).await;
        assert_eq!(answer(&w).await?, None, "{moved:?}");
    }
    Ok(())
}

/// The number of a case stays the one of the TJSP when it goes to the STJ (Res. CNJ 65/2008).
#[laravel::test]
async fn at_the_stj_the_holidays_of_the_state_do_not_count(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = and(facts(&w.criminal, "2027-07-07", CRIMINAL), "length", "2");
    assert_eq!(preview(&app, &w.admin, &form).await["fatal_date"], "2027-07-12");
    let mut case = w.criminal.clone();
    for (court, instance) in [
        ("STJ", None),
        ("STJ - 5ª Turma", Some("superior")),
        ("Superior Tribunal de Justiça", Some("superior")),
        // Which superior court it is nobody wrote: no court is better than the wrong one.
        ("TJSP", Some("superior")),
    ] {
        update!(case {
            court: Some(court.to_string()),
            instance: instance.map(ToString::to_string)
        })
        .await?;
        assert_eq!(
            preview(&app, &w.admin, &form).await["fatal_date"],
            "2027-07-09",
            "{court}"
        );
    }
    Ok(())
}

pub(super) async fn publication(
    w: &World,
    tribunal: &str,
    organ: &str,
    available: laravel::time::civil::Date,
) -> laravel::Result<String> {
    let publication = create!(Publication::factory() {
        firm_id: w.firm.id,
        source_id: format!("{tribunal}-{organ}"),
        case_number: Some(NUMBER.to_string()),
        tribunal: tribunal.to_string(),
        court_unit: Some(organ.to_string()),
        availability_date: available,
        legal_case_id: Some(w.criminal.id),
        status: "matched",
    })
    .await?;
    Ok(format!("/erp/juridico/publicacoes/{}", publication.id))
}

pub(super) fn from_publication(days: &str) -> Form {
    [
        ("title", "Manifestação"),
        ("kind", "criminal"),
        ("length", days),
        ("unit", "days"),
        ("soft_offset_days", "1"),
    ]
    .map(|(name, value)| (name, value.to_string()))
    .to_vec()
}

pub(super) async fn newest() -> laravel::Result<Deadline> {
    Ok(Deadline::query()
        .order_by(Deadline::id.desc())
        .first()
        .await?
        .expect("deadline"))
}

/// Available Tue 06/07/2027, so published on Wed 07/07.
#[laravel::test]
async fn a_publication_of_the_stj_counts_at_the_stj(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for (tribunal, fatal) in [("TJSP", date(2027, 7, 12)), ("STJ", date(2027, 7, 9))] {
        let page = publication(&w, tribunal, "5ª Turma", date(2027, 7, 6)).await?;
        app.post(format!("{page}/prazos"))
            .acting_as(&w.admin)
            .form(from_publication("2"))
            .await
            .assert_redirect_to(&page);
        assert_eq!(newest().await?.fatal_deadline, fatal, "{tribunal}");
    }
    Ok(())
}

/// Available Mon 14/12/2026, ten days: the suspension changes the date, so the form has to say whether it applies.
#[laravel::test]
async fn a_publication_asks_about_the_suspension(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let page = publication(&w, "TJSP", "1ª Vara Criminal", date(2026, 12, 14)).await?;
    app.post(format!("{page}/prazos"))
        .acting_as(&w.admin)
        .form(from_publication("10"))
        .await
        .assert_invalid_messages(&[("recess_rule", "Art. 798-A do CPP")]);
    assert_eq!(Deadline::query().count().await?, 0);
    Ok(())
}

/// Published Mon 14/12/2026 after a correction of a deadline of February: the question comes with the new facts.
#[laravel::test]
async fn a_correction_asks_about_the_suspension(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = save(&app, &w.admin, facts(&w.criminal, "2027-02-01", CRIMINAL)).await?;
    let mut form = facts(&w.criminal, "2026-12-14", CRIMINAL);
    form.push(("seen_revision", deadline.revision()));
    form.push(("confirmed_fatal_deadline", "2026-12-24".to_string()));
    form.push(("reason", "A data da publicação estava errada.".to_string()));
    app.put(format!("/erp/juridico/prazos/{}/correcao", deadline.id))
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_invalid_messages(&[("recess_rule", "Art. 798-A do CPP")]);
    let same = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(same.fatal_deadline, date(2027, 2, 11));
    Ok(())
}

/// The comarca chosen on the case page rules the next deadlines; the open ones stay as they are and are listed.
#[laravel::test]
async fn the_case_page_shows_and_changes_the_calendar(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let santos = unit_code("tjsp-santos").await?;
    let page = format!("/erp/juridico/cases/{}", w.criminal.id);
    let act = publication(&w, "TJSP", "1ª Vara Criminal", date(2027, 1, 20)).await?;
    app.post(format!("{act}/prazos"))
        .acting_as(&w.admin)
        .form(from_publication("5"))
        .await
        .assert_redirect_to(&act);
    let deadline = newest().await?;
    app.get(&page)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("calendar_place.asks_place", true)
        .equals("calendar_place.answered", false)
        .has_count("calendar_place.counted_elsewhere", 0);

    choose(&app, &w, &santos).await.assert_redirect_to(&page);
    app.get(&page)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("calendar_place.answered", true)
        .equals("calendar_place.code", santos.as_str())
        .has_count("calendar_place.counted_elsewhere", 1)
        .equals("calendar_place.counted_elsewhere.0.id", deadline.id)
        .equals("calendar_place.counted_elsewhere.0.fatal_deadline", AT_THE_SEAT)
        .equals("calendar_place.counted_elsewhere.0.fatal_date", IN_SANTOS);
    let same = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(same.fatal_deadline, date(2027, 1, 26), "nothing changes alone");
    assert_correction_uses_the_case(&app, &w, &deadline).await;

    choose(&app, &w, "").await.assert_redirect_to(&page);
    assert_eq!(answer(&w).await?, None);
    let logged = ActivityLog::query().filter(ActivityLog::action.eq("legal_case.calendar_chosen"));
    assert_eq!(logged.count().await?, 2);
    Ok(())
}

pub(super) async fn choose(app: &Application, w: &World, place: &str) -> laravel::testing::TestResponse {
    app.put(format!("/erp/juridico/cases/{}/calendario", w.criminal.id))
        .acting_as(&w.admin)
        .form([("case_place", place)])
        .await
}

/// The link of that list opens the correction with the calendar the case has now.
async fn assert_correction_uses_the_case(app: &Application, w: &World, deadline: &Deadline) {
    let edit = format!("/erp/juridico/prazos/{}/correcao", deadline.id);
    let page = app.get(format!("{edit}?calendario=processo")).acting_as(&w.admin).await;
    page.assert_inertia()
        .satisfies("facts.court_ref", |court: Value| court.is_null());
}

#[laravel::test]
async fn only_who_edits_the_case_changes_its_calendar(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let santos = unit_code("tjsp-santos").await?;
    let url = format!("/erp/juridico/cases/{}/calendario", w.criminal.id);
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    let form = [("case_place", santos.as_str())];
    app.put(&url).acting_as(&reader).form(form).await.assert_forbidden();

    let elsewhere = Firm::factory().create().await?;
    let stranger = member_with_permissions(&elsewhere, &["law.cases.view", "law.cases.manage"]).await?;
    app.put(&url).acting_as(&stranger).form(form).await.assert_not_found();

    choose(&app, &w, "5.02").await.assert_invalid(&["case_place"]);
    assert_eq!(answer(&w).await?, None);
    Ok(())
}

/// The form hides the question when the person picks another court for this one deadline.
#[laravel::test]
async fn a_hidden_answer_is_not_kept(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = and(
        facts(&w.criminal, "2027-03-01", CRIMINAL),
        "case_place",
        &unit_code("tjsp-santos").await?,
    );
    save(&app, &w.admin, and(form.clone(), "court_ref", "4.03")).await?;
    assert_eq!(answer(&w).await?, None);
    save(&app, &w.admin, form).await?;
    assert_eq!(answer(&w).await?, Some(unit_code("tjsp-santos").await?));
    Ok(())
}
