use app::models::opportunity::Opportunity;
use app::models::{Firm, LegalCase, User};
use app::services::{
    case_fees,
    crm_retention::{request_erasure, sweep_firm},
};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel::{db::query, model::create};

use super::{OLD_KEY, assert_activity, contact, firm_member, member, previous_key_app, seed};

/// LGPD arts. 7º VI and 16 I: an explicit client classification does not require a won opportunity.
#[laravel::test]
async fn client_type_takes_precedence_over_lead_outcomes(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
async fn client_anonymization_waits_for_fee_events_and_rule_23_retention(_: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    let membership_id = firm_member(firm_id, actor.id).await?;
    let event_id = pending_fee_event(firm_id, &actor, membership_id, legal_case.id, contact_id).await?;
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

async fn pending_fee_event(
    firm_id: i64,
    actor: &User,
    membership_id: i64,
    case_id: i64,
    contact_id: i64,
) -> laravel::Result<i64> {
    case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: None,
            kind: "contratual",
            amount_cents: 10_000,
            recognition_on: "2027-04-01",
            fee_target: Some("nenhum"),
            client_contact_id: Some(contact_id),
            opposing_contact_id: None,
            responsible_membership_id: None,
            evidence_reference: Some("Evento pendente"),
            membership_id,
            actor_id: actor.id,
        },
    )
    .await
}

/// CC art. 132 §3º: the last loss or interaction starts the six-month retention period.
#[laravel::test]
async fn lead_due_dates_use_latest_loss_and_interaction(_: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    let firm_id = seed().await?;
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
    let firm_id = seed().await?;
    let subject_digits = "52998224725";
    let opponent_digits = "12345678000195";
    seed_old_key_conflict_record(firm_id, subject_digits, opponent_digits).await?;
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
    current_only
        .scope(async || assert_rotated_documents_match(firm_id, subject_digits, opponent_digits).await)
        .await
}

async fn seed_old_key_conflict_record(
    firm_id: i64,
    subject_digits: &str,
    opponent_digits: &str,
) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypter};

    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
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
    Ok(())
}

async fn assert_rotated_documents_match(
    firm_id: i64,
    subject_digits: &str,
    opponent_digits: &str,
) -> laravel::Result<()> {
    use app::services::crm_conflicts::{document_index, screen};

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
}

#[laravel::test]
async fn merged_lead_retention_uses_moved_interaction_and_opposing_party(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    _: Application,
) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let actor = member("admin").await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let (lead, _) = contact(firm_id, "open").await?;
    let ids = store_lead_documents(firm_id, &actor, lead).await?;
    let (held, inside) = (ids[1], ids[2]);
    query!("UPDATE vault_documents SET legal_hold = TRUE WHERE id = {held}")
        .update()
        .await?;
    query!("UPDATE vault_documents SET retention_ends_on = CURRENT_DATE + 30 WHERE id = {inside}")
        .update()
        .await?;

    assert!(request_erasure(firm_id, lead, actor.id).await?);

    assert!(is_erased(ids[0]).await?);
    assert!(!is_erased(held).await?, "legal hold (#65) blocks the lead purge");
    assert!(
        !is_erased(inside).await?,
        "an unfinished retention period blocks it too"
    );
    let unlinked = query!("SELECT count(*) FROM vault_documents WHERE id IN ({held}, {inside}) AND contact_id IS NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(unlinked, Some(2), "the link to the erased lead is still cut");
    Ok(())
}

async fn store_lead_documents(firm_id: i64, actor: &User, lead: i64) -> laravel::Result<Vec<i64>> {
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
    Ok(ids)
}

async fn is_erased(id: i64) -> laravel::Result<bool> {
    Ok(
        query!("SELECT erased_at IS NOT NULL FROM vault_documents WHERE id = {id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false),
    )
}
