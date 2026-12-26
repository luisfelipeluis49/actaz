//! Per-user delegated OAuth 2.0 + PKCE state, token persistence, refresh, and disconnect (#58, ADR 0053).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::crypt;
use laravel::db::{self, FromRow};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::config::services::MicrosoftConnector;
use crate::models::connector::{
    AUDIT_EVENT_CONNECT, AUDIT_EVENT_DISCONNECT, AUDIT_EVENT_REFRESH_FAILED, ConnectorAuditLog, ConnectorConnection,
    PROVIDER_MICROSOFT_365, STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED,
};

use crate::support::lenient_encrypted::LenientEncrypted;

use super::microsoft::{OAuthTokenResponse, authorize_url, exchange_code, fetch_user_label, refresh_access_token};
use super::{ConnectorError, ConnectorTransport};

const OAUTH_STATE_TTL_SECS: i64 = 10 * 60;
const REFRESH_MARGIN_SECS: i64 = 60;

#[derive(FromRow)]
struct ConsumedOAuthState {
    id: i64,
    code_verifier_encrypted: LenientEncrypted<String>,
}

pub fn generate_pkce_pair() -> (String, String) {
    let mut raw = Vec::with_capacity(48);
    raw.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    raw.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    raw.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let challenge = pkce_s256_challenge(&verifier);
    (verifier, challenge)
}

pub fn pkce_s256_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn hash_token(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub async fn start_microsoft_oauth(
    config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
    session_id: &str,
    redirect_uri: &str,
) -> Result<String, ConnectorError> {
    if !config.is_configured() {
        return Err(ConnectorError::NotConfigured);
    }
    let state = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let state_hash = hash_token(&state);
    let session_id_hash = hash_token(session_id);
    let (verifier, challenge) = generate_pkce_pair();
    let verifier_encrypted =
        crypt::encrypt_string(&verifier).map_err(|_| ConnectorError::InvalidResponse("erro de criptografia".into()))?;
    let now = laravel::now();
    let expires_at = now.timestamp() + std::time::Duration::from_secs(OAUTH_STATE_TTL_SECS as u64);

    db::query!(
        "INSERT INTO connector_oauth_states
         (firm_id, user_id, provider, session_id_hash, state_hash, code_verifier_encrypted, expires_at)
         VALUES ({firm_id}, {user_id}, {PROVIDER_MICROSOFT_365}, {session_id_hash}, {state_hash}, {verifier_encrypted}, {expires_at})"
    )
    .statement()
    .await
    .map_err(|_| ConnectorError::InvalidResponse("erro ao gravar estado OAuth".into()))?;

    authorize_url(config, redirect_uri, &state, &challenge)
}

#[allow(clippy::too_many_arguments)]
pub async fn complete_microsoft_oauth(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
    session_id: &str,
    redirect_uri: &str,
    state: &str,
    code: &str,
) -> Result<ConnectorConnection, ConnectorError> {
    if !config.is_configured() {
        return Err(ConnectorError::NotConfigured);
    }
    if state.trim().is_empty() || code.trim().is_empty() {
        return Err(ConnectorError::InvalidState);
    }

    let now_ts = laravel::now().timestamp();
    let verifier = consume_oauth_state(firm_id, user_id, session_id, state, now_ts).await?;
    let tokens = exchange_code(transport, config, redirect_uri, code, &verifier).await?;
    let refresh_token = tokens
        .refresh_token
        .as_deref()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ConnectorError::InvalidResponse("refresh_token ausente".to_string()))?;

    let account_label = fetch_user_label(transport, &tokens.access_token).await.unwrap_or(None);
    let label = account_label.as_deref();
    let connection = upsert_connection(firm_id, user_id, &tokens, refresh_token, label, now_ts).await?;
    audit(firm_id, user_id, AUDIT_EVENT_CONNECT).await;
    Ok(connection)
}

