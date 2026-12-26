use app::models::contact_consent::{ConsentPurpose, active_grant_for};
use app::models::{Contact, Firm, LegalCase, User};
use app::services::case_fees;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{contact, member, merge, seed, submission};

#[laravel::test]
async fn merge_moves_evidence_preserves_target_and_keeps_oldest_series(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let (source, target) = seed_merge_pair(&app, firm_id, &admin).await?;
    assert_evidence_rows_stay_with_their_contact(firm_id, source, target).await?;

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));
    app.assert_database_missing("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    app.assert_database_has(
        "contacts",
        json!({ "firm_id": firm_id, "id": target, "email": "target@example.test",
        "phone": "11988765432" }),
    )
    .await;
    assert_consents_and_follow_ups_moved(&app, firm_id, target).await?;
    assert_merge_is_logged(&app, firm_id, source, target).await;
    Ok(())
}

async fn seed_merge_pair(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<(i64, i64)> {
    submission(app, "target@example.test", "11999876543", "0")
        .await
        .assert_redirect_back_without_errors();
    submission(app, "source@example.test", "11988765432", "1")
        .await
        .assert_redirect_back_without_errors();
    let target = contact(firm_id, "target@example.test").await?.id;
    let source = contact(firm_id, "source@example.test").await?.id;
    query!("UPDATE contacts SET phone = NULL WHERE firm_id = {firm_id} AND id = {target}")
        .update()
        .await?;
    query!("UPDATE opportunities SET created_at = '2026-01-01' WHERE firm_id = {firm_id} AND contact_id = {target}")
        .update()
        .await?;
    let ciphertext = laravel::crypt::encrypt_string("Resumo de teste")?;
    let admin_id = admin.id;
    query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
        VALUES ({firm_id}, {source}, {admin_id}, 'nota', 'interna', now(), {ciphertext})"
    )
    .insert()
    .await?;
    Ok((source, target))
}

async fn assert_evidence_rows_stay_with_their_contact(firm_id: i64, source: i64, target: i64) -> laravel::Result<()> {
    assert!(
        query!(
            "UPDATE contact_interactions SET contact_id = {target} WHERE firm_id = {firm_id} AND contact_id = {source}"
        )
        .update()
        .await
        .is_err()
    );
    assert!(
        query!("UPDATE contact_consents SET contact_id = {target} WHERE firm_id = {firm_id} AND contact_id = {source}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_consents_and_follow_ups_moved(app: &Application, firm_id: i64, target: i64) -> laravel::Result<()> {
    let purpose = ConsentPurpose::Newsletter;
    assert!(
        active_grant_for(firm_id, target, purpose, "source@example.test")
            .await?
            .is_some()
    );
    assert!(
        active_grant_for(firm_id, target, purpose, "target@example.test")
            .await?
            .is_none()
    );
    let counts = query!(
        "SELECT status, count(*) FROM follow_ups WHERE firm_id = {firm_id} AND contact_id = {target}
                         GROUP BY status ORDER BY status"
    )
    .select_as::<(String, i64)>()
    .await?;
    assert_eq!(counts, vec![("cancelled".to_owned(), 3), ("pending".to_owned(), 3)]);
    app.assert_database_has(
        "follow_ups",
        json!({ "firm_id": firm_id, "contact_id": target, "cancel_reason": "merged" }),
    )
    .await;
    Ok(())
}

async fn assert_merge_is_logged(app: &Application, firm_id: i64, source: i64, target: i64) {
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": firm_id, "action": "crm.contact.merged",
        "metadata": { "source_contact_id": source, "target_contact_id": target,
            "moved": { "opportunities": 1, "interactions": 1, "consents": 2, "follow_ups": 3,
                "checklists": 0, "proposals": 0, "opposing_parties": 0, "conflict_clearances": 0,
                "finance_entry_links": 0,
                "finance_title_links": 0,
                "finance_contact_documents": 0,
                "finance_charges": 0,
                "client_fund_receipts": 0,
                "fee_retention_authorizations": 0,
                "client_fund_statements": 0,
                "client_fund_bank_details": 0,
                "collection_outbox": 0,
                "channel_capture_entries": 1,
                "whatsapp_threads": 0,
                "whatsapp_messages": 0,
                "data_subject_requests": 0,
                "portal_accesses": 0,
                "document_requirements": 0,
                "legal_cases": 0, "domicilio_clients": 0, "publication_watchlists": 0 } } }),
    )
    .await;
}

