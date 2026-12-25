//! A login, or a notice, that finishes while staff take the access away (#519).
//!
//! Every task of a test shares one connection, which never waits for itself. Here the fixtures are committed and a
//! second connection changes the access, so the other side really waits for its lock (as in `nfse_issuance::lock_order`).

use app::models::{DocumentRequirement, PortalAccess};
use app::services::portal::{self, RequestNotice};
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    deliver_outbox, extract_magic_token_from_body, invite_contact, login_mail_bodies, release_case, request_document,
    setup_fixture,
};
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

const EMAIL: &str = "ana@cliente.com.br";

/// The login has read an access that works, and waits for its lock while the change of `status` is saved.
async fn assert_login_refused_after(app: &Application, status: &'static str) -> laravel::Result<()> {
    let (firm, admin, _, _, _, ana, _) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(app, &admin, &ana).await;
    app.post("/portal/entrar").form([("email", EMAIL)]).await;
    deliver_outbox().await?;
    let token = extract_magic_token_from_body(login_mail_bodies(&mail).last().expect("login mail"));
    let login_pid = own_pid().await?;
    commit(db::default_connection()?).await?;

    second()?
        .query("UPDATE portal_accesses SET status = $1 WHERE contact_id = $2")
        .bind(status)
        .bind(ana.id)
        .update()
        .await?;
    let login = laravel::task::spawn(async move { portal::verify_magic_token(&firm, &token, None, None).await });
    until_it_waits(login_pid).await?;
    commit(second()?).await?;

    let session = login.await.expect("login task")?;
    assert!(session.is_none(), "the access was taken away before the login ended");
    let access = PortalAccess::find_for_contact(ana.firm_id, ana.id).await?;
    assert_eq!(access.expect("access").status, status);
    app.assert_database_missing("portal_sessions", json!({ "contact_id": ana.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn a_login_does_not_bring_a_suspended_access_back(app: Application) -> laravel::Result<()> {
    assert_login_refused_after(&app, "suspenso").await
}

#[laravel::test]
async fn a_login_does_not_bring_a_revoked_access_back(app: Application) -> laravel::Result<()> {
    assert_login_refused_after(&app, "revogado").await
}

/// The notice about requested documents has begun, and waits for the lock while the suspension is saved.
#[laravel::test]
async fn a_suspension_at_the_same_moment_stops_the_notice(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let _mail = mail::fake();
    let (firm, admin, _, _, _, ana, legal_case) = Box::pin(setup_fixture()).await?;
    invite_contact(&app, &admin, &ana).await;
    let requirement_id = Box::pin(request_document(&app, &admin, &legal_case)).await?;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    db::query!("DELETE FROM mail_outbox WHERE contact_id = {ana.id}")
        .delete()
        .await?;
    db::query!("UPDATE document_requirements SET portal_notified_at = NULL WHERE id = {requirement_id}")
        .update()
        .await?;
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;

    second()?
        .query("UPDATE portal_accesses SET status = 'suspenso' WHERE contact_id = $1")
        .bind(ana.id)
        .update()
        .await?;
    let notice =
        laravel::task::spawn(async move { portal::notify_open_requests(&firm, ana.id, "https://firma.test").await });
    until_it_waits(pid).await?;
    commit(second()?).await?;

    assert_eq!(notice.await.expect("notice task")?, RequestNotice::None);
    app.assert_database_missing("mail_outbox", json!({ "contact_id": ana.id }))
        .await;
    let requirement = DocumentRequirement::find_or_fail(requirement_id).await?;
    assert!(requirement.portal_requested && requirement.portal_notified_at.is_none());
    Ok(())
}
