use std::sync::Arc;

use app::config::services::MicrosoftConnector;
use app::models::User;
use app::models::connector::{
    ConnectorAuditLog, ConnectorConnection, PROVIDER_MICROSOFT_365, STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED,
};
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport, oauth};
use laravel::crypt;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{Fixture, app_with_ms, enable_ms_for_firm, extract_query_param, insert_ms_connection, setup_fixture};

const CONSENT_URL: &str = "/erp/juridico/arquivos-externos";
const TOKEN_URL: &str = "https://login.microsoftonline.com/organizations/oauth2/v2.0/token";

/// Sends a Microsoft connector enable/disable form for `firm_id` as `admin`.
async fn toggle_connector(app: &Application, admin: &User, firm_id: i64, action: &str, revision: &str) -> TestResponse {
    app.post(format!("/adm/site-identity/{firm_id}/microsoft-connector"))
        .form([("action", action), ("microsoft_connector_revision", revision)])
        .acting_as(admin)
        .await
}

/// Users without conectores.usar get 403 on the page and on connecting.
async fn assert_no_permission_forbidden(app: &Application, fx: &Fixture) {
    let res = app.get(CONSENT_URL).acting_as(&fx.no_perm_a).await;
    res.assert_status(403);

    let res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);
}

/// A connection for admin_b in firm_b, carrying the same tokens as firm_a's.
async fn insert_admin_b_connection(fx: &Fixture) -> laravel::Result<()> {
    let enc_access = crypt::encrypt_string("tok-a")?;
    let enc_refresh = crypt::encrypt_string("ref-a")?;
    let now_ts = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_b.id}, {fx.admin_b.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {now_ts}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    Ok(())
}

/// Disabling firm_a must leave exactly firm_b's connection in place.
async fn assert_only_firm_b_connection_left(fx: &Fixture) -> laravel::Result<()> {
    let count_a = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id))
        .count()
        .await?;
    let count_b = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_b.id))
        .count()
        .await?;
    assert_eq!(count_a, 0);
    assert_eq!(count_b, 1);
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn policy_and_firm_toggle_enforce_rbac_and_wipe_tokens_on_disable(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;

    assert_no_permission_forbidden(&app, &fx).await;

    // Firm toggle off -> page renders "não configurado" and makes no network call
    let res = app.get(CONSENT_URL).acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"configured\":false"));
    assert_eq!(res.header("cache-control"), Some("private, no-store"));

    // Stale revision is rejected on firm toggle
    toggle_connector(&app, &fx.admin_a, fx.firm_a.id, "enable", "99")
        .await
        .assert_redirect();

    // Admin enables Microsoft 365 with revision 0
    toggle_connector(&app, &fx.admin_a, fx.firm_a.id, "enable", "0")
        .await
        .assert_redirect_to("/adm/site-identity");

    // Insert a connection in firm_a and another in firm_b
    insert_ms_connection(&fx, "tok-a", "ref-a").await?;
    insert_admin_b_connection(&fx).await?;

    // Disabling firm_a deletes firm_a's tokens in the same transaction, leaving firm_b untouched
    toggle_connector(&app, &fx.admin_a, fx.firm_a.id, "disable", "1")
        .await
        .assert_redirect_to("/adm/site-identity");
    assert_only_firm_b_connection_left(&fx).await?;

    // Cross-firm toggle attempt returns 404
    toggle_connector(&app, &fx.admin_a, fx.firm_b.id, "enable", "0")
        .await
        .assert_status(404);
    let _ = &mut fx;
    Ok(())
}

/// Step 1: starts the OAuth flow and returns the connect response plus the PKCE `state` from the redirect.
async fn start_oauth_flow(app: &Application, fx: &Fixture) -> (TestResponse, String) {
    let connect_res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.lawyer_a)
        .await;
    let loc = connect_res.header("location").expect("redirect to Microsoft");
    assert!(loc.starts_with("https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize"));
    assert!(loc.contains("code_challenge_method=S256"));
    assert!(loc.contains("Files.Read.All"));
    let state = extract_query_param(loc, "state").expect("state param");
    (connect_res, state)
}

