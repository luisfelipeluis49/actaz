//! The comarca chosen on a publication, and the one the case keeps (#519, ADR 0098).

use super::court_unit::{court_ref, court_units, file, publication_from};
use super::*;

/// A comarca chosen for one deadline rules the next ones of the case only when the person ticks the box (#519).
#[laravel::test]
async fn the_unit_stays_on_the_case_only_when_asked(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let santos = court_ref("tjsp-santos").await?;
    let publication = publication_from(&w, "900000111", "1ª Vara Cível").await?;
    assert_eq!(court_units(&app, &w, &publication).await["asks_place"], true);
    file(&app, &w, &publication, 9, Some(&santos)).await;
    let answer = async || LegalCase::find_or_fail(w.case_a.id).await.expect("case").calendar_ref;
    assert_eq!(answer().await, None);

    let second = publication_from(&w, "900000112", "1ª Vara Cível").await?;
    let mut form = deadline_form();
    form.push(("court_ref", santos.clone()));
    form.push(("remember_place", "1".to_string()));
    app.post(format!("{}/prazos", path(&second)))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();
    assert_eq!(answer().await, Some(santos));
    assert_eq!(court_units(&app, &w, &second).await["asks_place"], false);
    Ok(())
}
