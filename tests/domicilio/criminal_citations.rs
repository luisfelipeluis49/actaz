//! A citation confirmed in the Domicílio in a criminal case (#519). Criminal procedure has no electronic citation with its
//! five business days (Lei 11.419/2006 art. 6º): the day of the ciência is the day of the notice (CPP art. 798 §5º).
//!
//! Ciência on Mon 01/03/2027, ten days: 02 to Thu 11/03. By the gazette of the same day: published Tue 02/03, 03 to Fri
//! 12/03.

use super::*;

const NOTICE: civil::Date = date(2027, 3, 1);

/// Sent and confirmed on Mon 01/03/2027.
async fn confirmed_citation(app: &Application, w: &World) -> laravel::Result<Vec<Deadline>> {
    let mut confirmed = item("C-1", "CITACAO", "2027-03-01T12:00:00Z", 10);
    confirmed["varaJudicial"] = json!("1ª Vara Criminal");
    confirmed["status"] = json!("CIENTE");
    confirmed["dataCiente"] = json!("2027-03-01T14:00:00Z");
    w.fake.set_items(vec![confirmed]);
    app.travel_to(instant("2027-03-02T15:00:00Z"));
    sync(w, date(2027, 3, 2)).await;
    assert_eq!(communication("C-1").await.outcome, OUTCOME_DEADLINE);
    Ok(deadlines(w.case_a.id).await)
}

async fn criminal(w: &World) -> laravel::Result<LegalCase> {
    let mut case = w.case_a.clone();
    update!(case {
        practice_area: Some("direito-penal".to_string())
    })
    .await?;
    Ok(case)
}

async fn same_act(w: &World) -> laravel::Result<Publication> {
    create!(Publication::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: Some(w.case_a.id),
        source: "djen",
        availability_date: NOTICE,
    })
    .await
}

#[laravel::test]
async fn the_day_of_the_ciencia_is_the_day_of_the_notice(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    criminal(&w).await?;
    let found = confirmed_citation(&app, &w).await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, "criminal");
    assert_eq!(found[0].trigger_kind, Some(TriggerKind::Manual));
    assert_eq!(found[0].trigger_date, Some(NOTICE));
    assert_eq!(found[0].fatal_deadline, date(2027, 3, 11));
    Ok(())
}

#[laravel::test]
async fn it_counts_next_to_the_gazette_and_the_earlier_date_wins(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    criminal(&w).await?;
    same_act(&w).await?;
    let found = confirmed_citation(&app, &w).await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].trigger_kind, Some(TriggerKind::Availability));
    assert_eq!(found[0].alternate_trigger_kind, Some(TriggerKind::Manual));
    assert_eq!(found[0].alternate_trigger_date, Some(NOTICE));
    assert_eq!(found[0].fatal_deadline, date(2027, 3, 11));
    Ok(())
}

/// The deadline of the publication is there already, with 12/03.
#[laravel::test]
async fn it_moves_the_deadline_of_the_gazette_earlier(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let case = criminal(&w).await?;
    let publication = same_act(&w).await?;
    let form = json!({
        "title": "Resposta à acusação", "kind": "criminal", "length": 10, "unit": "days", "soft_offset_days": 2
    });
    app.travel_to(instant("2027-03-01T15:00:00Z"));
    app.post(format!("/erp/juridico/publicacoes/{}/prazos", publication.id))
        .acting_as(&w.admin)
        .json(form)
        .await
        .assert_redirect();
    assert_eq!(deadlines(case.id).await[0].fatal_deadline, date(2027, 3, 12));
    let found = confirmed_citation(&app, &w).await?;
    assert_eq!(found.len(), 1, "no second deadline for the same act");
    assert_eq!(found[0].alternate_trigger_kind, Some(TriggerKind::Manual));
    assert_eq!(found[0].fatal_deadline, date(2027, 3, 11));
    Ok(())
}

/// Not a criminal case. Only the publication of the same act says that the organ is the vara da infância.
#[laravel::test]
async fn the_organ_of_the_publication_of_the_act_warns_too(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut publication = same_act(&w).await?;
    update!(publication {
        court_unit: Some("Vara da Infância e da Juventude".to_string())
    })
    .await?;
    let found = confirmed_citation(&app, &w).await?;
    assert_eq!(found.len(), 1);
    let stored = found[0].calculation.as_ref().expect("a stored count").to_string();
    assert!(stored.contains("Art. 152, § 2º, da Lei 8.069/1990"), "{stored}");
    Ok(())
}
