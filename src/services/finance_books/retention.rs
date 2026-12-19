use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;
use std::str::FromStr;

use super::*;

#[derive(Debug, Serialize, FromRow)]
pub struct RetentionClientRow {
    pub contact_id: i64,
    pub client_name: String,
    pub last_billing_or_payment_on: Option<String>,
    pub contract_mandate_ended_on: Option<String>,
    pub retention_ends_on: Option<String>,
    pub tax_document_masked: Option<String>,
}

#[derive(FromRow)]
struct RetentionClientData {
    contact_id: i64,
    client_name: String,
    last_billing_or_payment_on: Option<String>,
    contract_mandate_ended_on: Option<String>,
    retention_ends_on: Option<String>,
    tax_document_encrypted: Option<Encrypted<String>>,
}

pub async fn retention_clients(firm_id: i64) -> laravel::Result<Vec<RetentionClientRow>> {
    let rows = db::query!(
        "WITH activity AS (
            SELECT i.client_contact_id AS contact_id, max(i.issued_on) AS last_on FROM invoices i
            WHERE i.firm_id={firm_id} AND i.issued_on IS NOT NULL GROUP BY i.client_contact_id
            UNION ALL
            SELECT l.contact_id,max(s.paid_on) FROM finance_title_settlements s
            JOIN finance_title_links l ON l.firm_id=s.firm_id AND l.title_id=s.title_id
            WHERE s.firm_id={firm_id} AND l.contact_id IS NOT NULL GROUP BY l.contact_id
            UNION ALL
            SELECT l.contact_id,max(e.occurred_on) FROM finance_entry_links l
            JOIN finance_entries e ON e.firm_id=l.firm_id AND (e.id=l.entry_id OR e.reverses_entry_id=l.entry_id)
            WHERE l.firm_id={firm_id} AND l.contact_id IS NOT NULL GROUP BY l.contact_id
         ), last_activity AS (
            SELECT contact_id,max(last_on) AS last_on FROM activity GROUP BY contact_id
         )
         SELECT c.id AS contact_id,c.name AS client_name,la.last_on::text AS last_billing_or_payment_on,
           c.contract_mandate_ended_on::text AS contract_mandate_ended_on,
           finance_document_retention_until(c.firm_id,c.id,NULL)::text AS retention_ends_on,
           c.tax_document_encrypted
         FROM contacts c LEFT JOIN last_activity la ON la.contact_id=c.id
         WHERE c.firm_id={firm_id} AND c.contact_type='client' ORDER BY c.name,c.id"
    )
    .select_as::<RetentionClientData>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| RetentionClientRow {
            contact_id: row.contact_id,
            client_name: row.client_name,
            last_billing_or_payment_on: row.last_billing_or_payment_on,
            contract_mandate_ended_on: row.contract_mandate_ended_on,
            retention_ends_on: row.retention_ends_on,
            tax_document_masked: row.tax_document_encrypted.map(|value| masked_document(value.as_str())),
        })
        .collect())
}

pub async fn update_client_retention(
    firm_id: i64,
    contact_id: i64,
    ended_on: Option<&str>,
    tax_document: Option<&str>,
    user_id: i64,
) -> laravel::Result<()> {
    let ended_on = ended_on
        .filter(|value| !value.trim().is_empty())
        .map(|value| Date::from_str(value).map_err(|_| laravel::abort(422)))
        .transpose()?;
    let document = tax_document
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.chars().filter(|c| c.is_ascii_digit()).collect::<String>());
    let encrypted_document = if let Some(document) = document.as_deref() {
        if document.len() != 11 && document.len() != 14 {
            return Err(laravel::abort(422));
        }
        Some(crypt::encrypt_string(document)?)
    } else {
        None
    };
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let is_company = tx.query("SELECT is_company FROM contacts WHERE firm_id=$1 AND id=$2 AND contact_type='client' FOR UPDATE")
            .bind(firm_id).bind(contact_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if let Some(document) = document.as_deref()
            && ((is_company && document.len()!=14) || (!is_company && document.len()!=11))
        {
            return Err(laravel::abort(422));
        }
        tx.query("UPDATE contacts SET contract_mandate_ended_on=$1::date,tax_document_encrypted=COALESCE($2,tax_document_encrypted),updated_at=now() WHERE firm_id=$3 AND id=$4")
            .bind(ended_on.map(|value| value.to_string())).bind(encrypted_document).bind(firm_id).bind(contact_id).update().await?;
        crate::services::contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await?;
        audit_tx(tx, firm_id, user_id, "finance.retention.client_updated", "Contact", contact_id,
            json!({"kind":"client_retention"})).await
    }).await
}

fn masked_document(document: &str) -> String {
    format!(
        "••••{}",
        document
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    )
}
