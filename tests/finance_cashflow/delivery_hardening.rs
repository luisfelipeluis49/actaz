use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::{contact, setup, title};
use crate::common::finance::category;
use app::config::services::Whatsapp as WhatsappConfig;
use app::jobs::{DeliverCollectionOutbox, DeliverMailOutbox, SweepCollectionReminders};
use app::mail::OutboxPlainMail;
use app::models::{User, WhatsappConnection, WhatsappThread};
use app::services::whatsapp::meta::{TransportResponse, WhatsappError, WhatsappErrorKind};
use app::services::whatsapp::{BoxFuture, WhatsappTransport, opt_in};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};

pub(super) type HookFn = Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>;

pub(super) struct HookedWhatsappTransport {
    responses: Mutex<VecDeque<Result<TransportResponse, WhatsappError>>>,
    calls: Mutex<Vec<Value>>,
    on_post: Option<HookFn>,
}

impl HookedWhatsappTransport {
    pub(super) fn new(responses: Vec<Result<TransportResponse, WhatsappError>>, on_post: Option<HookFn>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
            calls: Mutex::new(Vec::new()),
            on_post,
        }
    }

    pub(super) fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl WhatsappTransport for HookedWhatsappTransport {
    fn post_json<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
        body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        self.calls.lock().unwrap().push(body.clone());
        let hook = self.on_post.clone();
        let next = self.responses.lock().unwrap().pop_front().unwrap_or(Err(WhatsappError {
            kind: WhatsappErrorKind::NetworkDisabled,
        }));
        Box::pin(async move {
            if let Some(hook) = hook {
                hook().await;
            }
            next
        })
    }

    fn get_bytes<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        Box::pin(async {
            Err(WhatsappError {
                kind: WhatsappErrorKind::NetworkDisabled,
            })
        })
    }
}

pub(super) fn meta_cfg() -> WhatsappConfig {
    WhatsappConfig {
        provider: "meta".to_string(),
        app_secret: None,
        verify_token: None,
        graph_base_url: "https://graph.facebook.com/v25.0".to_string(),
    }
}

pub(super) fn meta_ok(wamid: &str) -> Result<TransportResponse, WhatsappError> {
    Ok(TransportResponse {
        status: 200,
        content_type: Some("application/json".to_string()),
        location: None,
        body: json!({ "messages": [{ "id": wamid }] }).to_string().into_bytes(),
    })
}

pub(super) fn meta_status(status: u16, code: i64) -> Result<TransportResponse, WhatsappError> {
    Ok(TransportResponse {
        status,
        content_type: Some("application/json".to_string()),
        location: None,
        body: json!({ "error": { "code": code, "message": "Meta error" } })
            .to_string()
            .into_bytes(),
    })
}

