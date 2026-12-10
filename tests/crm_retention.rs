use app::models::legal_case::CaseText;
use app::models::opportunity::Opportunity;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{
    case_fees,
    crm_retention::{request_erasure, sweep_firm},
    finance, finance_collection, payments,
};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{Date, date};
use laravel::{db::query, model::create};

async fn seed(app: &Application) -> laravel::Result<i64> {
    app.seed(app::seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn member(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn contact(firm_id: i64, status: &str) -> laravel::Result<(i64, i64)> {
    let id = create!(Contact::factory() { firm_id: firm_id, name: "Pessoa de Teste" })
        .await?
        .id;
    query!("UPDATE contacts SET created_at = '2027-03-15 12:00' WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    let opportunity = query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, created_at, lost_at, won_at, loss_reason)
         SELECT {firm_id}, {id}, 'Atendimento inicial', id, kind, '2027-03-15 12:00+00',
                CASE WHEN kind = 'lost' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'won' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'lost' THEN 'preco' END
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {status} ORDER BY position LIMIT 1 RETURNING id"
    ).scalar::<i64>().await?.unwrap();
    Ok((id, opportunity))
}

async fn eligible_closed_client(firm_id: i64) -> laravel::Result<(i64, i64)> {
    let (id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contact_type='client',contract_mandate_ended_on='2019-01-01' WHERE firm_id={firm_id} AND id={id}")
        .update().await?;
    let case_id = create!(LegalCase::factory() { firm_id, contact_id: Some(id) })
        .await?
        .id;
    query!("UPDATE legal_cases SET status='closed',opened_on='2010-01-01',closed_on='2019-01-01' WHERE firm_id={firm_id} AND id={case_id}")
        .update().await?;
    Ok((id, case_id))
}

async fn firm_member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn finance_category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn erasure_path(id: i64) -> String {
    format!("/erp/crm/contatos/{id}/eliminacao")
}

async fn assert_activity(firm_id: i64, id: i64, action: &str, basis: &str, kept: bool) -> laravel::Result<()> {
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {id} AND action = {action}"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(metadata, Some(json!({"basis": basis, "conflict_record_kept": kept})));
    Ok(())
}

/// LGPD arts. 15 I, 16 I and IV and CC art. 132 §3º: erase on the six-month date with aggregate upserts.
#[laravel::test]
async fn due_leads_roll_up_by_outcome_and_firm(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let (lost, _) = contact(firm_id, "lost").await?;
    let (open, _) = contact(firm_id, "open").await?;
    let (other_id, _) = contact(other, "open").await?;
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 14)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 2);
    let (again, _) = contact(firm_id, "open").await?;
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 1);
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 0);
    for id in [lost, open, again] {
        app.assert_database_missing("contacts", json!({"id": id, "firm_id": firm_id}))
            .await;
    }
    app.assert_database_has("contacts", json!({"id": other_id, "firm_id": other}))
        .await;
    app.assert_database_has("crm_funnel_aggregates", json!({
        "firm_id": firm_id, "period_month": "2027-03-01", "outcome": "lost", "loss_reason": "sem_retorno", "count": 2
    })).await;
    app.assert_database_has(
        "crm_funnel_aggregates",
        json!({
            "firm_id": firm_id, "outcome": "lost", "loss_reason": "preco", "count": 1
        }),
    )
    .await;
    app.assert_database_missing("crm_funnel_aggregates", json!({"firm_id": other}))
        .await;
    assert_activity(firm_id, lost, "crm.contact.erased", "lost_lead", false).await?;
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {open}
                           AND action = 'crm.contact.erased'"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(
        metadata,
        Some(json!({"basis": "no_reply", "conflict_record_kept": false}))
    );
    Ok(())
}

