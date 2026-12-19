use app::models::Firm;
use app::models::contact_consent::{ConsentPurpose, active_grant_for};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{assert_public_responses_equal, contact, member, seed, submission};

#[laravel::test]
async fn duplicate_form_preserves_response_and_stores_evidence(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    assert_consent_evidence(firm_id, second.id).await?;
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

async fn assert_consent_evidence(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    for purpose in ["newsletter", "service_sensitive_data"] {
        let (ip, agent, hash) = query!(
            "SELECT ip_address, user_agent, text_hash FROM contact_consents
             WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND purpose = {purpose}
             AND text_version = '2026-12-04.v1' AND status = 'active' AND recorded_at IS NOT NULL"
        )
        .select_one_as::<(String, String, String)>()
        .await?
        .unwrap();
        assert_eq!(laravel::crypt::decrypt_string(&ip)?, "192.0.2.42");
        assert_eq!(laravel::crypt::decrypt_string(&agent)?, "CRM integration test");
        assert_eq!(hash.len(), 64);
    }
    Ok(())
}

#[laravel::test]
async fn chatbot_matches_phone_and_email_wins_over_phone(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    post_chatbot_lead(&app).await;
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
    assert_no_interactions(firm_id, by_phone).await?;

    // Verified staff entry matches email over phone
    capture_verified_staff_entry(firm_id, admin.id).await?;
    app.assert_database_has(
        "contact_interactions",
        json!({ "firm_id": firm_id, "contact_id": by_email, "channel": "manual" }),
    )
    .await;
    Ok(())
}

async fn assert_no_interactions(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM contact_interactions WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

async fn post_chatbot_lead(app: &Application) {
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
}

async fn capture_verified_staff_entry(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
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
            actor_user_id: Some(admin_id),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn matching_is_tenant_scoped_and_excludes_ineligible_contacts(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let other = second_firm(firm_id).await?;
    let email = "eligibility@example.test";
    let phone = "11999876543";
    resubmit(&app, email, phone).await;
    let id = contact(firm_id, email).await?.id;
    submit_to_second_firm(&app, email, phone).await;
    contact(other, email).await?;
    query!("UPDATE contacts SET contact_type = 'client' WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    resubmit(&app, email, phone).await;
    let (second,) = query!("SELECT max(id) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .select_one_as::<(i64,)>()
        .await?
        .unwrap();
    assert!(second > id);
    query!("UPDATE contacts SET anonymized_at = now() WHERE firm_id = {firm_id} AND id = {second}")
        .update()
        .await?;
    resubmit(&app, email, phone).await;
    let third = query!("SELECT max(id) FROM contacts WHERE firm_id = {firm_id} AND email = {email}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(third > second);
    lose_opportunities(firm_id, third).await?;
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

async fn resubmit(app: &Application, email: &str, phone: &str) {
    submission(app, email, phone, "0")
        .await
        .assert_redirect_back_without_errors();
}

async fn submit_to_second_firm(app: &Application, email: &str, phone: &str) {
    submission(app, email, phone, "0")
        .header("Host", "second.example.test")
        .from("http://second.example.test/contato")
        .await
        .assert_redirect_back_without_errors();
}

async fn second_firm(firm_id: i64) -> laravel::Result<i64> {
    let identity = Firm::find_or_fail(firm_id).await?.public_site_identity;
    Ok(create!(Firm::factory() {
        domain: Some("second.example.test".to_owned()),
        public_site_identity: identity,
    })
    .await?
    .id)
}

async fn lose_opportunities(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!(
        "UPDATE opportunities SET status = 'lost', lost_at = now(), loss_reason = 'preco',
            stage_id = (SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'lost')
            WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn simultaneous_submissions_create_one_lead(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
async fn phone_match_records_consent_for_submitted_email(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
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
    let firm_id = seed().await?;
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
