//! Key rotation of the field values kept with each generated draft.

use laravel::crypt::{self, Encrypted};
use laravel::db;

#[derive(db::FromRow)]
struct GenerationValuesRow {
    id: i64,
    firm_id: i64,
    values_encrypted: Option<Encrypted<String>>,
}

/// Re-wraps generation field values that still use a previous APP_KEY (`sealed:rotate-keys`, ADR 0066).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut after_id = 0i64;
        let mut rotated = 0u64;
        loop {
            let rows = tx
                .query(
                    "SELECT id, firm_id, values_encrypted FROM document_generations
                     WHERE id > $1 AND values_encrypted IS NOT NULL ORDER BY id LIMIT 100",
                )
                .bind(after_id)
                .select_as::<GenerationValuesRow>()
                .await?;
            let Some(last) = rows.last() else {
                return Ok(rotated);
            };
            after_id = last.id;
            for row in rows {
                rotated += u64::from(rewrap_generation_values(tx, row).await?);
            }
        }
    })
    .await
}

async fn rewrap_generation_values(tx: &mut db::Transaction<'_>, row: GenerationValuesRow) -> laravel::Result<bool> {
    let Some(value) = row.values_encrypted.filter(Encrypted::uses_previous_key) else {
        return Ok(false);
    };
    let rewrapped = crypt::encrypt_string(value.as_str())?;
    // Key maintenance scans every tenant. The update matches both the tenant and the row from the scan.
    tx.query("UPDATE document_generations SET values_encrypted = $1 WHERE firm_id = $2 AND id = $3")
        .bind(rewrapped)
        .bind(row.firm_id)
        .bind(row.id)
        .update()
        .await?;
    Ok(true)
}