/// LGPD art. 18 VI, arts. 7º VI and 16 I, and CED arts. 19–21: keep only the minimum conflict record.
#[laravel::test]
async fn erasure_retains_conflict_evidence_and_purges_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "open").await?;
    let (no_evidence, _) = contact(firm_id, "open").await?;
    assert!(request_erasure(firm_id, no_evidence, actor.id).await?);
    assert_activity(firm_id, no_evidence, "crm.contact.erased", "erasure_request", false).await?;
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id}))
        .await;
    let (issued, issued_opportunity) = contact(firm_id, "open").await?;
    let ciphertext = laravel::crypt::encrypt_string("{}")?;
    query!(
        "INSERT INTO proposals (firm_id, opportunity_id, created_by, status, terms, issuance, sent_on, valid_until)
         VALUES ({firm_id}, {issued_opportunity}, {actor.id}, 'sent', {ciphertext}, {ciphertext}, '2027-03-15', '2027-04-15')"
    ).insert().await?;
    assert!(
        query!("DELETE FROM proposals WHERE firm_id = {firm_id} AND opportunity_id = {issued_opportunity}")
            .delete()
            .await
            .is_err()
    );
    assert!(request_erasure(firm_id, issued, actor.id).await?);
    app.assert_database_missing(
        "proposals",
        json!({"firm_id": firm_id, "opportunity_id": issued_opportunity}),
    )
    .await;
    let digits = "52998224725";
    let document = laravel::crypt::encrypt_string(digits)?;
    let index = app::services::crm_conflicts::document_index(firm_id, digits)?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste', {document}, {index})"
    )
    .insert()
    .await?;
    app.post(erasure_path(id))
        .acting_as(&actor)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {id}
                           AND action = 'crm.contact.erased'"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(
        metadata,
        Some(json!({"basis": "erasure_request", "conflict_record_kept": true}))
    );

    let retained_document = query!(
        "SELECT opposing_parties->0->>'document' FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND jsonb_array_length(opposing_parties) = 1"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert_eq!(laravel::crypt::decrypt_string(&retained_document)?, digits);

    let (_, screening) = contact(firm_id, "open").await?;
    app.post(format!("/erp/crm/funil/oportunidades/{screening}/partes-contrarias"))
        .acting_as(&actor)
        .json(json!({"party_name":"Pessoa de Teste"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "former_lead_record");
    let (new_subject, screening) = contact(firm_id, "open").await?;
    query!("UPDATE contacts SET name = 'Parte de Teste' WHERE firm_id = {firm_id} AND id = {new_subject}")
        .update()
        .await?;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{screening}/verificacoes-de-conflito"
    ))
    .acting_as(&actor)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_lead_record")
    .assert_json_path("report.hits.0.name", "");
    let purge = app::support::civil_periods::add_years_cc132(app::services::retention::today()?, 5);
    sweep_firm(firm_id, purge.yesterday()?).await?;
    let count = query!("SELECT count(*) FROM crm_conflict_records WHERE firm_id = {firm_id} AND purge_on = {purge}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(2));
    sweep_firm(firm_id, purge).await?;
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id, "purge_on": purge}))
        .await;
    Ok(())
}

#[laravel::test]
async fn erasing_a_lead_cancels_its_collection_schedule_without_queuing(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (contact_id, _) = contact(firm_id, "open").await?;
    query!("UPDATE contacts SET email='collection-erasure@example.test' WHERE firm_id={firm_id} AND id={contact_id}")
        .update()
        .await?;
    let category_id =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let created_by = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={actor.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let title_id = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id: Some(contact_id),
            legal_case_id: None,
            description: "Honorários vencidos",
            document_number: Some("DOC-ERASURE"),
            issued_on: "2027-02-01",
            due_on: "2027-02-08",
            competence_month: "2027-02-01",
            amount_cents: 10_000,
            installments: 1,
            created_by,
            audit_user_id: actor.id,
        },
    )
    .await?
    .first()
    .copied()
    .ok_or_else(|| laravel::abort(500))?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::sweep(laravel::now().into()).await?;
    // Reminders go only to client contacts, so a lead's schedule is held without a recipient.
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    assert!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND status='sem_destinatario'"
        )
        .scalar::<i64>()
        .await?
        .unwrap()
            > 0
    );
    assert!(!request_erasure(firm_id, contact_id, actor.id).await?);
    assert_activity(
        firm_id,
        contact_id,
        "crm.contact.erasure_refused",
        "erasure_request",
        false,
    )
    .await?;
    finance::cancel_title(firm_id, title_id, "Cobrança cancelada", actor.id).await?;
    assert!(request_erasure(firm_id, contact_id, actor.id).await?);
    assert_eq!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND active=true"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        0
    );
    assert!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND active=false"
        )
        .scalar::<i64>()
        .await?
        .unwrap()
            > 0
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );

    let (client_id, _) = contact(firm_id, "won").await?;
    // Winning converts the lead into a client, as crm_funnel does.
    query!("UPDATE contacts SET email='collection-client@example.test', contact_type='client', status='converted', contract_mandate_ended_on='2027-03-10' WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2027-03-10' WHERE firm_id={firm_id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    let client_title = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id: Some(client_id),
            legal_case_id: Some(legal_case.id),
            description: "Honorários de cliente",
            document_number: Some("DOC-CLIENTE"),
            issued_on: "2027-02-01",
            due_on: "2027-02-08",
            competence_month: "2027-02-01",
            amount_cents: 20_000,
            installments: 1,
            created_by,
            audit_user_id: actor.id,
        },
    )
    .await?
    .first()
    .copied()
    .ok_or_else(|| laravel::abort(500))?;
    finance_collection::sweep(laravel::now().into()).await?;
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={client_id} AND status='pendente'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );
    assert_eq!(sweep_firm(firm_id, date(2032, 3, 10)).await?, 0);
    app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": client_id}))
        .await;
    finance::cancel_title(firm_id, client_title, "Cobrança encerrada", actor.id).await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 3, 10)).await?, 1);
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={client_id} AND status='cancelado'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={client_title} AND active=true")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": client_id, "name": "Cliente anonimizado"}),
    )
    .await;
    Ok(())
}

