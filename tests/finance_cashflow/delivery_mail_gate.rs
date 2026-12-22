use std::sync::Arc;

use super::delivery_hardening::{assert_state, connect_wa, meta_cfg, seed_email_title, seed_wa_ready};
use super::{contact, setup};
use app::jobs::{DeliverCollectionOutbox, DeliverMailOutbox, SweepCollectionReminders};
use app::mail::OutboxPlainMail;
use app::models::{Firm, User};
use app::services::finance_collection;
use app::services::whatsapp::NoNetworkWhatsappTransport;
use laravel::db::query;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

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
    // Corrupted ciphertext on firm A triggers DecryptError; firm B's reminder must still deliver!
    connect_wa(firm_a_id).await?;
    query!(
        "UPDATE whatsapp_connections SET access_token_encrypted = 'not-valid-ciphertext' WHERE firm_id = {firm_a_id}"
    )
    .update()
    .await?;
    let (t_bad, _) = seed_wa_ready(firm_a_id, admin, "Cli Bad Cipher", "2027-03-10", "+5511999997009").await?;
    let c_good = contact(firm_b_id, "Cli Firm B Good", true, false).await?;
    let t_good = seed_email_title(firm_b_id, admin, "2027-03-10", c_good, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let report = finance_collection::deliver_batch(10, &meta_cfg(), Arc::new(NoNetworkWhatsappTransport)).await?;
    assert_eq!((report.retried, report.email_enqueued), (1, 1));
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
    assert_eq!(attempts, Some(1));
    Ok(())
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