#[laravel::test]
async fn merge_checks_firm_role_and_client_direction(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let other = create!(Firm::factory() {}).await?.id;
    let source = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" })
        .await?
        .id;
    let target = create!(Contact::factory() { firm_id: firm_id }).await?.id;
    let foreign = create!(Contact::factory() { firm_id: other, name: "Busca Exata" })
        .await?
        .id;
    let admin = member("admin").await?;
    for role in ["colaborador", "supervisionado"] {
        merge(&app, &member(role).await?, source, target)
            .await
            .assert_forbidden();
    }
    merge(&app, &admin, foreign, target).await.assert_not_found();
    merge(&app, &admin, source, foreign).await.assert_not_found();
    merge(&app, &admin, source, target).await.assert_status(422);
    merge(&app, &admin, target, target).await.assert_status(422);
    let local = create!(Contact::factory() { firm_id: firm_id, name: "Busca Exata" })
        .await?
        .id;
    let response = app
        .get(format!("/erp/crm/contatos/{target}/destinos?q=Busca"))
        .acting_as(&admin)
        .await;
    response.assert_ok().assert_json_path("0.id", local);
    let results: Vec<serde_json::Value> = serde_json::from_str(&response.text()).unwrap();
    assert_eq!(results.len(), 1);
    query!("UPDATE contacts SET anonymized_at = now() WHERE firm_id = {firm_id} AND id = {local}")
        .update()
        .await?;
    merge(&app, &admin, local, target).await.assert_status(422);
    merge(&app, &admin, target, local).await.assert_status(422);
    Ok(())
}

#[laravel::test]
async fn merge_refuses_finance_records_and_names_the_blocking_kind(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = create!(Contact::factory() { firm_id, contact_type: "client", name: "Contato com fatura" })
        .await?
        .id;
    let target = create!(Contact::factory() { firm_id, contact_type: "client", name: "Cliente destino" })
        .await?
        .id;
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!(
        "INSERT INTO invoices(firm_id,client_contact_id,competence_month,created_by)
        VALUES({firm_id},{source},'2027-01-01',{member_id})"
    )
    .insert()
    .await?;

    let response = merge(&app, &admin, source, target).await;
    response.assert_status(422);
    assert!(response.text().contains("faturas"));
    app.assert_database_has("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    Ok(())
}

#[laravel::test]
async fn merge_refuses_case_fee_agreements_and_names_the_blocking_kind(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = create!(Contact::factory() { firm_id, contact_type: "client", name: "Contato com acordo" })
        .await?
        .id;
    let target = create!(Contact::factory() { firm_id, contact_type: "client", name: "Cliente destino do acordo" })
        .await?
        .id;
    let legal_case = create!(LegalCase::factory() {
        firm_id,
        contact_id: Some(source),
        title: "Caso com acordo de honorários",
    })
    .await?;
    create_fixed_fee_agreement(firm_id, &admin, legal_case.id, source).await?;

    let response = merge(&app, &admin, source, target).await;
    response.assert_status(422);
    assert!(response.text().contains("acordos de honorários"));
    app.assert_database_has("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    Ok(())
}

async fn create_fixed_fee_agreement(firm_id: i64, admin: &User, case_id: i64, client_id: i64) -> laravel::Result<()> {
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    case_fees::create_agreement(
        firm_id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(100_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato teste de honorários"),
            contract_reference_date: Some("2027-01-10"),
            contract_filed_on: Some("2027-01-15"),
            retention_clause: None,
            effective_on: "2027-01-10",
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn merge_moves_whatsapp_threads_messages_portal_access_and_capture_entries(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Origem WhatsApp".to_owned(),
        phone: Some("11912340001".to_owned()),
    })
    .await?
    .id;
    let target = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Destino Principal".to_owned(),
        phone: Some("11912340002".to_owned()),
    })
    .await?
    .id;
    let records = seed_channel_records(firm_id, source).await?;

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));

    app.assert_database_missing("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    assert_channel_records_moved(&app, firm_id, target, &records).await;
    assert_existing_portal_access_wins(&app, &admin, firm_id, target, records.access).await?;
    Ok(())
}