/// EOAB arts. 25 and 25-A, CC arts. 132 §3º and 206 §5º II and LGPD arts. 7º VI, 15 I and 16 I.
#[laravel::test]
async fn client_requires_closed_cases_and_is_anonymized_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-05-20' WHERE firm_id={firm_id} AND id={id}")
        .update()
        .await?;
    let client_document = "12345678000195";
    let encrypted_document = laravel::crypt::encrypt_string(client_document)?;
    let document_index = app::services::crm_conflicts::document_index(firm_id, client_document)?;
    query!(
        "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
         VALUES ({firm_id}, {id}, 'Pessoa de Teste', {client_document})"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste', {encrypted_document}, {document_index})"
    )
    .insert()
    .await?;
    app.post(erasure_path(id))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_json_path(
            "errors.erasure.0",
            "Os dados são mantidos até o fim do prazo de retenção, conforme os arts. 7º, VI, e 16, I, da LGPD.",
        );

    assert_activity(firm_id, id, "crm.contact.erasure_refused", "erasure_request", false).await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 0);
    let case_id = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(id) })
        .await?
        .id;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 0);
    query!(
        "UPDATE legal_cases SET status = 'closed', opened_on = '2024-05-20', closed_on = '2027-05-20',
             opposing_party = 'Parte do processo'
            WHERE firm_id = {firm_id} AND id = {case_id}"
    )
    .update()
    .await?;
    let earlier_case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(id) })
        .await?
        .id;
    query!(
        "UPDATE legal_cases SET status = 'closed', opened_on = '2023-04-20', closed_on = '2027-04-20'
            WHERE firm_id = {firm_id} AND id = {earlier_case}"
    )
    .update()
    .await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 19)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 1);
    assert_activity(firm_id, id, "crm.contact.anonymized", "client_closed", true).await?;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": id, "name": "Cliente anonimizado", "email": null}),
    )
    .await;
    app.assert_database_has(
        "legal_cases",
        json!({"firm_id": firm_id, "id": case_id, "contact_id": id, "status": "closed"}),
    )
    .await;
    app.assert_database_missing("opportunities", json!({"firm_id": firm_id, "contact_id": id}))
        .await;
    let (kind, purge_on, start_year, end_year, encrypted_names) = query!(
        "SELECT kind, purge_on, engagement_start_year, engagement_end_year, opposing_party_names
         FROM crm_conflict_records WHERE firm_id = {firm_id}"
    )
    .select_one_as::<(
        String,
        Option<Date>,
        Option<i32>,
        Option<i32>,
        laravel::crypt::Encrypted<String>,
    )>()
    .await?
    .unwrap();
    assert_eq!(kind, "ex_cliente");
    assert_eq!(purge_on, None);
    assert_eq!((start_year, end_year), (Some(2023), Some(2027)));
    let names: Vec<String> = serde_json::from_str(encrypted_names.as_str()).unwrap();
    assert!(names.contains(&"Parte de Teste".to_string()));
    assert!(names.contains(&"Parte do processo".to_string()));

    let (_, name_screening) = contact(firm_id, "open").await?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {name_screening}, 'Pessoa de Teste', 'pessoa de teste')"
    )
    .insert()
    .await?;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{name_screening}/verificacoes-de-conflito"
    ))
    .acting_as(&admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_client_record")
    .assert_json_path("report.hits.0.kind", "exact_name");

    let (document_contact, document_screening) = contact(firm_id, "open").await?;
    query!("UPDATE contacts SET name = 'Novo Cliente' WHERE firm_id = {firm_id} AND id = {document_contact}")
        .update()
        .await?;
    let screening_document = laravel::crypt::encrypt_string(client_document)?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
         VALUES ({firm_id}, {document_screening}, 'Empresa Aurora', 'empresa aurora', {screening_document}, {document_index})"
    )
    .insert()
    .await?;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{document_screening}/verificacoes-de-conflito"
    ))
    .acting_as(&admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_client_record")
    .assert_json_path("report.hits.0.kind", "document");
    Ok(())
}