pub(super) async fn seed_wa_ready(
    firm_id: i64,
    admin: &User,
    name: &str,
    due_on: &str,
    phone: &str,
) -> laravel::Result<(i64, i64)> {
    let cid = contact(firm_id, name, false, true).await?;
    let thread_id = seed_opted_in_thread(firm_id, cid, phone, admin.id).await?;
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let tid = title(
        firm_id,
        admin,
        "receber",
        fees,
        12_000,
        due_on,
        Some(cid),
        None,
        name,
        None,
        None,
    )
    .await?;
    let channels = ["whatsapp".to_owned()];
    finance_collection::save_reminders(firm_id, tid, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    Ok((tid, thread_id))
}

async fn seed_opted_in_thread(firm_id: i64, cid: i64, phone: &str, admin_id: i64) -> laravel::Result<i64> {
    query!("UPDATE contacts SET phone = {phone} WHERE firm_id = {firm_id} AND id = {cid}")
        .update()
        .await?;
    let thread = create!(WhatsappThread {
        firm_id,
        contact_id: Some(cid),
        phone_hash: format!("h-{firm_id}-{cid}"),
        phone_encrypted: phone.to_string(),
        contact_name_encrypted: None,
        opted_in_at: None,
        opted_out_at: None,
        window_expires_at: None,
        last_inbound_at: None,
        last_message_at: None,
        ai_intake_state_encrypted: None,
    })
    .await?;
    opt_in::record_thread_opt_in(firm_id, thread.id, admin_id, Some("Opt-in"), false).await?;
    Ok(thread.id)
}

pub(super) async fn connect_wa(firm_id: i64) -> laravel::Result<()> {
    create!(WhatsappConnection {
        firm_id,
        waba_id: format!("waba-h-{firm_id}"),
        phone_number_id: format!("pn-h-{firm_id}"),
        display_phone_number: Some("+55 11 98888-1111".to_string()),
        access_token_encrypted: "tok-hardening".to_string(),
        verify_token_encrypted: "ver-hardening".to_string(),
        status: "connected".to_string(),
    })
    .await?;
    Ok(())
}

pub(super) async fn seed_email_title(
    firm_id: i64,
    admin: &User,
    due_on: &str,
    cid: i64,
    offsets: &[i16],
) -> laravel::Result<i64> {
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let tid = title(
        firm_id,
        admin,
        "receber",
        fees,
        15_000,
        due_on,
        Some(cid),
        None,
        "Hardening",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm_id,
        tid,
        offsets,
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    Ok(tid)
}

/// Point 1 & 3: age from `scheduled_at` in sweep + delivery; inactive reminder (`r.active = false`) cancels before send.
#[laravel::test]
async fn old_due_reminders_expire_in_sweep_even_when_resaved_or_recipient_added_late(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-17T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    // Case A: re-saving a schedule a week after D-2 (due_on 2027-03-10, D-2 was 2027-03-08).
    let c_resave = contact(firm.id, "Cli Resave Old", true, false).await?;
    let t_resave = seed_email_title(firm.id, &admin, "2027-03-10", c_resave, &[-2]).await?;
    // Case B: sem_destinatario reminder whose contact gets an email months later.
    let c_late = contact(firm.id, "Cli Late Email", false, false).await?;
    let t_late = seed_email_title(firm.id, &admin, "2027-01-15", c_late, &[0]).await?;
    // Case C: inactive reminder (`r.active = false`) on an already-pending outbox row.
    let c_inact = contact(firm.id, "Cli Inactive Rem", true, false).await?;
    let t_inact = seed_email_title(firm.id, &admin, "2027-03-17", c_inact, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    query!("UPDATE contacts SET email = 'late@example.test' WHERE firm_id = {firm.id} AND id = {c_late}")
        .update()
        .await?;
    query!("UPDATE collection_reminders SET active = false WHERE firm_id = {firm.id} AND title_id = {t_inact}")
        .update()
        .await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_state(firm.id, t_resave, "cancelado", Some("backlog_expirado")).await?;
    assert_state(firm.id, t_late, "cancelado", Some("backlog_expirado")).await?;
    assert_state(firm.id, t_inact, "cancelado", Some("agenda_substituida")).await?;
    Ok(())
}

/// Point 4: Friday 19:00 and a long national holiday weekend (Fri 2027-11-12 19:00 -> Tue 2027-11-16 08:00) survive;
/// past 2 business days after the first allowed slot expires with `backlog_expirado`.
#[laravel::test]
async fn friday_evening_and_long_holiday_reminders_survive_until_next_business_slot(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    // Friday 2027-03-12 19:00 BRT = 22:00Z -> survives weekend and sends at Monday 08:00 BRT (11:00Z).
    app.travel_to("2027-03-12T22:00:00Z".parse::<Timestamp>()?);
    let c_fri = contact(firm.id, "Cli Sexta 19h", true, false).await?;
    let t_fri = seed_email_title(firm.id, &admin, "2027-03-12", c_fri, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert_state(firm.id, t_fri, "pendente", None).await?;
    app.travel_to("2027-03-15T11:00:00Z".parse::<Timestamp>()?);
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    assert_state(firm.id, t_fri, "enviado", None).await?;
    // Long holiday: Fri 2027-11-12 19:00 BRT -> Mon 15 (Proclamação) -> Tue 16 08:00 BRT (11:00Z).
    app.travel_to("2027-11-12T22:00:00Z".parse::<Timestamp>()?);
    let c_hol = contact(firm.id, "Cli Feriadao", true, false).await?;
    let t_hol = seed_email_title(firm.id, &admin, "2027-11-12", c_hol, &[0]).await?;
    query!("UPDATE collection_reminders SET scheduled_at = '2027-11-12T22:00:00Z' WHERE firm_id = {firm.id} AND title_id = {t_hol}")
        .update()
        .await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.travel_to("2027-11-16T11:00:00Z".parse::<Timestamp>()?);
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    assert_state(firm.id, t_hol, "enviado", None).await?;
    mailer.assert_sent_times::<OutboxPlainMail>(2);
    assert_long_holiday_expires_after_two_business_days(&app, firm.id, &admin).await
}

async fn assert_long_holiday_expires_after_two_business_days(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    app.travel_to("2027-11-12T22:00:00Z".parse::<Timestamp>()?);
    let cid = contact(firm_id, "Cli Feriadao Expira", true, false).await?;
    let tid = seed_email_title(firm_id, admin, "2027-11-12", cid, &[0]).await?;
    query!("UPDATE collection_reminders SET scheduled_at = '2027-11-12T22:00:00Z' WHERE firm_id = {firm_id} AND title_id = {tid}")
        .update()
        .await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    // First allowed slot is Tue 2027-11-16 08:00 BRT -> 2 business days later is Thu 2027-11-18 08:00 BRT.
    app.travel_to("2027-11-18T11:01:00Z".parse::<Timestamp>()?);
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert_state(firm_id, tid, "cancelado", Some("backlog_expirado")).await
}

/// Point 2 & 8: 18:00:00 is allowed, 18:00:01 is deferred; fresh `now` per row stops after crossing 18:00.
#[laravel::test]
async fn window_boundary_at_18h_and_stale_reclaim_while_first_worker_alive(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    // 2027-03-10 18:00:01 BRT = 21:00:01Z -> must defer!
    app.travel_to("2027-03-10T21:00:01Z".parse::<Timestamp>()?);
    let c_after = contact(firm.id, "Cli 180001", true, false).await?;
    let t_after = seed_email_title(firm.id, &admin, "2027-03-10", c_after, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert_state(firm.id, t_after, "pendente", None).await?;
    // 2027-03-11 18:00:00 BRT = 21:00:00Z -> exact boundary is allowed!
    app.travel_to("2027-03-11T21:00:00Z".parse::<Timestamp>()?);
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    assert_state(firm.id, t_after, "enviado", None).await?;
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_stale_reclaim_prevents_double_send(&app, firm.id, &admin).await
}

async fn assert_stale_reclaim_prevents_double_send(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    let (tid, _) = seed_wa_ready(firm_id, admin, "Cli Stale Race", "2027-03-10", "+5511999997001").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    // Worker 1 claims row with token A, then pauses past the 600s stale cutoff.
    let worker1_claim = finance_collection::claim_next_row(laravel::now().timestamp())
        .await?
        .expect("worker 1 claimed");
    app.travel(15.minutes());
    // Worker 2 recovers stale claim and claims with token B, then sends once.
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.worker2"), meta_ok("wamid.worker1.must.not.run")],
        None,
    ));
    let r2 = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!(r2.whatsapp_sent, 1);
    // Worker 1 wakes up and tries to process its stale claim: token mismatch -> sends NOTHING!
    let mut r1 = finance_collection::CollectionDeliveryReport::default();
    finance_collection::process_claimed_row(
        &worker1_claim,
        laravel::now().timestamp(),
        &meta_cfg(),
        transport.clone(),
        &mut r1,
    )
    .await;
    assert_eq!(r1.whatsapp_sent, 0);
    assert_eq!(transport.call_count(), 1);
    assert_state(firm_id, tid, "enviado", None).await
}

/// Point 3, 5, 6, 8: cancel followed by 429 stays cancelled; Meta 5xx is nao_confirmado;
/// accepted send persists enviado before bookkeeping; resaving schedule after send preserves sent history.
#[laravel::test]
async fn cancel_before_429_meta_5xx_unconfirmed_and_enviado_before_bookkeeping(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    assert_cancel_then_429_stays_cancelled(&app, firm.id, &admin).await?;
    assert_meta_5xx_is_unconfirmed_not_retried(&app, firm.id, &admin).await?;
    assert_enviado_stored_even_if_thread_deleted_and_resave_keeps_history(&app, firm.id, &admin).await?;
    Ok(())
}

async fn assert_cancel_then_429_stays_cancelled(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    // Pre-dispatch cancel (`dispatched_at IS NULL`) cancels immediately and stale worker claim cannot revert it.
    let (tid_pre, _) = seed_wa_ready(firm_id, admin, "Cli Cancel Pre", "2027-03-10", "+5511999997002").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let claim = finance_collection::claim_next_row(laravel::now().timestamp())
        .await?
        .expect("claimed");
    finance::cancel_title(firm_id, tid_pre, "Cancelado antes do HTTP", admin.id).await?;
    let mut r_stale = finance_collection::CollectionDeliveryReport::default();
    let t_none = Arc::new(HookedWhatsappTransport::new(vec![meta_status(429, 130429)], None));
    finance_collection::process_claimed_row(
        &claim,
        laravel::now().timestamp(),
        &meta_cfg(),
        t_none.clone(),
        &mut r_stale,
    )
    .await;
    assert_eq!((r_stale.retried, t_none.call_count()), (0, 0));
    assert_state(firm_id, tid_pre, "cancelado", Some("titulo_cancelado")).await?;
    // Post-dispatch cancel (`dispatched_at IS NOT NULL`) + 429 cancels on next tick without resending.
    let (tid_post, _) = seed_wa_ready(firm_id, admin, "Cli Cancel 429", "2027-03-10", "+5511999997012").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let admin_id = admin.id;
    let hook: HookFn = Arc::new(move || {
        Box::pin(async move {
            let _ = finance::cancel_title(firm_id, tid_post, "Cancelado durante HTTP", admin_id).await;
        })
    });
    let transport = Arc::new(HookedWhatsappTransport::new(vec![meta_status(429, 130429)], Some(hook)));
    finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    app.travel(5.minutes());
    finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!(transport.call_count(), 1);
    assert_state(firm_id, tid_post, "cancelado", Some("titulo_cancelado")).await
}

async fn assert_meta_5xx_is_unconfirmed_not_retried(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    let (tid, _) = seed_wa_ready(firm_id, admin, "Cli Meta 503", "2027-03-10", "+5511999997003").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_status(503, 2), meta_ok("wamid.never.retried")],
        None,
    ));
    let r1 = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!((r1.unconfirmed, r1.retried), (1, 0));
    assert_state(firm_id, tid, "nao_confirmado", Some("whatsapp_nao_confirmado")).await?;
    app.travel(10.minutes());
    let r2 = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!(r2.claimed, 0);
    assert_eq!(transport.call_count(), 1);
    Ok(())
}

