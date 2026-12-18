use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

use super::StoredInvoiceText;

/// Re-encrypts every invoice text column still using the previous key; returns how many values changed.
pub async fn rotate_encrypted_text() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)")
            .statement()
            .await?;
        let mut changed = rotate_invoice_text(tx).await?;
        changed += rotate_item_columns(tx).await?;
        changed += rotate_invoice_documents(tx).await?;
        Ok(changed)
    })
    .await
}

/// Rotates the invoice free text and cancellation reason.
async fn rotate_invoice_text(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = 0;
    let free_text = tx.query("SELECT id,firm_id,free_text_encrypted FROM invoices WHERE free_text_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
        .select_as::<StoredInvoiceText>().await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoices SET free_text_encrypted=$1 WHERE firm_id=$2 AND id=$3",
        free_text
            .into_iter()
            .map(|row| (row.id, row.firm_id, row.free_text_encrypted))
            .collect(),
    )
    .await?;
    let reasons = tx.query("SELECT id,firm_id,cancellation_reason_encrypted FROM invoices WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3",
        reasons,
    )
    .await?;
    Ok(changed)
}

/// Rotates the invoice service description and NFS-e XML.
async fn rotate_invoice_documents(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = 0;
    let descriptions = tx.query("SELECT id,firm_id,service_description FROM invoices WHERE service_description IS NOT NULL ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoices SET service_description=$1 WHERE firm_id=$2 AND id=$3",
        descriptions,
    )
    .await?;
    let xmls = tx.query("SELECT id,firm_id,nsfe_xml_encrypted FROM invoices WHERE nsfe_xml_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoices SET nsfe_xml_encrypted=$1 WHERE firm_id=$2 AND id=$3",
        xmls,
    )
    .await?;
    Ok(changed)
}

/// Rotates the invoice item text columns: item description and member name snapshot.
async fn rotate_item_columns(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = 0;
    let items = tx
        .query("SELECT ii.id,ii.firm_id,ii.description FROM invoice_items ii ORDER BY ii.id FOR UPDATE")
        .select_as::<(i64, i64, Option<Encrypted<String>>)>()
        .await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3",
        items,
    )
    .await?;
    let member_names = tx.query("SELECT id,firm_id,member_name_snapshot FROM invoice_items WHERE member_name_snapshot IS NOT NULL ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
    changed += rotate_rows(
        tx,
        "UPDATE invoice_items SET member_name_snapshot=$1 WHERE firm_id=$2 AND id=$3",
        member_names,
    )
    .await?;
    Ok(changed)
}

/// Rewrites each `(id, firm_id, value)` row whose value still uses the previous key, one UPDATE per row.
async fn rotate_rows(
    tx: &mut Transaction<'_>,
    update: &'static str,
    rows: Vec<(i64, i64, Option<Encrypted<String>>)>,
) -> laravel::Result<u64> {
    let mut changed = 0;
    for (id, firm_id, value) in rows {
        if let Some(value) = value.filter(|value| value.uses_previous_key()) {
            tx.query(update)
                .bind(crypt::encrypt_string(value.as_str())?)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
            changed += 1;
        }
    }
    Ok(changed)
}
