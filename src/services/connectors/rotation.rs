//! Key rotation for encrypted connector tokens and OAuth PKCE verifiers (#58, ADR 0053).

use laravel::db::{self, FromRow};

use crate::support::key_rotation::rewrap;

#[derive(FromRow)]
struct ConnectionRow {
    id: i64,
    firm_id: i64,
    account_label_encrypted: Option<String>,
    access_token_encrypted: String,
    refresh_token_encrypted: String,
}

#[derive(FromRow)]
struct StateRow {
    id: i64,
    firm_id: i64,
    code_verifier_encrypted: String,
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Ok(rotate_connections().await? + rotate_oauth_states().await?)
}

async fn rotate_connections() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    let mut last_id = 0_i64;
    loop {
        let rows = db::query!(
            "SELECT id, firm_id, account_label_encrypted, access_token_encrypted, refresh_token_encrypted
             FROM connector_connections
             WHERE id > {last_id}
             ORDER BY id
             LIMIT 100"
        )
        .select_as::<ConnectionRow>()
        .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            last_id = row.id;
            rotated += u64::from(rotate_connection(&row).await?);
        }
    }
}

/// Re-encrypts a connection's secrets under the current key; returns whether it was stale.
async fn rotate_connection(row: &ConnectionRow) -> laravel::Result<bool> {
    let access = rewrap("connector_connections", row.id, Some(&row.access_token_encrypted))?;
    let refresh = rewrap("connector_connections", row.id, Some(&row.refresh_token_encrypted))?;
    let label = rewrap("connector_connections", row.id, row.account_label_encrypted.as_deref())?;
    if access.is_none() && refresh.is_none() && label.is_none() {
        return Ok(false);
    }
    db::query!(
        "UPDATE connector_connections
         SET access_token_encrypted = COALESCE({access}, access_token_encrypted),
             refresh_token_encrypted = COALESCE({refresh}, refresh_token_encrypted),
             account_label_encrypted = COALESCE({label}, account_label_encrypted)
         WHERE id = {row.id} AND firm_id = {row.firm_id}"
    )
    .update()
    .await?;
    Ok(true)
}

async fn rotate_oauth_states() -> laravel::Result<u64> {
    let mut rotated = 0_u64;
    let mut last_state_id = 0_i64;
    loop {
        let rows = db::query!(
            "SELECT id, firm_id, code_verifier_encrypted
             FROM connector_oauth_states
             WHERE id > {last_state_id}
             ORDER BY id
             LIMIT 100"
        )
        .select_as::<StateRow>()
        .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            last_state_id = row.id;
            rotated += u64::from(rotate_oauth_state(&row).await?);
        }
    }
}

async fn rotate_oauth_state(row: &StateRow) -> laravel::Result<bool> {
    let Some(verifier) = rewrap("connector_oauth_states", row.id, Some(&row.code_verifier_encrypted))? else {
        return Ok(false);
    };
    db::query!(
        "UPDATE connector_oauth_states
         SET code_verifier_encrypted = {verifier}
         WHERE id = {row.id} AND firm_id = {row.firm_id}"
    )
    .update()
    .await?;
    Ok(true)
}
