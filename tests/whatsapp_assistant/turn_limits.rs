use app::models::{Firm, WhatsappThread};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, connect_whatsapp, crm_task_count, current_hour_start,
    deliver_webhook, enable_firm_ai, seed_client, seed_user_with_permission, webhook_payload,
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
    connect_whatsapp(firm.id, "waba-rl", "pn-rl", "tok", "verify-secret").await?;
    seed_client(firm.id, "Cliente Flood", "+55 11 98888-7777").await?;

    let bucket_start = current_hour_start();
    let phone_hash = app::services::whatsapp::webhook::phone_hash_for_firm(firm.id, "+5511988887777")?;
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
        laravel::now().timestamp().as_second(),
    );
    deliver_webhook(&app, body).await;

    assert_eq!(scripted.requests().len(), 0);
    assert_fallback_sent_with_one_handover_task(&fake_wa, firm.id).await
}

async fn assert_fallback_sent_with_one_handover_task(
    fake_wa: &FakeWhatsappClient,
    firm_id: i64,
) -> laravel::Result<()> {
    assert_eq!(fake_wa.sent.lock().unwrap().len(), 1);
    assert!(
        fake_wa.sent.lock().unwrap()[0]
            .body
            .contains("atendimento automático está indisponível")
    );
    assert_eq!(crm_task_count(firm_id).await?, 1);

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
