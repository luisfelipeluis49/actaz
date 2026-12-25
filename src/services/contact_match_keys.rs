//! Firm-scoped blind-index side table (`contact_match_keys`) for contact matching (#174).
//!
//! Stores keyed HMAC-SHA256 digests of normalized e-mail, Brazilian phone, WhatsApp phone, and
//! CPF/CNPJ documents so capture, WhatsApp, and client-portal lookups hit an index instead of
//! scanning every contact in a firm. Callers always re-apply their exact Rust predicate on the
//! small set of returned contact IDs.

use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;

use crate::models::contact_consent::normalize_email;
use crate::services::channel_capture::matching::normalize_document;
use crate::services::client_documents::readable;
use crate::services::whatsapp::webhook::contact_whatsapp_phone;
use crate::support::blind_index::{ContactMatchKind, contact_match_index};
use crate::support::br_phone::comparable_phone;

const BATCH_SIZE: i64 = 100;

#[derive(FromRow)]
struct ContactIdentifiers {
    email: Option<String>,
    phone: Option<String>,
    tax_document_encrypted: Option<String>,
    anonymized_at: Option<Timestamp>,
}

#[derive(FromRow)]
struct FinanceDocRow {
    document_encrypted: String,
}

fn push_unique_key(
    keys: &mut Vec<(ContactMatchKind, String)>,
    firm_id: i64,
    kind: ContactMatchKind,
    normalized: &str,
) -> laravel::Result<()> {
    let entry = (kind, contact_match_index(firm_id, kind, normalized)?);
    if !keys.contains(&entry) {
        keys.push(entry);
    }
    Ok(())
}

fn build_keys(
    firm_id: i64,
    contact: &ContactIdentifiers,
    finance_doc: Option<&str>,
) -> laravel::Result<Vec<(ContactMatchKind, String)>> {
    let mut keys = Vec::new();
    if let Some(email) = contact.email.as_deref().and_then(normalize_email) {
        push_unique_key(&mut keys, firm_id, ContactMatchKind::Email, &email)?;
    }
    if let Some(phone) = contact.phone.as_deref() {
        if let Some(br) = comparable_phone(phone) {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::PhoneBr, &br)?;
        }
        let wa = contact_whatsapp_phone(phone);
        if !wa.is_empty() {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::PhoneWa, &wa)?;
        }
    }
    for doc in [contact.tax_document_encrypted.as_deref(), finance_doc]
        .into_iter()
        .flatten()
    {
        if let Some(digits) = readable(doc).as_deref().and_then(normalize_document) {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::Document, &digits)?;
        }
    }
    Ok(keys)
}

/// What happens to the document keys of a contact with a document that no key opens.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LostDocument {
    /// The change of `APP_KEY`: the key of the number cannot be computed again, so the old one stays (#519).
    KeepsItsKeys,
    /// Everything else, above all an edit: the keys are those of what is stored and can be read.
    LosesItsKeys,
}

/// Recomputes all `contact_match_keys` rows for one contact inside `tx`.
/// Locks the contact row first (`FOR NO KEY UPDATE`) so concurrent updates or anonymisation
/// serialize with index replacement; leaves zero rows when missing or anonymized.
pub async fn recompute_for_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    recompute(tx, firm_id, contact_id, LostDocument::LosesItsKeys).await
}

async fn recompute(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64, lost: LostDocument) -> laravel::Result<()> {
    let contact = load_contact_identifiers(tx, firm_id, contact_id).await?;
    let Some(contact) = contact.filter(|contact| contact.anonymized_at.is_none()) else {
        return clear_for_contact(tx, firm_id, contact_id).await;
    };
    let finance_doc = load_finance_doc(tx, firm_id, contact_id).await?;
    let documents = [contact.tax_document_encrypted.as_deref(), finance_doc.as_deref()];
    let one_is_lost = documents
        .into_iter()
        .flatten()
        .any(|document| readable(document).is_none());
    if one_is_lost && lost == LostDocument::KeepsItsKeys {
        clear_except_documents(tx, firm_id, contact_id).await?;
    } else {
        clear_for_contact(tx, firm_id, contact_id).await?;
    }
    let keys = build_keys(firm_id, &contact, finance_doc.as_deref())?;
    insert_keys(tx, firm_id, contact_id, &keys).await
}

