use laravel::crypt::{self, Encrypted};
use laravel::db::{self};

/// Re-wrap account numbers and encrypted descriptions under the current key (rule 20; `sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64, u64)> {
    let account_count = rotate_account_numbers().await?;
    let description_count = rotate_descriptions().await?;
    let bank_memo_count = crate::services::bank_reconciliation::rotate_memos().await?;
    Ok((account_count, description_count, bank_memo_count))
}

async fn rotate_account_numbers() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let rows = tx
            .query("SELECT id, firm_id, account_number_encrypted FROM finance_accounts WHERE account_number_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (id, firm_id, value) in rows {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_accounts SET account_number_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await
}

async fn rotate_descriptions() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_description_rotation = 'on'")
            .statement()
            .await?;
        let rows = tx
            .query("SELECT id, firm_id, description FROM finance_entries ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (id, firm_id, value) in rows {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_entries SET description = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        let reversals = tx
            .query("SELECT id, firm_id, reversal_reason_encrypted FROM finance_entries WHERE reversal_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (id, firm_id, value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE finance_entries SET reversal_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(crypt::encrypt_string(value.as_str())?)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        let titles = tx
            .query("SELECT id, firm_id, description FROM finance_titles ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut title_count = 0;
        tx.query("SET LOCAL actaz.finance_title_description_rotation = 'on'")
            .statement()
            .await?;
        for (id, firm_id, value) in titles {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_titles SET description = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                title_count += 1;
            }
        }
        let cancellation_reasons = tx
            .query("SELECT id, firm_id, cancellation_reason_encrypted FROM finance_titles WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (id, firm_id, value) in cancellation_reasons {
            if value.uses_previous_key() {
                tx.query("UPDATE finance_titles SET cancellation_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(crypt::encrypt_string(value.as_str())?)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                title_count += 1;
            }
        }
        count += title_count;
        Ok(count)
    })
    .await
}
