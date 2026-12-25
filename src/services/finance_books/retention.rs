use laravel::db::{self, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;
use std::str::FromStr;

use super::*;
use crate::models::FirmUser;
use crate::models::deadline_workflow::invalid;
use crate::services::client_documents::{self, ClientDocument, Writer};

#[derive(Debug, Serialize, FromRow)]
pub struct RetentionClientRow {
    pub contact_id: i64,
    pub client_name: String,
    pub last_billing_or_payment_on: Option<String>,
    pub contract_mandate_ended_on: Option<String>,
    pub retention_ends_on: Option<String>,
    pub tax_document_masked: Option<String>,
    /// The last digits of an old number that a person must check (ADR 0096).
    pub tax_document_to_review: Option<String>,
}

#[derive(FromRow)]
struct RetentionClientData {
    contact_id: i64,
    client_name: String,
    last_billing_or_payment_on: Option<String>,
    contract_mandate_ended_on: Option<String>,
    retention_ends_on: Option<String>,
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
           finance_document_retention_until(c.firm_id,c.id,NULL)::text AS retention_ends_on
         FROM contacts c LEFT JOIN last_activity la ON la.contact_id=c.id
         WHERE c.firm_id={firm_id} AND c.contact_type='client' ORDER BY c.name,c.id"
    )
    .select_as::<RetentionClientData>()
    .await?;
    let documents = client_documents::masked_by_contact(firm_id).await?;
    let to_review = client_documents::to_review_by_contact(firm_id).await?;
    Ok(rows
        .into_iter()
        .map(|row| RetentionClientRow {
            contact_id: row.contact_id,
            client_name: row.client_name,
            last_billing_or_payment_on: row.last_billing_or_payment_on,
            contract_mandate_ended_on: row.contract_mandate_ended_on,
            retention_ends_on: row.retention_ends_on,
            tax_document_masked: documents.get(&row.contact_id).cloned(),
            tax_document_to_review: to_review.get(&row.contact_id).cloned(),
        })
        .collect())
}

/// Saves the end of the contract and, when one was typed, the CPF or CNPJ of a client.
pub async fn update_client_retention(
    firm_id: i64,
    contact_id: i64,
    ended_on: Option<&str>,
    tax_document: Option<&str>,
    user_id: i64,
) -> laravel::Result<()> {
    let ended_on = filled(ended_on).map(parse_end).transpose()?;
    let document = filled(tax_document).map(parse_document).transpose()?;
    let member_id = FirmUser::active_in_firm(user_id, firm_id)
        .await?
        .map(|member| member.id);
    let writer = Writer {
        member_id,
        user_id: Some(user_id),
    };
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let is_company = lock_client(tx, firm_id, contact_id).await?;
        if let Some(document) = &document {
            ensure_kind(document, is_company)?;
            client_documents::save_tx(tx, (firm_id, contact_id), document, writer).await?;
        }
        save_end(tx, (firm_id, contact_id), ended_on).await?;
        let metadata = json!({"kind":"client_retention"});
        audit_tx(
            tx,
            firm_id,
            user_id,
            "finance.retention.client_updated",
            "Contact",
            contact_id,
            metadata,
        )
        .await
    })
    .await
}

async fn save_end(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    ended_on: Option<Date>,
) -> laravel::Result<()> {
    tx.query("UPDATE contacts SET contract_mandate_ended_on=$1::date,updated_at=now() WHERE firm_id=$2 AND id=$3")
        .bind(ended_on.map(|value| value.to_string()))
        .bind(firm_id)
        .bind(contact_id)
        .update()
        .await?;
    Ok(())
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn parse_end(typed: &str) -> laravel::Result<Date> {
    Date::from_str(typed).map_err(|_| invalid("contract_mandate_ended_on", "Informe uma data válida."))
}

fn parse_document(typed: &str) -> laravel::Result<ClientDocument> {
    ClientDocument::parse(typed).ok_or_else(|| {
        invalid(
            "tax_document",
            "Este CPF ou CNPJ não é válido. Confira os números e as letras.",
        )
    })
}

/// Whether the client is a company.
async fn lock_client(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    tx.query("SELECT is_company FROM contacts WHERE firm_id=$1 AND id=$2 AND contact_type='client' FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Taxes depend on whether the client is a company, so this page does not change it by the way.
fn ensure_kind(document: &ClientDocument, is_company: bool) -> laravel::Result<()> {
    if document.is_company() == is_company {
        return Ok(());
    }
    Err(invalid(
        "tax_document",
        if is_company {
            "Este cliente é uma pessoa jurídica: informe o CNPJ, ou mude o tipo em Editar, na página do cliente."
        } else {
            "Este cliente é uma pessoa física: informe o CPF, ou mude o tipo em Editar, na página do cliente."
        },
    ))
}
