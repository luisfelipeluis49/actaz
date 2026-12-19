use app::models::{Firm, WhatsappThread, WhatsappWebhookEvent};
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use app::support::blind_index::{ContactMatchKind, contact_match_index};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

const PREVIOUS_KEY: &str = "test-only-old-key-for-wa-phone-h";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

fn legacy_unkeyed_hash(firm_id: i64, normalized_phone: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(firm_id.to_string().as_bytes());
    hasher.update(b":");
    hasher.update(normalized_phone.as_bytes());
    hex::encode(hasher.finalize())
}

fn webhook_payload_json(wamid: &str, from: &str) -> String {
    json!({
        "wamid": wamid,
        "from": from,
        "timestamp": 1_765_000_000_i64,
        "message_type": "text",
        "body": "Olá",
        "profile_name": "Cliente"
    })
    .to_string()
}

#[laravel::test]
async fn phone_hash_is_keyed_and_distinct_per_firm(_: Application) -> laravel::Result<()> {
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let normalized = normalize_whatsapp_phone("5511999998888");

    let hash_a = phone_hash_for_firm(firm_a.id, &normalized)?;
    let hash_b = phone_hash_for_firm(firm_b.id, &normalized)?;
    let unkeyed_a = legacy_unkeyed_hash(firm_a.id, &normalized);
    let contact_wa = contact_match_index(firm_a.id, ContactMatchKind::PhoneWa, &normalized)?;

    assert_eq!(hash_a.len(), 64);
    assert_ne!(hash_a, unkeyed_a);
    assert_ne!(hash_a, hash_b);
    assert_ne!(hash_a, contact_wa);
    Ok(())
}

