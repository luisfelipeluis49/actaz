use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

/// Re-wrap account numbers, PIX keys and encrypted descriptions under the current key (rule 20; `sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64, u64)> {
    let account_count = rotate_account_numbers().await?;
    let description_count = rotate_descriptions().await?;
    let bank_memo_count = crate::services::bank_reconciliation::rotate_memos().await?;
    Ok((account_count, description_count, bank_memo_count))
}

async fn rotate_account_numbers() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let keys = rotate_rows_tx(
            tx,
            "SELECT id, firm_id, pix_key_encrypted FROM finance_accounts WHERE pix_key_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            "UPDATE finance_accounts SET pix_key_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        let numbers = rotate_rows_tx(
            tx,
            "SELECT id, firm_id, account_number_encrypted FROM finance_accounts WHERE account_number_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            "UPDATE finance_accounts SET account_number_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        Ok(keys + numbers)
    })
    .await
}

/// Entries and titles are rotated in one transaction; the description guards are set before their rows are rewritten.
async fn rotate_descriptions() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_description_rotation = 'on'")
            .statement()
            .await?;
        let mut count = rotate_rows_tx(
            tx,
            "SELECT id, firm_id, description FROM finance_entries ORDER BY id FOR UPDATE",
            "UPDATE finance_entries SET description = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        count += rotate_rows_tx(
            tx,
            "SELECT id, firm_id, reversal_reason_encrypted FROM finance_entries WHERE reversal_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            "UPDATE finance_entries SET reversal_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        count += rotate_title_texts_tx(tx).await?;
        Ok(count)
    })
    .await
}

/// Rotates the title descriptions and cancellation reasons. The title guard is set after the description rows are read.
async fn rotate_title_texts_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let titles = fetch_encrypted_rows_tx(
        tx,
        "SELECT id, firm_id, description FROM finance_titles ORDER BY id FOR UPDATE",
    )
    .await?;
    tx.query("SET LOCAL actaz.finance_title_description_rotation = 'on'")
        .statement()
        .await?;
    let mut title_count = rewrap_rows_tx(
        tx,
        "UPDATE finance_titles SET description = $1 WHERE firm_id = $2 AND id = $3",
        titles,
    )
    .await?;
    title_count += rotate_rows_tx(
        tx,
        "SELECT id, firm_id, cancellation_reason_encrypted FROM finance_titles WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE finance_titles SET cancellation_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    Ok(title_count)
}

/// Selects the `(id, firm_id, value)` rows of an encrypted column, then re-encrypts those still under a previous key.
async fn rotate_rows_tx(tx: &mut Transaction<'_>, select: &'static str, update: &'static str) -> laravel::Result<u64> {
    let rows = fetch_encrypted_rows_tx(tx, select).await?;
    rewrap_rows_tx(tx, update, rows).await
}

async fn fetch_encrypted_rows_tx(
    tx: &mut Transaction<'_>,
    select: &'static str,
) -> laravel::Result<Vec<(i64, i64, Encrypted<String>)>> {
    tx.query(select).select_as::<(i64, i64, Encrypted<String>)>().await
}

/// Writes each row whose value is still under a previous key back under the current one; returns how many.
async fn rewrap_rows_tx(
    tx: &mut Transaction<'_>,
    update: &'static str,
    rows: Vec<(i64, i64, Encrypted<String>)>,
) -> laravel::Result<u64> {
    let mut count = 0;
    for (id, firm_id, value) in rows {
        if value.uses_previous_key() {
            let encrypted = crypt::encrypt_string(value.as_str())?;
            tx.query(update).bind(encrypted).bind(firm_id).bind(id).update().await?;
            count += 1;
        }
    }
    Ok(count)
}
