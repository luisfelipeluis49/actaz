use laravel::crypt::Encrypted;
use laravel::db::{self, query};

use crate::models::legal_case::CaseText;

#[derive(db::FromRow)]
pub(super) struct Candidate {
    pub(super) id: i64,
    pub(super) contact_id: Option<i64>,
    pub(super) name: Option<String>,
    pub(super) name_key: Option<String>,
    pub(super) document_index: Option<String>,
    pub(super) sealed: bool,
    is_client: bool,
    sealed_text: Option<Encrypted<CaseText>>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Source {
    Contact,
    LeadOpponent,
    CaseOpponent,
    CaseClient,
}

impl Source {
    pub(super) const ALL: [Self; 4] = [Self::CaseClient, Self::CaseOpponent, Self::Contact, Self::LeadOpponent];

    pub(super) fn is_case(self) -> bool {
        matches!(self, Self::CaseOpponent | Self::CaseClient)
    }

    pub(super) fn label(self, candidate: &Candidate) -> &'static str {
        match self {
            Self::Contact if candidate.is_client => "client",
            Self::Contact => "lead",
            Self::LeadOpponent => "lead_opponent",
            Self::CaseOpponent => "case_opponent",
            Self::CaseClient => "case_client",
        }
    }
}

pub(super) async fn candidate_page(
    source: Source,
    firm_id: i64,
    contact_id: i64,
    cursor: i64,
    limit: i64,
) -> laravel::Result<Vec<Candidate>> {
    match source {
        Source::Contact => query!(
            "SELECT c.id, c.id AS contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
                    false AS sealed, NULL::text AS sealed_text, c.contact_type = 'client' AS is_client
             FROM contacts c
             WHERE c.firm_id = {firm_id} AND c.id > {cursor} AND c.id <> {contact_id} AND (
                 c.contact_type = 'client' OR (c.contact_type = 'lead' AND EXISTS (
                     SELECT 1 FROM opportunities o JOIN opportunity_opposing_parties p
                       ON p.firm_id = o.firm_id AND p.opportunity_id = o.id
                     WHERE o.firm_id = c.firm_id AND o.contact_id = c.id
                 ))
             )
             ORDER BY c.id LIMIT {limit}"
        ),
        Source::LeadOpponent => query!(
            "SELECT p.id, NULL::bigint AS contact_id, p.name, p.name_key, p.document_index,
                    false AS sealed, NULL::text AS sealed_text, false AS is_client
             FROM opportunity_opposing_parties p
             JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
             WHERE p.firm_id = {firm_id} AND p.id > {cursor} AND o.contact_id <> {contact_id}
             ORDER BY p.id LIMIT {limit}"
        ),
        Source::CaseOpponent => query!(
            "SELECT id, NULL::bigint AS contact_id, opposing_party AS name, NULL::text AS name_key,
                    NULL::text AS document_index, is_sealed AS sealed, sealed_text, false AS is_client
             FROM legal_cases
             WHERE firm_id = {firm_id} AND id > {cursor} AND (opposing_party IS NOT NULL OR is_sealed)
             ORDER BY id LIMIT {limit}"
        ),
        Source::CaseClient => query!(
            "SELECT lc.id, lc.contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
                    lc.is_sealed AS sealed, NULL::text AS sealed_text, false AS is_client
             FROM legal_cases lc JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
             WHERE lc.firm_id = {firm_id} AND lc.id > {cursor} AND c.id <> {contact_id}
             ORDER BY lc.id LIMIT {limit}"
        ),
    }
    .select_as()
    .await
}

pub(super) fn candidate_name(source: Source, candidate: &Candidate) -> Option<&str> {
    if source == Source::CaseOpponent && candidate.sealed {
        candidate
            .sealed_text
            .as_deref()
            .and_then(|text| text.opposing_party.as_deref())
    } else {
        candidate.name.as_deref()
    }
}
