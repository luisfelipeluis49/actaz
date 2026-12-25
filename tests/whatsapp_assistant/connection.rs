//! What ActaZ asks Meta after a connection is saved (ADR 0057), against a scripted transport: no test reaches Meta.

use app::models::{Firm, User, WhatsappConnection, WhatsappWebhookEvent};
use app::services::whatsapp::meta::{TransportResponse, WhatsappError, WhatsappErrorKind};
use app::services::whatsapp::{
    BoxFuture, FakeWhatsappClient, WhatsappClientOverride, WhatsappTransport, WhatsappTransportOverride,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::{deliver_webhook, seed_user_with_permission, webhook_payload};

pub(super) const WABA: &str = "100000000000001";
pub(super) const NUMBER: &str = "200000000000002";

/// Meta's next answer, or `None` for a call that never reached it. The status 0 is a call without an answer in time.
pub(super) type Answer = Option<(u16, Value)>;

#[derive(Default)]
pub(super) struct Meta {
    pub(super) answers: Mutex<VecDeque<Answer>>,
    calls: Mutex<Vec<String>>,
    pub(super) bodies: Mutex<Vec<Value>>,
}

impl Meta {
    fn next(&self, method: &str, url: &str) -> Result<TransportResponse, WhatsappError> {
        self.calls.lock().unwrap().push(format!("{method} {url}"));
        let answer = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("a call that the test did not expect");
        let failed = |kind| Err(WhatsappError { kind });
        let (status, body) = match answer {
            None => return failed(WhatsappErrorKind::Transport),
            Some((0, _)) => return failed(WhatsappErrorKind::Timeout),
            Some(answer) => answer,
        };
        Ok(TransportResponse {
            status,
            content_type: None,
            location: None,
            body: serde_json::to_vec(&body).unwrap(),
        })
    }

    pub(super) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl WhatsappTransport for Meta {
    fn post_json<'a>(
        &'a self,
        url: &'a str,
        _bearer_token: &'a str,
        body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        self.bodies.lock().unwrap().push(body.clone());
        Box::pin(async move { self.next("POST", url) })
    }

    fn get_bytes<'a>(
        &'a self,
        url: &'a str,
        _bearer_token: &'a str,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        Box::pin(async move { self.next("GET", url) })
    }
}

pub(super) fn answering(app: &Application, answers: impl IntoIterator<Item = Answer>) -> Arc<Meta> {
    let meta = Arc::new(Meta::default());
    meta.answers.lock().unwrap().extend(answers);
    app.swap(WhatsappTransportOverride(Some(meta.clone())));
    meta
}

/// The replies to incoming messages go here: the test queue runs each job at once.
pub(super) fn replies(app: &Application) -> Arc<FakeWhatsappClient> {
    let client = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(client.clone())));
    client
}

fn token(scopes: &[&str]) -> Answer {
    Some((
        200,
        json!({"data": {"is_valid": true, "application": "ActaZ", "scopes": scopes}}),
    ))
}

pub(super) fn full_token() -> Answer {
    token(&["whatsapp_business_management", "whatsapp_business_messaging"])
}

pub(super) fn numbers(status: &str) -> Answer {
    let number = json!({
        "id": NUMBER,
        "display_phone_number": "+55 11 3000-0000",
        "verified_name": "Silva Advogados",
        "status": status
    });
    Some((200, json!({"data": [number]})))
}

pub(super) fn platform(host: &str) -> Answer {
    Some((200, json!({"data": [{"id": NUMBER, "host_platform": host}]})))
}

pub(super) fn subscribed() -> Answer {
    Some((200, json!({"success": true})))
}

fn refused(status: u16, code: i64) -> Answer {
    Some((
        status,
        json!({"error": {"code": code, "message": "secret detail of Meta"}}),
    ))
}

pub(super) fn accepted() -> [Answer; 3] {
    [full_token(), numbers("CONNECTED"), subscribed()]
}

pub(super) fn meta_app() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", "meta-app-secret-123")
        .with_env("WHATSAPP_PROVIDER", "meta")
        .create()
}

pub(super) async fn firm_and_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    Ok((firm, admin))
}

pub(super) async fn save(app: &Application, firm: &Firm, admin: &User, access_token: &str) {
    let revision = connection_of(firm.id).await.map(|c| c.revision);
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(admin)
        .json(json!({
            "waba_id": WABA,
            "phone_number_id": NUMBER,
            "access_token": access_token,
            "verify_token": "verify-secret",
            "expected_revision": revision
        }))
        .await
        .assert_status(302);
}

