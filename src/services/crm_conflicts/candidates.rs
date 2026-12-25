use laravel::crypt;
use laravel::db::{self, query};

use crate::models::legal_case::CaseText;

use super::matching::normalize_name;
use super::party_names::{party_names, person_names};

#[derive(db::FromRow)]
pub struct Candidate {
    pub id: i64,
    pub(super) contact_id: Option<i64>,
    pub name: Option<String>,
    pub(super) name_key: Option<String>,
    pub(super) document_index: Option<String>,
    pub sealed: bool,
    /// Ciphertext: the name of a former lead or client, or the names of all opposing parties of the record.
    former_name: Option<String>,
    /// Which of these opposing parties the row is, from 1.
    position: Option<i64>,
    is_client: bool,
    /// Ciphertext. It is read in Rust: one row that no key opens must not stop the page.
    sealed_text: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Contact,
    LeadOpponent,
    CaseOpponent,
    CaseClient,
    FormerLead,
    FormerLeadOpponent,
    FormerClient,
    FormerClientOpponent,
}

impl Source {
    pub(super) const ALL: [Self; 8] = [
        Self::CaseClient,
        Self::CaseOpponent,
        Self::Contact,
        Self::LeadOpponent,
        Self::FormerLead,
        Self::FormerLeadOpponent,
        Self::FormerClient,
        Self::FormerClientOpponent,
    ];

    pub(super) fn is_case(self) -> bool {
        matches!(self, Self::CaseOpponent | Self::CaseClient)
    }

    /// Whether the opposing parties of the subject are compared with this source: people the firm acts or acted for,
    /// and every party of a registered case (rule 9).
    pub(super) fn compares_parties(self) -> bool {
        matches!(
            self,
            Self::Contact | Self::CaseClient | Self::CaseOpponent | Self::FormerLead | Self::FormerClient
        )
    }

    /// Whether the contact of the subject is compared with this source: everybody on the other side of a matter.
    pub(super) fn compares_contact(self) -> bool {
        matches!(
            self,
            Self::CaseOpponent | Self::LeadOpponent | Self::FormerLeadOpponent | Self::FormerClientOpponent
        )
    }

    fn is_opponent(self) -> bool {
        self.compares_contact()
    }

    pub(super) fn is_record(self) -> bool {
        matches!(
            self,
            Self::FormerLead | Self::FormerLeadOpponent | Self::FormerClient | Self::FormerClientOpponent
        )
    }

    pub(super) fn label(self, candidate: &Candidate) -> &'static str {
        match self {
            Self::Contact if candidate.is_client => "client",
            Self::Contact => "lead",
            Self::LeadOpponent => "lead_opponent",
            Self::CaseOpponent => "case_opponent",
            Self::CaseClient => "case_client",
            Self::FormerLead | Self::FormerLeadOpponent => "former_lead_record",
            Self::FormerClient | Self::FormerClientOpponent => "former_client_record",
        }
    }
}

/// What the check leaves out: the contact with all their own matters, and the case that is being checked.
#[derive(Clone, Copy, Default)]
pub struct Own {
    pub contact_id: Option<i64>,
    pub case_id: Option<i64>,
}

pub async fn candidate_page(
    source: Source,
    firm_id: i64,
    own: Own,
    cursor: i64,
    limit: i64,
) -> laravel::Result<Vec<Candidate>> {
    match source {
        Source::FormerLead => former_leads(firm_id, cursor, limit).await,
        Source::FormerLeadOpponent => former_lead_opponents(firm_id, cursor, limit).await,
        Source::FormerClient => former_clients(firm_id, cursor, limit).await,
        Source::FormerClientOpponent => former_client_opponents(firm_id, cursor, limit).await,
        Source::Contact => contacts(firm_id, own, cursor, limit).await,
        Source::LeadOpponent => lead_opponents(firm_id, own, cursor, limit).await,
        Source::CaseOpponent => case_opponents(firm_id, own, cursor, limit).await,
        Source::CaseClient => case_clients(firm_id, own, cursor, limit).await,
    }
}

