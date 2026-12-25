use laravel::db;

use crate::support::key_rotation::{rotate_column, rotate_pairs_in_batches};

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut rotated = rotate_access_secrets(tx).await?;
        rotated += rotate_governance_texts(tx).await?;
        Ok(rotated)
    })
    .await
}

/// Break-glass requests and second factors.
async fn rotate_access_secrets(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut rotated = rotate_pairs_in_batches(
        tx,
        "break_glass_requests",
        "SELECT id, firm_id, justification_encrypted, decision_note_encrypted FROM break_glass_requests
         WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE break_glass_requests
         SET justification_encrypted = COALESCE($1, justification_encrypted),
             decision_note_encrypted = COALESCE($2, decision_note_encrypted)
         WHERE firm_id = $3 AND id = $4",
    )
    .await?;
    // A second factor belongs to a user, not to a firm.
    rotated += rotate_pairs_in_batches(
        tx,
        "user_two_factor",
        "SELECT id, user_id, totp_secret_encrypted, recovery_codes_hashes_encrypted FROM user_two_factor
         WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE user_two_factor
         SET totp_secret_encrypted = COALESCE($1, totp_secret_encrypted),
             recovery_codes_hashes_encrypted = COALESCE($2, recovery_codes_hashes_encrypted)
         WHERE user_id = $3 AND id = $4",
    )
    .await?;
    Ok(rotated)
}

/// Security incidents, their append-only history and the LGPD governance records.
async fn rotate_governance_texts(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut rotated = rotate_column(
        tx,
        "security_incidents",
        "SELECT id, firm_id, containment_measures_encrypted FROM security_incidents ORDER BY id FOR UPDATE",
        "UPDATE security_incidents SET containment_measures_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    rotated += rotate_column(
        tx,
        "lgpd_governance_records",
        "SELECT id, firm_id, notes_encrypted FROM lgpd_governance_records WHERE notes_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE lgpd_governance_records SET notes_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    // The trigger of the history lets a change through only inside an erasure transaction. It ends with this one.
    tx.query("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;
    rotated += rotate_column(
        tx,
        "security_incident_events",
        "SELECT id, firm_id, summary_encrypted FROM security_incident_events WHERE summary_encrypted IS NOT NULL ORDER BY id",
        "UPDATE security_incident_events SET summary_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    Ok(rotated)
}

/// Notes on every firm that the whole rotation ran, and how many values of the installation it could not finish. With
/// any of them the page of the security posture shows the rotation as incomplete.
pub async fn record_rotation(skipped: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO firm_security_policies (firm_id, last_key_rotation_at, last_key_rotation_skipped, created_at, updated_at)
         SELECT id, {now}, {skipped}, {now}, {now} FROM firms
         ON CONFLICT (firm_id) DO UPDATE
         SET last_key_rotation_at = {now}, last_key_rotation_skipped = {skipped}, updated_at = {now}"
    )
    .statement()
    .await?;
    Ok(())
}
