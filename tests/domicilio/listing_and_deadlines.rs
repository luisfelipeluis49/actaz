use super::*;

// --- J2: the listing job -----------------------------------------------------------------------------------------

#[laravel::test]
async fn the_job_is_off_by_default(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.job(SyncDomicilio::default()).await.assert_succeeded();
    assert!(w.fake.calls().is_empty());
    app.assert_database_count("domicilio_communications", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_listing_stores_metadata_only_and_never_opens(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;
    assert_listing_stores_metadata_only(&w).await?;

    // The same item listed again is not duplicated.
    sync(&w, date(2027, 3, 8)).await;
    app.assert_database_count("domicilio_communications", 1).await;

    // A client without the checklist is not listed.
    let mut client = DomicilioClient::find_or_fail(w.client.id).await?;
    update!(client {
        dpa_signed_on: None::<civil::Date>
    })
    .await?;
    let before = w.fake.calls().len();
    sync(&w, date(2027, 3, 9)).await;
    assert_eq!(w.fake.calls().len(), before);

    Ok(())
}

/// The listing keeps the source process encrypted and drops the raw JSON, links and parties.
async fn assert_listing_stores_metadata_only(w: &World) -> laravel::Result<()> {
    let c = communication("C-1").await;
    assert_eq!(c.legal_case_id, Some(w.case_a.id), "matched by the CNJ blind index");
    assert_eq!(c.sent_on, date(2027, 3, 8));
    assert!(c.content.is_none());
    assert_eq!(w.fake.openings(), 0);
    let raw: String =
        db::query!("SELECT coalesce(string_agg(source_process, ' | '), '') FROM domicilio_communications")
            .scalar()
            .await?
            .unwrap_or_default();
    assert!(!raw.contains("00012340320268260100"), "encrypted at rest");
    let calls = w.fake.calls();
    assert!(calls.iter().all(|call| match call {
        FakeCall::List { on_behalf_of, .. } | FakeCall::Whoami { on_behalf_of } => on_behalf_of == CPF,
        FakeCall::Open { .. } => false,
    }));

    // No raw JSON, no links, no parties anywhere.
    let row: String =
        db::query!("SELECT coalesce(string_agg(row_to_json(m)::text, ' | '), '') FROM domicilio_communications m")
            .scalar()
            .await?
            .unwrap_or_default();
    assert!(!row.is_empty());
    assert!(!row.contains("tribunal.invalid") && !row.contains("Parte Contrária"));
    Ok(())
}

// --- J5: deadlines -----------------------------------------------------------------------------------------------

#[laravel::test]
async fn an_unopened_intimation_gets_the_tacit_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-18T15:00:00Z"));
    sync(&w, date(2027, 3, 18)).await;
    assert!(deadlines(w.case_a.id).await.is_empty(), "still within the 10 days");

    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;
    // Sent Mon 08/03/2027; tacit ciência 10 calendar days later, Thu 18/03 (Res. CNJ 455/2022, Art. 20 §3º). Five
    // business days from Fri 19/03: 19 (1), 22 (2), 23 (3), 24 (4); 25 and 26/03 are TJSP holidays; Mon 29/03 (5).
    // Gemini's 25/03 skipped the Holy Week holidays.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    let deadline = &rows[0];
    assert_eq!(deadline.trigger_kind, Some(TriggerKind::TacitElectronic));
    assert_eq!(deadline.fatal_deadline, date(2027, 3, 29));
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_DEADLINE);
    assert_eq!(c.deadline_id, Some(deadline.id));
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

#[laravel::test]
async fn a_private_citation_not_confirmed_raises_the_alert_and_no_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-11T15:00:00Z"));
    sync(&w, date(2027, 3, 11)).await;
    assert!(
        communication("C-1").await.alert_kind.is_none(),
        "the 3rd business day is still open"
    );

    app.travel_to(instant("2027-03-12T15:00:00Z"));
    sync(&w, date(2027, 3, 12)).await;
    // Sent Mon 08/03/2027: 3 business days are 09, 10, 11/03 (CPC Art. 246 §1º-A); alert on Fri 12/03. The task is
    // due 2 business days later: Mon 15 (1), Tue 16/03/2027 (2).
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_CITATION_NOT_CONFIRMED);
    assert_eq!(c.alert_kind.as_deref(), Some("citation_not_confirmed"));
    assert_eq!(c.suggested_task_due_on, Some(date(2027, 3, 16)));
    assert!(deadlines(w.case_a.id).await.is_empty(), "J4: no deadline");

    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/tarefa", c.id))
        .acting_as(&w.autonomous)
        .await
        .assert_redirect();
    let task = Task::query()
        .filter(Task::legal_case_id.eq(w.case_a.id))
        .first()
        .await?
        .expect("task");
    assert_eq!(
        task.title,
        "Documentar justa causa para a não confirmação da citação eletrônica (art. 246, § 1º-B, CPC)"
    );
    assert_eq!(task.due_on, Some(date(2027, 3, 16)));

    Ok(())
}