pub(super) async fn check_again(app: &Application, firm: &Firm, admin: &User) {
    app.post(format!("/adm/whatsapp/{}/check", firm.id))
        .acting_as(admin)
        .await
        .assert_status(302);
}

pub(super) async fn connection_of(firm_id: i64) -> Option<WhatsappConnection> {
    WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await
        .unwrap()
}

/// The status and the reason of the firm's connection.
pub(super) async fn state(firm: &Firm) -> (String, Option<String>) {
    let conn = connection_of(firm.id).await.unwrap();
    (conn.status, conn.last_error_code)
}

pub(super) async fn queued_events(firm: &Firm) -> u64 {
    WhatsappWebhookEvent::query()
        .filter(WhatsappWebhookEvent::firm_id.eq(firm.id))
        .count()
        .await
        .unwrap()
}

#[laravel::test(app = meta_app)]
async fn saving_reads_the_number_and_subscribes_the_app(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    let meta = answering(&app, accepted());

    save(&app, &firm, &admin, "system-user-token").await;

    let base = "https://graph.facebook.com/v25.0";
    assert_eq!(
        meta.calls(),
        [
            format!("GET {base}/debug_token?input_token=system-user-token"),
            format!("GET {base}/{WABA}/phone_numbers?fields=id,display_phone_number,verified_name,status&limit=100"),
            format!("POST {base}/{WABA}/subscribed_apps"),
        ]
    );
    let conn = connection_of(firm.id).await.unwrap();
    assert_eq!((conn.status.as_str(), conn.last_error_code), ("connected", None));
    assert_eq!(conn.verified_name.as_deref(), Some("Silva Advogados"));
    assert_eq!(conn.meta_display_phone.as_deref(), Some("+55 11 3000-0000"));
    assert_eq!(conn.app_name.as_deref(), Some("ActaZ"));
    assert!(conn.number_verified_at.is_some() && conn.subscribed_at.is_some());
    Ok(())
}

fn refusals() -> Vec<(&'static str, Vec<Answer>)> {
    let no_answer = || None;
    vec![
        ("token_invalid", vec![refused(400, 100), refused(401, 190)]),
        ("missing_messaging", vec![token(&["whatsapp_business_management"])]),
        ("missing_management", vec![token(&["whatsapp_business_messaging"])]),
        ("no_access", vec![no_answer(), refused(403, 200)]),
        ("wrong_id", vec![full_token(), refused(400, 100)]),
        (
            "number_not_in_account",
            vec![full_token(), Some((200, json!({"data": []})))],
        ),
        ("number_not_registered", vec![full_token(), refused(400, 133_010)]),
        ("token_invalid", vec![full_token(), refused(401, 0)]),
        (
            "app_not_assigned",
            vec![full_token(), numbers("CONNECTED"), refused(403, 200)],
        ),
        (
            "number_not_registered",
            vec![
                full_token(),
                numbers("PENDING"),
                platform("NOT_APPLICABLE"),
                subscribed(),
            ],
        ),
        ("meta_unavailable", vec![full_token(), refused(500, 1)]),
        ("network", vec![no_answer(), no_answer()]),
    ]
}

#[laravel::test(app = meta_app)]
async fn every_refusal_keeps_the_data_and_names_the_reason(app: Application) -> laravel::Result<()> {
    for (reason, answers) in refusals() {
        let (firm, admin) = firm_and_admin().await?;
        let meta = answering(&app, answers);

        save(&app, &firm, &admin, "system-user-token").await;

        assert_eq!(state(&firm).await, ("error".to_string(), Some(reason.to_string())));
        let conn = connection_of(firm.id).await.unwrap();
        assert_eq!(conn.read_access_token(), Ok(Some("system-user-token")), "{reason}");
        assert!(meta.answers.lock().unwrap().is_empty(), "{reason}: calls left over");
        app.get("/adm/whatsapp").acting_as(&admin).await.assert_status(200);
        disconnect(&app, &firm, &admin).await;
    }
    Ok(())
}