#[laravel::test]
async fn case_only_open_title_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (client_id, case_id) = eligible_closed_client(firm_id).await?;
    let title_id = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: finance_category(firm_id, "honorarios_contratuais").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case_id),
            description: "Título vinculado somente ao processo",
            document_number: None,
            issued_on: "2019-01-01",
            due_on: "2019-02-01",
            competence_month: "2019-01-01",
            amount_cents: 20_000,
            installments: 1,
            created_by: membership_id,
            audit_user_id: actor.id,
        },
    )
    .await?[0];
    assert_eq!(
        query!(
            "SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}"
        )
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?
        .unwrap(),
        (None, Some(case_id))
    );
    assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 0);
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm_id,"id":client_id,"anonymized_at":null}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn nonfinal_charge_on_a_settled_title_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (client_id, case_id) = eligible_closed_client(firm_id).await?;
    let account_id = finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de teste de retenção",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2019-01-01",
            audit_user_id: actor.id,
        },
    )
    .await?;
    payments::create_connection(
        firm_id,
        "asaas",
        "sandbox",
        payments::Credentials {
            api_key: "retention-test-key-not-a-real-secret".into(),
            environment: "sandbox".into(),
        },
        account_id,
        membership_id,
        actor.id,
    )
    .await?;
    payments::save_payer_document(firm_id, client_id, "cpf", "529.982.247-25", membership_id, actor.id).await?;
    let title_id = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: finance_category(firm_id, "honorarios_contratuais").await?,
            default_account_id: None,
            contact_id: Some(client_id),
            legal_case_id: Some(case_id),
            description: "Título quitado com cobrança pendente",
            document_number: None,
            issued_on: "2019-01-01",
            due_on: "2019-02-01",
            competence_month: "2019-01-01",
            amount_cents: 20_000,
            installments: 1,
            created_by: membership_id,
            audit_user_id: actor.id,
        },
    )
    .await?[0];
    let provider = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2019-02-01", &provider, actor.id).await?;
    finance::settle_title(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 20_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2019-03-01",
            created_by: membership_id,
            audit_user_id: actor.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT t.status,ch.status FROM finance_titles t JOIN finance_charges ch ON ch.firm_id=t.firm_id AND ch.title_id=t.id WHERE t.firm_id={firm_id} AND t.id={title_id} AND ch.id={charge_id}")
            .select_one_as::<(String, String)>().await?.unwrap(),
        ("quitado".into(), "cancelamento_pendente".into())
    );
    assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 0);
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm_id,"id":client_id,"anonymized_at":null}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn opposing_debtor_fee_event_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (opposing_id, _) = eligible_closed_client(firm_id).await?;
    let case_owner =
        create!(Contact::factory() { firm_id, contact_type: "client", name: "Cliente de outro processo" }).await?;
    let fee_case = create!(LegalCase::factory() { firm_id, contact_id: Some(case_owner.id) }).await?;
    let event_id = case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id: fee_case.id,
            agreement_id: None,
            kind: "sucumbencia",
            amount_cents: 10_000,
            recognition_on: "2027-01-01",
            client_contact_id: None,
            opposing_contact_id: Some(opposing_id),
            responsible_membership_id: None,
            evidence_reference: Some("Evento de parte contrária"),
            membership_id,
            actor_id: actor.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT opposing_contact_id FROM case_fee_events WHERE firm_id={firm_id} AND id={event_id}")
            .scalar::<i64>()
            .await?,
        Some(opposing_id)
    );
    assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 0);
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm_id,"id":opposing_id,"anonymized_at":null}),
    )
    .await;
    Ok(())
}

/// CED arts. 19–21 and LGPD arts. 7º II and 16 I: no former-client record exists without a party or linked case.
#[laravel::test]
async fn client_without_conflict_evidence_creates_no_record(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let (id, _) = contact(firm_id, "won").await?;
    assert_eq!(sweep_firm(firm_id, date(2047, 3, 15)).await?, 0);
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id}))
        .await;
    app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": id}))
        .await;
    Ok(())
}

/// CED arts. 19–21 and CPC art. 189: sealed counterparties stay exclusively on the case screening path.
#[laravel::test]
async fn sealed_case_counterparties_are_not_copied_into_the_client_registry(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let lawyer = member("autonomo").await?;
    let (client_id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-05-20' WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    let mut case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id) }).await?;
    let secret_party = "Parte Reservada do Processo";
    case.write_text(
        CaseText {
            title: "Processo sigiloso".into(),
            opposing_party: Some(secret_party.into()),
            ..CaseText::default()
        },
        true,
    )
    .await?;
    query!(
        "UPDATE legal_cases SET status = 'closed', opened_on = '2020-03-15', closed_on = '2027-05-20'
         WHERE firm_id = {firm_id} AND id = {case.id}"
    )
    .update()
    .await?;

    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 1);
    let (opposing_parties, encrypted_names) = query!(
        "SELECT opposing_parties, opposing_party_names FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND kind = 'ex_cliente'"
    )
    .select_one_as::<(serde_json::Value, laravel::crypt::Encrypted<String>)>()
    .await?
    .unwrap();
    assert_eq!(opposing_parties, json!([]));
    assert_eq!(encrypted_names.as_str(), "[]");

    let (_, screening) = contact(firm_id, "open").await?;
    let normalized = app::services::crm_conflicts::normalize_name(secret_party);
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {screening}, {secret_party}, {normalized})"
    )
    .insert()
    .await?;
    let response = app
        .post(format!(
            "/erp/crm/funil/oportunidades/{screening}/verificacoes-de-conflito"
        ))
        .acting_as(&lawyer)
        .await;
    response.assert_ok();
    let body = response.json();
    let hits = body["report"]["hits"].as_array().unwrap();
    assert!(
        hits.iter()
            .all(|hit| { hit["name"] != secret_party && hit["source"] != "former_client_record" })
    );
    Ok(())
}

