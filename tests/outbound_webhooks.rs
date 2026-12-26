use crate::common::encrypted::{lose, text};
use std::sync::{Arc, Mutex};

use app::models::{LegalCase, OutboundWebhook, OutboundWebhookDelivery};
use app::services::webhooks_outbound::transport::WebhookFuture;
use app::services::webhooks_outbound::{
    self, EVENT_CASE_CREATED, WebhookHttpRequest, WebhookHttpResponse, WebhookTransport, WebhookTransportError,
    WebhookTransportOverride, is_blocked_ip, validate_webhook_url, verify_signature,
};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[derive(Clone)]
struct FakeWebhookTransport {
    requests: Arc<Mutex<Vec<WebhookHttpRequest>>>,
    next_result: Arc<Mutex<Result<u16, String>>>,
}

impl FakeWebhookTransport {
    fn ok(status: u16) -> Self {
        Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            next_result: Arc::new(Mutex::new(Ok(status))),
        }
    }

    fn set_result(&self, res: Result<u16, String>) {
        *self.next_result.lock().unwrap() = res;
    }

    fn captured(&self) -> Vec<WebhookHttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl WebhookTransport for FakeWebhookTransport {
    fn post<'a>(
        &'a self,
        request: WebhookHttpRequest,
    ) -> WebhookFuture<'a, Result<WebhookHttpResponse, WebhookTransportError>> {
        self.requests.lock().unwrap().push(request);
        let outcome = self.next_result.lock().unwrap().clone();
        Box::pin(async move {
            match outcome {
                Ok(status) => Ok(WebhookHttpResponse { status }),
                Err(msg) => Err(WebhookTransportError(msg)),
            }
        })
    }
}

#[laravel::test]
async fn ssrf_guard_rejects_http_private_link_local_cgnat_and_ipv4_mapped_ipv6(
    _app: Application,
) -> laravel::Result<()> {
    for bad_url in [
        "http://hooks.example.com/actaz",
        "https://user:pass@hooks.example.com/actaz",
        "https://127.0.0.1/hook",
        "https://10.0.0.1/hook",
        "https://169.254.169.254/latest/meta-data",
        "https://100.64.0.1/hook",
        "https://[::1]/hook",
        "https://[fc00::1]/hook",
        "https://[::ffff:127.0.0.1]/hook",
        "https://[::ffff:169.254.169.254]/hook",
    ] {
        assert!(validate_webhook_url(bad_url).is_err(), "expected {bad_url} rejected");
    }
    assert!(is_blocked_ip("::ffff:127.0.0.1".parse().unwrap()));
    assert!(is_blocked_ip("::ffff:169.254.169.254".parse().unwrap()));
    assert!(validate_webhook_url("https://hooks.example.com/actaz").is_ok());
    Ok(())
}

#[laravel::test]
async fn webhook_delivery_signs_ids_only_payload_and_skips_sealed_cases(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let collab = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let body = json!({ "name": "No", "url": "https://hooks.example.com/a", "events": [EVENT_CASE_CREATED] });
    app.post("/adm/api/webhooks")
        .acting_as(&collab)
        .json(body)
        .await
        .assert_forbidden();

    let (webhook, secret) = create_case_webhook(firm.id, admin.id, "BI", "https://hooks.example.com/actaz").await?;
    let open = create!(LegalCase::factory() { firm_id: firm.id, title: "Confidencial Texto" }).await?;
    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Segredo" }).await?;
    sealed.seal(admin.id).await?;

    assert_eq!(
        webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", open.id, false).await?,
        1
    );
    assert_eq!(
        webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", sealed.id, true).await?,
        0
    );

    let fake = install_fake_transport(&app, 200);
    assert_eq!(webhooks_outbound::process_due_deliveries(&fake, 10).await?, 1);

    let req = fake.captured().pop().unwrap();
    assert_signed_ids_only(&req, firm.id, open.id, &secret)?;
    let delivery = latest_delivery(webhook.id).await?;
    assert_eq!(delivery.status, "delivered");
    Ok(())
}

