//! Key rotation of the field values kept with each generated draft.

use laravel::db;

use crate::support::key_rotation::rotate_column_in_batches;

/// Re-wraps generation field values that still use a previous APP_KEY (`sealed:rotate-keys`, ADR 0066).
/// Key maintenance scans every tenant. The update matches both the tenant and the row from the scan.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        rotate_column_in_batches(
            tx,
            "document_generations",
            "SELECT id, firm_id, values_encrypted FROM document_generations
             WHERE id > $1 AND values_encrypted IS NOT NULL ORDER BY id LIMIT 100",
            "UPDATE document_generations SET values_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await
    })
    .await
}
