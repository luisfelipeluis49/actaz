use laravel::db::{self, Transaction};

use crate::models::contact_consent::normalize_email;
use crate::services::client_documents::readable;
use crate::services::contact_match_keys;
use crate::services::whatsapp::webhook::contact_whatsapp_phone;
use crate::support::blind_index::ContactMatchKind;
use crate::support::br_phone::comparable_phone;

use super::{CaptureSender, MatchedBy};

#[derive(Debug, Clone)]
pub struct MatchOutcome {
    pub primary_contact_id: i64,
    pub matched_by: MatchedBy,
    pub potential_duplicate: bool,
    pub candidate_ids: Vec<i64>,
}

#[derive(db::FromRow)]
struct CandidateRow {
    id: i64,
    email: Option<String>,
    phone: Option<String>,
    tax_document_encrypted: Option<String>,
    finance_document_encrypted: Option<String>,
}

/// A CPF (11 digits) or CNPJ (14 characters) without its separators. A CNPJ may hold letters since July 2026 (#519).
pub fn normalize_document(raw: &str) -> Option<String> {
    let document: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let is_cpf = document.len() == 11 && document.bytes().all(|b| b.is_ascii_digit());
    (is_cpf || document.len() == 14).then_some(document)
}

const CANDIDATES_SQL: &str = "SELECT c.id, c.email, c.phone, c.tax_document_encrypted,
        fcd.document_encrypted AS finance_document_encrypted
     FROM contacts c
     LEFT JOIN finance_contact_documents fcd
            ON fcd.firm_id = c.firm_id AND fcd.contact_id = c.id
     WHERE c.firm_id = $1
       AND c.id = ANY(string_to_array($2, ',')::bigint[])
       AND c.anonymized_at IS NULL
     ORDER BY (c.contact_type = 'client') DESC,
              COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
                  WHERE i.firm_id = c.firm_id AND i.contact_id = c.id), c.created_at) DESC,
              c.id";

fn candidate_document_matches(candidate: &CandidateRow, target: &str) -> bool {
    let normalized = |encrypted: &Option<String>| normalize_document(&readable(encrypted.as_deref()?)?);
    normalized(&candidate.tax_document_encrypted).as_deref() == Some(target)
        || normalized(&candidate.finance_document_encrypted).as_deref() == Some(target)
}

async fn load_candidates(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_ids: &[i64],
) -> laravel::Result<Vec<CandidateRow>> {
    if contact_ids.is_empty() {
        return Ok(Vec::new());
    }
    let csv = contact_ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    tx.query(CANDIDATES_SQL)
        .bind(firm_id)
        .bind(csv)
        .select_as::<CandidateRow>()
        .await
}

async fn match_kind(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kind: ContactMatchKind,
    target: &str,
    predicate: impl Fn(&CandidateRow) -> bool,
) -> laravel::Result<Vec<i64>> {
    let hit_ids = contact_match_keys::lookup(tx, firm_id, kind, target).await?;
    let candidates = load_candidates(tx, firm_id, &hit_ids).await?;
    Ok(candidates.into_iter().filter(predicate).map(|row| row.id).collect())
}

/// The fewest digits of a foreign number with its country code. Fewer are an extension or half a number.
const MIN_FOREIGN_DIGITS: usize = 8;

/// How a phone is found: a Brazilian number in its comparable form, any other one by its digits (#519).
fn phone_key(phone: &str) -> Option<(ContactMatchKind, String)> {
    if let Some(brazilian) = comparable_phone(phone) {
        return Some((ContactMatchKind::PhoneBr, brazilian));
    }
    let digits = contact_whatsapp_phone(phone);
    (digits.len() >= MIN_FOREIGN_DIGITS).then_some((ContactMatchKind::PhoneWa, digits))
}

/// The contacts that match each identifier of the sender, in priority order. An identifier without a match is left out.
async fn matches_by_identifier(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    sender: &CaptureSender,
) -> laravel::Result<Vec<(MatchedBy, Vec<i64>)>> {
    let mut found = Vec::new();
    if let Some(target) = sender.email.as_deref().and_then(normalize_email) {
        let ids = match_kind(tx, firm_id, ContactMatchKind::Email, &target, |c| {
            c.email.as_deref().and_then(normalize_email).as_deref() == Some(target.as_str())
        })
        .await?;
        found.push((MatchedBy::Email, ids));
    }
    if let Some((kind, target)) = sender.phone.as_deref().and_then(phone_key) {
        let ids = match_kind(tx, firm_id, kind, &target, |c| {
            c.phone
                .as_deref()
                .and_then(phone_key)
                .is_some_and(|(_, phone)| phone == target)
        })
        .await?;
        found.push((MatchedBy::Phone, ids));
    }
    if let Some(target) = sender.document.as_deref().and_then(normalize_document) {
        let ids = match_kind(tx, firm_id, ContactMatchKind::Document, &target, |c| {
            candidate_document_matches(c, &target)
        })
        .await?;
        found.push((MatchedBy::Document, ids));
    }
    found.retain(|(_, ids)| !ids.is_empty());
    Ok(found)
}

/// Every contact with the e-mail or the phone that a member typed, for the question "is it this person?" (#519).
pub async fn known_contacts(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    sender: &CaptureSender,
) -> laravel::Result<Vec<(MatchedBy, i64)>> {
    let mut known: Vec<(MatchedBy, i64)> = Vec::new();
    for (matched_by, ids) in matches_by_identifier(tx, firm_id, sender).await? {
        for id in ids {
            if !known.iter().any(|(_, seen)| *seen == id) {
                known.push((matched_by, id));
            }
        }
    }
    Ok(known)
}

pub(super) async fn lock_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Finds matching contacts strictly within `firm_id` in priority order:
/// 1) email, 2) phone (a Brazilian one with or without the ninth digit, a foreign one by its digits), 3) CPF/CNPJ document.
///
/// Never matches on name alone. Returns `potential_duplicate = true` with all candidate IDs
/// when more than one contact matches on the winning identifier.
/// When `lock_primary` is true (verified identity), locks the primary contact `FOR UPDATE`.
pub async fn find_matches(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    sender: &CaptureSender,
    lock_primary: bool,
) -> laravel::Result<Option<MatchOutcome>> {
    let found = matches_by_identifier(tx, firm_id, sender).await?;
    let Some((matched_by, candidate_ids)) = found.into_iter().next() else {
        return Ok(None);
    };

    let primary_contact_id = candidate_ids[0];
    let potential_duplicate = !lock_primary || candidate_ids.len() > 1;
    let duplicate_ids = if potential_duplicate { candidate_ids } else { Vec::new() };

    if lock_primary {
        lock_contact(tx, firm_id, primary_contact_id).await?;
    }

    Ok(Some(MatchOutcome {
        primary_contact_id,
        matched_by,
        potential_duplicate,
        candidate_ids: duplicate_ids,
    }))
}
