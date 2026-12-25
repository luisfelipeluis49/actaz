//! Which place an act belongs to (#519): the organ that did it, and not only the comarca of the case. The dates are the
//! ones of [`super::courts`]: published Thu 21/01/2027, five days, Tue 26/01, or Wed 27/01 with the holiday of Santos.

use laravel::model::update;
use laravel::testing::TestResponse;

use super::courts::{AT_THE_SEAT, IN_SANTOS, from_publication, newest, publication};
use super::*;

/// In the first instance in Santos, as the case says.
async fn in_santos(w: &World) -> laravel::Result<()> {
    let mut case = w.criminal.clone();
    update!(case {
        district: Some("Santos".to_string()),
        instance: Some("first".to_string())
    })
    .await
}

/// A deadline of five days from an act of `organ`, available on Wed 20/01/2027, counted with `court_ref`.
async fn from_act(app: &Application, w: &World, organ: &str, court_ref: Option<&str>) -> laravel::Result<Deadline> {
    let page = publication(w, "TJSP", organ, date(2027, 1, 20)).await?;
    let mut form = from_publication("5");
    if let Some(code) = court_ref {
        form.push(("court_ref", code.to_string()));
    }
    app.post(format!("{page}/prazos"))
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to(&page);
    newest().await
}

async fn case_page(app: &Application, w: &World) -> TestResponse {
    let page = format!("/erp/juridico/cases/{}", w.criminal.id);
    app.get(page).acting_as(&w.admin).await
}

/// The câmara sits in São Paulo, so Tue 26/01 is right and Wed 27/01 would be too late.
#[laravel::test]
async fn an_act_of_a_camara_is_not_listed_with_the_date_of_the_comarca(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    in_santos(&w).await?;
    for organ in [
        "3ª Câmara de Direito Criminal",
        "1ª Vara Criminal da Comarca de São Paulo",
    ] {
        let deadline = from_act(&app, &w, organ, None).await?;
        assert_eq!(deadline.fatal_deadline, date(2027, 1, 26));
        case_page(&app, &w)
            .await
            .assert_inertia()
            .has_count("calendar_place.counted_elsewhere", 0);
    }
    Ok(())
}

/// The other way round the stored date is too late, and the list must not hide it.
#[laravel::test]
async fn an_act_of_a_camara_counted_with_the_comarca_shows_the_earlier_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    in_santos(&w).await?;
    let santos = unit_code("tjsp-santos").await?;
    let deadline = from_act(&app, &w, "3ª Câmara de Direito Criminal", Some(&santos)).await?;
    assert_eq!(deadline.fatal_deadline, date(2027, 1, 27));
    case_page(&app, &w)
        .await
        .assert_inertia()
        .has_count("calendar_place.counted_elsewhere", 1)
        .equals("calendar_place.counted_elsewhere.0.id", deadline.id)
        .equals("calendar_place.counted_elsewhere.0.fatal_date", AT_THE_SEAT)
        .equals("calendar_place.counted_elsewhere.0.act_place", "tribunal");

    // The link of that row opens the correction with the tribunal, and not with the comarca of the case.
    let edit = format!("/erp/juridico/prazos/{}/correcao?calendario=tribunal", deadline.id);
    app.get(edit)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("facts.court_ref", "8.26");
    Ok(())
}

/// A carta precatória: the act of a vara of São Paulo, counted with São Paulo, in a case of Santos. Four days from Thu
/// 21/01/2027 end on Mon 25/01, a holiday there, so Tue 26/01 is right and the date of Santos would be another one.
#[laravel::test]
async fn an_act_counted_with_its_own_comarca_is_not_listed(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    in_santos(&w).await?;
    let sao_paulo = unit_code("7066").await?;
    let organ = "1ª Vara Criminal da Comarca de São Paulo";
    let page = publication(&w, "TJSP", organ, date(2027, 1, 20)).await?;
    let mut form = from_publication("4");
    form.push(("court_ref", sao_paulo));
    app.post(format!("{page}/prazos"))
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to(&page);
    assert_eq!(newest().await?.fatal_deadline, date(2027, 1, 26));
    case_page(&app, &w)
        .await
        .assert_inertia()
        .has_count("calendar_place.counted_elsewhere", 0);
    Ok(())
}

#[laravel::test]
async fn an_act_of_the_vara_of_the_case_shows_both_dates(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    in_santos(&w).await?;
    from_act(&app, &w, "1ª Vara Criminal", None).await?;
    case_page(&app, &w)
        .await
        .assert_inertia()
        .has_count("calendar_place.counted_elsewhere", 1)
        .equals("calendar_place.counted_elsewhere.0.fatal_deadline", AT_THE_SEAT)
        .equals("calendar_place.counted_elsewhere.0.fatal_date", IN_SANTOS)
        .equals("calendar_place.counted_elsewhere.0.act_place", "case");
    Ok(())
}

/// Nobody knows which organ it was: the page asks for it and offers no later date.
#[laravel::test]
async fn a_deadline_without_a_source_shows_no_later_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = and(facts(&w.criminal, "2027-01-21", CRIMINAL), "length", "5");
    save(&app, &w.admin, form).await?;
    in_santos(&w).await?;
    case_page(&app, &w)
        .await
        .assert_inertia()
        .has_count("calendar_place.counted_elsewhere", 1)
        .equals("calendar_place.counted_elsewhere.0.fatal_deadline", AT_THE_SEAT)
        .equals("calendar_place.counted_elsewhere.0.fatal_date", Value::Null)
        .equals("calendar_place.counted_elsewhere.0.act_place", "unknown");
    Ok(())
}
