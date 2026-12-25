use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::{contact, setup, title};
use crate::common::finance::category;
use app::config::services::Whatsapp as WhatsappConfig;
use app::jobs::{DeliverCollectionOutbox, SweepCollectionReminders};
use app::models::{User, WhatsappConnection, WhatsappMessage, WhatsappThread};
use app::services::whatsapp::meta::{TransportResponse, WhatsappError, WhatsappErrorKind};
use app::services::whatsapp::{BoxFuture, WhatsappTransport, WhatsappTransportOverride, opt_in};
use app::services::{channel_capture, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};

struct StubWhatsappTransport {
    responses: Mutex<VecDeque<Result<TransportResponse, WhatsappError>>>,
    payloads: Mutex<Vec<Value>>,
}

impl StubWhatsappTransport {
    fn new(responses: Vec<Result<TransportResponse, WhatsappError>>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
            payloads: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Value> {
        self.payloads.lock().unwrap().clone()
    }
}

impl WhatsappTransport for StubWhatsappTransport {
    fn post_json<'a>(
        &'a self,
        _url: &'a str,
        _bearer_token: &'a str,
        body: &'a Value,
    ) -> BoxFuture<'a, Result<TransportResponse, WhatsappError>> {
        self.payloads.lock().unwrap().push(body.clone());
        let next = self.responses.lock().unwrap().pop_front().unwrap_or(Err(WhatsappError {
            kind: WhatsappErrorKind::NetworkDisabled,
        }));
        Box::pin(async move { next })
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

fn meta_ok(wamid: &str) -> Result<TransportResponse, WhatsappError> {
    Ok(TransportResponse {
        status: 200,
        content_type: Some("application/json".to_string()),
        location: None,
        body: json!({ "messages": [{ "id": wamid }] }).to_string().into_bytes(),
    })
}

fn meta_rate_limited() -> Result<TransportResponse, WhatsappError> {
    Ok(TransportResponse {
        status: 429,
        content_type: Some("application/json".to_string()),
        location: None,
        body: json!({ "error": { "code": 130429, "message": "Rate limit" } })
            .to_string()
            .into_bytes(),
    })
}

fn meta_config() -> WhatsappConfig {
    WhatsappConfig {
        provider: "meta".to_string(),
        app_secret: None,
        verify_token: None,
        graph_base_url: "https://graph.facebook.com/v25.0".to_string(),
    }
}

async fn connect_firm_whatsapp(firm_id: i64, status: &str) -> laravel::Result<()> {
    create!(WhatsappConnection {
        firm_id,
        waba_id: format!("waba-{firm_id}"),
        phone_number_id: format!("pn-{firm_id}"),
        display_phone_number: Some("+55 11 98888-0000".to_string()),
        access_token_encrypted: "test-system-user-token".to_string(),
        verify_token_encrypted: "test-verify-token".to_string(),
        status: status.to_string(),
    })
    .await?;
    Ok(())
}

async fn create_thread_with_opt_in(
    firm_id: i64,
    contact_id: i64,
    admin_id: i64,
    phone: &str,
    opted_in: bool,
) -> laravel::Result<i64> {
    query!("UPDATE contacts SET phone = {phone} WHERE firm_id = {firm_id} AND id = {contact_id}")
        .update()
        .await?;
    let thread = create!(WhatsappThread {
        firm_id,
        contact_id: Some(contact_id),
        phone_hash: format!("hash-{firm_id}-{contact_id}"),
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
    if opted_in {
        opt_in::record_thread_opt_in(firm_id, thread.id, admin_id, Some("Termo assinado"), false).await?;
    }
    Ok(thread.id)
}

async fn seed_whatsapp_title(
    firm_id: i64,
    admin: &User,
    due_on: &str,
    contact_id: i64,
    offsets: &[i16],
) -> laravel::Result<i64> {
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let tid = title(
        firm_id,
        admin,
        "receber",
        fees,
        25_000,
        due_on,
        Some(contact_id),
        None,
        "Honorários WhatsApp",
        Some("DOC-WA-437"),
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm_id,
        tid,
        offsets,
        &["whatsapp".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    Ok(tid)
}

#[laravel::test]
async fn whatsapp_sends_approved_utility_template_with_opt_in_and_connected_meta_provider(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let cid = contact(firm.id, "Cliente WA Feliz", false, true).await?;
    let thread_id = create_thread_with_opt_in(firm.id, cid, admin.id, "+5511999999999", true).await?;
    let tid = seed_whatsapp_title(firm.id, &admin, "2027-03-10", cid, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(StubWhatsappTransport::new(vec![meta_ok("wamid.live.437")]));
    let report = finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert_eq!(report.whatsapp_sent, 1);
    assert_eq!(transport.calls().len(), 1);
    assert_eq!(transport.calls()[0]["template"]["name"], "lembrete_vencimento_fatura");
    assert_eq!(transport.calls()[0]["template"]["language"]["code"], "pt_BR");
    assert_eq!(
        transport.calls()[0]["template"]["components"][0]["parameters"][0]["text"],
        "10/03/2027"
    );
    let outbox = query!(
        "SELECT status, external_message_id, failure_reason FROM collection_outbox
         WHERE firm_id = {firm.id} AND title_id = {tid}"
    )
    .select_one_as::<(String, Option<String>, Option<String>)>()
    .await?
    .unwrap();
    assert_eq!(outbox, ("enviado".into(), Some("wamid.live.437".into()), None));
    assert_eq!(
        WhatsappMessage::query()
            .filter(WhatsappMessage::firm_id.eq(firm.id) & WhatsappMessage::thread_id.eq(thread_id))
            .count()
            .await?,
        1
    );
    Ok(())
}

/// The contact has the number people dial, the thread the one Meta sent (#519). A foreign thread is another person.
#[laravel::test]
async fn the_ninth_digit_does_not_stop_a_collection_message(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let mut titles = Vec::new();
    for (thread_phone, contact_phone) in [("553177770011", "(31) 97777-0011"), ("6591234567", "(65) 99123-4567")] {
        let cid = contact(firm.id, "Cliente Nono Dígito", false, true).await?;
        create_thread_with_opt_in(firm.id, cid, admin.id, thread_phone, true).await?;
        query!("UPDATE contacts SET phone = {contact_phone} WHERE id = {cid}")
            .update()
            .await?;
        titles.push(seed_whatsapp_title(firm.id, &admin, "2027-03-10", cid, &[0]).await?);
    }
    app.job(SweepCollectionReminders).await.assert_succeeded();

    let transport = Arc::new(StubWhatsappTransport::new(vec![meta_ok("wamid.nine")]));
    finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;

    assert_eq!(transport.calls().len(), 1);
    assert_eq!(transport.calls()[0]["to"], "553177770011");
    assert_wa_outbox(firm.id, titles[0], "enviado", None).await?;
    assert_wa_outbox(firm.id, titles[1], "falhou", Some("destinatario_alterado")).await
}

#[laravel::test]
async fn whatsapp_fake_provider_never_marks_sent_and_opt_in_opt_out_gates_apply(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let c_fake = contact(firm.id, "Cliente Fake Provider", false, true).await?;
    create_thread_with_opt_in(firm.id, c_fake, admin.id, "+5511999990001", true).await?;
    let t_fake = seed_whatsapp_title(firm.id, &admin, "2027-03-10", c_fake, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    // Default test WHATSAPP_PROVIDER is "fake": must treat as not connected, NEVER enviado!
    let stub = Arc::new(StubWhatsappTransport::new(vec![meta_ok("wamid.should.not.run")]));
    app.swap(WhatsappTransportOverride(Some(stub.clone())));
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert!(stub.calls().is_empty());
    assert_wa_outbox(firm.id, t_fake, "falhou", Some("whatsapp_nao_conectado")).await?;
    assert_opt_in_and_opt_out_gates(&app, firm.id, &admin).await?;
    Ok(())
}

async fn assert_opt_in_and_opt_out_gates(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let c_no_opt = contact(firm_id, "Cliente Sem OptIn", false, true).await?;
    create_thread_with_opt_in(firm_id, c_no_opt, admin.id, "+5511999990002", false).await?;
    let t_no_opt = seed_whatsapp_title(firm_id, admin, "2027-03-10", c_no_opt, &[0]).await?;
    let c_opt_out = contact(firm_id, "Cliente OptOut", false, true).await?;
    create_thread_with_opt_in(firm_id, c_opt_out, admin.id, "+5511999990003", true).await?;
    channel_capture::mirror_whatsapp_opt_out(firm_id, c_opt_out, "whatsapp", None).await?;
    let t_opt_out = seed_whatsapp_title(firm_id, admin, "2027-03-10", c_opt_out, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(StubWhatsappTransport::new(vec![]));
    finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert!(transport.calls().is_empty());
    assert_wa_outbox(firm_id, t_no_opt, "falhou", Some("whatsapp_sem_opt_in")).await?;
    assert_wa_outbox(firm_id, t_opt_out, "falhou", Some("whatsapp_opt_out")).await?;
    Ok(())
}

#[laravel::test]
async fn whatsapp_never_sends_overdue_offsets_or_after_due_date(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-11T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let cid = contact(firm.id, "Cliente Atraso WA", true, true).await?;
    create_thread_with_opt_in(firm.id, cid, admin.id, "+5511999990004", true).await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let tid = title(
        firm.id,
        &admin,
        "receber",
        fees,
        15_000,
        "2027-03-10",
        Some(cid),
        None,
        "Atrasado",
        None,
        None,
    )
    .await?;
    assert_overdue_whatsapp_rejected_and_filtered(firm.id, &admin, tid).await?;
    // Today (2027-03-11) is past due_on (2027-03-10), within 48h of D-0: WhatsApp must cancel as pos_vencimento.
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(StubWhatsappTransport::new(vec![]));
    finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert!(transport.calls().is_empty());
    assert_wa_outbox(firm.id, tid, "cancelado", Some("whatsapp_pos_vencimento")).await?;
    Ok(())
}

async fn assert_overdue_whatsapp_rejected_and_filtered(firm_id: i64, admin: &User, tid: i64) -> laravel::Result<()> {
    assert!(
        finance_collection::save_reminders(
            firm_id,
            tid,
            &[3, 7],
            &["whatsapp".to_owned()],
            "America/Sao_Paulo",
            admin.id
        )
        .await
        .is_err()
    );
    finance_collection::save_reminders(
        firm_id,
        tid,
        &[0, 3, 7],
        &["email".to_owned(), "whatsapp".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    let wa_overdue = query!(
        "SELECT count(*) FROM collection_reminders
         WHERE firm_id = {firm_id} AND title_id = {tid} AND channel = 'whatsapp' AND offset_days > 0"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(wa_overdue, 0);
    Ok(())
}

#[laravel::test]
async fn whatsapp_retries_rate_limits_with_backoff_and_records_timeout_as_unconfirmed(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let c_retry = contact(firm.id, "Cliente Retry WA", false, true).await?;
    let c_timeout = contact(firm.id, "Cliente Timeout WA", false, true).await?;
    create_thread_with_opt_in(firm.id, c_retry, admin.id, "+5511999990005", true).await?;
    create_thread_with_opt_in(firm.id, c_timeout, admin.id, "+5511999990006", true).await?;
    let t_retry = seed_whatsapp_title(firm.id, &admin, "2027-03-10", c_retry, &[0]).await?;
    let t_timeout = seed_whatsapp_title(firm.id, &admin, "2027-03-10", c_timeout, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(StubWhatsappTransport::new(vec![
        meta_rate_limited(),
        Err(WhatsappError {
            kind: WhatsappErrorKind::Timeout,
        }),
        meta_ok("wamid.retry.ok"),
    ]));
    let r1 = finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert_eq!((r1.retried, r1.unconfirmed), (1, 1));
    assert_wa_outbox(firm.id, t_retry, "pendente", None).await?;
    assert_wa_outbox(firm.id, t_timeout, "nao_confirmado", Some("whatsapp_nao_confirmado")).await?;
    // Advance past backoff: retryable row sends and succeeds; unconfirmed timeout row is NEVER retried!
    app.travel(5.minutes());
    let r2 = finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert_eq!((r2.whatsapp_sent, r2.claimed), (1, 1));
    assert_eq!(transport.calls().len(), 3);
    assert_wa_outbox(firm.id, t_retry, "enviado", None).await?;
    assert_wa_outbox(firm.id, t_timeout, "nao_confirmado", Some("whatsapp_nao_confirmado")).await?;
    Ok(())
}

#[laravel::test]
async fn whatsapp_exhausts_retries_and_recovers_crashed_dispatch_as_unconfirmed(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_firm_whatsapp(firm.id, "connected").await?;
    let c_ex = contact(firm.id, "Cliente Exausto WA", false, true).await?;
    let c_crash = contact(firm.id, "Cliente Crash WA", false, true).await?;
    create_thread_with_opt_in(firm.id, c_ex, admin.id, "+5511999990007", true).await?;
    create_thread_with_opt_in(firm.id, c_crash, admin.id, "+5511999990008", true).await?;
    let t_ex = seed_whatsapp_title(firm.id, &admin, "2027-03-10", c_ex, &[0]).await?;
    let t_crash = seed_whatsapp_title(firm.id, &admin, "2027-03-10", c_crash, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    // Set max_attempts = 1 on t_ex, and simulate a worker crash mid-HTTP on t_crash.
    query!("UPDATE collection_outbox SET max_attempts = 1 WHERE firm_id = {firm.id} AND title_id = {t_ex}")
        .update()
        .await?;
    let stale_at = laravel::now().timestamp() - 15.minutes();
    query!(
        "UPDATE collection_outbox
         SET status = 'processando', claimed_at = {stale_at}, dispatched_at = {stale_at}, attempts = 1
         WHERE firm_id = {firm.id} AND title_id = {t_crash}"
    )
    .update()
    .await?;
    let transport = Arc::new(StubWhatsappTransport::new(vec![meta_rate_limited()]));
    let report = finance_collection::deliver_batch(50, &meta_config(), transport.clone()).await?;
    assert_eq!((report.failed, report.unconfirmed), (1, 1));
    assert_eq!(transport.calls().len(), 1);
    assert_wa_outbox(firm.id, t_ex, "falhou", Some("tentativas_esgotadas")).await?;
    assert_wa_outbox(firm.id, t_crash, "nao_confirmado", Some("whatsapp_nao_confirmado")).await?;
    Ok(())
}

async fn assert_wa_outbox(
    firm_id: i64,
    title_id: i64,
    expected_status: &str,
    expected_reason: Option<&str>,
) -> laravel::Result<()> {
    let row = query!(
        "SELECT status, failure_reason FROM collection_outbox
         WHERE firm_id = {firm_id} AND title_id = {title_id} AND channel = 'whatsapp'
         ORDER BY id DESC LIMIT 1"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?
    .expect("whatsapp outbox row exists");
    assert_eq!(row.0, expected_status);
    assert_eq!(row.1.as_deref(), expected_reason);
    Ok(())
}
