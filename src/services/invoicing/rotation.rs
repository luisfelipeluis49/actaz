use laravel::db::{self, Transaction};

use crate::support::key_rotation::rotate_column;

/// (table, select, update) of every encrypted text column of the invoices and their items.
const COLUMNS: [(&str, &str, &str); 6] = [
    (
        "invoices",
        "SELECT id,firm_id,free_text_encrypted FROM invoices WHERE free_text_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE invoices SET free_text_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    ),
    (
        "invoices",
        "SELECT id,firm_id,cancellation_reason_encrypted FROM invoices WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    ),
    (
        "invoice_items",
        "SELECT id,firm_id,description FROM invoice_items ORDER BY id FOR UPDATE",
        "UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3",
    ),
    (
        "invoice_items",
        "SELECT id,firm_id,member_name_snapshot FROM invoice_items WHERE member_name_snapshot IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE invoice_items SET member_name_snapshot=$1 WHERE firm_id=$2 AND id=$3",
    ),
    (
        "invoices",
        "SELECT id,firm_id,service_description FROM invoices WHERE service_description IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE invoices SET service_description=$1 WHERE firm_id=$2 AND id=$3",
    ),
    (
        "invoices",
        "SELECT id,firm_id,nsfe_xml_encrypted FROM invoices WHERE nsfe_xml_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
        "UPDATE invoices SET nsfe_xml_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    ),
];

/// Re-encrypts every invoice text column still using the previous key; returns how many values changed.
pub async fn rotate_encrypted_text() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        allow_text_rotation(tx).await?;
        let mut changed = 0;
        for (table, select, update) in COLUMNS {
            changed += rotate_column(tx, table, select, update).await?;
        }
        Ok(changed)
    })
    .await
}

async fn allow_text_rotation(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)")
        .statement()
        .await?;
    Ok(())
}