async fn load_contact_identifiers(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<ContactIdentifiers>> {
    tx.query(
        "SELECT email, phone, tax_document_encrypted, anonymized_at
         FROM contacts
         WHERE firm_id = $1 AND id = $2
         FOR NO KEY UPDATE",
    )
    .bind(firm_id)
    .bind(contact_id)
    .select_one_as::<ContactIdentifiers>()
    .await
}

async fn load_finance_doc(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    Ok(tx
        .query(
            "SELECT document_encrypted
             FROM finance_contact_documents
             WHERE firm_id = $1 AND contact_id = $2",
        )
        .bind(firm_id)
        .bind(contact_id)
        .select_one_as::<FinanceDocRow>()
        .await?
        .map(|row| row.document_encrypted))
}

async fn insert_keys(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    keys: &[(ContactMatchKind, String)],
) -> laravel::Result<()> {
    for (kind, key_index) in keys {
        tx.query(
            "INSERT INTO contact_match_keys (firm_id, contact_id, kind, key_index)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (firm_id, contact_id, kind, key_index) DO NOTHING",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(kind.as_str())
        .bind(key_index)
        .insert()
        .await?;
    }
    Ok(())
}

/// Recomputes all `contact_match_keys` rows for one contact atomically (transaction or savepoint).
pub async fn recompute_for_contact_db(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| recompute_for_contact(tx, firm_id, contact_id).await).await
}

async fn clear_except_documents(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("DELETE FROM contact_match_keys WHERE firm_id = $1 AND contact_id = $2 AND kind <> $3")
        .bind(firm_id)
        .bind(contact_id)
        .bind(ContactMatchKind::Document.as_str())
        .delete()
        .await?;
    Ok(())
}

/// Deletes all `contact_match_keys` rows for one contact inside `tx`.
pub async fn clear_for_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("DELETE FROM contact_match_keys WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    Ok(())
}

/// Deletes all `contact_match_keys` rows for one contact on the current connection/transaction.
pub async fn clear_for_contact_db(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM contact_match_keys WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}

/// Returns candidate contact IDs matching `(firm_id, kind, normalized)` inside `tx`.
pub async fn lookup(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kind: ContactMatchKind,
    normalized: &str,
) -> laravel::Result<Vec<i64>> {
    let key_index = contact_match_index(firm_id, kind, normalized)?;
    let rows = tx
        .query(
            "SELECT contact_id
             FROM contact_match_keys
             WHERE firm_id = $1 AND kind = $2 AND key_index = $3
             ORDER BY contact_id",
        )
        .bind(firm_id)
        .bind(kind.as_str())
        .bind(key_index)
        .select_as::<(i64,)>()
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Returns candidate contact IDs matching `(firm_id, kind, normalized)` on the current connection.
pub async fn lookup_db(firm_id: i64, kind: ContactMatchKind, normalized: &str) -> laravel::Result<Vec<i64>> {
    let key_index = contact_match_index(firm_id, kind, normalized)?;
    let kind_str = kind.as_str();
    let rows = db::query!(
        "SELECT contact_id
         FROM contact_match_keys
         WHERE firm_id = {firm_id} AND kind = {kind_str} AND key_index = {key_index}
         ORDER BY contact_id"
    )
    .select_as::<(i64,)>()
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Idempotently recomputes `contact_match_keys` for every contact in one firm, in batches.
pub async fn backfill_firm(firm_id: i64) -> laravel::Result<u64> {
    recompute_firm(firm_id, LostDocument::LosesItsKeys).await
}

async fn recompute_firm(firm_id: i64, lost: LostDocument) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut processed = 0_u64;
    loop {
        let batch = db::transaction(async |tx| recompute_batch(tx, firm_id, after_id, lost).await).await?;
        if batch.is_empty() {
            return Ok(processed);
        }
        after_id = *batch.last().expect("non-empty batch");
        processed += batch.len() as u64;
    }
}

async fn recompute_batch(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    after_id: i64,
    lost: LostDocument,
) -> laravel::Result<Vec<i64>> {
    let rows = tx
        .query(
            "SELECT id FROM contacts
             WHERE firm_id = $1 AND id > $2
             ORDER BY id
             LIMIT $3",
        )
        .bind(firm_id)
        .bind(after_id)
        .bind(BATCH_SIZE)
        .select_as::<(i64,)>()
        .await?;
    let ids: Vec<i64> = rows.into_iter().map(|(id,)| id).collect();
    for contact_id in &ids {
        recompute(tx, firm_id, *contact_id, lost).await?;
    }
    Ok(ids)
}

/// Backfills `contact_match_keys` for every firm. Returns `(firms_count, contacts_count)`.
pub async fn backfill_all_firms() -> laravel::Result<(u64, u64)> {
    recompute_all_firms(LostDocument::LosesItsKeys).await
}

async fn recompute_all_firms(lost: LostDocument) -> laravel::Result<(u64, u64)> {
    let firms = db::query!("SELECT id FROM firms ORDER BY id")
        .select_as::<(i64,)>()
        .await?;
    let mut contacts = 0_u64;
    for (firm_id,) in &firms {
        contacts += recompute_firm(*firm_id, lost).await?;
    }
    Ok((firms.len() as u64, contacts))
}

/// Recomputes `contact_match_keys` for every contact across all firms under the current `APP_KEY`.
pub async fn rotate_all() -> laravel::Result<u64> {
    let (_, contacts) = recompute_all_firms(LostDocument::KeepsItsKeys).await?;
    Ok(contacts)
}
