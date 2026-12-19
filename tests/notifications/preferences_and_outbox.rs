use app::jobs::{DeliverMailOutbox, SendDailyNotificationDigests};
use app::mail::OutboxPlainMail;
use app::models::notification::{DELIVERY_DAILY_DIGEST, DELIVERY_EMAIL, DELIVERY_IN_APP_ONLY};
use app::services::mail_outbox::{self, CATEGORY_PORTAL_LOGIN, NewOutboxMail};
use app::services::notifications::{self, NotificationCategory, NotifyPayload};
use laravel::db;
use laravel::mail;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use crate::common::members::{LAWYER_EMAIL, seeded_firm, seeded_user};

use super::{outbox_count_for_user, set_delivery_mode};

fn sample_payload(firm_id: i64, title: &str, body: &str, dedupe: Option<&str>) -> NotifyPayload {
    NotifyPayload {
        firm_id,
        legal_case_id: None,
        category: NotificationCategory::DeadlineWorkflow,
        kind: "deadline_assigned".to_string(),
        title: title.to_string(),
        body: body.to_string(),
        link_url: Some("/erp/juridico/prazos".to_string()),
        dedupe_key: dedupe.map(str::to_string),
    }
}

async fn assert_outbox_encrypted(firm_id: i64, user_id: i64, subject: &str, body: &str) -> laravel::Result<()> {
    let (raw_email, raw_subject, raw_body): (String, String, String) = db::query!(
        "SELECT recipient_email_encrypted, subject_encrypted, body_encrypted
         FROM mail_outbox WHERE firm_id = {firm_id} AND recipient_user_id = {user_id}"
    )
    .select_as::<(String, String, String)>()
    .await?
    .pop()
    .unwrap();
    assert!(!raw_email.contains(LAWYER_EMAIL));
    assert!(!raw_subject.contains(subject));
    assert!(!raw_body.contains(body));
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn delivery_modes_in_app_only_and_immediate_email_work_with_encrypted_outbox(
    _app: Application,
) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;

    set_delivery_mode(firm.id, lawyer.id, DELIVERY_IN_APP_ONLY).await?;
    notifications::notify_users(&[lawyer.id], &sample_payload(firm.id, "Sem email", "Corpo 1", None)).await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 0);

    set_delivery_mode(firm.id, lawyer.id, DELIVERY_EMAIL).await?;
    notifications::notify_users(
        &[lawyer.id],
        &sample_payload(firm.id, "Assunto imediato", "Corpo secreto imediato", None),
    )
    .await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 1);
    assert_outbox_encrypted(firm.id, lawyer.id, "Assunto imediato", "Corpo secreto imediato").await?;

    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 1);
    let sent_status =
        db::query!("SELECT status FROM mail_outbox WHERE firm_id = {firm.id} AND recipient_user_id = {lawyer.id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert_eq!(sent_status, "sent");
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn daily_digest_batches_unread_notifications_and_is_idempotent(_app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    set_delivery_mode(firm.id, lawyer.id, DELIVERY_DAILY_DIGEST).await?;

    notifications::notify_users(&[lawyer.id], &sample_payload(firm.id, "Item A", "Corpo A", None)).await?;
    notifications::notify_users(&[lawyer.id], &sample_payload(firm.id, "Item B", "Corpo B", None)).await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 0);

    SendDailyNotificationDigests.handle().await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 1);

    SendDailyNotificationDigests.handle().await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 1);

    notifications::notify_users(&[lawyer.id], &sample_payload(firm.id, "Item C", "Corpo C", None)).await?;
    SendDailyNotificationDigests.handle().await?;
    assert_eq!(outbox_count_for_user(firm.id, lawyer.id).await?, 1);
    let undigested: i64 = db::query!(
        "SELECT COUNT(*) FROM in_app_notifications
         WHERE firm_id = {firm.id} AND user_id = {lawyer.id} AND title = 'Item C' AND digest_sent_at IS NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(undigested, 1, "same-day deduped digest must leave new items undigested");

    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 1);
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn mail_outbox_enqueue_deduplicates_by_firm_and_key(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let make_mail = || NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: "cliente@example.com".to_string(),
        subject: "Acesso ao portal".to_string(),
        text_body: "Seu código é 123456".to_string(),
        category: CATEGORY_PORTAL_LOGIN.to_string(),
        dedupe_key: Some("portal-login-1".to_string()),
    };

    assert!(mail_outbox::enqueue(make_mail()).await?.is_some());
    assert!(mail_outbox::enqueue(make_mail()).await?.is_none());
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn mail_outbox_reclaims_stale_processing_rows(_app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let id = mail_outbox::enqueue(NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: None,
        recipient_email: "cliente@example.com".to_string(),
        subject: "Recuperação".to_string(),
        text_body: "Corpo".to_string(),
        category: CATEGORY_PORTAL_LOGIN.to_string(),
        dedupe_key: None,
    })
    .await?
    .unwrap();

    let stale_at = laravel::now().timestamp() - 900.seconds();
    db::query!(
        "UPDATE mail_outbox SET status = 'processing', updated_at = {stale_at}
         WHERE firm_id = {firm.id} AND id = {id}"
    )
    .update()
    .await?;

    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 1);
    let status = db::query!("SELECT status FROM mail_outbox WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(status, "sent");
    Ok(())
}