/// Ids of the channel records attached to the merge source.
struct ChannelRecords {
    thread: i64,
    message: i64,
    access: i64,
    entry: i64,
}

async fn seed_channel_records(firm_id: i64, source: i64) -> laravel::Result<ChannelRecords> {
    let (thread, message) = seed_whatsapp_records(firm_id, source).await?;
    let (access, entry) = seed_portal_and_capture_records(firm_id, source).await?;
    Ok(ChannelRecords {
        thread,
        message,
        access,
        entry,
    })
}

async fn seed_whatsapp_records(firm_id: i64, source: i64) -> laravel::Result<(i64, i64)> {
    let thread = create!(app::models::WhatsappThread {
        firm_id: firm_id,
        contact_id: Some(source),
        phone_hash: "merge-phone-hash".to_owned(),
        phone_encrypted: "+5511912340001".to_owned(),
    })
    .await?;
    let msg = create!(app::models::WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: Some(source),
        direction: "inbound".to_owned(),
        message_type: "text".to_owned(),
        sender_kind: "contact".to_owned(),
        body_encrypted: "Olá".to_owned(),
        event_timestamp: laravel::now().timestamp(),
    })
    .await?;
    Ok((thread.id, msg.id))
}

async fn seed_portal_and_capture_records(firm_id: i64, source: i64) -> laravel::Result<(i64, i64)> {
    let access = create!(app::models::PortalAccess {
        firm_id: firm_id,
        contact_id: source,
        status: "ativo".to_owned(),
        legal_basis: "lgpd_7_v".to_owned(),
    })
    .await?;
    let entry = create!(app::models::ChannelCaptureEntry {
        firm_id: firm_id,
        channel: "whatsapp".to_owned(),
        contact_id: source,
        status: "pending".to_owned(),
        potential_duplicate: false,
        needs_human_reply: true,
        duplicate_candidate_ids: json!([]),
        captured_at: laravel::now().timestamp(),
    })
    .await?;
    Ok((access.id, entry.id))
}

async fn assert_channel_records_moved(app: &Application, firm_id: i64, target: i64, records: &ChannelRecords) {
    app.assert_database_has(
        "whatsapp_threads",
        json!({ "id": records.thread, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "whatsapp_messages",
        json!({ "id": records.message, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "portal_accesses",
        json!({ "id": records.access, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "channel_capture_entries",
        json!({ "id": records.entry, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
}

/// When target already has a portal_accesses row, keep target's access and drop source's on merge.
async fn assert_existing_portal_access_wins(
    app: &Application,
    admin: &User,
    firm_id: i64,
    target: i64,
    access_id: i64,
) -> laravel::Result<()> {
    let source2 = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Origem Com Portal".to_owned(),
    })
    .await?
    .id;
    let source2_access = create!(app::models::PortalAccess {
        firm_id: firm_id,
        contact_id: source2,
        status: "revogado".to_owned(),
        legal_basis: "lgpd_7_v".to_owned(),
    })
    .await?;
    Box::pin(async { merge(app, admin, source2, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));
    app.assert_database_missing("portal_accesses", json!({ "id": source2_access.id }))
        .await;
    app.assert_database_has(
        "portal_accesses",
        json!({ "id": access_id, "firm_id": firm_id, "contact_id": target, "status": "ativo" }),
    )
    .await;
    Ok(())
}
