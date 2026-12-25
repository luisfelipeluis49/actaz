//! A case that is not in its comarca (#519): nobody is asked for one, and an answer counts for nothing. Published Thu
//! 21/01/2027, five days: Tue 26/01 at the seat of the tribunal, Wed 27/01 in Santos.

use laravel::model::update;

use super::courts::{AT_THE_SEAT, IN_SANTOS, answer, choose, five_days};
use super::*;

async fn on_appeal(w: &World) -> laravel::Result<LegalCase> {
    let mut case = w.criminal.clone();
    update!(case {
        district: Some("Santos".to_string()),
        instance: Some("second".to_string()),
        phase: Some("appeal".to_string())
    })
    .await?;
    Ok(case)
}

fn five_days_form(w: &World) -> Form {
    and(facts(&w.criminal, "2027-01-21", CRIMINAL), "length", "5")
}

#[laravel::test]
async fn an_answer_about_the_comarca_does_not_count(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    on_appeal(&w).await?;
    let santos = unit_code("tjsp-santos").await?;
    let asked = and(five_days_form(&w), "case_place", &santos);
    assert_eq!(preview(&app, &w.admin, &asked).await["fatal_date"], AT_THE_SEAT);
    let stored = save(&app, &w.admin, asked).await?;
    assert_eq!(stored.fatal_deadline, date(2027, 1, 26));
    assert_eq!(answer(&w).await?, None);

    // Another court chosen for this one deadline is still possible.
    let elsewhere = and(five_days_form(&w), "court_ref", &santos);
    assert_eq!(preview(&app, &w.admin, &elsewhere).await["fatal_date"], IN_SANTOS);
    Ok(())
}

/// An answer that is on the case already, from the time before the appeal.
#[laravel::test]
async fn an_older_answer_does_not_count_either(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = on_appeal(&w).await?;
    update!(case {
        calendar_ref: Some(unit_code("tjsp-santos").await?)
    })
    .await?;
    assert_eq!(five_days(&app, &w).await, AT_THE_SEAT);
    Ok(())
}

#[laravel::test]
async fn the_case_page_does_not_ask(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    on_appeal(&w).await?;
    let santos = unit_code("tjsp-santos").await?;
    choose(&app, &w, &santos).await.assert_invalid(&["case_place"]);
    assert_eq!(answer(&w).await?, None);
    let page = format!("/erp/juridico/cases/{}", w.criminal.id);
    app.get(&page)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("calendar_place.asks_place", false)
        .equals("calendar_place.in_comarca", false)
        .equals("calendar_place.name", Value::Null);
    Ok(())
}