/// Steps 2 and 3: a bad state, another user's use of the state, and a foreign browser session are all rejected.
async fn assert_foreign_states_rejected(app: &Application, fx: &Fixture, connect_res: &TestResponse, state: &str) {
    let res = app
        .get("/erp/juridico/arquivos-externos/callback?state=invalid-state&code=abc")
        .with_cookies_from(connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=abc"
        ))
        .with_cookies_from(connect_res)
        .acting_as(&fx.admin_a)
        .await;
    res.assert_status(400);

    // 3b. Different browser session (no cookies from connect_res) cannot consume lawyer_a's state
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=abc"
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);
}

/// Queues the Microsoft token endpoint and Graph `/me` responses for a successful code exchange.
fn push_token_exchange(fake: &FakeConnectorTransport) {
    fake.push_json(
        ConnectorHttpMethod::Post,
        TOKEN_URL,
        200,
        json!({
            "access_token": "secret-access-token-1",
            "refresh_token": "secret-refresh-token-1",
            "expires_in": 3600,
            "scope": "Files.Read.All Sites.Read.All offline_access User.Read"
        }),
    );
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me",
        200,
        json!({ "displayName": "Dra. Maria", "mail": "maria@escritorio.com.br" }),
    );
}

/// Step 4 exchanges the code for encrypted tokens; step 5 checks the state is single-use.
async fn complete_callback(
    app: &Application,
    fx: &Fixture,
    fake: &FakeConnectorTransport,
    connect_res: &TestResponse,
    state: &str,
) -> laravel::Result<()> {
    push_token_exchange(fake);
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to(CONSENT_URL);

    // 5. Reusing the same state is rejected (single-use)
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    // Verify tokens are encrypted at rest in DB
    let raw_tok: String = db::query!(
        "SELECT access_token_encrypted FROM connector_connections WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .scalar()
    .await?
    .expect("connection row");
    assert!(!raw_tok.contains("secret-access-token-1"));
    Ok(())
}

/// Step 6: an expired access token triggers a refresh, and invalid_grant marks the connection reconnect_required.
async fn expire_and_fail_refresh(fx: &Fixture, fake: &FakeConnectorTransport) -> laravel::Result<()> {
    let past = laravel::now().timestamp() - std::time::Duration::from_secs(120);
    db::query!(
        "UPDATE connector_connections SET expires_at = {past} WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .update()
    .await?;

    fake.push_json(
        ConnectorHttpMethod::Post,
        TOKEN_URL,
        400,
        json!({ "error": "invalid_grant", "error_description": "Token revoked" }),
    );

    let cfg = laravel::config();
    let ms_cfg = cfg.section::<MicrosoftConnector>();
    let err = oauth::get_valid_access_token(fake, ms_cfg, fx.firm_a.id, fx.lawyer_a.id)
        .await
        .expect_err("revoked refresh should fail");
    assert_eq!(err, app::services::connectors::ConnectorError::ReconnectRequired);
    assert_reconnect_required(fx).await
}

async fn assert_reconnect_required(fx: &Fixture) -> laravel::Result<()> {
    let conn = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("conn");
    assert_eq!(conn.status, STATUS_RECONNECT_REQUIRED);
    Ok(())
}

/// Step 7: disconnect deletes the tokens and logs the connect, refresh_failed and disconnect events.
async fn disconnect_and_audit(app: &Application, fx: &Fixture) -> laravel::Result<()> {
    let res = app
        .post("/erp/juridico/arquivos-externos/desconectar")
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to(CONSENT_URL);
    assert!(
        ConnectorConnection::query()
            .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
            .first()
            .await?
            .is_none()
    );

    let events: Vec<String> = ConnectorAuditLog::query()
        .filter(ConnectorAuditLog::firm_id.eq(fx.firm_a.id) & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id))
        .order_by(ConnectorAuditLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|l| l.event)
        .collect();
    assert_eq!(events, vec!["connect", "refresh_failed", "disconnect"]);
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn oauth_pkce_state_validation_refresh_and_reconnect(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // 1. Start OAuth flow
    let (connect_res, state) = start_oauth_flow(&app, &fx).await;
    // 2. - 3b. Foreign states are rejected
    assert_foreign_states_rejected(&app, &fx, &connect_res, &state).await;
    // 4. - 5. Valid callback exchanges code and stores encrypted tokens
    complete_callback(&app, &fx, &fake, &connect_res, &state).await?;
    // 6. Expired access token triggers refresh; invalid_grant marks connection reconnect_required
    expire_and_fail_refresh(&fx, &fake).await?;
    // 7. Disconnect deletes tokens and logs event
    disconnect_and_audit(&app, &fx).await?;

    // 8. Append-only trigger rejects UPDATE on connector_audit_logs
    let upd = db::query!("UPDATE connector_audit_logs SET event = 'tamper'")
        .update()
        .await;
    assert!(upd.is_err());

    Ok(())
}

/// Graph answers 401 on browse, and the forced refresh then fails with invalid_grant.
fn push_browse_unauthorized(fake: &FakeConnectorTransport) {
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me/drives",
        401,
        json!({ "error": { "code": "InvalidAuthenticationToken" } }),
    );
    fake.push_json(
        ConnectorHttpMethod::Post,
        TOKEN_URL,
        400,
        json!({ "error": "invalid_grant" }),
    );
}

#[laravel::test(app = app_with_ms)]
async fn browse_401_forces_refresh_and_persists_reconnect_required(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
    insert_ms_connection(&fx, "tok-stale", "ref-revoked").await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // Graph returns 401 on browse -> triggers forced refresh -> invalid_grant persists reconnect_required + refresh_failed
    push_browse_unauthorized(&fake);

    let res = app.get(CONSENT_URL).acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"connection_status\":\"reconnect_required\""));
    assert_reconnect_required(&fx).await?;

    let failed_logs = ConnectorAuditLog::query()
        .filter(
            ConnectorAuditLog::firm_id.eq(fx.firm_a.id)
                & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id)
                & ConnectorAuditLog::event.eq("refresh_failed"),
        )
        .count()
        .await?;
    assert_eq!(failed_logs, 1);

    Ok(())
}

