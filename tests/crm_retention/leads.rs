use app::models::{Firm, LegalCase, User};
use app::services::{
    crm_retention::{request_erasure, sweep_firm},
    finance, finance_collection,
};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::date;
use laravel::{db::query, model::create};

use super::{assert_activity, contact, erasure_path, finance_category, firm_member, member, seed};

/// LGPD arts. 15 I, 16 I and IV and CC art. 132 §3º: erase on the six-month date with aggregate upserts.
#[laravel::test]
async fn due_leads_roll_up_by_outcome_and_firm(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    assert_funnel_aggregates(&app, firm_id, other).await;
    assert_activity(firm_id, lost, "crm.contact.erased", "lost_lead", false).await?;
    assert_activity(firm_id, open, "crm.contact.erased", "no_reply", false).await?;
    Ok(())
}

async fn assert_funnel_aggregates(app: &Application, firm_id: i64, other: i64) {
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
}

/// LGPD art. 18 VI, arts. 7º VI and 16 I, and CED arts. 19–21: keep only the minimum conflict record.
#[laravel::test]
async fn erasure_retains_conflict_evidence_and_purges_on_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let (id, opportunity) = contact(firm_id, "open").await?;
    erase_leads_without_evidence_and_with_an_issued_proposal(&app, firm_id, &actor).await?;
    let digits = "52998224725";
    seed_opposing_party(firm_id, opportunity, digits).await?;
    app.post(erasure_path(id))
        .acting_as(&actor)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    assert_activity(firm_id, id, "crm.contact.erased", "erasure_request", true).await?;
    assert_retained_document(firm_id, digits).await?;
    assert_former_lead_record_hits(&app, firm_id, &actor).await?;
    assert_conflict_records_purge_on_due_date(&app, firm_id).await?;
    Ok(())
}

async fn erase_leads_without_evidence_and_with_an_issued_proposal(
    app: &Application,
    firm_id: i64,
    actor: &User,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn seed_opposing_party(firm_id: i64, opportunity: i64, digits: &str) -> laravel::Result<()> {
    let document = laravel::crypt::encrypt_string(digits)?;
    let index = app::services::crm_conflicts::document_index(firm_id, digits)?;
    query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
         VALUES ({firm_id}, {opportunity}, 'Parte de Teste', 'parte de teste', {document}, {index})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn assert_retained_document(firm_id: i64, digits: &str) -> laravel::Result<()> {
    let retained_document = query!(
        "SELECT opposing_parties->0->>'document' FROM crm_conflict_records
         WHERE firm_id = {firm_id} AND jsonb_array_length(opposing_parties) = 1"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert_eq!(laravel::crypt::decrypt_string(&retained_document)?, digits);
    Ok(())
}

async fn assert_former_lead_record_hits(app: &Application, firm_id: i64, actor: &User) -> laravel::Result<()> {
    let (_, screening) = contact(firm_id, "open").await?;
    app.post(format!("/erp/crm/funil/oportunidades/{screening}/partes-contrarias"))
        .acting_as(actor)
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
    .acting_as(actor)
    .await
    .assert_ok()
    .assert_json_path("report.hits.0.source", "former_lead_record")
    .assert_json_path("report.hits.0.name", "");
    Ok(())
}

async fn assert_conflict_records_purge_on_due_date(app: &Application, firm_id: i64) -> laravel::Result<()> {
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
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let (contact_id, _) = contact(firm_id, "open").await?;
    query!("UPDATE contacts SET email='collection-erasure@example.test' WHERE firm_id={firm_id} AND id={contact_id}")
        .update()
        .await?;
    let billing = Billing::new(firm_id, &actor).await?;
    let title_id = billing
        .receivable(contact_id, None, "Honorários vencidos", "DOC-ERASURE", 10_000)
        .await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::sweep(laravel::now().into()).await?;
    assert_lead_schedule_is_held_without_recipient(firm_id, contact_id, title_id).await?;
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
    assert_eq!(count_reminders(firm_id, title_id, true).await?, 0);
    assert!(count_reminders(firm_id, title_id, false).await? > 0);
    assert_eq!(count_outbox(firm_id, contact_id).await?, 0);
    client_collection_follows_its_title(&app, &billing).await
}

/// Reminders go only to client contacts, so a lead's schedule is held without a recipient.
async fn assert_lead_schedule_is_held_without_recipient(
    firm_id: i64,
    contact_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    assert_eq!(count_outbox(firm_id, contact_id).await?, 0);
    assert!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND status='sem_destinatario'"
        )
        .scalar::<i64>()
        .await?
        .unwrap()
            > 0
    );
    Ok(())
}

async fn client_collection_follows_its_title(app: &Application, billing: &Billing) -> laravel::Result<()> {
    let firm_id = billing.firm_id;
    let (client_id, case_id) = closed_case_client(firm_id).await?;
    let title = billing
        .receivable(client_id, Some(case_id), "Honorários de cliente", "DOC-CLIENTE", 20_000)
        .await?;
    finance_collection::sweep(laravel::now().into()).await?;
    // The 2027-02-08 title's D+30 reminder (due 2027-03-10) is pending; older offsets expired as backlog_expirado (#437).
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={client_id} AND status='pendente'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    assert_eq!(sweep_firm(firm_id, date(2032, 3, 10)).await?, 0);
    app.assert_database_has("contacts", json!({"firm_id": firm_id, "id": client_id}))
        .await;
    finance::cancel_title(firm_id, title, "Cobrança encerrada", billing.actor_id).await?;
    assert_eq!(sweep_firm(firm_id, date(2032, 3, 10)).await?, 1);
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={client_id} AND status='cancelado'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );
    assert_eq!(count_reminders(firm_id, title, true).await?, 0);
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": client_id, "name": "Cliente anonimizado"}),
    )
    .await;
    Ok(())
}

async fn closed_case_client(firm_id: i64) -> laravel::Result<(i64, i64)> {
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
    Ok((client_id, legal_case.id))
}

async fn count_outbox(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm_id} AND contact_id={contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn count_reminders(firm_id: i64, title_id: i64, active: bool) -> laravel::Result<i64> {
    Ok(query!(
        "SELECT count(*) FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND active={active}"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// Finance context shared by the receivable titles this test creates.
struct Billing {
    firm_id: i64,
    category_id: i64,
    created_by: i64,
    actor_id: i64,
}

impl Billing {
    async fn new(firm_id: i64, actor: &User) -> laravel::Result<Self> {
        Ok(Self {
            firm_id,
            category_id: finance_category(firm_id, "honorarios_contratuais").await?,
            created_by: firm_member(firm_id, actor.id).await?,
            actor_id: actor.id,
        })
    }

    async fn receivable(
        &self,
        contact_id: i64,
        legal_case_id: Option<i64>,
        description: &str,
        document_number: &str,
        amount_cents: i64,
    ) -> laravel::Result<i64> {
        finance::create_titles(
            self.firm_id,
            finance::NewTitle {
                kind: "receber",
                category_id: self.category_id,
                default_account_id: None,
                contact_id: Some(contact_id),
                legal_case_id,
                description,
                document_number: Some(document_number),
                issued_on: "2027-02-01",
                due_on: "2027-02-08",
                competence_month: "2027-02-01",
                amount_cents,
                installments: 1,
                created_by: self.created_by,
                audit_user_id: self.actor_id,
            },
        )
        .await?
        .first()
        .copied()
        .ok_or_else(|| laravel::abort(500))
    }
}