async fn upsert_connection(
    firm_id: i64,
    user_id: i64,
    tokens: &OAuthTokenResponse,
    refresh_token: &str,
    account_label: Option<&str>,
    now_ts: Timestamp,
) -> Result<ConnectorConnection, ConnectorError> {
    let account_label_encrypted = account_label.map(seal).transpose()?;
    let access_token_encrypted = seal(&tokens.access_token)?;
    let refresh_token_encrypted = seal(refresh_token)?;
    let expires_at = now_ts + std::time::Duration::from_secs(tokens.expires_in_secs.max(60) as u64);

    let connection = db::query!(
        "INSERT INTO connector_connections
         (firm_id, user_id, provider, status, account_label_encrypted, access_token_encrypted, refresh_token_encrypted, expires_at, scopes, updated_at)
         VALUES ({firm_id}, {user_id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {account_label_encrypted}, {access_token_encrypted}, {refresh_token_encrypted}, {expires_at}, {tokens.scope}, {now_ts})
         ON CONFLICT (firm_id, user_id, provider) DO UPDATE SET
            status = EXCLUDED.status,
            account_label_encrypted = EXCLUDED.account_label_encrypted,
            access_token_encrypted = EXCLUDED.access_token_encrypted,
            refresh_token_encrypted = EXCLUDED.refresh_token_encrypted,
            expires_at = EXCLUDED.expires_at,
            scopes = EXCLUDED.scopes,
            updated_at = EXCLUDED.updated_at
         RETURNING *"
    )
    .select_one_as::<ConnectorConnection>()
    .await
    .map_err(|_| ConnectorError::InvalidResponse("erro ao salvar conexão".into()))?
    .ok_or_else(|| ConnectorError::InvalidResponse("erro ao salvar conexão".into()))?;
    Ok(connection)
}

fn seal(value: &str) -> Result<String, ConnectorError> {
    crypt::encrypt_string(value).map_err(|_| ConnectorError::InvalidResponse("erro de criptografia".into()))
}

/// Best-effort audit entry; failures never block the connector flow.
async fn audit(firm_id: i64, user_id: i64, event: &str) {
    let _ = ConnectorAuditLog::record(firm_id, user_id, PROVIDER_MICROSOFT_365, event, None, None, None, None).await;
}

/// Atomically marks the pending OAuth state as used and returns its PKCE verifier.
async fn consume_oauth_state(
    firm_id: i64,
    user_id: i64,
    session_id: &str,
    state: &str,
    now_ts: Timestamp,
) -> Result<String, ConnectorError> {
    let state_hash = hash_token(state);
    let session_id_hash = hash_token(session_id);
    let consumed = db::query!(
        "UPDATE connector_oauth_states
         SET used_at = {now_ts}
         WHERE state_hash = {state_hash}
           AND firm_id = {firm_id}
           AND user_id = {user_id}
           AND provider = {PROVIDER_MICROSOFT_365}
           AND session_id_hash = {session_id_hash}
           AND used_at IS NULL
           AND expires_at > {now_ts}
         RETURNING id, code_verifier_encrypted"
    )
    .select_one_as::<ConsumedOAuthState>()
    .await
    .map_err(|_| ConnectorError::InvalidState)?
    .ok_or(ConnectorError::InvalidState)?;
    // The person only starts the connection again.
    match consumed
        .code_verifier_encrypted
        .read("connector_oauth_states", consumed.id)
    {
        Ok(Some(verifier)) => Ok(verifier.clone()),
        _ => Err(ConnectorError::InvalidState),
    }
}

pub async fn get_valid_access_token(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
) -> Result<String, ConnectorError> {
    resolve_access_token(transport, config, firm_id, user_id, false).await
}

pub async fn force_refresh_access_token(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
) -> Result<String, ConnectorError> {
    resolve_access_token(transport, config, firm_id, user_id, true).await
}

pub async fn mark_reconnect_required(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE connector_connections
         SET status = {STATUS_RECONNECT_REQUIRED}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND user_id = {user_id} AND provider = {PROVIDER_MICROSOFT_365}"
    )
    .update()
    .await?;
    Ok(())
}