/// CED arts. 19–21 and CC art. 132 §3º: a later case-entry date cannot block the anonymization sweep.
#[laravel::test]
async fn engagement_years_include_the_closure_and_are_capped_at_it(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let (client_id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2020-03-15' WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    let case_id = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id) })
        .await?
        .id;
    query!(
        "UPDATE legal_cases SET status = 'closed', closed_on = '2020-03-15', created_at = '2026-04-01 12:00'
         WHERE firm_id = {firm_id} AND id = {case_id}"
    )
    .update()
    .await?;

    assert_eq!(sweep_firm(firm_id, date(2025, 3, 15)).await?, 1);
    let years = query!(
        "SELECT engagement_start_year, engagement_end_year FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND kind = 'ex_cliente'"
    )
    .select_one_as::<(i32, i32)>()
    .await?
    .unwrap();
    assert_eq!(years, (2020, 2020));
    assert_activity(firm_id, client_id, "crm.contact.anonymized", "client_closed", true).await?;
    Ok(())
}

#[laravel::test]
async fn conflict_record_kind_requires_the_matching_purge_date(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    query!(
        r#"DO $$ BEGIN
             BEGIN
               INSERT INTO crm_conflict_records
                   (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
               VALUES ((SELECT min(id) FROM firms), 'test-name', '[]', 'test-names', CURRENT_DATE, CURRENT_DATE, NULL, 'ex_lead');
               RAISE EXCEPTION 'expected ex_lead NULL purge_on to be rejected';
             EXCEPTION WHEN check_violation THEN NULL;
             END;
             BEGIN
               INSERT INTO crm_conflict_records
                   (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
               VALUES ((SELECT min(id) FROM firms), 'test-name', '[]', 'test-names', CURRENT_DATE, CURRENT_DATE,
                       CURRENT_DATE + 1, 'ex_cliente');
               RAISE EXCEPTION 'expected ex_cliente non-NULL purge_on to be rejected';
             EXCEPTION WHEN check_violation THEN NULL;
             END;
           END $$"#
    )
    .statement()
    .await?;
    app.assert_database_missing("crm_conflict_records", json!({"kind": "ex_lead"}))
        .await;
    app.assert_database_missing("crm_conflict_records", json!({"kind": "ex_cliente"}))
        .await;
    Ok(())
}

/// LGPD arts. 7º VI, 16 I and 18 VI and CED arts. 19–21: enforce confidentiality and tenant boundaries.
#[laravel::test]
async fn erasure_and_conflict_records_are_role_and_tenant_scoped(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let (id, _) = contact(firm_id, "open").await?;
    let (foreign, _) = contact(other, "open").await?;
    let admin = member("admin").await?;
    let lawyer = member("autonomo").await?;
    create_record(
        firm_id,
        &laravel::crypt::encrypt_string("Lead arquivado")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    let client_name = laravel::crypt::encrypt_string("Cliente arquivado")?;
    let empty_opponents = laravel::crypt::encrypt_string("[]")?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
         VALUES ({firm_id}, {client_name}, '[]', {empty_opponents}, '2027-03-15', '2032-09-15', NULL, 'ex_cliente')"
    )
    .insert()
    .await?;
    let record = create_record(
        other,
        &laravel::crypt::encrypt_string("Nome")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    for role in ["colaborador", "supervisionado"] {
        app.post(erasure_path(id))
            .acting_as(&member(role).await?)
            .await
            .assert_forbidden();
    }
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    app.get("/erp/crm/registros-de-conflito")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/ConflictRecords")
        .has_count("records", 2)
        .satisfies("records", |rows: Vec<serde_json::Value>| {
            let kinds: Vec<_> = rows.iter().filter_map(|row| row["kind"].as_str()).collect();
            kinds.contains(&"ex_lead") && kinds.contains(&"ex_cliente")
        });
    app.get(format!("/erp/crm/registros-de-conflito/{record}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(erasure_path(foreign))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(erasure_path(id))
        .acting_as(&lawyer)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    Ok(())
}

/// CED arts. 19–21: former-client records are screened only inside their firm.
#[laravel::test]
async fn former_client_conflict_screening_is_firm_scoped(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let admin = member("admin").await?;
    let (contact_id, opportunity_id) = contact(firm_id, "open").await?;
    let name = laravel::crypt::encrypt_string("Cliente Confidencial")?;
    let opponents = laravel::crypt::encrypt_string("[]")?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
         VALUES ({other}, {name}, '[]', {opponents}, '2027-03-15', '2027-09-15', NULL, 'ex_cliente')"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {opportunity_id}, 'Cliente Confidencial', 'cliente confidencial')"
    )
    .insert()
    .await?;
    app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": contact_id}))
        .await;
    app.post(format!(
        "/erp/crm/funil/oportunidades/{opportunity_id}/verificacoes-de-conflito"
    ))
    .acting_as(&admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits", json!([]));
    Ok(())
}

async fn create_record(firm_id: i64, name: &str, opponents: &str) -> laravel::Result<i64> {
    Ok(query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, {name}, '[]', {opponents}, '2027-03-15', '2027-09-15', '2032-09-15') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// LGPD arts. 16 I and 18 VI: ordinary deletion must still reject append-only evidence.
#[laravel::test]
async fn plain_deletes_preserve_evidence(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    assert!(
        query!("DELETE FROM contact_consents WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM contact_interactions WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM conflict_clearances WHERE firm_id = {firm_id}")
            .delete()
            .await
            .is_err()
    );
    let record = create_record(
        firm_id,
        &laravel::crypt::encrypt_string("Nome")?,
        &laravel::crypt::encrypt_string("[]")?,
    )
    .await?;
    assert!(
        query!("DELETE FROM crm_conflict_records WHERE firm_id = {firm_id} AND id = {record}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

const OLD_KEY: &str = "test-only-old-key-for-conflicts!";

fn previous_key_app() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

/// LGPD arts. 7º II and 16 I and CED arts. 19–21 and 35–36: preserve ex-client names through key rotation.
#[laravel::test(app = previous_key_app)]
async fn rotates_ex_client_conflict_secrets_and_indexes(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypted, Encrypter};

    let firm_id = seed(&app).await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let subject_digits = "52998224725";
    let opponent_digits = "12345678000195";
    let subject_name = old.encrypt_string("Nome")?;
    let subject_document = old.encrypt_string(subject_digits)?;
    let opponents = old.encrypt_string("[\"Outra pessoa\"]")?;
    let party_document = old.encrypt_string(opponent_digits)?;
    let parties = json!([{
        "name_key": "outra pessoa",
        "document": party_document,
        "document_index": "old-opponent-index"
    }]);
    let id = query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
          triage_date, erased_on, purge_on, kind)
         VALUES ({firm_id}, {subject_name}, {subject_document}, 'old-subject-index', {parties}, {opponents},
                 '2027-03-15', '2032-09-15', NULL, 'ex_cliente')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.command("sealed:rotate-keys").await.assert_successful();
    let (subject, opponents, document, subject_index, parties) = query!(
        "SELECT subject_name, opposing_party_names, subject_document, subject_document_index, opposing_parties
         FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND id = {id} AND kind = 'ex_cliente' AND purge_on IS NULL"
    )
    .select_one_as::<(
        Encrypted<String>,
        Encrypted<String>,
        Encrypted<String>,
        String,
        serde_json::Value,
    )>()
    .await?
    .unwrap();
    assert_eq!(subject.as_str(), "Nome");
    assert_eq!(opponents.as_str(), "[\"Outra pessoa\"]");
    assert!(!subject.uses_previous_key() && !opponents.uses_previous_key());
    assert_eq!(document.as_str(), subject_digits);
    assert_eq!(
        subject_index,
        app::services::crm_conflicts::document_index(firm_id, subject_digits)?
    );
    let party = &parties[0];
    assert_eq!(
        laravel::crypt::decrypt_string(party["document"].as_str().unwrap())?,
        opponent_digits
    );
    assert_eq!(
        party["document_index"].as_str(),
        Some(app::services::crm_conflicts::document_index(firm_id, opponent_digits)?.as_str())
    );
    Ok(())
}

/// LGPD arts. 7º VI and 16 I: an explicit client classification does not require a won opportunity.
#[laravel::test]
async fn client_type_takes_precedence_over_lead_outcomes(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (lost, _) = contact(firm_id, "lost").await?;
    let (open, _) = contact(firm_id, "open").await?;
    for id in [lost, open] {
        query!("UPDATE contacts SET contact_type = 'client' WHERE firm_id = {firm_id} AND id = {id}")
            .update()
            .await?;
        assert!(!request_erasure(firm_id, id, actor.id).await?);
        assert_activity(firm_id, id, "crm.contact.erasure_refused", "erasure_request", false).await?;
    }
    assert_eq!(sweep_firm(firm_id, date(2027, 9, 15)).await?, 0);
    for id in [lost, open] {
        app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": id}))
            .await;
    }
    let case_id = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(lost) })
        .await?
        .id;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-05-20' WHERE firm_id={firm_id} AND id={lost}")
        .update()
        .await?;
    query!(
        "UPDATE legal_cases SET status = 'closed', closed_on = '2027-05-20'
            WHERE firm_id = {firm_id} AND id = {case_id}"
    )
    .update()
    .await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 19)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 1);
    assert_activity(firm_id, lost, "crm.contact.anonymized", "client_closed", true).await?;
    Ok(())
}

#[laravel::test]
async fn client_anonymization_waits_for_fee_events_and_rule_23_retention(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (contact_id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contact_type='client',contract_mandate_ended_on='2020-01-01' WHERE firm_id={firm_id} AND id={contact_id}")
        .update()
        .await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(contact_id) }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2019-12-31' WHERE firm_id={firm_id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={actor.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let event_id = case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: None,
            kind: "contratual",
            amount_cents: 10_000,
            recognition_on: "2027-04-01",
            client_contact_id: Some(contact_id),
            opposing_contact_id: None,
            responsible_membership_id: None,
            evidence_reference: Some("Evento pendente"),
            membership_id,
            actor_id: actor.id,
        },
    )
    .await?;
    assert_eq!(sweep_firm(firm_id, date(2030, 1, 1)).await?, 0);
    case_fees::transition_event(
        firm_id,
        event_id,
        "cancelado",
        "2027-04-02",
        "Cancelamento registrado",
        Some("Evento cancelado"),
        membership_id,
        actor.id,
    )
    .await?;
    assert_eq!(sweep_firm(firm_id, date(2024, 12, 31)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2025, 1, 1)).await?, 1);
    Ok(())
}

/// CC art. 132 §3º: the last loss or interaction starts the six-month retention period.
#[laravel::test]
async fn lead_due_dates_use_latest_loss_and_interaction(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (lost, first) = contact(firm_id, "lost").await?;
    query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, lost_at, loss_reason)
            SELECT firm_id, contact_id, 'Segundo atendimento', stage_id, status, '2027-04-15 12:00+00', loss_reason
            FROM opportunities WHERE firm_id = {firm_id} AND id = {first}"
    )
    .insert()
    .await?;
    let (open, _) = contact(firm_id, "open").await?;
    let summary = laravel::crypt::encrypt_string("Contato por e-mail")?;
    query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
            VALUES ({firm_id}, {open}, {actor.id}, 'email', 'saida', '2027-04-15 12:00+00', {summary})"
    )
    .insert()
    .await?;

    assert_eq!(sweep_firm(firm_id, date(2027, 10, 14)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2027, 10, 15)).await?, 2);
    assert_activity(firm_id, lost, "crm.contact.erased", "lost_lead", false).await?;
    assert_activity(firm_id, open, "crm.contact.erased", "no_reply", false).await?;
    Ok(())
}