async fn assert_enviado_stored_even_if_thread_deleted_and_resave_keeps_history(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    let (tid, thread_id) = seed_wa_ready(firm_id, admin, "Cli Bookkeep Fail", "2027-03-10", "+5511999997004").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let hook: HookFn = Arc::new(move || {
        Box::pin(async move {
            let _ = query!("DELETE FROM whatsapp_threads WHERE firm_id = {firm_id} AND id = {thread_id}")
                .delete()
                .await;
        })
    });
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.persisted.first")],
        Some(hook),
    ));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport).await?;
    assert_eq!(report.whatsapp_sent, 1);
    let saved = query!(
        "SELECT status, external_message_id FROM collection_outbox WHERE firm_id = {firm_id} AND title_id = {tid}"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?;
    assert_eq!(saved, Some(("enviado".into(), Some("wamid.persisted.first".into()))));
    // Re-saving schedule after a send preserves the sent outbox row intact.
    finance_collection::save_reminders(firm_id, tid, &[3], &["email".to_owned()], "America/Sao_Paulo", admin.id)
        .await?;
    let still_sent = query!(
        "SELECT count(*) FROM collection_outbox WHERE firm_id = {firm_id} AND title_id = {tid} AND status = 'enviado'"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(still_sent, 1);
    Ok(())
}

pub(super) async fn assert_state(
    firm_id: i64,
    title_id: i64,
    expected_status: &str,
    expected_reason: Option<&str>,
) -> laravel::Result<()> {
    let row = query!(
        "SELECT status, failure_reason FROM collection_outbox
         WHERE firm_id = {firm_id} AND title_id = {title_id} ORDER BY id DESC LIMIT 1"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?
    .expect("outbox row exists");
    assert_eq!(row.0, expected_status);
    assert_eq!(row.1.as_deref(), expected_reason);
    Ok(())
}