async fn resolve_access_token(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
    force_refresh: bool,
) -> Result<String, ConnectorError> {
    if !config.is_configured() {
        return Err(ConnectorError::NotConfigured);
    }

    let connection = load_connected(firm_id, user_id).await?;
    let now_ts = laravel::now().timestamp();
    if !force_refresh && connection.expires_at > now_ts + std::time::Duration::from_secs(REFRESH_MARGIN_SECS as u64) {
        return readable_token(&connection.access_token_encrypted, connection.id);
    }

    let refresh = readable_token(&connection.refresh_token_encrypted, connection.id)?;
    match refresh_access_token(transport, config, &refresh).await {
        Ok(tokens) => store_refreshed_tokens(&connection, tokens, refresh, now_ts).await,
        Err(ConnectorError::ReconnectRequired) => {
            let _ = db::query!(
                "UPDATE connector_connections
                 SET status = {STATUS_RECONNECT_REQUIRED}, updated_at = {now_ts}
                 WHERE id = {connection.id} AND firm_id = {firm_id}"
            )
            .update()
            .await;
            audit(firm_id, user_id, AUDIT_EVENT_REFRESH_FAILED).await;
            Err(ConnectorError::ReconnectRequired)
        }
        Err(other) => Err(other),
    }
}

/// A token that no key opens is no token: the person has to connect again.
fn readable_token(token: &LenientEncrypted<String>, id: i64) -> Result<String, ConnectorError> {
    match token.read("connector_connections", id) {
        Ok(Some(token)) => Ok(token.clone()),
        _ => Err(ConnectorError::ReconnectRequired),
    }
}

async fn load_connected(firm_id: i64, user_id: i64) -> Result<ConnectorConnection, ConnectorError> {
    let connection = ConnectorConnection::query()
        .filter(
            ConnectorConnection::firm_id.eq(firm_id)
                & ConnectorConnection::user_id.eq(user_id)
                & ConnectorConnection::provider.eq(PROVIDER_MICROSOFT_365),
        )
        .first()
        .await
        .map_err(|_| ConnectorError::InvalidResponse("erro ao consultar conexão".into()))?
        .ok_or(ConnectorError::ReconnectRequired)?;

    if connection.status != STATUS_CONNECTED {
        return Err(ConnectorError::ReconnectRequired);
    }
    Ok(connection)
}

/// Persists the refreshed token pair (keeping the old refresh token if none was rotated) and returns the access token.
async fn store_refreshed_tokens(
    connection: &ConnectorConnection,
    tokens: OAuthTokenResponse,
    previous_refresh: String,
    now_ts: Timestamp,
) -> Result<String, ConnectorError> {
    let (firm_id, id) = (connection.firm_id, connection.id);
    let new_access_enc = seal(&tokens.access_token)?;
    let new_refresh_enc = seal(tokens.refresh_token.as_deref().unwrap_or(&previous_refresh))?;
    let new_expires_at: Timestamp = now_ts + std::time::Duration::from_secs(tokens.expires_in_secs.max(60) as u64);

    db::query!(
        "UPDATE connector_connections
         SET status = {STATUS_CONNECTED},
             access_token_encrypted = {new_access_enc},
             refresh_token_encrypted = {new_refresh_enc},
             expires_at = {new_expires_at},
             scopes = {tokens.scope},
             updated_at = {now_ts}
         WHERE id = {id} AND firm_id = {firm_id}"
    )
    .update()
    .await
    .map_err(|_| ConnectorError::InvalidResponse("erro ao atualizar token".into()))?;

    Ok(tokens.access_token)
}

pub async fn disconnect_microsoft(firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    let deleted = db::query!(
        "DELETE FROM connector_connections
         WHERE firm_id = {firm_id} AND user_id = {user_id} AND provider = {PROVIDER_MICROSOFT_365}"
    )
    .delete()
    .await?;
    let _ = db::query!(
        "DELETE FROM connector_oauth_states
         WHERE firm_id = {firm_id} AND user_id = {user_id} AND provider = {PROVIDER_MICROSOFT_365}"
    )
    .delete()
    .await?;

    if deleted > 0 {
        ConnectorAuditLog::record(
            firm_id,
            user_id,
            PROVIDER_MICROSOFT_365,
            AUDIT_EVENT_DISCONNECT,
            None,
            None,
            None,
            None,
        )
        .await?;
    }
    Ok(deleted > 0)
}

/// Sweeps expired or already-consumed OAuth state rows so short-lived PKCE verifiers do not linger.
pub async fn sweep_expired_oauth_states() -> laravel::Result<u64> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "DELETE FROM connector_oauth_states
         WHERE used_at IS NOT NULL OR expires_at <= {now_ts}"
    )
    .delete()
    .await
}
