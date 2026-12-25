//! ActaZ has no area for the ECA, whose procedures count calendar days (Lei 8.069/1990 art. 152 §2º). A civil count is
//! too late there, so an organ of the "infância" gets the warning, wherever its name comes from (#519).

use laravel::model::update;

use super::courts::{from_publication, newest, publication};
use super::*;

const LAW: &str = "Art. 152, § 2º, da Lei 8.069/1990";

/// The text of the warning about the kind of count, empty without one.
fn message(calculation: &Value) -> String {
    let warnings = calculation["warnings"].as_array().expect("warnings");
    let found = warnings.iter().find(|warning| warning["code"] == "kind_against_area");
    found.map(|w| w["message"].to_string()).unwrap_or_default()
}

#[laravel::test]
async fn a_civil_count_at_the_vara_da_infancia_has_a_warning(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = case_of(&w.firm, "direito-de-familia-e-sucessoes").await?;
    let form = facts(&case, "2027-02-01", CIVIL);
    assert_eq!(message(&preview(&app, &w.admin, &form).await), "");
    for (organ, court) in [
        (Some("Vara da Infância e da Juventude"), None),
        (Some("VARA REGIONAL DA INFANCIA"), Some("TJSP")),
        (None, Some("Vara da Infância e Juventude de Santos")),
    ] {
        update!(case {
            court_unit: organ.map(ToString::to_string),
            court: court.map(ToString::to_string)
        })
        .await?;
        let calculation = preview(&app, &w.admin, &form).await;
        assert!(message(&calculation).contains(LAW), "{organ:?} {court:?}");
        assert!(!message(&calculation).contains("área penal"));
        // No other count: ten business days, as in the civil example.
        assert_eq!(calculation["fatal_date"], "2027-02-17");
    }
    Ok(())
}

/// The case says nothing, and the publication comes from the vara.
#[laravel::test]
async fn the_organ_of_the_publication_counts_too(app: Application) -> laravel::Result<()> {
    let mut w = world(&app).await?;
    w.criminal = case_of(&w.firm, "direito-civil").await?;
    let page = publication(&w, "TJSP", "Vara da Infância e da Juventude", date(2027, 1, 29)).await?;
    let id = page.rsplit('/').next().expect("an id").to_string();
    let shown = and(facts(&w.criminal, "2027-02-01", CIVIL), "publication_id", &id);
    assert!(message(&preview(&app, &w.admin, &shown).await).contains(LAW));

    let form = and(
        and(from_publication("10"), "kind", "procedural"),
        "unit",
        "business_days",
    );
    app.post(format!("{page}/prazos"))
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to(&page);
    assert!(message(&newest().await?.calculation.expect("a count")).contains(LAW));
    Ok(())
}
