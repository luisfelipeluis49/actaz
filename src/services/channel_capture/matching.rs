use laravel::crypt::Encrypted;
use laravel::db::{self, Transaction};

use crate::models::contact_consent::normalize_email;
use crate::support::br_phone::normalize_phone;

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
    tax_document_encrypted: Option<Encrypted<String>>,
    finance_document_encrypted: Option<Encrypted<String>>,
}

/// Normalizes a Brazilian CPF (11 digits) or CNPJ (14 digits) to digits only.
pub fn normalize_document(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() == 11 || digits.len() == 14 {
        Some(digits)
    } else {
        None
    }
}

fn candidate_sql(open_leads_only: bool) -> &'static str {
    if open_leads_only {
        "SELECT c.id, c.email, c.phone, c.tax_document_encrypted,
                fcd.document_encrypted AS finance_document_encrypted
         FROM contacts c
         LEFT JOIN finance_contact_documents fcd
                ON fcd.firm_id = c.firm_id AND fcd.contact_id = c.id
         WHERE c.firm_id = $1 AND c.anonymized_at IS NULL AND c.contact_type <> 'client'
           AND EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'open')
           AND NOT EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'won')
         ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
             WHERE i.firm_id = c.firm_id AND i.contact_id = c.id), c.created_at) DESC, c.id"
    } else {
        "SELECT c.id, c.email, c.phone, c.tax_document_encrypted,
                fcd.document_encrypted AS finance_document_encrypted
         FROM contacts c
         LEFT JOIN finance_contact_documents fcd
                ON fcd.firm_id = c.firm_id AND fcd.contact_id = c.id
         WHERE c.firm_id = $1 AND c.anonymized_at IS NULL
         ORDER BY (c.contact_type = 'client') DESC,
                  COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
                      WHERE i.firm_id = c.firm_id AND i.contact_id = c.id), c.created_at) DESC,
                  c.id"
    }
}

fn candidate_document_matches(candidate: &CandidateRow, target: &str) -> bool {
    let normalized = |enc: &Option<Encrypted<String>>| enc.as_ref().and_then(|e| normalize_document(e.as_str()));
    normalized(&candidate.tax_document_encrypted).as_deref() == Some(target)
        || normalized(&candidate.finance_document_encrypted).as_deref() == Some(target)
}

/// Collects candidates per identifier and returns the highest-priority non-empty group.
fn pick_winning_identifier(
    candidates: &[CandidateRow],
    email: Option<&String>,
    phone: Option<&String>,
    document: Option<&String>,
) -> Option<(MatchedBy, Vec<i64>)> {
    let ids_where = |keep: &dyn Fn(&CandidateRow) -> bool| -> Vec<i64> {
        candidates.iter().filter(|c| keep(c)).map(|c| c.id).collect()
    };
    let by_email = email.map_or_else(Vec::new, |target| {
        ids_where(&|c| c.email.as_deref().and_then(normalize_email).as_ref() == Some(target))
    });
    if !by_email.is_empty() {
        return Some((MatchedBy::Email, by_email));
    }
    let by_phone = phone.map_or_else(Vec::new, |target| {
        ids_where(&|c| c.phone.as_deref().and_then(normalize_phone).as_ref() == Some(target))
    });
    if !by_phone.is_empty() {
        return Some((MatchedBy::Phone, by_phone));
    }
    let by_doc = document.map_or_else(Vec::new, |target| ids_where(&|c| candidate_document_matches(c, target)));
    (!by_doc.is_empty()).then_some((MatchedBy::Document, by_doc))
}

async fn load_candidates(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    open_leads_only: bool,
) -> laravel::Result<Vec<CandidateRow>> {
    tx.query(candidate_sql(open_leads_only))
        .bind(firm_id)
        .select_as::<CandidateRow>()
        .await
}

async fn lock_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Finds matching contacts strictly within `firm_id` in priority order:
/// 1) email, 2) normalized Brazilian phone, 3) CPF/CNPJ document.
///
/// Never matches on name alone. Returns `potential_duplicate = true` with all candidate IDs
/// when more than one contact matches on the winning identifier.
/// When `lock_primary` is true (verified identity), locks the primary contact `FOR UPDATE`.
pub async fn find_matches(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    sender: &CaptureSender,
    open_leads_only: bool,
    lock_primary: bool,
) -> laravel::Result<Option<MatchOutcome>> {
    let email = sender.email.as_deref().and_then(normalize_email);
    let phone = sender.phone.as_deref().and_then(normalize_phone);
    let document = sender.document.as_deref().and_then(normalize_document);

    if email.is_none() && phone.is_none() && document.is_none() {
        return Ok(None);
    }

    let candidates = load_candidates(tx, firm_id, open_leads_only).await?;

    let Some((matched_by, candidate_ids)) =
        pick_winning_identifier(&candidates, email.as_ref(), phone.as_ref(), document.as_ref())
    else {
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
