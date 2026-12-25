use laravel::crypt;
use laravel::db::Transaction;

/// One encryption layer less, when what is inside `raw` is itself a ciphertext (#519: the finding of a document check
/// was encrypted by hand and again by its column).
fn unwrap_if_double_encrypted(raw: &str) -> Option<String> {
    let once = crypt::decrypt_string(raw).ok()?;
    crypt::decrypt_string(&once).ok()?;
    Some(once)
}

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let rows: Vec<(i64, i64, String, Option<String>)> = tx
        .query("SELECT id, firm_id, issues_json_encrypted, summary_encrypted FROM document_validation_results")
        .select_as()
        .await?;
    // The table is append-only; its trigger lets the encrypted columns change under this transaction-local setting.
    tx.query("SELECT set_config('actaz.document_validation_key_rotation', 'on', true)")
        .select_one()
        .await?;
    for (id, firm_id, issues_raw, summary_raw) in rows {
        let issues = unwrap_if_double_encrypted(&issues_raw);
        let summary = summary_raw.as_deref().and_then(unwrap_if_double_encrypted);
        if issues.is_none() && summary.is_none() {
            continue;
        }
        tx.query(
            "UPDATE document_validation_results
             SET issues_json_encrypted = COALESCE($1, issues_json_encrypted),
                 summary_encrypted = COALESCE($2, summary_encrypted)
             WHERE firm_id = $3 AND id = $4",
        )
        .bind(issues)
        .bind(summary)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    }
    tx.query("SELECT set_config('actaz.document_validation_key_rotation', 'off', true)")
        .select_one()
        .await?;
    Ok(())
}
