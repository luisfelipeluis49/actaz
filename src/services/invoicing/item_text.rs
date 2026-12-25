//! What the client reads of an activity on the invoice (#519). A person writes it on the draft; the member's own note is
//! never copied by the system. It stays on the invoice: notes, charges and e-mails keep the generic text of rule 17.
use laravel::crypt;
use laravel::db;
use serde_json::json;

use super::{audit_tx, lock_firm};

/// The text of an activity that nobody described for the client.
pub const GENERIC_SERVICE: &str = "Serviços advocatícios";

/// The case of a time item on a draft, for a caller that checks who may see it.
pub async fn time_item_case(firm_id: i64, invoice_id: i64, item_id: i64) -> laravel::Result<i64> {
    db::query!(
        "SELECT te.legal_case_id FROM invoice_items ii
         JOIN invoices i ON i.firm_id=ii.firm_id AND i.id=ii.invoice_id AND i.status='rascunho'
         JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
         WHERE ii.firm_id={firm_id} AND ii.invoice_id={invoice_id} AND ii.id={item_id} AND ii.kind='tempo'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub async fn set_item_text(
    firm_id: i64,
    (invoice_id, item_id): (i64, i64),
    text: Option<&str>,
    actor_id: i64,
) -> laravel::Result<()> {
    let typed = text.map(str::trim).filter(|text| !text.is_empty());
    let encrypted = crypt::encrypt_string(typed.unwrap_or(GENERIC_SERVICE))?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let changed = tx
            .query(
                "UPDATE invoice_items ii SET description=$1 FROM invoices i
                 WHERE ii.firm_id=$2 AND ii.invoice_id=$3 AND ii.id=$4 AND ii.kind='tempo'
                   AND i.firm_id=ii.firm_id AND i.id=ii.invoice_id AND i.status='rascunho'",
            )
            .bind(encrypted)
            .bind(firm_id)
            .bind(invoice_id)
            .bind(item_id)
            .update()
            .await?;
        if changed == 0 {
            return Err(laravel::abort(404));
        }
        let metadata = json!({"kind":"tempo","item_id":item_id});
        audit_tx(
            tx,
            firm_id,
            actor_id,
            "finance.invoice.item_text_changed",
            invoice_id,
            metadata,
        )
        .await
    })
    .await
}
