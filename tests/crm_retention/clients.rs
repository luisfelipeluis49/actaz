use app::models::legal_case::CaseText;
use app::models::{Contact, LegalCase, User};
use app::services::{case_fees, crm_retention::sweep_firm, finance, nfse, payments};
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use laravel::{db::query, model::create};

use super::{
    assert_activity, contact, eligible_closed_client, erasure_path, finance_category, firm_member, member, seed,
};

/// EOAB arts. 25 and 25-A, CC arts. 132 §3º and 206 §5º II and LGPD arts. 7º VI, 15 I and 16 I.
#[laravel::test]
async fn client_requires_closed_cases_and_is_anonymized_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-05-20' WHERE firm_id={firm_id} AND id={id}")
        .update()
        .await?;
    let client_document = "12345678000195";
    let document_index = seed_client_registry(firm_id, id, opportunity, client_document).await?;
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
    close_cases(firm_id, id, case_id).await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 19)).await?, 0);
    assert_eq!(sweep_firm(firm_id, date(2032, 5, 20)).await?, 1);
    assert_activity(firm_id, id, "crm.contact.anonymized", "client_closed", true).await?;
    assert_client_is_anonymized(&app, firm_id, id, case_id).await;
    assert_ex_client_conflict_record(firm_id).await?;
    assert_name_screening_hits_former_client(&app, &admin, firm_id).await?;
    assert_document_screening_hits_former_client(&app, &admin, firm_id, client_document, &document_index).await?;
    Ok(())
}

/// Registers the client's CNPJ and an opposing party carrying it; returns the firm-scoped document index.
async fn seed_client_registry(
    firm_id: i64,
    id: i64,
    opportunity: i64,
    client_document: &str,
) -> laravel::Result<String> {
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
    Ok(document_index)
}

async fn close_cases(firm_id: i64, id: i64, case_id: i64) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_client_is_anonymized(app: &Application, firm_id: i64, id: i64, case_id: i64) {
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
}

async fn assert_ex_client_conflict_record(firm_id: i64) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_name_screening_hits_former_client(
    app: &Application,
    admin: &User,
    firm_id: i64,
) -> laravel::Result<()> {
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
    .acting_as(admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_client_record")
    .assert_json_path("report.hits.0.kind", "exact_name");
    Ok(())
}

async fn assert_document_screening_hits_former_client(
    app: &Application,
    admin: &User,
    firm_id: i64,
    client_document: &str,
    document_index: &str,
) -> laravel::Result<()> {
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
    .acting_as(admin)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_client_record")
    .assert_json_path("report.hits.0.kind", "document");
    Ok(())
}

#[laravel::test]
async fn case_only_open_title_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (client_id, case_id) = eligible_closed_client(firm_id).await?;
    let title_id = old_receivable(
        firm_id,
        &actor,
        membership_id,
        (None, case_id),
        "Título vinculado somente ao processo",
    )
    .await?;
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

/// A 2019 receivable linked to the given contact and case.
async fn old_receivable(
    firm_id: i64,
    actor: &User,
    membership_id: i64,
    (contact_id, case_id): (Option<i64>, i64),
    description: &str,
) -> laravel::Result<i64> {
    Ok(finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: finance_category(firm_id, "honorarios_contratuais").await?,
            default_account_id: None,
            contact_id,
            legal_case_id: Some(case_id),
            description,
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
    .await?[0])
}

#[laravel::test]
async fn nonfinal_charge_on_a_settled_title_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (client_id, case_id) = eligible_closed_client(firm_id).await?;
    let account_id = connect_payments(firm_id, &actor, membership_id, client_id).await?;
    let title_id = old_receivable(
        firm_id,
        &actor,
        membership_id,
        (Some(client_id), case_id),
        "Título quitado com cobrança pendente",
    )
    .await?;
    let provider = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2019-02-01", &provider, actor.id).await?;
    settle_in_full(firm_id, title_id, account_id, membership_id, &actor).await?;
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

async fn settle_in_full(
    firm_id: i64,
    title_id: i64,
    account_id: i64,
    membership_id: i64,
    actor: &User,
) -> laravel::Result<()> {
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
    Ok(())
}

/// Opens a bank account and a sandbox payment connection and stores the client's payer document.
async fn connect_payments(firm_id: i64, actor: &User, membership_id: i64, client_id: i64) -> laravel::Result<i64> {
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
    Ok(account_id)
}

/// The answers about who pays go away with the client's number (#479).
#[laravel::test]
async fn erasure_takes_the_answers_about_who_pays(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let membership_id = firm_member(firm_id, actor.id).await?;
    let (id, _) = eligible_closed_client(firm_id).await?;
    payments::save_payer_document(firm_id, id, "cnpj", "99999999000191", membership_id, actor.id).await?;
    let mut details = nfse::ClientDetails::default();
    details.set_payer(Some("2"), Some(true))?;
    nfse::save_client_details(firm_id, id, actor.id, details).await?;
    app.assert_database_has(
        "finance_contact_documents",
        json!({"contact_id":id,"public_body_level":"2","csll_agreement":true}),
    )
    .await;
    // A number that waited for a person since before ADR 0096, and whom to talk to at the company.
    query!("UPDATE contacts SET tax_document_encrypted='old', contact_person='Joana Teste' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(sweep_firm(firm_id, date(2040, 1, 1)).await?, 1);
    app.assert_database_missing("finance_contact_documents", json!({"contact_id":id}))
        .await;
    app.assert_database_has(
        "contacts",
        json!({"id":id,"tax_document_encrypted":null,"contact_person":null}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn opposing_debtor_fee_event_blocks_client_sweep(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
            fee_target: Some("nenhum"),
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
    let firm_id = seed().await?;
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
    let firm_id = seed().await?;
    let lawyer = member("autonomo").await?;
    let (client_id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-05-20' WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    let secret_party = "Parte Reservada do Processo";
    closed_sealed_case(firm_id, client_id, secret_party).await?;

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
    assert_screening_hides_sealed_party(&app, &lawyer, firm_id, secret_party).await
}

async fn closed_sealed_case(firm_id: i64, client_id: i64, secret_party: &str) -> laravel::Result<()> {
    let mut case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id) }).await?;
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
    Ok(())
}

async fn assert_screening_hides_sealed_party(
    app: &Application,
    lawyer: &User,
    firm_id: i64,
    secret_party: &str,
) -> laravel::Result<()> {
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
        .acting_as(lawyer)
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
