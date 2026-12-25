use laravel::config::session::Driver;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{default_sessions, sign_in, stored_sessions, user};
use app::jobs::ApplyRetention;

fn configured(envs: &[(&'static str, &'static str)]) -> (Driver, bool) {
    let app = app::testing::configure().with_envs(envs.iter().copied()).create();
    (app.config().session.driver.clone(), app.config().session.encrypt)
}

#[test]
fn sessions_are_in_the_database_and_encrypted_unless_the_environment_says_otherwise() {
    assert_eq!(configured(&[("SESSION_DRIVER", "")]), (Driver::Database, true));
    assert_eq!(
        configured(&[("SESSION_DRIVER", "redis"), ("SESSION_ENCRYPT", "false")]),
        (Driver::Redis, false)
    );
    assert_eq!(configured(&[]).0, Driver::Memory, "the other tests stay on `memory`");
}

#[laravel::test(app = default_sessions)]
async fn the_stored_session_is_not_readable(app: Application) -> laravel::Result<()> {
    sign_in(&app, false).await;
    let user_id = user().await?.id;
    let payload = db::query!("SELECT payload FROM sessions WHERE user_id = {user_id}")
        .scalar::<String>()
        .await?
        .expect("one session");
    assert!(
        !payload.contains("_token") && !payload.contains("fingerprint"),
        "{payload}"
    );
    let opened: serde_json::Value = serde_json::from_str(&laravel::crypt::decrypt_string(&payload)?)?;
    assert_eq!(opened["_auth"]["web"]["id"], user_id);
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_daily_retention_job_deletes_expired_sessions(app: Application) -> laravel::Result<()> {
    let now = laravel::now();
    for (id, minutes) in [("expired", 121), ("alive", 119)] {
        let last_activity = now.timestamp() - minutes.minutes();
        db::query!(
            "INSERT INTO sessions (id, ip_address, user_agent, payload, last_activity)
             VALUES ({id}, '203.0.113.9', 'Navegador', '', {last_activity})"
        )
        .statement()
        .await?;
    }
    app.job(ApplyRetention).await.assert_succeeded();
    app.assert_database_missing("sessions", json!({ "id": "expired" }))
        .await;
    app.assert_database_has("sessions", json!({ "id": "alive" })).await;
    assert_eq!(stored_sessions(user().await?.id).await?, 0);
    Ok(())
}

/// Both hold personal data that nobody needs after a day (#519).
#[laravel::test(app = default_sessions)]
async fn the_daily_retention_job_deletes_old_login_counters_and_recovery_mails(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = app::models::FirmUser::active_for_user(user().await?.id)
        .await?
        .expect("active membership")
        .firm_id;
    for (name, hours) in [("old", 25), ("new", 23)] {
        let at = laravel::now().timestamp() - hours.hours();
        db::query!("INSERT INTO login_attempts (email_hash, last_failed_at) VALUES ({name}, {at})")
            .statement()
            .await?;
        for category in ["password_reset", "notification"] {
            db::query!(
                "INSERT INTO mail_outbox (firm_id, recipient_email_encrypted, subject_encrypted, body_encrypted,
                    category, status, last_error, created_at)
                 VALUES ({firm_id}, '', '', '', {category}, 'sent', {name}, {at})"
            )
            .statement()
            .await?;
        }
    }
    app.job(ApplyRetention).await.assert_succeeded();

    app.assert_database_missing("login_attempts", json!({ "email_hash": "old" }))
        .await;
    app.assert_database_has("login_attempts", json!({ "email_hash": "new" }))
        .await;
    let left = db::query!("SELECT category || ' ' || last_error FROM mail_outbox ORDER BY 1")
        .select_as::<String>()
        .await?;
    assert_eq!(left, ["notification new", "notification old", "password_reset new"]);
    Ok(())
}
