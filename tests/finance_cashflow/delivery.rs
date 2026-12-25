use super::{TITLES, account, contact, grant_permission, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::{DeliverCollectionOutbox, DeliverMailOutbox, SweepCollectionReminders};
use app::mail::OutboxPlainMail;
use app::models::{Firm, LegalCase, User};
use app::services::{contact_merge, finance, finance_collection};
use laravel::db::query;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

const SETTINGS_URL: &str = "/erp/financeiro/lembretes/configuracoes";

async fn enable_auto_send(app: &Application, admin: &User, enabled: bool) {
    app.patch(SETTINGS_URL)
        .acting_as(admin)
        .json(json!({ "auto_send": enabled }))
        .await
        .assert_redirect_to("/erp/financeiro/titulos?kind=receber");
}

async fn seed_due_email_title(
    firm_id: i64,
    admin: &User,
    due_on: &str,
    amount_cents: i64,
    contact_id: i64,
    offsets: &[i16],
    tz: &str,
) -> laravel::Result<i64> {
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let tid = title(
        firm_id,
        admin,
        "receber",
        fees,
        amount_cents,
        due_on,
        Some(contact_id),
        None,
        "Honorários teste envio",
        Some("DOC-CONFIDENCIAL-437"),
        None,
    )
    .await?;
    finance_collection::save_reminders(firm_id, tid, offsets, &["email".to_owned()], tz, admin.id).await?;
    Ok(tid)
}

#[laravel::test]
async fn auto_send_switch_is_off_by_default_gated_by_finance_manage_and_audited(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, collaborator) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    assert!(!firm.collection_reminders_auto_send);
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    assert_switch_permissions(&app, &collaborator, &supervised).await;
    let cid = contact(firm.id, "Cliente Switch Off", true, false).await?;
    let tid = seed_due_email_title(firm.id, &admin, "2027-03-10", 20_000, cid, &[0], "America/Sao_Paulo").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_page_shows_switch_and_status(&app, &admin, tid, false, "nao_enviado", Some("auto_envio_desativado")).await;
    enable_auto_send(&app, &admin, true).await;
    assert_switch_audited(firm.id, admin.id, true).await?;
    assert_page_shows_switch_and_status(&app, &admin, tid, true, "agendado", None).await;
    Ok(())
}

async fn assert_switch_permissions(app: &Application, collaborator: &User, supervised: &User) {
    app.patch(SETTINGS_URL)
        .acting_as(collaborator)
        .json(json!({ "auto_send": true }))
        .await
        .assert_status(403);
    app.patch(SETTINGS_URL)
        .acting_as(supervised)
        .json(json!({ "auto_send": true }))
        .await
        .assert_status(403);
}