async fn seed_legacy_rows(firm_id: i64, raw_phone: &str) -> laravel::Result<(i64, i64, i64, i64)> {
    let normalized = normalize_whatsapp_phone(raw_phone);
    let legacy = legacy_unkeyed_hash(firm_id, &normalized);

    let thread = create!(WhatsappThread {
        firm_id,
        phone_hash: legacy.clone(),
        phone_encrypted: normalized.clone(),
    })
    .await?;
    let erased = create!(WhatsappThread {
        firm_id,
        phone_hash: "erased:99999".to_string(),
        phone_encrypted: "[removido]".to_string(),
    })
    .await?;
    let event = create!(WhatsappWebhookEvent {
        firm_id,
        wamid: "wamid.legacy.1".to_string(),
        phone_number_id: "pn-legacy".to_string(),
        phone_hash: Some(legacy),
        payload_encrypted: webhook_payload_json("wamid.legacy.1", raw_phone),
        event_timestamp: laravel::now().timestamp(),
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;
    let scrubbed = create!(WhatsappWebhookEvent {
        firm_id,
        wamid: "wamid.scrubbed.1".to_string(),
        phone_number_id: "pn-legacy".to_string(),
        phone_hash: None,
        payload_encrypted: webhook_payload_json("wamid.scrubbed.1", "[removido]"),
        event_timestamp: laravel::now().timestamp(),
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;
    Ok((thread.id, erased.id, event.id, scrubbed.id))
}

#[laravel::test]
async fn recompute_command_updates_legacy_hashes_idempotently_and_skips_erased(
    app: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let raw_phone = "5511977776666";
    let expected = phone_hash_for_firm(firm.id, &normalize_whatsapp_phone(raw_phone))?;
    let (thread_id, erased_id, event_id, scrubbed_id) = seed_legacy_rows(firm.id, raw_phone).await?;

    app.command("whatsapp:recompute-phone-hashes").await.assert_successful();

    assert_eq!(WhatsappThread::find_or_fail(thread_id).await?.phone_hash, expected);
    assert_eq!(
        WhatsappThread::find_or_fail(erased_id).await?.phone_hash,
        "erased:99999"
    );
    assert_eq!(
        WhatsappWebhookEvent::find_or_fail(event_id)
            .await?
            .phone_hash
            .as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(WhatsappWebhookEvent::find_or_fail(scrubbed_id).await?.phone_hash, None);

    // Second run is a clean idempotent no-op.
    assert_eq!(
        app::services::whatsapp::retention::recompute_phone_hashes().await?,
        (0, 0)
    );
    app.command("whatsapp:recompute-phone-hashes").await.assert_successful();
    assert_eq!(WhatsappThread::find_or_fail(thread_id).await?.phone_hash, expected);
    Ok(())
}

struct RotationFixture {
    old_cipher_thread_id: i64,
    new_cipher_thread_id: i64,
    erased_thread_id: i64,
    old_cipher_event_id: i64,
    new_cipher_event_id: i64,
}

async fn seed_rotation_threads(
    firm_id: i64,
    previous: &Encrypter,
    phone_a: &str,
    phone_b: &str,
) -> laravel::Result<(i64, i64, i64)> {
    let old_ct_a = previous.encrypt_string(phone_a)?;
    let old_ct_erased = previous.encrypt_string("[removido]")?;
    let old_cipher_thread_id = db::query!(
        "INSERT INTO whatsapp_threads (firm_id, phone_hash, phone_encrypted, created_at, updated_at)
         VALUES ({firm_id}, 'stale-hash-a', {old_ct_a}, now(), now()) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    // Ciphertext already under current APP_KEY, but phone_hash still stale.
    let new_cipher_thread = create!(WhatsappThread {
        firm_id,
        phone_hash: "stale-hash-b".to_string(),
        phone_encrypted: phone_b.to_string(),
    })
    .await?;
    let erased_thread_id = db::query!(
        "INSERT INTO whatsapp_threads (firm_id, phone_hash, phone_encrypted, created_at, updated_at)
         VALUES ({firm_id}, 'erased:4242', {old_ct_erased}, now(), now()) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok((old_cipher_thread_id, new_cipher_thread.id, erased_thread_id))
}

async fn seed_rotation_events(
    firm_id: i64,
    previous: &Encrypter,
    raw_a: &str,
    raw_b: &str,
) -> laravel::Result<(i64, i64)> {
    let now = laravel::now().timestamp();
    let old_payload = previous.encrypt_string(&webhook_payload_json("wamid.rot.a", raw_a))?;
    let old_cipher_event_id = db::query!(
        "INSERT INTO whatsapp_webhook_events
         (firm_id, wamid, phone_number_id, phone_hash, payload_encrypted, event_timestamp, status, attempts, created_at, updated_at)
         VALUES ({firm_id}, 'wamid.rot.a', 'pn-rot', 'stale-ev-a', {old_payload}, {now}, 'processed', 1, now(), now())
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let new_cipher_event = create!(WhatsappWebhookEvent {
        firm_id,
        wamid: "wamid.rot.b".to_string(),
        phone_number_id: "pn-rot".to_string(),
        phone_hash: Some("stale-ev-b".to_string()),
        payload_encrypted: webhook_payload_json("wamid.rot.b", raw_b),
        event_timestamp: now,
        status: "processed".to_string(),
        attempts: 1,
    })
    .await?;
    Ok((old_cipher_event_id, new_cipher_event.id))
}

async fn seed_rotation_fixture(firm_id: i64, raw_a: &str, raw_b: &str) -> laravel::Result<RotationFixture> {
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let phone_a = normalize_whatsapp_phone(raw_a);
    let phone_b = normalize_whatsapp_phone(raw_b);
    let (old_cipher_thread_id, new_cipher_thread_id, erased_thread_id) =
        seed_rotation_threads(firm_id, &previous, &phone_a, &phone_b).await?;
    let (old_cipher_event_id, new_cipher_event_id) = seed_rotation_events(firm_id, &previous, raw_a, raw_b).await?;
    Ok(RotationFixture {
        old_cipher_thread_id,
        new_cipher_thread_id,
        erased_thread_id,
        old_cipher_event_id,
        new_cipher_event_id,
    })
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_recomputes_phone_hash_and_preserves_erased_threads(
    app: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let (raw_a, raw_b) = ("5511966661111", "5511966662222");
    let fix = seed_rotation_fixture(firm.id, raw_a, raw_b).await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let hash_a = phone_hash_for_firm(firm.id, &normalize_whatsapp_phone(raw_a))?;
    let hash_b = phone_hash_for_firm(firm.id, &normalize_whatsapp_phone(raw_b))?;

    let t_a = WhatsappThread::find_or_fail(fix.old_cipher_thread_id).await?;
    assert!(!t_a.phone_encrypted.uses_previous_key());
    assert_eq!(t_a.phone_hash, hash_a);

    let t_b = WhatsappThread::find_or_fail(fix.new_cipher_thread_id).await?;
    assert_eq!(t_b.phone_hash, hash_b);

    let found_b = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm.id) & WhatsappThread::phone_hash.eq(&hash_b))
        .first()
        .await?;
    assert_eq!(found_b.map(|t| t.id), Some(fix.new_cipher_thread_id));

    let erased = WhatsappThread::find_or_fail(fix.erased_thread_id).await?;
    assert!(!erased.phone_encrypted.uses_previous_key());
    assert_eq!(erased.phone_hash, "erased:4242");

    let ev_a = WhatsappWebhookEvent::find_or_fail(fix.old_cipher_event_id).await?;
    assert!(!ev_a.payload_encrypted.uses_previous_key());
    assert_eq!(ev_a.phone_hash.as_deref(), Some(hash_a.as_str()));

    let ev_b = WhatsappWebhookEvent::find_or_fail(fix.new_cipher_event_id).await?;
    assert_eq!(ev_b.phone_hash.as_deref(), Some(hash_b.as_str()));
    Ok(())
}
