//! The frequent opposing parties (ADR 0025): the reason of each mark, and the CNPJ with its blind index.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

#[derive(db::FromRow)]
struct MarkKeys {
    id: i64,
    firm_id: i64,
    reason: Encrypted<String>,
    document: Option<Encrypted<String>>,
}

pub(super) async fn rotate() -> laravel::Result<u64> {
    db::transaction(async |tx| rotate_batches(tx).await).await
}

async fn rotate_batches(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let (mut after_id, mut rotated) = (0, 0);
    loop {
        // Rotation scans all tenants and updates each row through the firm it belongs to.
        let rows = tx
            .query(
                "SELECT id, firm_id, reason, document FROM frequent_opposing_parties
                 WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<MarkKeys>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            rotated += u64::from(rotate_mark(tx, row).await?);
        }
    }
}

/// Whether anything of the mark was still under a previous key.
async fn rotate_mark(tx: &mut Transaction<'_>, row: MarkKeys) -> laravel::Result<bool> {
    let reason = Some(row.reason)
        .filter(Encrypted::uses_previous_key)
        .map(|reason| crypt::encrypt_string(&reason))
        .transpose()?;
    let (mut document, mut index) = (None, None);
    if let Some(digits) = row.document.filter(Encrypted::uses_previous_key) {
        index = Some(crate::services::crm_conflicts::document_index(row.firm_id, &digits)?);
        document = Some(crypt::encrypt_string(&digits)?);
    }
    if reason.is_none() && document.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE frequent_opposing_parties SET reason = COALESCE($1, reason), document = COALESCE($2, document),
         document_index = COALESCE($3, document_index) WHERE firm_id = $4 AND id = $5",
    )
    .bind(reason)
    .bind(document)
    .bind(index)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}
