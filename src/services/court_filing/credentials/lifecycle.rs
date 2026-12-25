//! Key rotation and member-removal lifecycle hooks for `filing_credentials` and `certificate_usage_logs` (#359).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

use crate::models::filing_credential::STATUS_REVOKED;
use crate::services::court_filing::credentials::crypto::{unwrap_dek, wrap_dek};

#[derive(db::FromRow)]
struct CredentialRotationRow {
    id: i64,
    firm_id: i64,
    user_id: i64,
    wrapped_dek: Option<String>,
    cloud_credential_ref_encrypted: Option<Encrypted<String>>,
}

/// Re-wraps unpurged `filing_credentials.wrapped_dek` and `cloud_credential_ref_encrypted` under the current `APP_KEY`.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| rotate_credentials_tx(tx).await).await
}

async fn rotate_credentials_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, user_id, wrapped_dek, cloud_credential_ref_encrypted
                 FROM filing_credentials
                 WHERE id > $1
                   AND (wrapped_dek IS NOT NULL OR cloud_credential_ref_encrypted IS NOT NULL)
                 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<CredentialRotationRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_credential_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_credential_row(tx: &mut Transaction<'_>, row: CredentialRotationRow) -> laravel::Result<bool> {
    let mut new_wrapped: Option<String> = None;
    if let Some(wrapped) = row.wrapped_dek.as_deref() {
        let (dek, used_previous) = unwrap_dek(row.firm_id, row.id, row.user_id, wrapped)?;
        if used_previous {
            new_wrapped = Some(wrap_dek(row.firm_id, row.id, row.user_id, &dek)?);
        }
    }
    let new_cloud_ref = row
        .cloud_credential_ref_encrypted
        .filter(Encrypted::uses_previous_key)
        .map(|val| crypt::encrypt_string(val.as_str()))
        .transpose()?;
    if new_wrapped.is_none() && new_cloud_ref.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE filing_credentials
         SET wrapped_dek = COALESCE($1, wrapped_dek),
             cloud_credential_ref_encrypted = COALESCE($2, cloud_credential_ref_encrypted),
             updated_at = NOW()
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(new_wrapped)
    .bind(new_cloud_ref)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

/// Called inside `actaz.erasure = 'on'` when a firm member is removed:
/// immediately revokes & purges all credentials and the recorded CPF of `(firm_id, user_id)`, nulls actor FKs,
/// and pseudonymizes `certificate_usage_logs`.
pub async fn purge_and_pseudonymize_member(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE filing_credentials
         SET wrapped_dek = NULL,
             pfx_ciphertext = NULL,
             pin_ciphertext = NULL,
             cloud_credential_ref_encrypted = NULL,
             status = {STATUS_REVOKED},
             revoked_at = COALESCE(revoked_at, NOW()),
             updated_at = NOW()
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE filing_credentials
         SET revoked_by_user_id = NULL, updated_at = NOW()
         WHERE firm_id = {firm_id} AND revoked_by_user_id = {user_id}"
    )
    .update()
    .await?;

    forget_member_cpf(firm_id, user_id).await?;
    pseudonymize_member_traces(firm_id, user_id, pseudonym).await
}

async fn pseudonymize_member_traces(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE firms
         SET court_filing_a1_opted_in_by = NULL, updated_at = NOW()
         WHERE id = {firm_id} AND court_filing_a1_opted_in_by = {user_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE certificate_usage_logs
         SET user_id = NULL, actor_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// The CPF of a removed member goes; the CPFs they recorded for others stay without their id.
async fn forget_member_cpf(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM filing_member_cpfs WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!(
        "UPDATE filing_member_cpfs SET recorded_by_user_id = NULL
         WHERE firm_id = {firm_id} AND recorded_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}
