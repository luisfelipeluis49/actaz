use std::sync::Arc;

use super::delivery_hardening::{
    HookFn, HookedWhatsappTransport, assert_state, connect_wa, meta_cfg, meta_ok, meta_status, seed_email_title,
    seed_wa_ready,
};
use super::{contact, setup};
use app::jobs::{DeliverCollectionOutbox, DeliverMailOutbox, SweepCollectionReminders};
use app::mail::OutboxPlainMail;
use app::models::User;
use app::services::whatsapp::meta::{WhatsappError, WhatsappErrorKind};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::mail;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

async fn save_channel_reminders(
    firm_id: i64,
    title_id: i64,
    offsets: &[i16],
    channel: &str,
    admin_id: i64,
) -> laravel::Result<()> {
    let channels = [channel.to_owned()];
    finance_collection::save_reminders(firm_id, title_id, offsets, &channels, "America/Sao_Paulo", admin_id).await
}

/// Point 1: re-saving a schedule the next day never resends the same offset for e-mail or WhatsApp;
/// changing `due_on` allows sending again, and under-lock pre-send cancels any duplicate outbox row as `ja_enviado`.
#[laravel::test]
async fn resaving_schedule_next_day_never_resends_same_offset_until_due_date_changes(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-11T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    let c_email = contact(firm.id, "Cli Dedupe Email", true, false).await?;
    let t_email = seed_email_title(firm.id, &admin, "2027-03-08", c_email, &[3]).await?;
    let (t_wa, _) = seed_wa_ready(firm.id, &admin, "Cli Dedupe WA", "2027-03-13", "+5511999998001").await?;
    save_channel_reminders(firm.id, t_wa, &[-2], "whatsapp", admin.id).await?;
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.day1"), meta_ok("wamid.newdue")],
        None,
    ));
    app.job(SweepCollectionReminders).await.assert_succeeded();
    finance_collection::deliver_batch(20, &meta_cfg(), transport.clone()).await?;
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_eq!(transport.call_count(), 1);
    assert_resave_next_day_blocks_both(&app, firm.id, &admin, t_email, t_wa, &mailer, &transport).await?;
    assert_under_lock_dedupe_and_due_date_change(&app, firm.id, &admin, t_email, t_wa, &mailer, &transport).await
}

async fn assert_resave_next_day_blocks_both(
    app: &Application,
    firm_id: i64,
    admin: &User,
    t_email: i64,
    t_wa: i64,
    mailer: &laravel::mail::MailFake,
    transport: &Arc<HookedWhatsappTransport>,
) -> laravel::Result<()> {
    // Next day (within 48h and before WA due_on 2027-03-13): re-save same offsets + add D+15.
    app.travel_to("2027-03-12T13:00:00Z".parse::<Timestamp>()?);
    save_channel_reminders(firm_id, t_email, &[3, 15], "email", admin.id).await?;
    save_channel_reminders(firm_id, t_wa, &[-2], "whatsapp", admin.id).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    finance_collection::deliver_batch(20, &meta_cfg(), transport.clone()).await?;
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_eq!(transport.call_count(), 1);
    Ok(())
}

