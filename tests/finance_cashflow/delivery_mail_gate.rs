use std::sync::Arc;

use super::delivery_hardening::{assert_state, connect_wa, meta_cfg, seed_email_title, seed_wa_ready};
use super::{contact, setup};
use app::jobs::{DeliverCollectionOutbox, DeliverMailOutbox, SweepCollectionReminders};
use app::mail::OutboxPlainMail;
use app::models::{Firm, User};
use app::services::whatsapp::NoNetworkWhatsappTransport;
use app::services::{finance_collection, mail_outbox};
use laravel::db::{self, query};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

#[allow(dead_code)]
#[path = "../../database/migrations/2026_12_22_004800_collection_outbox_delivery.rs"]
mod delivery_migration;

/// Point 7, 6 & 9: mail gate verifies current contact email and 48h business-day age;
/// bad row in one firm does not block another firm; mail + collection outbox mark sent together.
#[laravel::test]
async fn mail_gate_checks_address_change_and_expiry_and_isolates_row_errors(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    let c_addr = contact(firm.id, "Cli Endereco Mudou", true, false).await?;
    let c_stale = contact(firm.id, "Cli Mail Parado", true, false).await?;
    let t_addr = seed_email_title(firm.id, &admin, "2027-03-10", c_addr, &[0]).await?;
    let t_stale = seed_email_title(firm.id, &admin, "2027-03-10", c_stale, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    // Advance > 48 business-day hours before DeliverMailOutbox runs -> backlog_expirado!
    app.travel(50.hours());
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_state(firm.id, t_addr, "cancelado", Some("backlog_expirado")).await?;
    assert_state(firm.id, t_stale, "cancelado", Some("backlog_expirado")).await?;
    assert_address_change_when_fresh(&app, firm.id, &admin, &mailer).await?;
    assert_bad_row_does_not_stop_other_firm(&app, firm.id, &admin, &mailer).await
}

async fn assert_address_change_when_fresh(
    app: &Application,
    firm_id: i64,
    admin: &User,
    mailer: &laravel::mail::MailFake,
) -> laravel::Result<()> {
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let cid = contact(firm_id, "Cli Troca Email", true, false).await?;
    let tid = seed_email_title(firm_id, admin, "2027-03-10", cid, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    query!("UPDATE contacts SET email = 'outro@example.test' WHERE firm_id = {firm_id} AND id = {cid}")
        .update()
        .await?;
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_state(firm_id, tid, "cancelado", Some("destinatario_alterado")).await
}

async fn assert_bad_row_does_not_stop_other_firm(
    app: &Application,
    firm_a_id: i64,
    admin: &User,
    mailer: &laravel::mail::MailFake,
) -> laravel::Result<()> {
    let firm_b_id = seed_other_firm_auto_send(admin.id).await?;
    // No key opens the number of firm A's conversation: that reminder is refused with its reason (#519), and firm B's
    // reminder must still deliver!
    connect_wa(firm_a_id).await?;
    let (t_bad, _) = seed_wa_ready(firm_a_id, admin, "Cli Bad Cipher", "2027-03-10", "+5511999997009").await?;
    query!("UPDATE whatsapp_threads SET phone_encrypted = 'not-valid-ciphertext' WHERE firm_id = {firm_a_id}")
        .update()
        .await?;
    let c_good = contact(firm_b_id, "Cli Firm B Good", true, false).await?;
    let t_good = seed_email_title(firm_b_id, admin, "2027-03-10", c_good, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let report = finance_collection::deliver_batch(10, &meta_cfg(), Arc::new(NoNetworkWhatsappTransport)).await?;
    assert_eq!((report.failed, report.email_enqueued), (1, 1));
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_state(firm_b_id, t_good, "enviado", None).await?;
    let mail_status = query!(
        "SELECT m.status FROM mail_outbox m JOIN collection_outbox o ON o.mail_outbox_id = m.id
         WHERE o.firm_id = {firm_b_id} AND o.title_id = {t_good}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(mail_status.as_deref(), Some("sent"));
    let attempts = query!("SELECT attempts FROM collection_outbox WHERE firm_id = {firm_a_id} AND title_id = {t_bad}")
        .scalar::<i32>()
        .await?;
    assert_eq!(attempts, Some(0));
    assert_state(firm_a_id, t_bad, "falhou", Some("whatsapp_numero_ilegivel")).await
}

async fn seed_other_firm_auto_send(admin_id: i64) -> laravel::Result<i64> {
    let firm_b = create!(Firm::factory() { name: "Firma Isolada Erro", slug: "firma-isolada-erro-437" }).await?;
    query!(
        "INSERT INTO firm_user(firm_id, user_id, profile_id, active)
         SELECT {firm_b.id}, {admin_id}, id, true FROM profiles WHERE name = 'Administrator'"
    )
    .insert()
    .await?;
    finance_collection::set_auto_send(firm_b.id, true, admin_id).await?;
    Ok(firm_b.id)
}

/// Point 5: mail_outbox claim token prevents stale double-send for all mail and isolates bad rows in a batch.
#[laravel::test]
async fn mail_outbox_claim_token_prevents_stale_double_send_and_isolates_bad_row(
    app: Application,
) -> laravel::Result<()> {
    let (firm, _, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let bad_id = enqueue_plain_mail(firm.id, "bad@example.test", "Bad").await?;
    let good_id = enqueue_plain_mail(firm.id, "good@example.test", "Good").await?;
    query!("UPDATE mail_outbox SET recipient_email_encrypted = 'not-ciphertext' WHERE firm_id = {firm.id} AND id = {bad_id}")
        .update()
        .await?;
    let report = mail_outbox::deliver_batch(10).await?;
    assert_eq!((report.sent, report.retried), (1, 1));
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    let good_status = query!("SELECT status FROM mail_outbox WHERE firm_id = {firm.id} AND id = {good_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(good_status.as_deref(), Some("sent"));
    assert_mail_stale_claim_cannot_send_twice(&app, firm.id, &mailer).await
}

async fn enqueue_plain_mail(firm_id: i64, to: &str, subject: &str) -> laravel::Result<i64> {
    Ok(mail_outbox::enqueue(mail_outbox::NewOutboxMail {
        firm_id,
        recipient_user_id: None,
        recipient_email: to.to_string(),
        subject: subject.to_string(),
        text_body: "Corpo de teste".to_string(),
        category: mail_outbox::CATEGORY_NOTIFICATION.to_string(),
        dedupe_key: None,
    })
    .await?
    .expect("enqueued"))
}

async fn assert_mail_stale_claim_cannot_send_twice(
    app: &Application,
    firm_id: i64,
    mailer: &laravel::mail::MailFake,
) -> laravel::Result<()> {
    let id = enqueue_plain_mail(firm_id, "stale@example.test", "Stale").await?;
    let w1_rows = mail_outbox::claim_rows(laravel::now().timestamp(), 10).await?;
    let w1_row = w1_rows.into_iter().find(|r| r.id == id).expect("worker 1 claimed");
    app.travel(15.minutes());
    let r2 = mail_outbox::deliver_batch(10).await?;
    assert_eq!(r2.sent, 1);
    let mut r1 = mail_outbox::DeliveryReport::default();
    mail_outbox::deliver_one(&w1_row, &mut r1).await?;
    assert_eq!(r1.sent, 0);
    mailer.assert_sent_times::<OutboxPlainMail>(2);
    Ok(())
}

/// Point 7c & 8: failure between `mail_outbox` and `collection_outbox` rolls back both atomically;
/// migration cleanup deactivates legacy `whatsapp` reminders with `offset_days > 0` and no outbox row.
#[laravel::test]
async fn outbox_sent_failure_rolls_back_both_tables_and_migration_deactivates_legacy_wa(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let _mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    let cid = contact(firm.id, "Cli Tx Atomic", true, true).await?;
    let tid = seed_email_title(firm.id, &admin, "2027-03-10", cid, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    install_fail_on_enviado_trigger().await?;
    let mail_row = mail_outbox::claim_rows(laravel::now().timestamp(), 10)
        .await?
        .pop()
        .expect("claimed");
    let mut report = mail_outbox::DeliveryReport::default();
    assert!(mail_outbox::deliver_one(&mail_row, &mut report).await.is_err());
    drop_fail_on_enviado_trigger().await?;
    assert_state(firm.id, tid, "enfileirado", None).await?;
    let mail_status = query!("SELECT status FROM mail_outbox WHERE firm_id = {firm.id} AND id = {mail_row.id}")
        .scalar::<String>()
        .await?;
    assert_eq!(mail_status.as_deref(), Some("processing"));
    assert_accepted_mail_wins_over_concurrent_cancel(firm.id, tid, mail_row.id).await?;
    assert_migration_deactivates_legacy_overdue_whatsapp(firm.id, tid).await
}

/// The schedule is replaced while the provider is accepting the e-mail: the row must end as sent.
async fn assert_accepted_mail_wins_over_concurrent_cancel(
    firm_id: i64,
    title_id: i64,
    mail_id: i64,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        finance_collection::cancel_title_outbox_tx(tx, firm_id, title_id, "agenda_substituida").await?;
        Ok(())
    })
    .await?;
    assert_state(firm_id, title_id, "cancelado", Some("agenda_substituida")).await?;
    db::transaction(async |tx| finance_collection::mark_email_outbox_sent_tx(tx, firm_id, mail_id, now).await).await?;
    assert_state(firm_id, title_id, "enviado", None).await
}

async fn install_fail_on_enviado_trigger() -> laravel::Result<()> {
    query!(
        "CREATE OR REPLACE FUNCTION test_fail_collection_enviado() RETURNS trigger AS $$
         BEGIN
             IF NEW.status = 'enviado' THEN RAISE EXCEPTION 'simulated failure between outbox tables'; END IF;
             RETURN NEW;
         END;
         $$ LANGUAGE plpgsql"
    )
    .statement()
    .await?;
    query!(
        "CREATE TRIGGER trg_test_fail_collection_enviado
         BEFORE UPDATE ON collection_outbox
         FOR EACH ROW EXECUTE FUNCTION test_fail_collection_enviado()"
    )
    .statement()
    .await?;
    Ok(())
}

async fn drop_fail_on_enviado_trigger() -> laravel::Result<()> {
    query!("DROP TRIGGER IF EXISTS trg_test_fail_collection_enviado ON collection_outbox")
        .statement()
        .await?;
    query!("DROP FUNCTION IF EXISTS test_fail_collection_enviado()")
        .statement()
        .await?;
    Ok(())
}

async fn assert_migration_deactivates_legacy_overdue_whatsapp(firm_id: i64, tid: i64) -> laravel::Result<()> {
    let legacy_wa_id = query!(
        "INSERT INTO collection_reminders(firm_id, title_id, offset_days, channel, timezone, scheduled_at, status, active)
         VALUES({firm_id}, {tid}, 3, 'whatsapp', 'America/Sao_Paulo', now(), 'agendada', true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let keep_due_wa_id = query!(
        "INSERT INTO collection_reminders(firm_id, title_id, offset_days, channel, timezone, scheduled_at, status, active)
         VALUES({firm_id}, {tid}, 0, 'whatsapp', 'America/Sao_Paulo', now(), 'agendada', true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::transaction(async |tx| delivery_migration::deactivate_legacy_overdue_whatsapp_reminders(tx).await).await?;
    let legacy_active =
        query!("SELECT active FROM collection_reminders WHERE firm_id = {firm_id} AND id = {legacy_wa_id}")
            .scalar::<bool>()
            .await?;
    let due_active =
        query!("SELECT active FROM collection_reminders WHERE firm_id = {firm_id} AND id = {keep_due_wa_id}")
            .scalar::<bool>()
            .await?;
    assert_eq!((legacy_active, due_active), (Some(false), Some(true)));
    Ok(())
}