async fn create_case_webhook(
    firm_id: i64,
    user_id: i64,
    name: &str,
    url: &str,
) -> laravel::Result<(OutboundWebhook, String)> {
    webhooks_outbound::create_webhook(firm_id, user_id, name, url, &[EVENT_CASE_CREATED.to_string()]).await
}

fn install_fake_transport(app: &Application, status: u16) -> FakeWebhookTransport {
    let fake = FakeWebhookTransport::ok(status);
    let override_transport = WebhookTransportOverride::default();
    override_transport.set(Arc::new(fake.clone()));
    app.swap(override_transport);
    fake
}

async fn latest_delivery(webhook_id: i64) -> laravel::Result<OutboundWebhookDelivery> {
    OutboundWebhookDelivery::query()
        .filter(OutboundWebhookDelivery::webhook_id.eq(webhook_id))
        .first_or_fail()
        .await
}

fn assert_signed_ids_only(req: &WebhookHttpRequest, firm_id: i64, case_id: i64, secret: &str) -> laravel::Result<()> {
    let body_json: serde_json::Value = serde_json::from_str(&req.body)?;
    assert_eq!(body_json["event"], EVENT_CASE_CREATED);
    assert_eq!(body_json["firm_id"], firm_id);
    assert_eq!(body_json["resource_type"], "legal_case");
    assert_eq!(body_json["resource_id"], case_id);
    assert!(!req.body.contains("Confidencial Texto"));

    let ts = header_value(&req.headers, "X-ActaZ-Timestamp").unwrap();
    let sig = header_value(&req.headers, "X-ActaZ-Signature").unwrap();
    let now_secs = laravel::now().timestamp().as_second();
    assert!(verify_signature(secret, ts, &req.body, sig, now_secs));
    assert!(!verify_signature(secret, ts, &req.body, sig, now_secs + 301));
    Ok(())
}

#[laravel::test]
async fn webhook_retries_fails_and_supports_manual_redelivery_and_secret_rotation(
    app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let (webhook, old_secret) =
        create_case_webhook(firm.id, admin.id, "Retry", "https://hooks.example.com/retry").await?;

    webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", 77, false).await?;
    let fake = FakeWebhookTransport::ok(500);
    for _ in 0..5 {
        assert_eq!(webhooks_outbound::process_due_deliveries(&fake, 10).await?, 1);
        app.travel(65.minutes());
    }
    let delivery = latest_delivery(webhook.id).await?;
    assert_eq!(delivery.status, "failed");
    assert_eq!(delivery.attempts, 5);

    let (_rotated, new_secret) = webhooks_outbound::rotate_secret(firm.id, admin.id, webhook.id).await?;
    app.post(format!(
        "/adm/api/webhooks/{}/deliveries/{}/redeliver",
        webhook.id, delivery.id
    ))
    .acting_as(&admin)
    .json(json!({}))
    .await
    .assert_redirect();

    fake.set_result(Ok(200));
    assert_eq!(webhooks_outbound::process_due_deliveries(&fake, 10).await?, 1);
    let last = fake.captured().pop().unwrap();
    assert_dual_signature(&last, &new_secret, &old_secret);
    Ok(())
}

fn assert_dual_signature(req: &WebhookHttpRequest, new_secret: &str, old_secret: &str) {
    let ts = header_value(&req.headers, "X-ActaZ-Timestamp").unwrap();
    let sig = header_value(&req.headers, "X-ActaZ-Signature").unwrap();
    let now_secs = laravel::now().timestamp().as_second();
    assert!(verify_signature(new_secret, ts, &req.body, sig, now_secs));
    assert!(verify_signature(old_secret, ts, &req.body, sig, now_secs));
}