async fn assert_under_lock_dedupe_and_due_date_change(
    app: &Application,
    firm_id: i64,
    admin: &User,
    t_email: i64,
    t_wa: i64,
    mailer: &laravel::mail::MailFake,
    transport: &Arc<HookedWhatsappTransport>,
) -> laravel::Result<()> {
    // Even if a duplicate pendente outbox row is inserted directly, pre-send under lock cancels it as `ja_enviado`.
    let dup_rem_id = query!(
        "INSERT INTO collection_reminders(firm_id, title_id, offset_days, channel, timezone, scheduled_at, status, active)
         VALUES({firm_id}, {t_email}, 3, 'email', 'America/Sao_Paulo', '2027-03-11T12:00:00Z', 'enfileirada', true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let cid = query!("SELECT contact_id FROM finance_title_links WHERE firm_id = {firm_id} AND title_id = {t_email}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!(
        "INSERT INTO collection_outbox(firm_id, reminder_id, title_id, contact_id, channel, subject, body, status, snapshot_due_on, snapshot_outstanding_cents, next_attempt_at, created_at, updated_at)
         VALUES({firm_id}, {dup_rem_id}, {t_email}, {cid}, 'email', 'Dup', 'Dup', 'pendente', '2027-03-08'::date, 15000, '2027-03-12T12:00:00Z', '2027-03-12T12:00:00Z', '2027-03-12T12:00:00Z')"
    )
    .insert()
    .await?;
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_state(firm_id, t_email, "cancelado", Some("ja_enviado")).await?;
    assert_due_date_change_allows_resend(app, firm_id, admin, t_wa, transport).await
}

async fn assert_due_date_change_allows_resend(
    app: &Application,
    firm_id: i64,
    admin: &User,
    t_wa: i64,
    transport: &Arc<HookedWhatsappTransport>,
) -> laravel::Result<()> {
    // Changing due_on allows the same offset to send again for the new due date.
    query!("UPDATE finance_titles SET due_on = '2027-03-20'::date WHERE firm_id = {firm_id} AND id = {t_wa}")
        .update()
        .await?;
    save_channel_reminders(firm_id, t_wa, &[-2], "whatsapp", admin.id).await?;
    app.travel_to("2027-03-18T14:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    finance_collection::deliver_batch(20, &meta_cfg(), transport.clone()).await?;
    assert_eq!(transport.call_count(), 2);
    Ok(())
}

/// Point 2 & 7b: stale recovery while Worker 1 is alive mid-HTTP marks the dispatched WhatsApp row
/// `nao_confirmado` (never `pendente`), so Worker 2 sends nothing and Worker 1's late response cannot overwrite it.
#[laravel::test]
async fn stale_recovery_while_worker_alive_mid_http_marks_unconfirmed_not_pendente(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    let (tid, _) = seed_wa_ready(firm.id, &admin, "Cli Stale MidHTTP", "2027-03-10", "+5511999998002").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let app_hook = app.clone();
    let w2_transport = Arc::new(HookedWhatsappTransport::new(vec![meta_ok("wamid.w2.never")], None));
    let w2_clone = w2_transport.clone();
    let hook: HookFn = Arc::new(move || {
        let app_inner = app_hook.clone();
        let w2_t = w2_clone.clone();
        Box::pin(async move {
            app_inner.travel(15.minutes());
            let r2 = finance_collection::deliver_batch(10, &meta_cfg(), w2_t).await.unwrap();
            assert_eq!((r2.unconfirmed, r2.claimed, r2.whatsapp_sent), (1, 0, 0));
        })
    });
    let w1_transport = Arc::new(HookedWhatsappTransport::new(vec![meta_ok("wamid.w1.late")], Some(hook)));
    let r1 = finance_collection::deliver_batch(10, &meta_cfg(), w1_transport.clone()).await?;
    assert_eq!(
        (r1.whatsapp_sent, w1_transport.call_count(), w2_transport.call_count()),
        (0, 1, 0)
    );
    assert_state(firm.id, tid, "nao_confirmado", Some("whatsapp_nao_confirmado")).await
}

/// Point 3: cancel during HTTP when `dispatched_at` is set does not cancel the row; `record_sent`
/// still marks `enviado` + `wamid`, and erasure during HTTP suppresses post-erasure `whatsapp_messages`.
#[laravel::test]
async fn dispatched_whatsapp_survives_concurrent_cancel_and_erasure_suppresses_late_messages(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    assert_cancel_mid_http_keeps_enviado(&app, firm.id, &admin).await?;
    assert_erasure_mid_http_suppresses_late_message_insert(&app, firm.id, &admin).await
}

async fn assert_cancel_mid_http_keeps_enviado(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let (tid, _) = seed_wa_ready(firm_id, admin, "Cli MidHTTP Cancel", "2027-03-10", "+5511999998003").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let admin_id = admin.id;
    let hook: HookFn = Arc::new(move || {
        Box::pin(async move {
            let _ = finance::cancel_title(firm_id, tid, "Cancelado apos envio iniciar", admin_id).await;
        })
    });
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.delivered.ok")],
        Some(hook),
    ));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport).await?;
    assert_eq!(report.whatsapp_sent, 1);
    let saved = query!(
        "SELECT status, external_message_id FROM collection_outbox WHERE firm_id = {firm_id} AND title_id = {tid}"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?;
    assert_eq!(saved, Some(("enviado".into(), Some("wamid.delivered.ok".into()))));
    Ok(())
}

async fn assert_erasure_mid_http_suppresses_late_message_insert(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    let (tid, thread_id) = seed_wa_ready(firm_id, admin, "Cli MidHTTP Erase", "2027-03-10", "+5511999998004").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let contact_id = query!("SELECT contact_id FROM collection_outbox WHERE firm_id = {firm_id} AND title_id = {tid}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let hook: HookFn = Arc::new(move || {
        Box::pin(async move {
            let _ = finance_collection::cancel_contact_outbox_on_erasure(firm_id, contact_id).await;
            let _ = query!("UPDATE contacts SET anonymized_at = now() WHERE firm_id = {firm_id} AND id = {contact_id}")
                .update()
                .await;
        })
    });
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.erased.mid")],
        Some(hook),
    ));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport).await?;
    assert_eq!(report.whatsapp_sent, 1);
    let msgs = query!("SELECT count(*) FROM whatsapp_messages WHERE firm_id = {firm_id} AND thread_id = {thread_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(msgs, 0);
    Ok(())
}

