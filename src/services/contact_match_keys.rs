//! Firm-scoped blind-index side table (`contact_match_keys`) for contact matching (#174).
//!
//! Stores keyed HMAC-SHA256 digests of normalized e-mail, Brazilian phone, WhatsApp phone, and
//! CPF/CNPJ documents so capture, WhatsApp, and client-portal lookups hit an index instead of
//! scanning every contact in a firm. Callers always re-apply their exact Rust predicate on the
//! small set of returned contact IDs.

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;

use crate::models::contact_consent::normalize_email;
use crate::services::channel_capture::matching::normalize_document;
use crate::services::whatsapp::webhook::normalize_whatsapp_phone;
use crate::support::blind_index::{ContactMatchKind, contact_match_index};
use crate::support::br_phone::normalize_phone;

const BATCH_SIZE: i64 = 100;

#[derive(FromRow)]
struct ContactIdentifiers {
    email: Option<String>,
    phone: Option<String>,
    tax_document_encrypted: Option<Encrypted<String>>,
    anonymized_at: Option<Timestamp>,
}

#[derive(FromRow)]
struct FinanceDocRow {
    document_encrypted: Encrypted<String>,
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
    finance_doc: Option<&Encrypted<String>>,
) -> laravel::Result<Vec<(ContactMatchKind, String)>> {
    if contact.anonymized_at.is_some() {
        return Ok(Vec::new());
    }
    let mut keys = Vec::new();
    if let Some(email) = contact.email.as_deref().and_then(normalize_email) {
        push_unique_key(&mut keys, firm_id, ContactMatchKind::Email, &email)?;
    }
    if let Some(phone) = contact.phone.as_deref() {
        if let Some(br) = normalize_phone(phone) {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::PhoneBr, &br)?;
        }
        let wa = normalize_whatsapp_phone(phone);
        if !wa.is_empty() {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::PhoneWa, &wa)?;
        }
    }
    for doc in [contact.tax_document_encrypted.as_ref(), finance_doc]
        .into_iter()
        .flatten()
    {
        if let Some(digits) = normalize_document(doc.as_str()) {
            push_unique_key(&mut keys, firm_id, ContactMatchKind::Document, &digits)?;
        }
    }
    Ok(keys)
}

/// Recomputes all `contact_match_keys` rows for one contact inside `tx`.
/// Deletes stale rows first; leaves zero rows when the contact is missing or anonymized.
pub async fn recompute_for_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    clear_for_contact(tx, firm_id, contact_id).await?;
    let Some(contact) = load_contact_identifiers(tx, firm_id, contact_id).await? else {
        return Ok(());
    };
    let finance_doc = load_finance_doc(tx, firm_id, contact_id).await?;
    let keys = build_keys(firm_id, &contact, finance_doc.as_ref())?;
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
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .select_one_as::<ContactIdentifiers>()
    .await
}

async fn load_finance_doc(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<Encrypted<String>>> {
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

/// Recomputes all `contact_match_keys` rows for one contact using the current task-local connection/transaction.
pub async fn recompute_for_contact_db(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    clear_for_contact_db(firm_id, contact_id).await?;
    let Some(contact) = db::query!(
        "SELECT email, phone, tax_document_encrypted, anonymized_at
         FROM contacts
         WHERE firm_id = {firm_id} AND id = {contact_id}"
    )
    .select_one_as::<ContactIdentifiers>()
    .await?
    else {
        return Ok(());
    };
    let finance_doc = db::query!(
        "SELECT document_encrypted
         FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<FinanceDocRow>()
    .await?
    .map(|row| row.document_encrypted);

    let keys = build_keys(firm_id, &contact, finance_doc.as_ref())?;
    for (kind, key_index) in keys {
        let kind_str = kind.as_str();
        db::query!(
            "INSERT INTO contact_match_keys (firm_id, contact_id, kind, key_index)
             VALUES ({firm_id}, {contact_id}, {kind_str}, {key_index})
             ON CONFLICT (firm_id, contact_id, kind, key_index) DO NOTHING"
        )
        .insert()
        .await?;
    }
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
    let mut after_id = 0_i64;
    let mut processed = 0_u64;
    loop {
        let batch = db::transaction(async |tx| backfill_firm_batch(tx, firm_id, after_id).await).await?;
        if batch.is_empty() {
            return Ok(processed);
        }
        after_id = *batch.last().expect("non-empty batch");
        processed += batch.len() as u64;
    }
}

async fn backfill_firm_batch(tx: &mut Transaction<'_>, firm_id: i64, after_id: i64) -> laravel::Result<Vec<i64>> {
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
        recompute_for_contact(tx, firm_id, *contact_id).await?;
    }
    Ok(ids)
}

/// Backfills `contact_match_keys` for every firm. Returns `(firms_count, contacts_count)`.
pub async fn backfill_all_firms() -> laravel::Result<(u64, u64)> {
    let firms = db::query!("SELECT id FROM firms ORDER BY id")
        .select_as::<(i64,)>()
        .await?;
    let mut contacts = 0_u64;
    for (firm_id,) in &firms {
        contacts += backfill_firm(*firm_id).await?;
    }
    Ok((firms.len() as u64, contacts))
}

/// Recomputes `contact_match_keys` for every contact across all firms under the current `APP_KEY`.
pub async fn rotate_all() -> laravel::Result<u64> {
    let (_, contacts) = backfill_all_firms().await?;
    Ok(contacts)
}
