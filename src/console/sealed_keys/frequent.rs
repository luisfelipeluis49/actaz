//! The frequent opposing parties (ADR 0025): the reason of each mark, and the CNPJ with its blind index.

use laravel::db::{self, Transaction};

use crate::support::key_rotation::rewrap;

use super::rotated_document;

const TABLE: &str = "frequent_opposing_parties";

/// `(id, firm_id, reason, document)`.
type Mark = (i64, i64, String, Option<String>);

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
            .select_as::<Mark>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.0;
            rotated += u64::from(rotate_mark(tx, row).await?);
        }
    }
}

/// Whether anything of the mark was still under a previous key.
async fn rotate_mark(tx: &mut Transaction<'_>, (id, firm_id, reason, document): Mark) -> laravel::Result<bool> {
    let reason = rewrap(TABLE, id, Some(&reason))?;
    let document = rotated_document(TABLE, id, firm_id, document.as_deref())?;
    if reason.is_none() && document.is_none() {
        return Ok(false);
    }
    let (document, index) = document.map(|document| (document.ciphertext, document.index)).unzip();
    tx.query(
        "UPDATE frequent_opposing_parties SET reason = COALESCE($1, reason), document = COALESCE($2, document),
         document_index = COALESCE($3, document_index) WHERE firm_id = $4 AND id = $5",
    )
    .bind(reason)
    .bind(document)
    .bind(index)
    .bind(firm_id)
    .bind(id)
    .update()
    .await?;
    Ok(true)
}