const PREVIOUS_KEY: &str = "test-only-old-key-webhook-rotate";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_reencrypts_outbound_webhook_secrets(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let (webhook, _) = webhooks_outbound::create_webhook(
        firm.id,
        admin.id,
        "Rotate",
        "https://hooks.example.com/rotate",
        &[EVENT_CASE_CREATED.to_string()],
    )
    .await?;

    let prev = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_primary = prev.encrypt_string("whsec_primary_old_key")?;
    let old_prev = prev.encrypt_string("whsec_previous_old_key")?;
    db::query!(
        "UPDATE outbound_webhooks
         SET signing_secret_encrypted = {old_primary}, previous_secret_encrypted = {old_prev}
         WHERE firm_id = {firm.id} AND id = {webhook.id}"
    )
    .update()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let reloaded = OutboundWebhook::find_or_fail(webhook.id).await?;
    assert!(!reloaded.signing_secret_encrypted.uses_previous_key());
    assert_eq!(text(&reloaded.signing_secret_encrypted), "whsec_primary_old_key");
    let prev_field = reloaded.previous_secret_encrypted;
    assert!(!prev_field.uses_previous_key());
    assert_eq!(text(&prev_field), "whsec_previous_old_key");
    Ok(())
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

#[laravel::test]
async fn sealing_case_after_enqueue_blocks_delivery_and_redelivery(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let (webhook, _) = create_case_webhook(firm.id, admin.id, "Seal Guard", "https://hooks.example.com/seal").await?;
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm.id, title: "Caso Inicial Aberto" }).await?;

    assert_eq!(
        webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", legal_case.id, false).await?,
        1
    );
    legal_case.seal(admin.id).await?;

    let fake = install_fake_transport(&app, 200);
    assert_eq!(webhooks_outbound::process_due_deliveries(&fake, 10).await?, 1);
    assert!(fake.captured().is_empty(), "sealed case must not emit outbound HTTP");

    let delivery = latest_delivery(webhook.id).await?;
    assert_eq!(delivery.status, "failed");
    assert_eq!(
        delivery.last_error.as_deref(),
        Some("Entrega bloqueada: processo em segredo de justiça.")
    );

    app.post(format!(
        "/adm/api/webhooks/{}/deliveries/{}/redeliver",
        webhook.id, delivery.id
    ))
    .acting_as(&admin)
    .json(json!({}))
    .await
    .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn stuck_pending_delivery_at_max_attempts_is_reaped_to_failed(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let (webhook, _) = create_case_webhook(firm.id, admin.id, "Reaper", "https://hooks.example.com/reaper").await?;
    webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", 88, false).await?;

    let delivery = latest_delivery(webhook.id).await?;
    let past_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE outbound_webhook_deliveries
         SET status = 'pending', attempts = max_attempts, next_attempt_at = {past_ts}
         WHERE firm_id = {firm.id} AND id = {delivery.id}"
    )
    .update()
    .await?;

    let fake = install_fake_transport(&app, 200);
    assert_eq!(webhooks_outbound::process_due_deliveries(&fake, 10).await?, 0);
    assert!(fake.captured().is_empty(), "exhausted delivery must not be dispatched");

    let reaped = latest_delivery(webhook.id).await?;
    assert_eq!(reaped.status, "failed");
    assert_eq!(reaped.attempts, reaped.max_attempts);
    assert_eq!(
        reaped.last_error.as_deref(),
        Some("Número máximo de tentativas excedido.")
    );
    Ok(())
}

/// A message that nobody signed must not leave (#519). The other addresses of the firm still get theirs.
#[laravel::test]
async fn a_lost_secret_fails_its_own_delivery_only(_: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let (damaged, _) = create_case_webhook(firm.id, admin.id, "Perdido", "https://hooks.example.com/lost").await?;
    let (healthy, _) = create_case_webhook(firm.id, admin.id, "Legível", "https://hooks.example.com/ok").await?;
    lose("outbound_webhooks", "signing_secret_encrypted", damaged.id).await?;
    webhooks_outbound::enqueue_event(firm.id, EVENT_CASE_CREATED, "legal_case", 77, false).await?;

    let fake = FakeWebhookTransport::ok(200);
    webhooks_outbound::process_due_deliveries(&fake, 10).await?;

    assert_eq!(fake.captured().len(), 1);
    assert_eq!(latest_delivery(healthy.id).await?.status, "delivered");
    let failed = latest_delivery(damaged.id).await?;
    assert_eq!(failed.status, "failed");
    assert!(failed.last_error.is_some_and(|reason| reason.contains("ilegível")));
    // A new secret works at once, without the lost one beside it.
    let (rotated, _) = webhooks_outbound::rotate_secret(firm.id, admin.id, damaged.id).await?;
    assert!(rotated.previous_secret_encrypted.is_none());
    Ok(())
}
