use std::sync::Arc;

use app::config::services::MicrosoftConnector;
use app::models::connector::{
    ConnectorAuditLog, ConnectorConnection, PROVIDER_MICROSOFT_365, STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED,
};
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport, oauth};
use laravel::crypt;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{app_with_ms, enable_ms_for_firm, extract_query_param, setup_fixture};

#[laravel::test(app = app_with_ms)]
async fn policy_and_firm_toggle_enforce_rbac_and_wipe_tokens_on_disable(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;

    // User without conectores.usar gets 403
    let res = app
        .get("/erp/juridico/arquivos-externos")
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);

    let res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);

    // Firm toggle off -> page renders "não configurado" and makes no network call
    let res = app.get("/erp/juridico/arquivos-externos").acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"configured\":false"));
    assert_eq!(res.header("cache-control"), Some("private, no-store"));

    // Stale revision is rejected on firm toggle
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "99")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect();

    // Admin enables Microsoft 365 with revision 0
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "0")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect_to("/adm/site-identity");

    // Insert a connection in firm_a and another in firm_b
    let enc_access = crypt::encrypt_string("tok-a")?;
    let enc_refresh = crypt::encrypt_string("ref-a")?;
    let now_ts = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {now_ts}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_b.id}, {fx.admin_b.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {now_ts}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    // Disabling firm_a deletes firm_a's tokens in the same transaction, leaving firm_b untouched
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "disable"), ("microsoft_connector_revision", "1")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect_to("/adm/site-identity");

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

    // Cross-firm toggle attempt returns 404
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_b.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "0")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_status(404);
    let _ = &mut fx;
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn oauth_pkce_state_validation_refresh_and_reconnect(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // 1. Start OAuth flow
    let connect_res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.lawyer_a)
        .await;
    let loc = connect_res.header("location").expect("redirect to Microsoft");
    assert!(loc.starts_with("https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize"));
    assert!(loc.contains("code_challenge_method=S256"));
    assert!(loc.contains("Files.Read.All"));
    let state = extract_query_param(loc, "state").expect("state param");

    // 2. Bad state is rejected
    let res = app
        .get("/erp/juridico/arquivos-externos/callback?state=invalid-state&code=abc")
        .with_cookies_from(&connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    // 3. Another user cannot consume lawyer_a's state
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=abc"
        ))
        .with_cookies_from(&connect_res)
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

    // 4. Valid callback exchanges code and stores encrypted tokens
    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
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

    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(&connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to("/erp/juridico/arquivos-externos");

    // 5. Reusing the same state is rejected (single-use)
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(&connect_res)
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

    // 6. Expired access token triggers refresh; invalid_grant marks connection reconnect_required
    let past = laravel::now().timestamp() - std::time::Duration::from_secs(120);
    db::query!(
        "UPDATE connector_connections SET expires_at = {past} WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .update()
    .await?;

    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
        400,
        json!({ "error": "invalid_grant", "error_description": "Token revoked" }),
    );

    let cfg = laravel::config();
    let ms_cfg = cfg.section::<MicrosoftConnector>();
    let err = oauth::get_valid_access_token(fake.as_ref(), ms_cfg, fx.firm_a.id, fx.lawyer_a.id)
        .await
        .expect_err("revoked refresh should fail");
    assert_eq!(err, app::services::connectors::ConnectorError::ReconnectRequired);

    let conn = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("conn");
    assert_eq!(conn.status, STATUS_RECONNECT_REQUIRED);

    // 7. Disconnect deletes tokens and logs event
    let res = app
        .post("/erp/juridico/arquivos-externos/desconectar")
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to("/erp/juridico/arquivos-externos");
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

    // 8. Append-only trigger rejects UPDATE on connector_audit_logs
    let upd = db::query!("UPDATE connector_audit_logs SET event = 'tamper'")
        .update()
        .await;
    assert!(upd.is_err());

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn browse_401_forces_refresh_and_persists_reconnect_required(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-stale")?;
    let enc_refresh = crypt::encrypt_string("ref-revoked")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // Graph returns 401 on browse -> triggers forced refresh -> invalid_grant persists reconnect_required + refresh_failed
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me/drives",
        401,
        json!({ "error": { "code": "InvalidAuthenticationToken" } }),
    );
    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
        400,
        json!({ "error": "invalid_grant" }),
    );

    let res = app.get("/erp/juridico/arquivos-externos").acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"connection_status\":\"reconnect_required\""));

    let conn = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("conn");
    assert_eq!(conn.status, STATUS_RECONNECT_REQUIRED);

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