#[laravel::test]
async fn retention_job_purges_only_due_conflict_records(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let other = create!(Firm::factory() {}).await?.id;
    let today = app::services::retention::today()?;
    let tomorrow = today.tomorrow()?;
    let name = laravel::crypt::encrypt_string("Nome")?;
    let opponents = laravel::crypt::encrypt_string("[]")?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, {name}, '[]', {opponents}, {today}, {today}, {today}),
                ({other}, {name}, '[]', {opponents}, {today}, {today}, {tomorrow})"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
         VALUES ({firm_id}, {name}, '[]', {opponents}, {today}, {today}, NULL, 'ex_cliente')"
    )
    .insert()
    .await?;

    app::jobs::ApplyCrmRetention.handle().await?;
    app.assert_database_missing("crm_conflict_records", json!({"firm_id": firm_id, "kind": "ex_lead"}))
        .await;
    app.assert_database_has("crm_conflict_records", json!({"firm_id": other, "purge_on": tomorrow}))
        .await;
    let twenty_years_later = app::support::civil_periods::add_years_cc132(today, 20);
    sweep_firm(firm_id, twenty_years_later).await?;
    app.assert_database_has(
        "crm_conflict_records",
        json!({"firm_id": firm_id, "kind": "ex_cliente", "purge_on": null}),
    )
    .await;
    Ok(())
}

