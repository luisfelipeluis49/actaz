//! Key rotation for encrypted connector tokens and OAuth PKCE verifiers (#58, ADR 0053).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow};

#[derive(FromRow)]
struct ConnectionRow {
    id: i64,
    firm_id: i64,
    account_label_encrypted: Option<Encrypted<String>>,
    access_token_encrypted: Encrypted<String>,
    refresh_token_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct StateRow {
    id: i64,
    firm_id: i64,
    code_verifier_encrypted: Encrypted<String>,
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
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
            break;
        }
        for row in rows {
            last_id = row.id;
            let stale = row.access_token_encrypted.uses_previous_key()
                || row.refresh_token_encrypted.uses_previous_key()
                || row
                    .account_label_encrypted
                    .as_ref()
                    .is_some_and(Encrypted::uses_previous_key);
            if !stale {
                continue;
            }
            let access = crypt::encrypt_string(row.access_token_encrypted.as_str())?;
            let refresh = crypt::encrypt_string(row.refresh_token_encrypted.as_str())?;
            let label = match row.account_label_encrypted.as_ref() {
                Some(l) => Some(crypt::encrypt_string(l.as_str())?),
                None => None,
            };
            db::query!(
                "UPDATE connector_connections
                 SET access_token_encrypted = {access},
                     refresh_token_encrypted = {refresh},
                     account_label_encrypted = {label}
                 WHERE id = {row.id} AND firm_id = {row.firm_id}"
            )
            .update()
            .await?;
            rotated += 1;
        }
    }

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
            break;
        }
        for row in rows {
            last_state_id = row.id;
            if !row.code_verifier_encrypted.uses_previous_key() {
                continue;
            }
            let verifier = crypt::encrypt_string(row.code_verifier_encrypted.as_str())?;
            db::query!(
                "UPDATE connector_oauth_states
                 SET code_verifier_encrypted = {verifier}
                 WHERE id = {row.id} AND firm_id = {row.firm_id}"
            )
            .update()
            .await?;
            rotated += 1;
        }
    }

    Ok(rotated)
}
