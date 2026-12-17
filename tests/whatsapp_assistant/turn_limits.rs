use app::models::{Contact, Firm, Task, WhatsappConnection, WhatsappThread};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, enable_firm_ai, seed_user_with_permission, sign_payload,
    webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn hourly_turn_rate_limit_caps_llm_calls(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    create!(WhatsappConnection {
        firm_id: firm.id,
        waba_id: "waba-rl".to_string(),
        phone_number_id: "pn-rl".to_string(),
        access_token_encrypted: "tok".to_string(),
        verify_token_encrypted: "verify-secret".to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await?;

    let client = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente Flood".to_string(),
        phone: Some("+55 11 98888-7777".to_string()),
    })
    .await?;
    let _ = client;

    let now = laravel::now();
    let bucket_epoch = now.timestamp().as_second() - now.timestamp().as_second().rem_euclid(3600);
    let bucket_start = laravel::time::Timestamp::from_second(bucket_epoch).unwrap();
    let phone_hash = app::services::whatsapp::webhook::phone_hash_for_firm(firm.id, "+5511988887777");
    laravel::db::query!(
        "INSERT INTO whatsapp_hourly_turn_caps (firm_id, phone_hash, bucket_start, turn_count)
         VALUES ({firm.id}, {phone_hash}, {bucket_start}, 20)"
    )
    .insert()
    .await?;

    let body = webhook_payload(
        "pn-rl",
        "wamid.rl21",
        "5511988887777",
        "Mensagem 21",
        now.timestamp().as_second(),
    );
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body))
        .body(body)
        .await
        .assert_status(200);

    assert_eq!(scripted.requests().len(), 0);
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    assert!(
        fake_wa.sent.lock().unwrap()[0]
            .body
            .contains("atendimento automático está indisponível")
    );
    assert_eq!(
        Task::query()
            .filter(Task::firm_id.eq(firm.id) & Task::area.eq("crm"))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn privacy_notice_claim_is_atomic_across_sequential_calls(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let mut thread = create!(WhatsappThread {
        firm_id: firm.id,
        phone_hash: "atomic-notice-hash".to_string(),
        phone_encrypted: "+5511977778888".to_string(),
    })
    .await?;

    let first = app::services::whatsapp::assistant::claim_privacy_notice(firm.id, &mut thread).await?;
    let second = app::services::whatsapp::assistant::claim_privacy_notice(firm.id, &mut thread).await?;
    assert!(first);
    assert!(!second);

    Ok(())
}