/// Point 4, 6 & 7a: changed contact phone fails WhatsApp with `destinatario_alterado`; Meta 5xx with
/// code 130429/131056 is `nao_confirmado` (not retried); clock crossing 18:00 mid-batch defers row 2.
#[laravel::test]
async fn whatsapp_phone_mismatch_meta_5xx_rate_code_and_mid_batch_18h_crossing(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    assert_whatsapp_phone_mismatch_fails(&app, firm.id, &admin).await?;
    assert_meta_5xx_with_rate_limit_codes_is_unconfirmed(&app, firm.id, &admin).await?;
    assert_mid_batch_18h_clock_crossing_defers_second_row(&app, firm.id, &admin).await
}

async fn assert_whatsapp_phone_mismatch_fails(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let (tid, _) = seed_wa_ready(firm_id, admin, "Cli Phone Changed", "2027-03-10", "+5511999998005").await?;
    let cid = query!("SELECT contact_id FROM finance_title_links WHERE firm_id = {firm_id} AND title_id = {tid}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("UPDATE contacts SET phone = '+5511988887777' WHERE firm_id = {firm_id} AND id = {cid}")
        .update()
        .await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(HookedWhatsappTransport::new(vec![meta_ok("wamid.wrong.person")], None));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!((report.failed, transport.call_count()), (1, 0));
    assert_state(firm_id, tid, "falhou", Some("destinatario_alterado")).await
}

/// A token that no key opens is no connection (#519): the reminder fails at once, and nothing is sent or tried again.
#[laravel::test]
async fn an_unreadable_token_fails_the_reminder_at_once(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T14:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    connect_wa(firm.id).await?;
    query!("UPDATE whatsapp_connections SET access_token_encrypted = 'no ciphertext' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    let (tid, _) = seed_wa_ready(firm.id, &admin, "Cli Token Perdido", "2027-03-10", "+5511999998009").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(HookedWhatsappTransport::new(vec![meta_ok("wamid.never")], None));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!((report.failed, transport.call_count()), (1, 0));
    assert_state(firm.id, tid, "falhou", Some("whatsapp_nao_conectado")).await
}

async fn assert_meta_5xx_with_rate_limit_codes_is_unconfirmed(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    let err_503 = WhatsappError::from_graph_error(503, Some(130429), "Overloaded".to_string());
    let err_500 = WhatsappError::from_graph_error(500, Some(131056), "Pair overload".to_string());
    assert!(matches!(err_503.kind, WhatsappErrorKind::ApiError { status: 503, .. }));
    assert!(err_503.is_unconfirmed() && !err_503.is_retryable());
    assert!(err_500.is_unconfirmed() && !err_500.is_retryable());
    let (tid, _) = seed_wa_ready(firm_id, admin, "Cli 503 130429", "2027-03-10", "+5511999998006").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_status(503, 130429), meta_ok("wamid.must.not.retry")],
        None,
    ));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!((report.unconfirmed, report.retried, transport.call_count()), (1, 0, 1));
    assert_state(firm_id, tid, "nao_confirmado", Some("whatsapp_nao_confirmado")).await
}

async fn assert_mid_batch_18h_clock_crossing_defers_second_row(
    app: &Application,
    firm_id: i64,
    admin: &User,
) -> laravel::Result<()> {
    // 2027-03-10 17:59:55 BRT = 20:59:55Z; after row 1 sends, hook advances 10s to 18:00:05 BRT.
    app.travel_to("2027-03-10T20:59:55Z".parse::<Timestamp>()?);
    let (t1, _) = seed_wa_ready(firm_id, admin, "Cli Batch 1759", "2027-03-10", "+5511999998007").await?;
    let (t2, _) = seed_wa_ready(firm_id, admin, "Cli Batch 1800", "2027-03-10", "+5511999998008").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let app_hook = app.clone();
    let hook: HookFn = Arc::new(move || {
        let app_inner = app_hook.clone();
        Box::pin(async move {
            app_inner.travel(10.seconds());
        })
    });
    let transport = Arc::new(HookedWhatsappTransport::new(
        vec![meta_ok("wamid.before18"), meta_ok("wamid.after18.never")],
        Some(hook),
    ));
    let report = finance_collection::deliver_batch(10, &meta_cfg(), transport.clone()).await?;
    assert_eq!(
        (report.whatsapp_sent, report.deferred, transport.call_count()),
        (1, 1, 1)
    );
    assert_state(firm_id, t1, "enviado", None).await?;
    assert_state(firm_id, t2, "pendente", None).await?;
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert_state(firm_id, t2, "pendente", None).await
}
