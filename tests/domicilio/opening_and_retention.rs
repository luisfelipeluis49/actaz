use super::*;
use app::services::member_handover::{Answer, Answers, WorkKind};

// --- J3: "Abrir teor" ---------------------------------------------------------------------------------------------

#[laravel::test]
async fn opening_needs_the_permission_the_confirmation_and_a_representative(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let path = format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id);

    // The page carries the exact confirmation text (J3).
    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .component("Erp/Law/Domicilio/Communication")
        .equals(
            "confirmation_text",
            "Atenção: ao abrir o conteúdo desta citação, será registrada ciência oficial no Domicílio Judicial \
             Eletrônico em nome de Comercial Exemplo Ltda. / CNPJ 11.222.333/0001-81 usando seu CPF, iniciando o \
             prazo processual. Confirma?",
        )
        .equals("content", Value::Null);

    assert_opening_refused_without_permission_or_representation(&app, &w, &path).await;
    assert_eq!(w.fake.openings(), 0);
    app.assert_database_count("domicilio_openings", 0).await;

    Ok(())
}

async fn assert_opening_refused_without_permission_or_representation(app: &Application, w: &World, path: &str) {
    // The supervised lawyer may see it but not open it.
    app.post(path)
        .acting_as(&w.supervised)
        .json(json!({ "confirmed": true }))
        .await
        .assert_status(403);
    // Without the confirmation nothing is sent.
    app.post(path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": false }))
        .await
        .assert_invalid(&["confirmed"]);
    // The administrator has the permission but is not a representative of the company.
    app.post(path)
        .acting_as(&w.admin)
        .json(json!({ "confirmed": true }))
        .await
        .assert_invalid(&["confirmed"]);
}

#[laravel::test]
async fn opening_a_citation_logs_the_ciencia_and_creates_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let path = format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id);

    app.post(&path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect()
        .assert_session_has("status", "Ciência registrada e prazo criado.");

    assert!(w.fake.calls().contains(&FakeCall::Open {
        process: "00012340320268260100".to_string(),
        communication: "C-1".to_string(),
        on_behalf_of: CPF.to_string(),
    }));
    assert_opening_log(&w, &c).await?;
    assert_citation_creates_the_deadline(&w).await?;

    // A second click opens nothing again.
    app.post(&path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_invalid(&["confirmed"]);
    assert_eq!(w.fake.openings(), 1);

    assert_opening_log_is_append_only().await;
    assert_removed_member_keeps_a_pseudonymous_record(&w).await?;

    Ok(())
}

async fn assert_opening_log(w: &World, c: &DomicilioCommunication) -> laravel::Result<()> {
    let opening = DomicilioOpening::query().first().await?.expect("opening log");
    assert_eq!(opening.user_id, Some(w.autonomous.id));
    assert_eq!(crate::common::encrypted::text(&opening.cpf), CPF);
    assert_eq!(opening.user_pseudonym, None);
    assert_eq!(opening.client_cnpj, "11222333000181");
    assert_eq!(opening.source_id, "C-1");
    assert_eq!(opening.communication_type, "citation");
    assert_eq!(opening.opened_at_utc, instant("2027-03-08T15:00:00Z"));
    assert_eq!(opening.court_time_zone, "America/Sao_Paulo");
    assert_eq!(opening.court_local_date, date(2027, 3, 8));
    assert!(opening.court_local_at.starts_with("2027-03-08T12:00:00"));
    assert_eq!(opening.result, "opened");
    assert_eq!(opening.confirmation_text, confirmation_text(&w.client, c));
    Ok(())
}

async fn assert_citation_creates_the_deadline(w: &World) -> laravel::Result<()> {
    // Citation confirmed Mon 08/03/2027 (CPC Art. 231 IX; engine rule from #103 I5, earlier reading): the 5th
    // business day after it, Mon 15/03, is the first counted day. 15 (1)–19 (5), 22 (6), 23 (7), 24 (8); 25 and
    // 26/03 TJSP holidays; 29 (9), 30 (10), 31 (11), 01/04 (12), 02 (13), 05 (14), Tue 06/04/2027 (15). Gemini's
    // 05/04 did not skip the Quinta-feira Santa.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::ElectronicCitationConfirmed));
    assert_eq!(rows[0].trigger_date, Some(date(2027, 3, 8)));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 6));
    let c = communication("C-1").await;
    assert_eq!(c.deadline_id, Some(rows[0].id));
    assert!(
        c.opened_content()
            .ok()
            .flatten()
            .is_some_and(|content| !content.links.is_empty())
    );
    Ok(())
}

/// The opening log is append-only.
async fn assert_opening_log_is_append_only() {
    assert!(
        db::query!("UPDATE domicilio_openings SET result = 'x'")
            .update()
            .await
            .is_err()
    );
    assert!(db::query!("DELETE FROM domicilio_openings").delete().await.is_err());
}