#[laravel::test]
async fn daily_retention_sweeps_expired_and_used_connector_oauth_states(_: Application) -> laravel::Result<()> {
    let fx = setup_fixture().await?;
    let now_ts = laravel::now().timestamp();
    let enc_verifier = crypt::encrypt_string("pkce-verifier")?;
    let expired_at = now_ts - std::time::Duration::from_secs(60);
    let active_until = now_ts + std::time::Duration::from_secs(600);
    let used_at = now_ts - std::time::Duration::from_secs(10);

    for (state_hash, expires_at, used) in [
        ("state-expired", expired_at, None),
        ("state-used", active_until, Some(used_at)),
        ("state-active", active_until, None),
    ] {
        db::query!(
            "INSERT INTO connector_oauth_states
             (firm_id, user_id, provider, session_id_hash, state_hash, code_verifier_encrypted, expires_at, used_at)
             VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, 'sess-hash', {state_hash}, {enc_verifier}, {expires_at}, {used})"
        )
        .statement()
        .await?;
    }

    app::jobs::ApplyRetention.handle().await?;

    let remaining: Vec<String> =
        db::query!("SELECT state_hash FROM connector_oauth_states WHERE firm_id = {fx.firm_a.id}")
            .select_as::<String>()
            .await?
            .into_iter()
            .map(|s| s.trim_end().to_string())
            .collect();
    assert_eq!(remaining, vec!["state-active".to_string()]);

    Ok(())
}
