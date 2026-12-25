//! A login that finishes while staff take the access away (#519).
//!
//! Every task of a test shares one connection, which never waits for itself. Here the fixtures are committed and a
//! second connection changes the access, so the login really waits for its lock (as in `nfse_issuance::lock_order`).

use std::time::Duration;

use app::models::PortalAccess;
use app::services::portal;
use laravel::db::{self, Connection};
use laravel::mail;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{deliver_outbox, extract_magic_token_from_body, invite_contact, login_mail_bodies, setup_fixture};

const EMAIL: &str = "ana@cliente.com.br";
/// Frees the locks and shows the rows to other connections. The savepoint is the one the framework expects.
const COMMIT: &str = "COMMIT AND CHAIN; SAVEPOINT laravel_checkout";
/// Longer than any wait here needs, so a login that never waits fails the test instead of blocking it.
const PATIENCE: Duration = Duration::from_secs(30);

/// The second connection.
fn staff() -> laravel::Result<Connection> {
    Ok(db::default_connection()?.outside_transaction())
}

/// Returns once Postgres reports that the login waits for a lock of the second connection.
async fn until_login_waits(login_pid: i32) -> laravel::Result<()> {
    let waits = async {
        loop {
            let blocked = staff()?
                .query("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
                .bind(login_pid)
                .scalar::<bool>()
                .await?;
            if blocked == Some(true) {
                return laravel::Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, waits)
        .await
        .expect("the login must wait for the change of the access")
}

/// The login has read an access that works, and waits for its lock while the change of `status` is saved.
async fn assert_login_refused_after(app: &Application, status: &'static str) -> laravel::Result<()> {
    let (firm, admin, _, _, _, ana, _) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(app, &admin, &ana).await;
    app.post("/portal/entrar").form([("email", EMAIL)]).await;
    deliver_outbox().await?;
    let token = extract_magic_token_from_body(login_mail_bodies(&mail).last().expect("login mail"));
    let login_pid = db::query!("SELECT pg_backend_pid()")
        .scalar::<i32>()
        .await?
        .expect("pid");
    db::default_connection()?.query(COMMIT).unprepared().await?;

    staff()?
        .query("UPDATE portal_accesses SET status = $1 WHERE contact_id = $2")
        .bind(status)
        .bind(ana.id)
        .update()
        .await?;
    let login = laravel::task::spawn(async move { portal::verify_magic_token(&firm, &token, None, None).await });
    until_login_waits(login_pid).await?;
    staff()?.query(COMMIT).unprepared().await?;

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
