use laravel::crypt::Encrypted;
use laravel::db::{self, query};

use crate::models::legal_case::CaseText;

use super::matching::{normalize_name, party_names};

#[derive(db::FromRow)]
pub struct Candidate {
    pub id: i64,
    pub(super) contact_id: Option<i64>,
    pub name: Option<String>,
    pub(super) name_key: Option<String>,
    pub(super) document_index: Option<String>,
    pub sealed: bool,
    former_name: Option<Encrypted<String>>,
    is_client: bool,
    sealed_text: Option<Encrypted<CaseText>>,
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
                    false AS is_client, subject_name AS former_name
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
                    false AS is_client, NULL::text AS former_name
             FROM (SELECT id, opposing_parties FROM crm_conflict_records
                   WHERE firm_id = {firm_id} AND kind = 'ex_lead' AND id > {cursor}
                     AND jsonb_array_length(opposing_parties) > 0
                   ORDER BY id LIMIT {limit}) r
             CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) p
             ORDER BY r.id"
    )
    .select_as()
    .await
}

async fn former_clients(firm_id: i64, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT id, NULL::bigint AS contact_id, NULL::text AS name, NULL::text AS name_key,
                    subject_document_index AS document_index, false AS sealed, NULL::text AS sealed_text,
                    false AS is_client, subject_name AS former_name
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
                    false AS is_client, NULL::text AS former_name
             FROM (SELECT id, opposing_parties FROM crm_conflict_records
                   WHERE firm_id = {firm_id} AND kind = 'ex_cliente' AND id > {cursor}
                     AND jsonb_array_length(opposing_parties) > 0 ORDER BY id LIMIT {limit}) r
             CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) p
             ORDER BY r.id"
    )
    .select_as()
    .await
}

async fn contacts(firm_id: i64, own: Own, cursor: i64, limit: i64) -> laravel::Result<Vec<Candidate>> {
    let contact_id = own.contact_id;
    query!(
            "SELECT c.id, c.id AS contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
                    false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, c.contact_type = 'client' AS is_client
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
                    false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, false AS is_client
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
                    NULL::text AS document_index, is_sealed AS sealed, sealed_text, NULL::text AS former_name, false AS is_client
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
                    lc.is_sealed AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, false AS is_client
             FROM legal_cases lc JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
             WHERE lc.firm_id = {firm_id} AND lc.id > {cursor} AND c.id IS DISTINCT FROM {contact_id}::bigint AND c.anonymized_at IS NULL
               AND lc.id IS DISTINCT FROM {case_id}::bigint
             ORDER BY lc.id LIMIT {limit}"
    )
    .select_as()
    .await
}

/// The names to compare. A stored key comes first; the opposing party of a case may name several people.
pub(super) fn candidate_keys(source: Source, candidate: &Candidate) -> Vec<String> {
    let name = candidate_name(source, candidate).unwrap_or_default();
    match &candidate.name_key {
        Some(key) => vec![key.clone()],
        None if source == Source::CaseOpponent => party_names(name),
        None => vec![normalize_name(name)],
    }
}

pub(super) fn candidate_name(source: Source, candidate: &Candidate) -> Option<&str> {
    if matches!(source, Source::FormerLead | Source::FormerClient) {
        candidate.former_name.as_deref().map(String::as_str)
    } else if source == Source::CaseOpponent && candidate.sealed {
        candidate
            .sealed_text
            .as_deref()
            .and_then(|text| text.opposing_party.as_deref())
    } else {
        candidate.name.as_deref()
    }
}
