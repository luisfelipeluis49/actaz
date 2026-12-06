use laravel::crypt::Encrypted;
use laravel::db::{self, AnyTransaction};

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

/// Finds matching contacts strictly within `firm_id` in priority order:
/// 1) email, 2) normalized Brazilian phone, 3) CPF/CNPJ document.
///
/// Never matches on name alone. Returns `potential_duplicate = true` with all candidate IDs
/// when more than one contact matches on the winning identifier.
/// When `lock_primary` is true (verified identity), locks the primary contact `FOR UPDATE`.
pub async fn find_matches(
    tx: &mut AnyTransaction<'_>,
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

    let sql = if open_leads_only {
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
    };

    let candidates = tx.query(sql).bind(firm_id).select_as::<CandidateRow>().await?;

    let mut email_matches = Vec::new();
    let mut phone_matches = Vec::new();
    let mut doc_matches = Vec::new();

    for candidate in candidates {
        if let Some(target_email) = &email
            && candidate.email.as_deref().and_then(normalize_email).as_ref() == Some(target_email)
        {
            email_matches.push(candidate.id);
        }
        if let Some(target_phone) = &phone
            && candidate.phone.as_deref().and_then(normalize_phone).as_ref() == Some(target_phone)
        {
            phone_matches.push(candidate.id);
        }
        if let Some(target_doc) = &document {
            let tax_doc = candidate
                .tax_document_encrypted
                .as_ref()
                .and_then(|enc| normalize_document(enc.as_str()));
            let fin_doc = candidate
                .finance_document_encrypted
                .as_ref()
                .and_then(|enc| normalize_document(enc.as_str()));
            if tax_doc.as_ref() == Some(target_doc) || fin_doc.as_ref() == Some(target_doc) {
                doc_matches.push(candidate.id);
            }
        }
    }

    let chosen = if !email_matches.is_empty() {
        Some((MatchedBy::Email, email_matches))
    } else if !phone_matches.is_empty() {
        Some((MatchedBy::Phone, phone_matches))
    } else if !doc_matches.is_empty() {
        Some((MatchedBy::Document, doc_matches))
    } else {
        None
    };

    let Some((matched_by, candidate_ids)) = chosen else {
        return Ok(None);
    };

    let primary_contact_id = candidate_ids[0];
    let potential_duplicate = !lock_primary || candidate_ids.len() > 1;
    let duplicate_ids = if potential_duplicate { candidate_ids } else { Vec::new() };

    if lock_primary {
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(primary_contact_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    }

    Ok(Some(MatchOutcome {
        primary_contact_id,
        matched_by,
        potential_duplicate,
        candidate_ids: duplicate_ids,
    }))
}