/// Frees the number for the next firm of a test.
async fn disconnect(app: &Application, firm: &Firm, admin: &User) {
    app.delete(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(admin)
        .await
        .assert_status(302);
}

#[laravel::test(app = meta_app)]
async fn a_pending_number_that_meta_hosts_on_the_cloud_api_connects(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    let answers = [full_token(), numbers("PENDING"), platform("CLOUD_API"), subscribed()];
    let meta = answering(&app, answers);

    save(&app, &firm, &admin, "system-user-token").await;

    assert_eq!(state(&firm).await, ("connected".to_string(), None));
    assert!(meta.calls()[2].ends_with("fields=id,host_platform&limit=100"));
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn a_transient_failure_does_not_take_a_working_connection_down(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    let replies = replies(&app);
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;

    answering(&app, [None, None]);
    check_again(&app, &firm, &admin).await;
    assert_eq!(
        state(&firm).await,
        ("connected".to_string(), Some("network".to_string()))
    );

    answering(&app, [full_token(), refused(401, 190)]);
    check_again(&app, &firm, &admin).await;
    assert_eq!(
        state(&firm).await,
        ("error".to_string(), Some("token_invalid".to_string()))
    );

    // The number stays the firm's: its messages are still received, and wait until the connection is up.
    let now = laravel::now().timestamp().as_second();
    deliver_webhook(
        &app,
        webhook_payload(NUMBER, "wamid.waiting", "5511988880000", "Olá", now),
    )
    .await;
    assert_eq!(queued_events(&firm).await, 1);
    assert!(replies.sent.lock().unwrap().is_empty());

    answering(&app, accepted());
    check_again(&app, &firm, &admin).await;
    assert_eq!(state(&firm).await, ("connected".to_string(), None));
    assert!(
        !replies.sent.lock().unwrap().is_empty(),
        "the waiting message is answered"
    );
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn an_unconfirmed_number_gets_no_messages_and_blocks_nobody(app: Application) -> laravel::Result<()> {
    replies(&app);
    let (stranger, stranger_admin) = firm_and_admin().await?;
    answering(&app, [full_token(), refused(403, 200)]);
    save(&app, &stranger, &stranger_admin, "token-of-somebody-else").await;

    let (owner, owner_admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &owner, &owner_admin, "system-user-token").await;
    assert_eq!(state(&owner).await, ("connected".to_string(), None));

    let now = laravel::now().timestamp().as_second();
    deliver_webhook(
        &app,
        webhook_payload(NUMBER, "wamid.owner", "5511988880000", "Olá", now),
    )
    .await;
    assert_eq!(queued_events(&stranger).await, 0);
    assert!(connection_of(stranger.id).await.unwrap().last_webhook_at.is_none());
    assert!(connection_of(owner.id).await.unwrap().last_webhook_at.is_some());

    // The stranger cannot confirm a number that is already confirmed, and is told nothing about who has it.
    answering(&app, accepted());
    check_again(&app, &stranger, &stranger_admin).await;
    assert_eq!(
        state(&stranger).await,
        ("error".to_string(), Some("number_claimed".to_string()))
    );
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn another_account_or_number_drops_what_was_confirmed(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;

    answering(&app, [full_token(), refused(400, 100)]);
    app.post(format!("/adm/whatsapp/{}", firm.id))
        .acting_as(&admin)
        .json(json!({
            "waba_id": "999999999999999",
            "phone_number_id": NUMBER,
            "expected_revision": connection_of(firm.id).await.unwrap().revision
        }))
        .await
        .assert_status(302);

    let conn = connection_of(firm.id).await.unwrap();
    assert!(conn.number_verified_at.is_none() && conn.subscribed_at.is_none() && conn.verified_name.is_none());
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn a_message_without_a_phone_number_is_reported_on_the_page(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;

    let message = json!({"from_user_id": "BR.1234567890", "id": "wamid.username", "timestamp": "1", "type": "text"});
    let value = json!({"metadata": {"phone_number_id": NUMBER}, "messages": [message]});
    let body = json!({"entry": [{"id": WABA, "changes": [{"field": "messages", "value": value}]}]});
    deliver_webhook(&app, serde_json::to_vec(&body).unwrap()).await;

    assert_eq!(queued_events(&firm).await, 0);
    assert!(connection_of(firm.id).await.unwrap().unreadable_message_at.is_some());
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn another_firm_cannot_check_the_connection(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    let (_, other_admin) = firm_and_admin().await?;
    let meta = answering(&app, accepted());
    save(&app, &firm, &admin, "system-user-token").await;

    app.post(format!("/adm/whatsapp/{}/check", firm.id))
        .acting_as(&other_admin)
        .await
        .assert_status(404);
    assert_eq!(meta.calls().len(), 3);
    Ok(())
}

#[laravel::test]
async fn without_the_meta_provider_nothing_is_asked(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_and_admin().await?;
    let meta = answering(&app, []);

    save(&app, &firm, &admin, "system-user-token").await;
    check_again(&app, &firm, &admin).await;

    assert!(meta.calls().is_empty());
    let conn = connection_of(firm.id).await.unwrap();
    assert_eq!((conn.status.as_str(), conn.number_verified_at), ("connected", None));
    Ok(())
}
