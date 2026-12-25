//! The comarca of a recalculation from a publication review (#430). Same rules as the creation form: only units of
//! the deadline's court, and a warning while none is chosen.
//!
//! 15 business days from availability on Thu 10/12/2026 (Arts. 219, 220, 224 §§2º-3º CPC): 03/02/2027 with no unit;
//! 04/02/2027 in the Comarca de Santos, closed on 26/01 for the city's anniversary (Art. 216 CPC).

use app::models::CourtUnit;

use super::*;

const NO_UNIT: &str = "court_unit_not_chosen";

async fn unit_id(external_code: &str) -> laravel::Result<i64> {
    Ok(CourtUnit::query()
        .filter(CourtUnit::external_code.eq(external_code))
        .first()
        .await?
        .expect("seeded unit")
        .id)
}

async fn santos() -> laravel::Result<String> {
    Ok(format!("8.26/{}", unit_id("tjsp-santos").await?))
}

async fn flagged(w: &World) -> laravel::Result<PublicationReview> {
    import(w.firm_a.id, vec![changed()]).await?;
    pending(w.deadline.id).await
}

async fn preview(app: &Application, w: &World, review: &PublicationReview, query: &str) -> Value {
    let url = format!("{}/calculo?trigger_date=2026-12-10{query}", review_path(review));
    let response = app.get(url).acting_as(&w.admin_a).await;
    response.assert_ok();
    response.json()
}

fn assert_dated(preview: &Value, fatal: &str, warned: bool) {
    assert_eq!(preview["calculation"]["fatal_date"], fatal);
    let warnings = preview["calculation"]["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.iter().any(|warning| warning["code"] == NO_UNIT), warned);
}

async fn recalculate(
    app: &Application,
    w: &World,
    review: &PublicationReview,
    fatal: &str,
    court: Option<&str>,
) -> laravel::Result<()> {
    let mut form = vec![
        ("decision", "recalculate".to_string()),
        ("trigger_date", "2026-12-10".to_string()),
        ("confirmed_fatal_deadline", fatal.to_string()),
        ("seen_revision", shown_revision(review).await?),
    ];
    if let Some(court) = court {
        form.push(("court_ref", court.to_string()));
    }
    app.post(decision_path(review))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_stored(w: &World, fatal: Date, court: &str) -> laravel::Result<()> {
    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(deadline.fatal_deadline, fatal);
    assert_eq!(deadline.court_ref.as_deref(), Some(court));
    Ok(())
}

#[laravel::test]
async fn a_recalculation_can_add_the_unit_of_the_deadlines_court(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let review = flagged(&w).await?;
    let santos = santos().await?;

    let page = app.get(review_path(&review)).acting_as(&w.admin_a).await;
    let props = page.assert_ok().assert_inertia().page().props.clone();
    assert_eq!(props["court_units"]["court"], "8.26");
    assert_eq!(props["deadline"]["court_ref"], "8.26");

    assert_dated(&preview(&app, &w, &review, "").await, "2027-02-03", true);
    let chosen = format!("&court_ref={santos}");
    assert_dated(&preview(&app, &w, &review, &chosen).await, "2027-02-04", false);

    let labour = format!("8.26/{}", unit_id("trt2-santos").await?);
    let revision = shown_revision(&review).await?;
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "recalculate"),
            ("seen_revision", revision.as_str()),
            ("trigger_date", "2026-12-10"),
            ("confirmed_fatal_deadline", "2027-02-03"),
            ("court_ref", labour.as_str()),
        ])
        .await
        .assert_invalid_messages(&[("court_ref", "tribunal deste prazo")]);

    recalculate(&app, &w, &review, "2027-02-04", Some(&santos)).await?;
    assert_stored(&w, date(2027, 2, 4), &santos).await
}

#[laravel::test]
async fn a_recalculation_keeps_the_saved_unit_until_the_lawyer_clears_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let santos = santos().await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        court_ref: Some(santos.clone())
    })
    .await?;
    let review = flagged(&w).await?;

    assert_dated(&preview(&app, &w, &review, "").await, "2027-02-04", false);
    assert_dated(&preview(&app, &w, &review, "&court_ref=8.26").await, "2027-02-03", true);
    recalculate(&app, &w, &review, "2027-02-04", None).await?;
    assert_stored(&w, date(2027, 2, 4), &santos).await?;

    let mut corrected = changed();
    corrected["texto"] = Value::from("<p>Segunda retificação.</p>");
    import(w.firm_a.id, vec![corrected]).await?;
    let second = reviews(w.deadline.id).await?.pop().expect("new review");
    recalculate(&app, &w, &second, "2027-02-03", Some("8.26")).await?;
    assert_stored(&w, date(2027, 2, 3), "8.26").await
}