async fn assert_switch_audited(firm_id: i64, user_id: i64, expected: bool) -> laravel::Result<()> {
    let meta = query!(
        "SELECT metadata FROM activity_log
         WHERE firm_id = {firm_id} AND user_id = {user_id}
           AND action = 'finance.collection_reminders.auto_send_updated'
         ORDER BY id DESC LIMIT 1"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(meta, Some(json!({ "enabled": expected })));
    Ok(())
}

async fn assert_page_shows_switch_and_status(
    app: &Application,
    user: &User,
    title_id: i64,
    expected_auto_send: bool,
    expected_delivery: &str,
    expected_reason: Option<&str>,
) {
    let resp = app.get(format!("{TITLES}?kind=receber")).acting_as(user).await;
    resp.assert_ok();
    let page = resp.assert_inertia();
    page.equals("collection_reminders_auto_send", expected_auto_send);
    let reminders = page.prop("reminders").unwrap().as_array().unwrap();
    let row = reminders
        .iter()
        .find(|r| r["title_id"].as_i64() == Some(title_id))
        .expect("reminder row present");
    assert_eq!(row["delivery_status"].as_str(), Some(expected_delivery));
    assert_eq!(row["failure_reason"].as_str(), expected_reason);
    let serialized = serde_json::to_string(row).unwrap();
    assert!(
        !serialized.contains("@example.com"),
        "reminder payload must not leak e-mail"
    );
    assert!(!serialized.contains("+55"), "reminder payload must not leak phone");
}

#[laravel::test]
async fn email_delivery_rebuilds_neutral_message_and_links_mail_outbox_atomically(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET phone = '+551133334444' WHERE id = {firm.id}")
        .update()
        .await?;
    enable_auto_send(&app, &admin, true).await;
    let (tid, sealed_num) = seed_partial_sealed_title(&firm, &admin).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    // Partial settlement after sweep: delivery must rebuild from current remaining balance (R$ 300,00).
    let acc = account(firm.id, &admin, "Conta parcial").await?;
    settle_amount(firm.id, &admin, tid, acc, 20_000, "2027-03-10").await?;
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    assert_outbox_state(firm.id, tid, "enfileirado", None).await?;
    mailer.assert_nothing_sent();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    assert_outbox_state(firm.id, tid, "enviado", None).await?;
    assert_sent_email_neutral(&mailer, &firm.name, tid, sealed_num);
    assert_page_shows_switch_and_status(&app, &admin, tid, true, "enviado", None).await;
    Ok(())
}

async fn seed_partial_sealed_title(firm: &Firm, admin: &User) -> laravel::Result<(i64, &'static str)> {
    let sealed_num = "5000001-22.2027.8.26.0100";
    let mut case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Sigiloso Cobrança",
        case_number: Some(sealed_num.to_owned()),
    })
    .await?;
    case.seal(admin.id).await?;
    let cid = contact(firm.id, "Cliente Email Feliz", true, false).await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let tid = title(
        firm.id,
        admin,
        "receber",
        fees,
        50_000,
        "2027-03-10",
        Some(cid),
        Some(case.id),
        "Sigiloso",
        Some(sealed_num),
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, tid, &[0], &["email".to_owned()], "America/Sao_Paulo", admin.id)
        .await?;
    Ok((tid, sealed_num))
}

fn assert_sent_email_neutral(mailer: &laravel::mail::MailFake, firm_name: &str, title_id: i64, forbidden: &str) {
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    mailer.assert_sent_where::<OutboxPlainMail>(|sent| {
        let mail = sent.mailable();
        mail.subject.contains(&format!("Título nº {title_id}"))
            && mail.body.contains("R$ 300,00")
            && mail.body.contains("10/03/2027")
            && mail.body.contains(firm_name)
            && mail.body.contains("+551133334444")
            && !mail.subject.contains(forbidden)
            && !mail.body.contains(forbidden)
    });
}

async fn seed_brt_email(
    firm_id: i64,
    admin: &User,
    due_on: &str,
    contact_id: i64,
    offsets: &[i16],
) -> laravel::Result<i64> {
    seed_due_email_title(firm_id, admin, due_on, 10_000, contact_id, offsets, "America/Sao_Paulo").await
}

async fn seed_named_brt_email(firm_id: i64, admin: &User, name: &str) -> laravel::Result<i64> {
    let cid = contact(firm_id, name, true, false).await?;
    seed_brt_email(firm_id, admin, "2027-03-10", cid, &[0]).await
}

#[laravel::test]
async fn paid_cancelled_due_changed_or_switch_off_after_mail_enqueue_sends_nothing(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    enable_auto_send(&app, &admin, true).await;
    let acc = account(firm.id, &admin, "Conta quitação pós-fila").await?;
    let t_paid = seed_named_brt_email(firm.id, &admin, "Cli Pago").await?;
    let t_cancel = seed_named_brt_email(firm.id, &admin, "Cli Canc").await?;
    let t_due = seed_named_brt_email(firm.id, &admin, "Cli Due").await?;
    let t_off = seed_named_brt_email(firm.id, &admin, "Cli Off").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    settle_amount(firm.id, &admin, t_paid, acc, 10_000, "2027-03-10").await?;
    finance::cancel_title(firm.id, t_cancel, "Cancelado pós fila", admin.id).await?;
    query!("UPDATE finance_titles SET due_on = '2027-03-25'::date WHERE firm_id = {firm.id} AND id = {t_due}")
        .update()
        .await?;
    enable_auto_send(&app, &admin, false).await;
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_outbox_state(firm.id, t_paid, "cancelado", Some("titulo_quitado")).await?;
    assert_outbox_state(firm.id, t_cancel, "cancelado", Some("titulo_cancelado")).await?;
    assert_outbox_state(firm.id, t_due, "cancelado", Some("vencimento_alterado")).await?;
    assert_outbox_state(firm.id, t_off, "cancelado", Some("auto_envio_desativado")).await?;
    Ok(())
}