#[laravel::test(app = previous_key_app)]
async fn rotated_conflict_documents_match_with_only_the_current_key(app: Application) -> laravel::Result<()> {
    use app::services::crm_conflicts::{document_index, screen};
    use laravel::crypt::{Cipher, Encrypter};

    let firm_id = seed(&app).await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let subject_digits = "52998224725";
    let opponent_digits = "12345678000195";
    let subject_document = old.encrypt_string(subject_digits)?;
    let subject_name = old.encrypt_string("Antigo titular")?;
    let opponent_names = old.encrypt_string("[\"Antiga parte\"]")?;
    let parties = json!([{
        "name_key": "antiga parte",
        "document": old.encrypt_string(opponent_digits)?,
        "document_index": "old-opponent-index"
    }]);
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
          triage_date, erased_on, purge_on)
         VALUES ({firm_id}, {subject_name}, {subject_document}, 'old-subject-index', {parties}, {opponent_names},
                 '2027-03-15', '2027-09-15', '2032-09-15')"
    )
    .insert()
    .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let current_key = app.config().app.key.clone().unwrap();
    let database = laravel::db::manager();
    // Reuse the test transaction while booting an encrypter without previous keys.
    let current_only = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("GEMINI_API_KEY", "")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .with_services(move |services| {
            services.instance_as::<laravel::db::DatabaseManager>(database.into());
        })
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_KEY", current_key)
        .with_env("APP_PREVIOUS_KEYS", "")
        .create();
    current_only.scope(async || {
        assert!(laravel::config().app.previous_keys.is_empty());
        let actor = member("admin").await?;
        let (id, opportunity_id) = contact(firm_id, "open").await?;
        let index = document_index(firm_id, subject_digits)?;
        let document = laravel::crypt::encrypt_string(subject_digits)?;
        query!(
            "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
             VALUES ({firm_id}, {opportunity_id}, 'Companhia Aurora', 'companhia aurora', {document}, {index})"
        )
        .insert()
        .await?;
        query!(
            "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
                VALUES ({firm_id}, {id}, 'Empresa Horizonte', {opponent_digits})"
        )
        .insert()
        .await?;

        let opportunity = Opportunity::find_or_fail(opportunity_id).await?;
            let report = serde_json::to_value(screen(&opportunity, &actor, false).await?.report).unwrap();
            let hits = report["hits"].as_array().unwrap();
            assert_eq!(hits.len(), 2);
            for hit in hits {
                assert_eq!(hit["kind"], "document");
                assert_eq!(hit["source"], "former_lead_record");
            }
            Ok(())
        })
        .await
}