async fn former_leads(firm_id: i64, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT id, NULL::bigint AS contact_id, NULL::text AS name, NULL::text AS name_key,
                    subject_document_index AS document_index, false AS sealed, NULL::text AS sealed_text,
                    false AS is_client, subject_name AS former_name, NULL::bigint AS position
             FROM crm_conflict_records WHERE firm_id = {firm_id} AND kind = 'ex_lead'
               AND id > {cursor} ORDER BY id LIMIT {limit}"
    )
    .select_as()
    .await
}

async fn former_lead_opponents(firm_id: i64, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT r.id, NULL::bigint AS contact_id, NULL::text AS name, p.value->>'name_key' AS name_key,
                    p.value->>'document_index' AS document_index, false AS sealed, NULL::text AS sealed_text,
                    false AS is_client, r.opposing_party_names AS former_name, p.position
             FROM (SELECT id, opposing_parties, opposing_party_names FROM crm_conflict_records
                   WHERE firm_id = {firm_id} AND kind = 'ex_lead' AND id > {cursor}
                     AND jsonb_array_length(opposing_parties) > 0
                   ORDER BY id LIMIT {limit}) r
             CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) WITH ORDINALITY AS p (value, position)
             ORDER BY r.id"
    )
    .select_as()
    .await
}

async fn former_clients(firm_id: i64, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT id, NULL::bigint AS contact_id, NULL::text AS name, NULL::text AS name_key,
                    subject_document_index AS document_index, false AS sealed, NULL::text AS sealed_text,
                    false AS is_client, subject_name AS former_name, NULL::bigint AS position
             FROM crm_conflict_records WHERE firm_id = {firm_id} AND kind = 'ex_cliente'
               AND id > {cursor} ORDER BY id LIMIT {limit}"
    )
    .select_as()
    .await
}

async fn former_client_opponents(firm_id: i64, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT r.id, NULL::bigint AS contact_id, NULL::text AS name, p.value->>'name_key' AS name_key,
                    p.value->>'document_index' AS document_index, false AS sealed, NULL::text AS sealed_text,
                    false AS is_client, r.opposing_party_names AS former_name, p.position
             FROM (SELECT id, opposing_parties, opposing_party_names FROM crm_conflict_records
                   WHERE firm_id = {firm_id} AND kind = 'ex_cliente' AND id > {cursor}
                     AND jsonb_array_length(opposing_parties) > 0 ORDER BY id LIMIT {limit}) r
             CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) WITH ORDINALITY AS p (value, position)
             ORDER BY r.id"
    )
    .select_as()
    .await
}

async fn contacts(firm_id: i64, own: Own, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    let contact_id = own.contact_id;
    query!(
            "SELECT c.id, c.id AS contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
                    false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, NULL::bigint AS position, c.contact_type = 'client' AS is_client
             FROM contacts c
             WHERE c.firm_id = {firm_id} AND c.id > {cursor} AND c.id IS DISTINCT FROM {contact_id}::bigint AND c.anonymized_at IS NULL AND (
                 c.contact_type = 'client' OR (c.contact_type = 'lead' AND EXISTS (
                     SELECT 1 FROM opportunities o JOIN opportunity_opposing_parties p
                       ON p.firm_id = o.firm_id AND p.opportunity_id = o.id
                     WHERE o.firm_id = c.firm_id AND o.contact_id = c.id
                 ))
             )
             ORDER BY c.id LIMIT {limit}"
        )
    .select_as()
    .await
}

async fn lead_opponents(firm_id: i64, own: Own, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    let contact_id = own.contact_id;
    query!(
        "SELECT p.id, NULL::bigint AS contact_id, p.name, p.name_key, p.document_index,
                    false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, NULL::bigint AS position, false AS is_client
             FROM opportunity_opposing_parties p
             JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
             WHERE p.firm_id = {firm_id} AND p.id > {cursor} AND o.contact_id IS DISTINCT FROM {contact_id}::bigint
             ORDER BY p.id LIMIT {limit}"
    )
    .select_as()
    .await
}