#[laravel::test]
async fn a_citation_confirmed_late_in_the_portal_still_gets_its_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-12T15:00:00Z"));
    sync(&w, date(2027, 3, 12)).await;
    assert_eq!(communication("C-1").await.outcome, OUTCOME_CITATION_NOT_CONFIRMED);

    // The company opens it in the portal on Mon 15/03/2027.
    let mut confirmed = item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15);
    confirmed["status"] = json!("CIENTE");
    confirmed["dataCiente"] = json!("2027-03-15T13:00:00Z");
    w.fake.set_items(vec![confirmed]);
    app.travel_to(instant("2027-03-15T16:00:00Z"));
    sync(&w, date(2027, 3, 15)).await;

    // Confirmed Mon 15/03: 5th business day after it, Mon 22/03 (16, 17, 18, 19, 22), is the first counted day.
    // 22 (1), 23 (2), 24 (3); 25 and 26/03 holidays; 29 (4), 30 (5), 31 (6), 01/04 (7), 02 (8), 05 (9), 06 (10),
    // 07 (11), 08 (12), 09 (13), 12 (14), Tue 13/04/2027 (15).
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::ElectronicCitationConfirmed));
    assert_eq!(rows[0].trigger_date, Some(date(2027, 3, 15)));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 13));
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_DEADLINE);
    // The J4 alert stays: the fine risk and the justification task remain.
    assert_eq!(c.alert_kind.as_deref(), Some("citation_not_confirmed"));
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

#[laravel::test]
async fn a_public_entity_citation_gets_the_tacit_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut client = DomicilioClient::find_or_fail(w.client.id).await?;
    update!(client {
        legal_nature: "public".to_string()
    })
    .await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;

    // Tacit ciência Thu 18/03/2027 (Res. CNJ 455/2022, Art. 20 §3º-A). Fifteen business days from Fri 19/03:
    // 19, 22, 23, 24 (4); 25 and 26/03 holidays; 29, 30, 31/03, 01, 02/04 (9); 05–09/04 (14); Mon 12/04/2027 (15).
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::TacitElectronic));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 12));

    Ok(())
}

/// The case's lawyer gets the deadline only while they can do its work; else it waits for a person (#519, ADR 0097).
#[laravel::test]
async fn a_lawyer_without_access_does_not_get_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = w.case_a.clone();
    update!(case {
        responsible_user_id: Some(w.collaborator.id)
    })
    .await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;
    let rows = deadlines(w.case_a.id).await;
    assert_eq!((rows.len(), rows[0].assignee_id), (1, None));
    Ok(())
}

/// A criminal case counts calendar days (CPP art. 798): tacit notice Thu 18/03/2027, then Fri 19 to Tue 23/03.
#[laravel::test]
async fn a_criminal_case_gets_the_criminal_count(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = w.case_a.clone();
    update!(case {
        practice_area: Some("direito-penal".to_string())
    })
    .await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(
        (rows[0].kind.as_str(), rows[0].fatal_deadline),
        ("criminal", date(2027, 3, 23))
    );
    Ok(())
}
