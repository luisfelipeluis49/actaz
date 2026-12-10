use app::models::contact_consent::{ConsentPurpose, active_grant_for};
use app::models::{Contact, Firm, LegalCase, User};
use app::services::case_fees;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};

async fn seed(app: &Application) -> laravel::Result<i64> {
    app.seed(app::seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

fn submission(app: &Application, email: &str, phone: &str, consent: &str) -> TestRequest {
    app.post("/contato")
        .from("/contato")
        .header("User-Agent", "CRM integration test")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 42))
        .form([
            ("first_name", "Contato"),
            ("last_name", "Teste"),
            ("email", email),
            ("phone", phone),
            ("message", "Preciso revisar um contrato."),
            ("privacy_acknowledged", "1"),
            ("newsletter", consent),
            ("service_sensitive_data", consent),
            ("consent_text_version", "2026-12-04.v1"),
        ])
}

async fn contact(firm_id: i64, email: &str) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::email.eq(email))
        .first_or_fail()
        .await
}

async fn member(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

fn merge(app: &Application, user: &User, source: i64, target: i64) -> TestRequest {
    app.post(format!("/erp/crm/contatos/{source}/mesclar"))
        .acting_as(user)
        .json(json!({ "target_contact_id": target }))
}

fn assert_public_responses_equal(a: &TestResponse, b: &TestResponse) {
    assert_eq!(a.status(), b.status());
    assert_eq!(a.text(), b.text());
    assert_eq!(a.header("location"), b.header("location"));
    assert_eq!(a.session("status"), b.session("status"));
    assert!(a.session("status").is_some());
}

#[laravel::test]
async fn duplicate_form_preserves_response_and_stores_evidence(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let first = submission(&app, "dedupe@example.test", "11999876543", "0").await;
    first.assert_redirect_back_without_errors();
    let victim = contact(firm_id, "dedupe@example.test").await?;
    let duplicate = submission(&app, "DEDUPE@example.test", "11988765432", "1").await;
    duplicate.assert_redirect_back_without_errors();
    assert_public_responses_equal(&first, &duplicate);
    let id = victim.id;
    let second = contact(firm_id, "DEDUPE@example.test").await?;
    assert_ne!(second.id, id);
    app.assert_database_has("contacts", json!({ "id": id, "phone": "11999876543" }))
        .await;
    let victim_interactions =
        query!("SELECT count(*) FROM contact_interactions WHERE firm_id = {firm_id} AND contact_id = {id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(victim_interactions, Some(0));
    let victim_consents =
        query!("SELECT count(*) FROM contact_consents WHERE firm_id = {firm_id} AND contact_id = {id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(victim_consents, Some(0));
    for purpose in ["newsletter", "service_sensitive_data"] {
        let (ip, agent, hash) = query!(
            "SELECT ip_address, user_agent, text_hash FROM contact_consents
             WHERE firm_id = {firm_id} AND contact_id = {second.id} AND purpose = {purpose}
             AND text_version = '2026-12-04.v1' AND status = 'active' AND recorded_at IS NOT NULL"
        )
        .select_one_as::<(String, String, String)>()
        .await?
        .unwrap();
        assert_eq!(laravel::crypt::decrypt_string(&ip)?, "192.0.2.42");
        assert_eq!(laravel::crypt::decrypt_string(&agent)?, "CRM integration test");
        assert_eq!(hash.len(), 64);
    }
    app.assert_database_has(
        "channel_capture_entries",
        json!({
            "firm_id": firm_id,
            "contact_id": second.id,
            "channel": "website_form",
            "potential_duplicate": true,
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn chatbot_matches_phone_and_email_wins_over_phone(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = member("admin").await?;
    submission(&app, "phone@example.test", "11999876543", "0")
        .await
        .assert_redirect_back_without_errors();
    submission(&app, "email@example.test", "11988765432", "0")
        .await
        .assert_redirect_back_without_errors();
    let by_phone = contact(firm_id, "phone@example.test").await?.id;
    let by_email = contact(firm_id, "email@example.test").await?.id;

    // Anonymous chatbot submission creates a separate flagged contact without touching existing leads
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Contato Teste"),
            ("email", "new@example.test"),
            ("phone", "+55 (11) 99987-6543"),
            ("subject", "Contrato"),
            ("description", "Solicitação de revisão."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    let flagged = contact(firm_id, "new@example.test").await?;
    app.assert_database_has(
        "channel_capture_entries",
        json!({
            "firm_id": firm_id,
            "contact_id": flagged.id,
            "channel": "website_chatbot",
            "potential_duplicate": true,
        }),
    )
    .await;
    assert_eq!(
        query!("SELECT count(*) FROM contact_interactions WHERE firm_id = {firm_id} AND contact_id = {by_phone}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    // Verified staff entry matches email over phone
    app::services::channel_capture::capture(
        firm_id,
        app::services::channel_capture::CaptureChannel::Manual,
        app::services::channel_capture::CaptureSender {
            name: Some("Contato Teste".to_owned()),
            email: Some("email@example.test".to_owned()),
            email_verified: true,
            phone: Some("+55 (11) 99987-6543".to_owned()),
            phone_verified: true,
            ..Default::default()
        },
        app::services::channel_capture::CapturePayload {
            actor_user_id: Some(admin.id),
            ..Default::default()
        },
    )
    .await?;
    app.assert_database_has(
        "contact_interactions",
        json!({ "firm_id": firm_id, "contact_id": by_email, "channel": "manual" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn matching_is_tenant_scoped_and_excludes_ineligible_contacts(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let identity = Firm::find_or_fail(firm_id).await?.public_site_identity;
    let other = create!(Firm::factory() {
        domain: Some("second.example.test".to_owned()),
        public_site_identity: identity,
    })
    .await?
    .id;
    let email = "eligibility@example.test";
    let phone = "11999876543";
    submission(&app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
    let id = contact(firm_id, email).await?.id;
    submission(&app, email, phone, "0")
        .header("Host", "second.example.test")
        .from("http://second.example.test/contato")
        .await
        .assert_redirect_back_without_errors();
    contact(other, email).await?;
    query!("UPDATE contacts SET contact_type = 'client' WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    submission(&app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
    let (second,) = query!("SELECT max(id) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .select_one_as::<(i64,)>()
        .await?
        .unwrap();
    assert!(second > id);
    query!("UPDATE contacts SET anonymized_at = now() WHERE firm_id = {firm_id} AND id = {second}")
        .update()
        .await?;
    submission(&app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
    let third = query!("SELECT max(id) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(third > second);
    query!(
        "UPDATE opportunities SET status = 'lost', lost_at = now(), loss_reason = 'preco',
            stage_id = (SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'lost')
            WHERE firm_id = {firm_id} AND contact_id = {third}"
    )
    .update()
    .await?;
    submission(&app, email, phone, "0")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 43))
        .await
        .assert_redirect_back_without_errors();
    let count = query!("SELECT count(*) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(4));
    Ok(())
}

#[laravel::test]
async fn simultaneous_submissions_create_one_lead(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let email = "parallel@example.test";
    let (first, second) = tokio::join!(
        Box::pin(async { submission(&app, email, "11999876543", "0").await }),
        Box::pin(async { submission(&app, email, "11999876543", "0").await }),
    );
    first.assert_redirect_back_without_errors();
    second.assert_redirect_back_without_errors();
    let count = query!("SELECT count(*) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(2));
    let flagged = query!(
        "SELECT count(*) FROM channel_capture_entries
         WHERE firm_id = {firm_id} AND potential_duplicate = TRUE"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(flagged, Some(1));
    Ok(())
}

#[laravel::test]
async fn merge_moves_evidence_preserves_target_and_keeps_oldest_series(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = member("admin").await?;
    submission(&app, "target@example.test", "11999876543", "0")
        .await
        .assert_redirect_back_without_errors();
    submission(&app, "source@example.test", "11988765432", "1")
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
                "legal_cases": 0, "domicilio_clients": 0 } } }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn merge_checks_firm_role_and_client_direction(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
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
    let firm_id = seed(&app).await?;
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
    let firm_id = seed(&app).await?;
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
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    case_fees::create_agreement(
        firm_id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(source),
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
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;

    let response = merge(&app, &admin, source, target).await;
    response.assert_status(422);
    assert!(response.text().contains("acordos de honorários"));
    app.assert_database_has("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    Ok(())
}

#[laravel::test]
async fn phone_match_records_consent_for_submitted_email(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let phone = "11999876543";
    submission(&app, "old@example.test", phone, "0")
        .await
        .assert_redirect_back_without_errors();
    let old_id = contact(firm_id, "old@example.test").await?.id;
    submission(&app, "NEW@example.test", phone, "1")
        .await
        .assert_redirect_back_without_errors();
    let new_id = contact(firm_id, "NEW@example.test").await?.id;
    assert_ne!(old_id, new_id);
    let purpose = ConsentPurpose::Newsletter;
    assert!(
        active_grant_for(firm_id, old_id, purpose, "old@example.test")
            .await?
            .is_none()
    );
    assert!(
        active_grant_for(firm_id, old_id, purpose, "new@example.test")
            .await?
            .is_none()
    );
    let grant = active_grant_for(firm_id, new_id, purpose, "new@example.test")
        .await?
        .unwrap();
    assert_eq!(grant.authorized_address.as_deref(), Some("new@example.test"));
    let admin = member("admin").await?;
    app.delete(format!("/erp/crm/contacts/{new_id}/consents/newsletter"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{new_id}"));
    assert!(
        active_grant_for(firm_id, new_id, purpose, "new@example.test")
            .await?
            .is_none()
    );
    Ok(())
}

#[laravel::test]
async fn won_opportunity_excludes_a_lead_with_an_open_opportunity(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let email = "won@example.test";
    let phone = "11999876543";
    submission(&app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
    let id = contact(firm_id, email).await?.id;
    query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, won_at)
         SELECT {firm_id}, {id}, 'Atendimento concluído', id, 'won', now()
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'won'"
    )
    .insert()
    .await?;
    submission(&app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
    assert_eq!(
        query!("SELECT count(*) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

#[laravel::test]
async fn merge_moves_whatsapp_threads_messages_portal_access_and_capture_entries(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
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

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));

    app.assert_database_missing("contacts", json!({ "firm_id": firm_id, "id": source }))
        .await;
    app.assert_database_has(
        "whatsapp_threads",
        json!({ "id": thread.id, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "whatsapp_messages",
        json!({ "id": msg.id, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "portal_accesses",
        json!({ "id": access.id, "firm_id": firm_id, "contact_id": target }),
    )
    .await;
    app.assert_database_has(
        "channel_capture_entries",
        json!({ "id": entry.id, "firm_id": firm_id, "contact_id": target }),
    )
    .await;

    // When target already has a portal_accesses row, keep target's access and drop source's on merge.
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
    Box::pin(async { merge(&app, &admin, source2, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));
    app.assert_database_missing("portal_accesses", json!({ "id": source2_access.id }))
        .await;
    app.assert_database_has(
        "portal_accesses",
        json!({ "id": access.id, "firm_id": firm_id, "contact_id": target, "status": "ativo" }),
    )
    .await;

    Ok(())
}
