//! One e-mail that no key opens (#519): it is tried again like any other failure, and the next ones leave.

use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::services::mail_outbox::{self, CATEGORY_PORTAL_LOGIN, NewOutboxMail};
use laravel::db;
use laravel::mail;
use laravel::testing::prelude::*;

use crate::common::encrypted::lose;
use crate::common::members::seeded_firm;

async fn queued(firm_id: i64, subject: &str) -> laravel::Result<i64> {
    let mail = NewOutboxMail {
        firm_id,
        recipient_user_id: None,
        recipient_email: "cliente@exemplo.com.br".to_owned(),
        subject: subject.to_owned(),
        text_body: "Corpo".to_owned(),
        category: CATEGORY_PORTAL_LOGIN.to_owned(),
        dedupe_key: None,
    };
    Ok(mail_outbox::enqueue(mail).await?.expect("queued"))
}

#[laravel::test]
async fn a_lost_email_waits_and_the_next_one_leaves(_: Application) -> laravel::Result<()> {
    let sent = mail::fake();
    let firm = seeded_firm().await?;
    let damaged = queued(firm.id, "Assunto perdido").await?;
    let healthy = queued(firm.id, "Assunto legível").await?;
    lose("mail_outbox", "body_encrypted", damaged).await?;

    DeliverMailOutbox::default().handle().await?;

    let mails = sent.sent::<OutboxPlainMail>();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].mailable().subject, "Assunto legível");
    let status = async |id: i64| {
        db::query!("SELECT status FROM mail_outbox WHERE id = {id}")
            .scalar::<String>()
            .await
    };
    assert_eq!(status(damaged).await?.as_deref(), Some("pending"));
    assert_eq!(status(healthy).await?.as_deref(), Some("sent"));
    Ok(())
}
