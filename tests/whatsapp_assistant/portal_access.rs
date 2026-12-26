use app::models::{Firm, WhatsappMessage};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use crate::common::encrypted::text;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, completion, connect_whatsapp, current_hour_start, deliver_webhook,
    enable_firm_ai, seed_case, seed_client, seed_portal_access, seed_user_with_permission, webhook_payload,
};

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn revoked_portal_access_and_duplicate_phone_never_expose_cases(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    let scripted = Arc::new(ScriptedProvider::new([
        Ok(completion(
            r#"{"reply":"Não há processos disponíveis no portal.","handover":false,"confidence":"high"}"#,
        )),
        Ok(completion(
            r#"{"reply":"Qual é o seu nome e assunto?","name":null,"subject":null,"urgency":null,"handover":false,"confidence":"high"}"#,
        )),
    ]));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    let mut firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    enable_firm_ai(&mut firm, admin.id, None).await?;
    connect_whatsapp(firm.id, "waba-rev", "pn-rev", "tok", "verify-secret").await?;

    let now_secs = laravel::now().timestamp().as_second();
    assert_revoked_access_hides_case(&app, firm.id, &scripted, now_secs).await?;
    assert_duplicate_phone_hides_case(&app, firm.id, &scripted, now_secs).await
}

/// 1. Revoked portal access -> load_cases_told_on_whatsapp returns empty.
async fn assert_revoked_access_hides_case(
    app: &Application,
    firm_id: i64,
    scripted: &ScriptedProvider,
    now_secs: i64,
) -> laravel::Result<()> {
    let revoked_client = seed_client(firm_id, "Cliente Revogado", "+55 11 91111-2222").await?;
    seed_portal_access(firm_id, revoked_client.id, "revogado").await?;
    seed_case(
        firm_id,
        revoked_client.id,
        "Processo Revogado Secreto",
        Some("Resumo confidencial"),
    )
    .await?;

    let body_rev = webhook_payload(
        "pn-rev",
        "wamid.rev1",
        "5511911112222",
        "Como está meu processo?",
        now_secs,
    );
    deliver_webhook(app, body_rev).await;

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 1);
    let sys_prompt = serde_json::to_string(&reqs[0].turns).unwrap();
    assert!(!sys_prompt.contains("Processo Revogado Secreto"));
    assert!(!sys_prompt.contains("Resumo confidencial"));
    Ok(())
}

/// 2. Two contacts sharing a phone -> treated as unknown (intake flow, no case data) + flagged potential_duplicate.
async fn assert_duplicate_phone_hides_case(
    app: &Application,
    firm_id: i64,
    scripted: &ScriptedProvider,
    now_secs: i64,
) -> laravel::Result<()> {
    let dup_a = seed_client(firm_id, "Duplicado A", "+55 11 92222-3333").await?;
    let _dup_b = seed_client(firm_id, "Duplicado B", "+55 11 92222-3333").await?;
    seed_portal_access(firm_id, dup_a.id, "ativo").await?;
    seed_case(firm_id, dup_a.id, "Caso Duplicado Privado", Some("Não pode vazar")).await?;

    // 1st message: privacy notice (0 LLM calls). 2nd message: intake LLM call, no case data, flagged potential_duplicate.
    let dup1 = webhook_payload("pn-rev", "wamid.dup1", "5511922223333", "Oi", now_secs + 1);
    deliver_webhook(app, dup1).await;
    let dup2 = webhook_payload(
        "pn-rev",
        "wamid.dup2",
        "5511922223333",
        "Quero falar sobre meu caso",
        now_secs + 2,
    );
    deliver_webhook(app, dup2).await;

    let reqs = scripted.requests();
    assert_eq!(reqs.len(), 2);
    let intake_prompt = serde_json::to_string(&reqs[1].turns).unwrap();
    assert!(!intake_prompt.contains("Caso Duplicado Privado"));
    assert!(!intake_prompt.contains("Não pode vazar"));

    let dup_entries = app::models::ChannelCaptureEntry::query()
        .filter(
            app::models::ChannelCaptureEntry::firm_id.eq(firm_id)
                & app::models::ChannelCaptureEntry::potential_duplicate.eq(true),
        )
        .get()
        .await?;
    assert!(!dup_entries.is_empty());

    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn over_cap_31st_message_does_not_error_and_known_client_bypasses_cap(app: Application) -> laravel::Result<()> {
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(fake_wa.clone())));
    app.swap(RuntimeLlmOverride(Some(Arc::new(ScriptedProvider::new([])))));

    let firm = create!(Firm::factory() {}).await?;
    connect_whatsapp(firm.id, "waba-cap", "pn-cap", "tok", "verify-secret").await?;

    // Seed hourly cap at 30 for unknown number +5511933334444.
    let bucket_start = current_hour_start();
    seed_hourly_cap(firm.id, "+5511933334444", bucket_start).await?;

    let now_secs = laravel::now().timestamp().as_second();
    let body31 = webhook_payload("pn-cap", "wamid.cap31", "5511933334444", "Mensagem 31", now_secs);
    deliver_webhook(&app, body31).await;

    assert_over_cap_message_stored_without_contact(firm.id).await?;

    // Known client bypasses the 30/hr new-contact cap even when their phone bucket is at 30.
    let known = seed_client(firm.id, "Cliente Frequente", "+55 11 93333-5555").await?;
    seed_hourly_cap(firm.id, "+5511933335555", bucket_start).await?;

    let body_known = webhook_payload("pn-cap", "wamid.knowncap", "5511933335555", "Olá equipe", now_secs + 1);
    deliver_webhook(&app, body_known).await;

    let known_entry = app::models::ChannelCaptureEntry::query()
        .filter(
            app::models::ChannelCaptureEntry::firm_id.eq(firm.id)
                & app::models::ChannelCaptureEntry::contact_id.eq(known.id),
        )
        .first()
        .await?;
    assert!(known_entry.is_some());

    Ok(())
}

/// Inbound message stored encrypted on thread without a contact_id (no FK crash).
async fn assert_over_cap_message_stored_without_contact(firm_id: i64) -> laravel::Result<()> {
    let msg = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::wamid.eq(Some("wamid.cap31".to_string())))
        .first_or_fail()
        .await?;
    assert_eq!(msg.contact_id, None);
    assert_eq!(text(&msg.body_encrypted), "Mensagem 31");
    Ok(())
}

async fn seed_hourly_cap(firm_id: i64, phone: &str, bucket_start: laravel::time::Timestamp) -> laravel::Result<()> {
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    hasher.update(format!("{firm_id}:phone:{phone}").as_bytes());
    let cap_key = format!("sender:{}", hex::encode(hasher.finalize()));
    laravel::db::query!(
        "INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
         VALUES ({firm_id}, 'whatsapp', {cap_key}, {bucket_start}, 30)"
    )
    .insert()
    .await?;
    Ok(())
}