#[laravel::test]
async fn backlog_older_than_48h_is_cancelled_and_daily_cap_limits_to_one_per_channel(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    enable_auto_send(&app, &admin, true).await;
    let c_old = contact(firm.id, "Cliente Antigo", true, false).await?;
    let t_old = seed_brt_email(firm.id, &admin, "2027-03-10", c_old, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.travel(49.hours());
    let c_cap = contact(firm.id, "Cliente Cap Diario", true, false).await?;
    let t_cap = seed_brt_email(firm.id, &admin, "2027-03-12", c_cap, &[-1, 0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    assert_outbox_state(firm.id, t_old, "cancelado", Some("backlog_expirado")).await?;
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_daily_cap_statuses(firm.id, t_cap).await
}

async fn assert_daily_cap_statuses(firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let statuses = query!(
        "SELECT status, failure_reason FROM collection_outbox
         WHERE firm_id = {firm_id} AND title_id = {title_id} ORDER BY id"
    )
    .select_as::<(String, Option<String>)>()
    .await?;
    assert_eq!(
        statuses,
        vec![
            ("enviado".to_string(), None),
            ("cancelado".to_string(), Some("limite_diario".to_string())),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn contact_timezone_and_weekday_window_defer_sends_until_business_hours(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    // 2027-03-10 13:00Z is 10:00 in Sao Paulo, but 05:00 in America/Los_Angeles (before 08:00!).
    app.travel_to("2027-03-10T13:00:00Z".parse::<Timestamp>()?);
    enable_auto_send(&app, &admin, true).await;
    let cid = contact(firm.id, "Cliente Pacifico", true, false).await?;
    let tid = seed_due_email_title(firm.id, &admin, "2027-03-09", 10_000, cid, &[0], "America/Los_Angeles").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_outbox_state(firm.id, tid, "pendente", None).await?;
    // Move to 2027-03-10 17:30Z = 09:30 in America/Los_Angeles (inside 08:00-18:00 weekday window).
    app.travel_to("2027-03-10T17:30:00Z".parse::<Timestamp>()?);
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_outbox_state(firm.id, tid, "enviado", None).await?;
    Ok(())
}

#[laravel::test]
async fn contact_erasure_via_retention_and_merge_cancel_outbox_and_queued_mail(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    enable_auto_send(&app, &admin, true).await;
    let c_anon = seed_erasable_client(firm.id).await?;
    let c_source = contact(firm.id, "Cliente Origem Merge", true, false).await?;
    let c_target = contact(firm.id, "Cliente Destino Merge", true, false).await?;
    let t_anon = seed_brt_email(firm.id, &admin, "2027-03-10", c_anon, &[0]).await?;
    let t_merge = seed_brt_email(firm.id, &admin, "2027-03-10", c_source, &[0]).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    prepare_closed_title_with_inflight_mail(firm.id, &admin, t_anon).await?;
    assert_eq!(
        app::services::crm_retention::sweep_firm(firm.id, super::date("2035-03-15")).await?,
        1
    );
    contact_merge::merge(&admin, firm.id, c_source, c_target).await?;
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_nothing_sent();
    assert_outbox_state(firm.id, t_anon, "cancelado", Some("contato_removido")).await?;
    assert_outbox_state(firm.id, t_merge, "cancelado", Some("contato_mesclado")).await?;
    assert_erased_contact_has_zero_mail_rows(firm.id, c_anon).await?;
    Ok(())
}

async fn prepare_closed_title_with_inflight_mail(firm_id: i64, admin: &User, title_id: i64) -> laravel::Result<()> {
    let acc = account(firm_id, admin, "Conta quitação retenção").await?;
    settle_amount(firm_id, admin, title_id, acc, 10_000, "2027-03-10").await?;
    // Simulate a lingering in-flight outbox + pending mail_outbox row so the real retention sweep cancels both.
    query!(
        "UPDATE mail_outbox SET status = 'pending'
         WHERE firm_id = {firm_id} AND id IN (
             SELECT mail_outbox_id FROM collection_outbox WHERE firm_id = {firm_id} AND title_id = {title_id}
         )"
    )
    .update()
    .await?;
    query!(
        "UPDATE collection_outbox SET status = 'enfileirado', failure_reason = NULL
         WHERE firm_id = {firm_id} AND title_id = {title_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn seed_erasable_client(firm_id: i64) -> laravel::Result<i64> {
    let cid = contact(firm_id, "Cliente Retenção Real", true, false).await?;
    query!("UPDATE contacts SET contract_mandate_ended_on = '2027-03-10' WHERE firm_id = {firm_id} AND id = {cid}")
        .update()
        .await?;
    let case = create!(LegalCase::factory() { firm_id, contact_id: Some(cid) }).await?;
    query!("UPDATE legal_cases SET status = 'closed', closed_on = '2027-03-10' WHERE firm_id = {firm_id} AND id = {case.id}")
        .update()
        .await?;
    Ok(cid)
}

async fn assert_erased_contact_has_zero_mail_rows(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let remaining = query!(
        "SELECT count(*) FROM mail_outbox
         WHERE firm_id = {firm_id}
           AND (status = 'pending' OR id IN (
               SELECT mail_outbox_id FROM collection_outbox
               WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND mail_outbox_id IS NOT NULL
           ))"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(remaining, 0);
    Ok(())
}

#[laravel::test]
async fn tenant_isolation_and_double_workers_never_send_twice(app: Application) -> laravel::Result<()> {
    let (firm_a, admin, _, _) = setup().await?;
    let mailer = mail::fake();
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let firm_b = create!(Firm::factory() { name: "Firma B Isolada", slug: "firma-b-isolada-437" }).await?;
    query!(
        "INSERT INTO firm_user(firm_id, user_id, profile_id, active)
         SELECT {firm_b.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator'"
    )
    .insert()
    .await?;
    enable_auto_send(&app, &admin, true).await;
    assert!(!Firm::find_or_fail(firm_b.id).await?.collection_reminders_auto_send);
    let c_a = contact(firm_a.id, "Cliente A", true, false).await?;
    let c_b = contact(firm_b.id, "Cliente B", true, false).await?;
    let t_a = seed_due_email_title(firm_a.id, &admin, "2027-03-10", 10_000, c_a, &[0], "America/Sao_Paulo").await?;
    let t_b = seed_due_email_title(firm_b.id, &admin, "2027-03-10", 10_000, c_b, &[0], "America/Sao_Paulo").await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let cfg = app::config::services::Whatsapp {
        provider: "fake".to_string(),
        app_secret: None,
        verify_token: None,
        graph_base_url: "https://graph.facebook.com/v25.0".to_string(),
    };
    let transport = std::sync::Arc::new(app::services::whatsapp::NoNetworkWhatsappTransport);
    let (r1, r2) = tokio::join!(
        finance_collection::deliver_batch(50, &cfg, transport.clone()),
        finance_collection::deliver_batch(50, &cfg, transport),
    );
    assert_eq!(r1?.email_enqueued + r2?.email_enqueued, 1);
    app.job(DeliverMailOutbox::default()).await.assert_succeeded();
    mailer.assert_sent_times::<OutboxPlainMail>(1);
    assert_outbox_state(firm_a.id, t_a, "enviado", None).await?;
    assert_outbox_state(firm_b.id, t_b, "pendente", None).await?;
    Ok(())
}

async fn settle_amount(
    firm_id: i64,
    admin: &User,
    title_id: i64,
    account_id: i64,
    principal_cents: i64,
    paid_on: &str,
) -> laravel::Result<()> {
    finance::settle_title(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on,
            created_by: member_id(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn assert_outbox_state(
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