#[laravel::test]
async fn merged_lead_retention_uses_moved_interaction_and_opposing_party(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let (source, opportunity) = contact(firm_id, "open").await?;
    let (target, _) = contact(firm_id, "open").await?;
    let summary = laravel::crypt::encrypt_string("Contato por e-mail")?;
    query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, opportunity_id, author_user_id, kind, direction, occurred_at, summary)
         VALUES ({firm_id}, {source}, {opportunity}, {actor.id}, 'email', 'saida', '2027-04-15 12:00+00', {summary})"
    ).insert().await?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste')"
    )
    .insert()
    .await?;
    Box::pin(async {
        app.post(format!("/erp/crm/contatos/{source}/mesclar"))
            .acting_as(&actor)
            .json(json!({"target_contact_id": target}))
            .await
    })
    .await
    .assert_redirect_to(format!("/erp/crm/contacts/{target}"));
    assert_eq!(sweep_firm(firm_id, date(2027, 10, 14)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2027, 10, 15)).await?, 1);
    assert_activity(firm_id, target, "crm.contact.erased", "no_reply", true).await?;
    app.assert_database_has("crm_conflict_records", json!({"firm_id": firm_id}))
        .await;
    Ok(())
}

#[laravel::test]
async fn erasing_a_lead_keeps_documents_under_legal_hold_or_inside_their_retention(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let actor = member("admin").await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let (lead, _) = contact(firm_id, "open").await?;
    let mut ids = Vec::new();
    for title in ["Sem trava", "Em litígio", "Guarda vigente"] {
        let document = app::services::vault::store_bytes(
            firm_id,
            app::services::vault::NewDocument {
                title,
                kind: "other",
                legal_case_id: None,
                contact_id: Some(lead),
                uploaded_by_id: Some(actor.id),
                retention_obligation: false,
                source_filing_proof_id: None,
                record_upload: true,
            },
            b"%PDF-1.7\n%binary\n%%EOF".to_vec(),
        )
        .await?;
        ids.push(document.id);
    }
    let (held, inside) = (ids[1], ids[2]);
    query!("UPDATE vault_documents SET legal_hold = TRUE WHERE id = {held}")
        .update()
        .await?;
    query!("UPDATE vault_documents SET retention_ends_on = CURRENT_DATE + 30 WHERE id = {inside}")
        .update()
        .await?;

    assert!(request_erasure(firm_id, lead, actor.id).await?);

    let erased = |id: i64| async move {
        Ok::<bool, laravel::Error>(
            query!("SELECT erased_at IS NOT NULL FROM vault_documents WHERE id = {id}")
                .scalar::<bool>()
                .await?
                .unwrap_or(false),
        )
    };
    assert!(erased(ids[0]).await?);
    assert!(!erased(held).await?, "legal hold (#65) blocks the lead purge");
    assert!(!erased(inside).await?, "an unfinished retention period blocks it too");
    let unlinked = query!("SELECT count(*) FROM vault_documents WHERE id IN ({held}, {inside}) AND contact_id IS NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(unlinked, Some(2), "the link to the erased lead is still cut");
    Ok(())
}
