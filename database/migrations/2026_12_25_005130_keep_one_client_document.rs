use std::collections::HashMap;

use laravel::crypt;
use laravel::db::Transaction;

use actaz_core::support::blind_index::{ContactMatchKind, contact_match_index};
use actaz_core::support::br_documents::{parse_cnpj, parse_cpf};

/// One place for the CPF or CNPJ of a contact: `finance_contact_documents` (#519, ADR 0096).
///
/// The retention page and the capture of leads kept a second number in `contacts.tax_document_encrypted`. A valid one
/// moves when the contact has none yet. A number with wrong check digits, or one that differs from the stored one, stays
/// where it is, and the page of the client shows it for a person to decide. Nothing is deleted except an exact copy.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        // The person to talk to at a company.
        "ALTER TABLE contacts ADD COLUMN contact_person VARCHAR(255)",
        // A number from a capture or from this migration has no member who typed it.
        "ALTER TABLE finance_contact_documents ALTER COLUMN updated_by DROP NOT NULL",
    ] {
        tx.query(statement).statement().await?;
    }
    let stored = stored_documents(tx).await?;
    let old: Vec<(i64, i64, String)> = tx
        .query(
            "SELECT firm_id, id, tax_document_encrypted FROM contacts
             WHERE tax_document_encrypted IS NOT NULL AND anonymized_at IS NULL ORDER BY firm_id, id FOR UPDATE",
        )
        .select_as()
        .await?;
    for (firm_id, contact_id, encrypted) in old {
        let Some((kind, number)) = crypt::decrypt_string(&encrypted).ok().as_deref().and_then(valid) else {
            continue;
        };
        match stored.get(&(firm_id, contact_id)) {
            Some(known) if *known != number => continue,
            Some(_) => {}
            None => insert_document(tx, (firm_id, contact_id), kind, &number).await?,
        }
        tx.query("UPDATE contacts SET tax_document_encrypted = NULL WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
    }
    // An anonymized contact kept its number until now.
    tx.query("UPDATE contacts SET tax_document_encrypted = NULL WHERE anonymized_at IS NOT NULL")
        .update()
        .await?;
    index_numbers_with_letters(tx, &stored).await
}

fn valid(number: &str) -> Option<(&'static str, String)> {
    parse_cpf(number)
        .map(|cpf| ("cpf", cpf))
        .or_else(|| parse_cnpj(number).map(|cnpj| ("cnpj", cnpj)))
}

/// The readable numbers by firm and contact. One that cannot be read counts as another number, so nothing replaces it.
async fn stored_documents(tx: &mut Transaction<'_>) -> laravel::Result<HashMap<(i64, i64), String>> {
    let rows: Vec<(i64, i64, String)> = tx
        .query("SELECT firm_id, contact_id, document_encrypted FROM finance_contact_documents FOR UPDATE")
        .select_as()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(firm_id, contact_id, raw)| ((firm_id, contact_id), crypt::decrypt_string(&raw).unwrap_or_default()))
        .collect())
}

async fn insert_document(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    kind: &str,
    number: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(kind)
    .bind(crypt::encrypt_string(number)?)
    .insert()
    .await?;
    index_number(tx, (firm_id, contact_id), number).await
}

/// The blind index left out the CNPJs with letters.
async fn index_numbers_with_letters(
    tx: &mut Transaction<'_>,
    stored: &HashMap<(i64, i64), String>,
) -> laravel::Result<()> {
    let with_letters = stored
        .iter()
        .filter(|(_, number)| number.chars().any(|c| c.is_ascii_uppercase()) && parse_cnpj(number).is_some());
    for ((firm_id, contact_id), number) in with_letters {
        index_number(tx, (*firm_id, *contact_id), number).await?;
    }
    Ok(())
}

async fn index_number(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    number: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO contact_match_keys (firm_id, contact_id, kind, key_index) VALUES ($1, $2, $3, $4)
         ON CONFLICT (firm_id, contact_id, kind, key_index) DO NOTHING",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(ContactMatchKind::Document.as_str())
    .bind(contact_match_index(firm_id, ContactMatchKind::Document, number)?)
    .insert()
    .await?;
    Ok(())
}