/// Leaves out the contact's own cases. A case without a client is nobody's own case, also when the subject has no contact.
async fn case_opponents(firm_id: i64, own: Own, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    let Own { contact_id, case_id } = own;
    query!(
            "SELECT id, NULL::bigint AS contact_id, opposing_party AS name, NULL::text AS name_key,
                    NULL::text AS document_index, is_sealed AS sealed, sealed_text, NULL::text AS former_name, NULL::bigint AS position, false AS is_client
             FROM legal_cases
             WHERE firm_id = {firm_id} AND id > {cursor} AND (opposing_party IS NOT NULL OR is_sealed)
               AND id IS DISTINCT FROM {case_id}::bigint
               AND ({contact_id}::bigint IS NULL OR contact_id IS DISTINCT FROM {contact_id}::bigint)
             ORDER BY id LIMIT {limit}"
        )
    .select_as()
    .await
}

async fn case_clients(firm_id: i64, own: Own, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    let Own { contact_id, case_id } = own;
    query!(
        "SELECT lc.id, lc.contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
                    lc.is_sealed AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, NULL::bigint AS position, false AS is_client
             FROM legal_cases lc JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
             WHERE lc.firm_id = {firm_id} AND lc.id > {cursor} AND c.id IS DISTINCT FROM {contact_id}::bigint AND c.anonymized_at IS NULL
               AND lc.id IS DISTINCT FROM {case_id}::bigint
             ORDER BY lc.id LIMIT {limit}"
    )
    .select_as()
    .await
}

/// The stored names of a candidate in clear. `is_unreadable`: no key opened one, and only the rest is compared.
#[derive(Default)]
pub(super) struct Names {
    pub(super) shown: Option<String>,
    pub(super) keys: Vec<String>,
    pub(super) is_unreadable: bool,
}

/// The names to compare. An opposing party is free text that may name several people; a contact is one person.
pub(super) fn candidate_names(source: Source, candidate: &Candidate) -> Names {
    let read = stored_name(source, candidate);
    let is_unreadable = read.is_err();
    if is_unreadable {
        // Which kind of record and its id, for the operator. Never the value.
        tracing::warn!(
            record_id = candidate.id,
            source = source.label(candidate),
            "name in a conflict check cannot be decrypted"
        );
    }
    let shown = read.unwrap_or_default();
    let key = candidate.name_key.clone();
    let text = shown.as_deref().or(key.as_deref()).unwrap_or_default();
    let keys = if source.is_opponent() {
        party_names(text, key.clone())
    } else {
        person_names(normalize_name(text))
    };
    Names {
        shown,
        keys,
        is_unreadable,
    }
}

struct Unreadable;

fn stored_name(source: Source, candidate: &Candidate) -> Result<Option<String>, Unreadable> {
    match source {
        Source::FormerLead | Source::FormerClient => candidate.former_name.as_deref().map(decrypted).transpose(),
        Source::FormerLeadOpponent | Source::FormerClientOpponent => former_opponent(candidate),
        Source::CaseOpponent if candidate.sealed => sealed_opponent(candidate),
        _ => Ok(candidate.name.clone()),
    }
}

fn decrypted(stored: &str) -> Result<String, Unreadable> {
    crypt::decrypt_string(stored).map_err(|_| Unreadable)
}

/// The names of a minimal record are one encrypted list, in the order of its keys.
fn former_opponent(candidate: &Candidate) -> Result<Option<String>, Unreadable> {
    let (Some(stored), Some(position)) = (&candidate.former_name, candidate.position) else {
        return Ok(None);
    };
    let names: Vec<String> = serde_json::from_str(&decrypted(stored)?).map_err(|_| Unreadable)?;
    Ok(usize::try_from(position - 1)
        .ok()
        .and_then(|index| names.into_iter().nth(index)))
}

fn sealed_opponent(candidate: &Candidate) -> Result<Option<String>, Unreadable> {
    let Some(stored) = &candidate.sealed_text else {
        return Ok(None);
    };
    let text: CaseText = crypt::decrypt(stored).map_err(|_| Unreadable)?;
    Ok(text.opposing_party)
}
