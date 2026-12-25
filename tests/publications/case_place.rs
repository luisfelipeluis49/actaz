//! The comarca chosen on a publication, and the one the case keeps (#519, ADR 0098).

use super::court_unit::{court_ref, court_units, file, publication_from};
use super::*;
use laravel::model::update;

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

/// The case is in São Paulo. An act of a vara of Santos, as in a carta precatória, does not get the holidays of São Paulo.
#[laravel::test]
async fn an_act_of_another_comarca_gets_no_unit(app: Application) -> laravel::Result<()> {
    let mut w = world().await?;
    update!(w.case_a { district: Some("São Paulo".to_string()) }).await?;
    let sao_paulo = court_ref("7066").await?;
    for (source_id, organ, suggested) in [
        ("900000121", "1ª Vara Cível", Some(sao_paulo.as_str())),
        ("900000122", "2ª Vara Cível de Santos", None),
        ("900000123", "1ª Vara Cível do Foro de São José dos Campos", None),
        ("900000124", "3ª Vara Cível de São Paulo", Some(sao_paulo.as_str())),
    ] {
        let publication = publication_from(&w, source_id, organ).await?;
        let units = court_units(&app, &w, &publication).await;
        assert_eq!(units["suggested"]["code"].as_str(), suggested, "{organ}");
    }
    Ok(())
}
