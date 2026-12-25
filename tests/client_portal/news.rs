//! The e-mail about something released in the portal: short, seldom, and only while it is true (#519).

use app::mail::OutboxPlainMail;
use laravel::db;
use laravel::mail::MailFake;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::document_releases::{Given, given};
use super::{deliver_outbox, invite_contact, release_case};

fn news(mail: &MailFake) -> Vec<String> {
    mails_that_start_with(mail, "Novidade no Portal do Cliente")
}

fn mails_that_start_with(mail: &MailFake, subject: &str) -> Vec<String> {
    mail.sent::<OutboxPlainMail>()
        .iter()
        .map(|sent| sent.mailable())
        .filter(|mail| mail.subject.starts_with(subject))
        .map(|mail| format!("{}\n{}", mail.subject, mail.body))
        .collect()
}

async fn turn_case(app: &Application, g: &Given, on: bool) {
    release_case(app, &g.admin, g.legal_case.id, on).await.assert_redirect();
}

#[laravel::test]
async fn several_releases_make_one_short_email(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    db::query!("UPDATE firms SET domain = 'souza.adv.br' WHERE id = {g.firm.id}")
        .update()
        .await?;
    g.released(&app).await?;
    g.released(&app).await?;
    deliver_outbox().await?;
    let sent = news(&g.mail);
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].contains("://souza.adv.br/portal"),
        "the firm's own address: {}",
        sent[0]
    );
    for private in [
        g.contact.name.as_str(),
        "Ana",
        "Petição",
        g.legal_case.title.as_str(),
        "1000111",
        "R$",
        "processo",
    ] {
        assert!(!sent[0].contains(private), "{private:?} is in {}", sent[0]);
    }
    g.released(&app).await?;
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 1, "the next one waits");
    app.travel(11.minutes());
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 2);
    app.travel(11.minutes());
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 2);
    Ok(())
}

/// The e-mail stops only when nothing it told about is left; an older release that was told before does not keep it.
#[laravel::test]
async fn a_release_taken_back_in_time_stops_its_email(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    g.released(&app).await?;
    deliver_outbox().await?;
    app.travel(11.minutes());
    let second = g.released(&app).await?;
    let third = g.released(&app).await?;
    g.withdraw(&app, second).await?;
    app.assert_database_has("mail_outbox", json!({ "category": "portal_news", "status": "pending" }))
        .await;
    g.withdraw(&app, third).await?;
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 1, "only the first one");
    Ok(())
}

#[laravel::test]
async fn a_case_that_is_off_tells_nothing_until_it_is_on(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    g.released(&app).await?;
    turn_case(&app, &g, false).await;
    g.released(&app).await?;
    deliver_outbox().await?;
    assert!(news(&g.mail).is_empty());
    turn_case(&app, &g, true).await;
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 1);
    Ok(())
}

#[laravel::test]
async fn an_invitation_tells_about_what_already_waits(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let suspend = format!("/erp/crm/contacts/{}/portal/suspender", g.contact.id);
    app.post(suspend).acting_as(&g.admin).await.assert_redirect();
    g.released(&app).await?;
    deliver_outbox().await?;
    assert!(news(&g.mail).is_empty(), "nobody is told who cannot sign in");
    app.travel(11.minutes());
    invite_contact(&app, &g.admin, &g.contact).await;
    deliver_outbox().await?;
    assert!(news(&g.mail).is_empty(), "one e-mail for both");
    let invitations = mails_that_start_with(&g.mail, "Convite para o Portal");
    let last = invitations.last().expect("invitation");
    assert!(last.contains("já colocou algo para você ler"), "{last}");
    assert!(!last.contains("Petição"), "{last}");
    Ok(())
}

/// An e-mail that never arrived told nothing: the next release speaks for both.
#[laravel::test]
async fn a_release_whose_email_failed_for_good_is_told_with_the_next_one(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    deliver_outbox().await?;
    let first = g.released(&app).await?;
    db::query!("UPDATE mail_outbox SET body_encrypted = 'x', max_attempts = 1 WHERE category = 'portal_news'")
        .update()
        .await?;
    deliver_outbox().await?;
    app.assert_database_has("mail_outbox", json!({ "category": "portal_news", "status": "failed" }))
        .await;
    assert!(news(&g.mail).is_empty());

    let second = g.released(&app).await?;
    let told_by = async |document: i64| {
        db::query!("SELECT announced_by_mail_id FROM portal_document_releases WHERE vault_document_id = {document}")
            .scalar::<Option<i64>>()
            .await
            .map(Option::flatten)
    };
    assert!(told_by(first).await?.is_some());
    assert_eq!(told_by(first).await?, told_by(second).await?);
    // Without the second one the notice still has something to say.
    g.withdraw(&app, second).await?;
    deliver_outbox().await?;
    assert_eq!(news(&g.mail).len(), 1);
    Ok(())
}