/// Removing the member keeps the record of who took ciência, under a pseudonym (#81 I11; ADR 0019).
async fn assert_removed_member_keeps_a_pseudonymous_record(w: &World) -> laravel::Result<()> {
    let membership = app::models::FirmUser::query()
        .filter(app::models::FirmUser::user_id.eq(w.autonomous.id))
        .first()
        .await?
        .expect("membership");
    let kinds = [WorkKind::Cases, WorkKind::Deadlines, WorkKind::Tasks];
    let answers = Answers::from(kinds.map(|kind| (kind, Answer::Person(w.admin.id))));
    app::services::member_removal::remove(w.admin.id, &membership, &answers).await?;
    let opening = DomicilioOpening::query().first().await?.expect("opening log");
    assert_eq!(opening.user_id, None);
    assert!(opening.cpf.is_none());
    assert!(
        opening
            .user_pseudonym
            .as_deref()
            .is_some_and(|p| p.starts_with(app::services::member_removal::PSEUDONYM_PREFIX))
    );
    assert_eq!(opening.result, "opened");
    assert_eq!(opening.client_cnpj, "11222333000181");
    Ok(())
}

/// The same act published in the DJEN, made available Mon 08/03/2027, with its deadline: published Tue 09/03
/// (first business day after availability), counting from Wed 10/03: 10–12 (3), 15–19 (8), 22, 23, 24 (11); 25
/// and 26/03 holidays; 29, 30, 31/03, 01/04 (15). Fatal Thu 01/04/2027.
pub(super) async fn seed_djen_deadline(w: &World) -> laravel::Result<Deadline> {
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: Some(w.case_a.id),
        source: "djen",
        availability_date: date(2027, 3, 8),
    })
    .await?;
    let djen = create_deadline_for_case_by(
        &w.case_a,
        None,
        NewDeadline::typed(
            "Prazo da publicação".to_string(),
            Some(w.autonomous.id),
            DeadlineRequest {
                kind: DeadlineKind::Procedural,
                trigger_kind: TriggerKind::Availability,
                trigger_date: date(2027, 3, 8),
                length: 15,
                unit: LengthUnit::BusinessDays,
                doubled_reason: None,
                substantive_nature: None,
                court: CourtRef::parse("8.26").expect("court"),
                soft_offset_days: 2,
                alternate_trigger: None,
                recess: None,
            },
        ),
    )
    .await?;
    assert_eq!(djen.fatal_deadline, date(2027, 4, 1));
    create!(PublicationDeadline {
        firm_id: w.firm_a.id,
        publication_id: publication.id,
        deadline_id: djen.id,
    })
    .await?;

    Ok(djen)
}

#[laravel::test]
async fn an_opening_paired_with_djen_moves_the_existing_deadline_earlier(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let djen = seed_djen_deadline(&w).await?;

    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();

    // Intimation opened Mon 08/03 (CPC Art. 231 V): counting from Tue 09/03: 09–12 (4), 15–19 (9), 22, 23, 24 (12);
    // 25 and 26/03 holidays; 29, 30, Wed 31/03/2027 (15). Earlier than the DJEN date, so it wins (#103 F3); the DJEN
    // deadline is updated, not duplicated.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, djen.id);
    assert_eq!(rows[0].fatal_deadline, date(2027, 3, 31));
    assert_eq!(communication("C-1").await.deadline_id, Some(djen.id));

    Ok(())
}

// --- Sealed cases and retention ----------------------------------------------------------------------------------

#[laravel::test]
async fn a_communication_of_a_sealed_case_follows_the_case_visibility(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        is_sealed: true,
        strict_seal: true
    })
    .await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    assert_eq!(c.legal_case_id, Some(w.case_a.id));

    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.supervised)
        .await
        .assert_status(404);
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.supervised)
        .await
        .assert_inertia()
        .has_count("communications", 0);
    // Owners and administrators see every case (ADR 0017).
    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.admin)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn retention_deletes_communications_five_years_after_the_case_is_archived(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_openings", 1).await;

    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        status: "archived".to_string(),
        closed_on: Some(date(2027, 3, 10))
    })
    .await?;

    // Still within the 5 years.
    let report = retention::purge(date(2032, 3, 10)).await?;
    assert_eq!(report.domicilio_communications_deleted, 0);

    let report = retention::purge(date(2032, 3, 11)).await?;
    assert_eq!(report.domicilio_communications_deleted, 1);
    assert_eq!(report.domicilio_openings_deleted, 1);
    app.assert_database_count("domicilio_communications", 0).await;
    app.assert_database_count("domicilio_openings", 0).await;

    Ok(())
}

/// A new case takes the number of the old one, and the publication of the act with it.
async fn move_publication_to_new_case(w: &World) -> laravel::Result<LegalCase> {
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        case_number: None::<String>
    })
    .await?;
    let new_case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Ação certa",
        case_number: Some(CNJ.to_string()),
        responsible_user_id: Some(w.autonomous.id),
    })
    .await?;
    let mut publication = Publication::query()
        .filter(Publication::firm_id.eq(w.firm_a.id))
        .first_or_fail()
        .await?;
    update!(publication {
        legal_case_id: Some(new_case.id)
    })
    .await?;
    Ok(new_case)
}

/// The publication went to another case and left its deadline behind (#519): the same act opened for that case gets a
/// deadline of its own, and the one left behind is not touched.
#[laravel::test]
async fn an_opening_never_moves_a_deadline_left_on_a_former_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    let left = seed_djen_deadline(&w).await?;
    let new_case = move_publication_to_new_case(&w).await?;

    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();

    let own = deadlines(new_case.id).await;
    assert_eq!(own.len(), 1);
    assert_eq!(communication("C-1").await.deadline_id, Some(own[0].id));
    assert_eq!(
        Deadline::find_or_fail(left.id).await?.fatal_deadline,
        left.fatal_deadline
    );
    Ok(())
}
