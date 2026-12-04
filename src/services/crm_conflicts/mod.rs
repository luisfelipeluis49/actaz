//! CED arts. 19–21 and LGPD art. 6º III. Screening is a firm-scoped point-in-time check.
mod matching;

use std::collections::HashSet;

use laravel::crypt::{self, Encrypted, Encrypter};
use laravel::db::{self, query};
use serde::Serialize;
use serde_json::json;

use crate::models::legal_case::CaseText;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};
use crate::support::blind_index::firm_index;

pub use matching::normalize_name;
use matching::{MatchKind, exact_match, similar_name};

const DOCUMENT_LABEL: &[u8] = b"actaz.crm.conflict-document.v1";
const HIT_LABEL: &[u8] = b"actaz.crm.conflict-hit.v1";
const SNAPSHOT_LABEL: &[u8] = b"actaz.crm.conflict-snapshot.v1";
pub const BLOCK_MESSAGE: &str = "Conversão bloqueada por possível conflito de interesses.";
pub const STALE_MESSAGE: &str = "Os resultados mudaram. Verifique os conflitos novamente antes de liberar.";

#[derive(db::FromRow, Serialize)]
pub struct PartySummary {
    id: i64,
    name: String,
    has_document: bool,
}

#[derive(db::FromRow)]
struct PartyKey {
    id: i64,
    name_key: String,
    document_index: Option<String>,
}

#[derive(db::FromRow)]
struct Candidate {
    id: i64,
    source: String,
    name: Option<String>,
    name_key: Option<String>,
    document: Option<String>,
    document_index: Option<String>,
    sealed: bool,
    sealed_text: Option<Encrypted<CaseText>>,
}

struct Hit {
    fingerprints: Vec<String>,
    kind: MatchKind,
    candidate: usize,
    cleared: bool,
}

#[derive(Serialize)]
struct VisibleHit {
    kind: Option<MatchKind>,
    source: String,
    name: String,
    case_id: Option<i64>,
    cleared: bool,
}

#[derive(Serialize)]
pub struct Report {
    hits: Vec<VisibleHit>,
    pub snapshot: String,
    pub unresolved: bool,
    similar_names_available: bool,
    can_clear: bool,
}

pub struct Screening {
    pub report: Report,
    fingerprints: Vec<String>,
}

pub async fn parties(firm_id: i64, opportunity_id: i64) -> laravel::Result<Vec<PartySummary>> {
    query!(
        "SELECT id, name, document_index IS NOT NULL AS has_document FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id"
    )
    .select_as()
    .await
}

pub fn document_index(firm_id: i64, digits: &str) -> laravel::Result<String> {
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    Ok(firm_index(encrypter.key(), DOCUMENT_LABEL, firm_id, digits))
}

pub async fn screen(opportunity: &Opportunity, actor: &User, redact_sealed: bool) -> laravel::Result<Screening> {
    let firm_id = opportunity.firm_id;
    let opportunity_id = opportunity.id;
    let contact_id = opportunity.contact_id;
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let similar_names_available = query!("SELECT to_regprocedure('crm_conflict_similarity(text,text)') IS NOT NULL")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let parties = query!(
        "SELECT id, name_key, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id"
    )
    .select_as::<PartyKey>()
    .await?;
    let candidates = candidates(firm_id, contact_id, !parties.is_empty()).await?;
    let own_contact = candidates.iter().find(|candidate| candidate.source == "own_contact");
    let own_key = own_contact
        .and_then(|candidate| candidate.name.as_deref())
        .map(normalize_name)
        .unwrap_or_default();
    let own_document_indexes = indexes(
        &encrypter,
        firm_id,
        own_contact.and_then(|candidate| candidate.document.as_deref()),
    );

    // TODO(#113): Also check the minimal conflict records retained by the lead erasure workflow.
    let mut hits = Vec::new();
    let mut pending = Vec::new();
    for (candidate_index, candidate) in candidates.iter().enumerate() {
        if candidate.source == "own_contact" {
            continue;
        }
        let name = candidate_name(candidate);
        let derived_name_key;
        let candidate_key = match candidate.name_key.as_deref() {
            Some(key) => key,
            None => {
                derived_name_key = normalize_name(name.unwrap_or_default());
                &derived_name_key
            }
        };
        let document_indexes = indexes(&encrypter, firm_id, candidate.document.as_deref());
        let reverse = candidate.source == "lead_opponent";
        let subjects: &[PartyKey] = if reverse { &[] } else { &parties };
        let comparisons = subjects
            .iter()
            .map(|party| {
                (
                    party.id,
                    party.name_key.as_str(),
                    party.document_index.as_deref(),
                    document_indexes.as_slice(),
                )
            })
            .chain(reverse.then_some((
                0,
                own_key.as_str(),
                candidate.document_index.as_deref(),
                own_document_indexes.as_slice(),
            )));
        for (party_id, key, document_index, other_documents) in comparisons {
            let document_match = document_index.filter(|index| other_documents.iter().any(|other| other == index));
            let exact = exact_match(key, document_index, candidate_key, document_match);
            let comparison = Comparison {
                candidate: candidate_index,
                party_id,
                left: key.to_owned(),
                right: candidate_key.to_owned(),
            };
            if let Some(kind) = exact {
                hits.push(hit(&encrypter, opportunity, &comparison, candidate, kind));
            } else if similar_names_available && !key.is_empty() && !candidate_key.is_empty() {
                if candidate.sealed {
                    if similar_name(key, candidate_key) {
                        hits.push(hit(
                            &encrypter,
                            opportunity,
                            &comparison,
                            candidate,
                            MatchKind::SimilarName,
                        ));
                    }
                } else {
                    pending.push(comparison);
                }
            }
        }
    }

    // Bound the size of each SQL bind. Sealed names never become database query parameters.
    for batch in pending.chunks(1000) {
        let comparisons = serde_json::to_value(batch)?;
        let similar = query!(
            "SELECT ordinality FROM jsonb_array_elements({comparisons}::jsonb) WITH ORDINALITY
            WHERE crm_conflict_similarity(value->>'left', value->>'right') >= 0.6::real"
        )
        .select_as::<(i64,)>()
        .await?;
        for (position,) in similar {
            let comparison = &batch[(position - 1) as usize];
            hits.push(hit(
                &encrypter,
                opportunity,
                comparison,
                &candidates[comparison.candidate],
                MatchKind::SimilarName,
            ));
        }
    }

    let cleared: HashSet<_> = query!(
        "SELECT DISTINCT fingerprint
         FROM conflict_clearances CROSS JOIN LATERAL jsonb_array_elements_text(fingerprints) AS f(fingerprint)
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id}"
    )
    .select_as::<(String,)>()
    .await?
    .into_iter()
    .map(|(fingerprint,)| fingerprint)
    .collect();
    for hit in &mut hits {
        hit.cleared = hit.fingerprints.iter().any(|fingerprint| cleared.contains(fingerprint));
    }
    let mut fingerprints: Vec<_> = hits
        .iter()
        .filter(|hit| !hit.cleared)
        .map(|hit| hit.fingerprints[0].clone())
        .collect();
    fingerprints.sort_unstable();
    let snapshot = firm_index(
        encrypter.key(),
        SNAPSHOT_LABEL,
        firm_id,
        &format!("{opportunity_id}:{}", fingerprints.join(",")),
    );
    let unresolved = !fingerprints.is_empty();

    log(
        opportunity,
        actor,
        "opportunity.conflict_checked",
        json!({"hits": hits.len(), "unresolved": fingerprints.len()}),
    )
    .await?;
    let visible_hits = visible_hits(actor, firm_id, &candidates, hits, redact_sealed).await?;
    Ok(Screening {
        report: Report {
            snapshot,
            unresolved,
            hits: visible_hits,
            similar_names_available,
            can_clear: OpportunityPolicy::clear_conflicts(actor, opportunity).await,
        },
        fingerprints,
    })
}

pub async fn record_clearance(
    opportunity: &Opportunity,
    actor: &User,
    screening: Screening,
    justification: &str,
) -> laravel::Result<Report> {
    let firm_id = opportunity.firm_id;
    let opportunity_id = opportunity.id;
    let actor_id = actor.id;
    let encrypted = crypt::encrypt_string(justification)?;
    let fingerprints = json!(screening.fingerprints);
    let id = query!(
        "INSERT INTO conflict_clearances (firm_id, opportunity_id, actor_user_id, fingerprints, justification)
        VALUES ({firm_id}, {opportunity_id}, {actor_id}, {fingerprints}, {encrypted}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    log(
        opportunity,
        actor,
        "opportunity.conflict_cleared",
        json!({"clearance_id": id}),
    )
    .await?;
    let mut report = screening.report;
    for hit in &mut report.hits {
        hit.cleared = true;
    }
    report.unresolved = false;
    Ok(report)
}

pub async fn log(
    opportunity: &Opportunity,
    actor: &User,
    event: &str,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(opportunity.firm_id),
        Some(actor.id),
        event,
        Some("Opportunity"),
        Some(opportunity.id),
        metadata,
    )
    .await?;
    Ok(())
}

async fn candidates(firm_id: i64, contact_id: i64, has_parties: bool) -> laravel::Result<Vec<Candidate>> {
    query!(
        "SELECT c.id,
            CASE WHEN c.id = {contact_id} THEN 'own_contact' WHEN c.contact_type = 'client' THEN 'client' ELSE 'lead' END AS source,
            c.name, NULL::text AS name_key, d.cnpj AS document, NULL::text AS document_index,
            false AS sealed, NULL::text AS sealed_text
         FROM contacts c
         LEFT JOIN domicilio_clients d ON d.firm_id = c.firm_id AND d.contact_id = c.id
         WHERE c.firm_id = {firm_id} AND (c.id = {contact_id} OR ({has_parties} AND (
             c.contact_type = 'client' OR (c.contact_type = 'lead' AND EXISTS (
                 SELECT 1 FROM opportunities o JOIN opportunity_opposing_parties p
                   ON p.firm_id = o.firm_id AND p.opportunity_id = o.id
                 WHERE o.firm_id = c.firm_id AND o.contact_id = c.id
             ))
         )))
         UNION ALL
         SELECT p.id, 'lead_opponent', p.name, p.name_key, NULL, p.document_index, false, NULL
         FROM opportunity_opposing_parties p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id AND c.contact_type = 'lead'
         WHERE p.firm_id = {firm_id} AND o.contact_id <> {contact_id}
         UNION ALL
         SELECT lc.id, 'case_opponent', lc.opposing_party, NULL, NULL, NULL, lc.is_sealed, lc.sealed_text
         FROM legal_cases lc
         WHERE lc.firm_id = {firm_id} AND {has_parties} AND (lc.opposing_party IS NOT NULL OR lc.is_sealed)
         UNION ALL
         SELECT lc.id, 'case_client', c.name, NULL, d.cnpj, NULL, lc.is_sealed, NULL
         FROM legal_cases lc JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
         LEFT JOIN domicilio_clients d ON d.firm_id = c.firm_id AND d.contact_id = c.id
         WHERE lc.firm_id = {firm_id} AND {has_parties} AND c.id <> {contact_id}
         ORDER BY source, id, document"
    ).select_as().await
}

fn candidate_name(candidate: &Candidate) -> Option<&str> {
    if candidate.sealed && candidate.source == "case_opponent" {
        // Confidentiality exception for screening only. The visibility gate below controls disclosure.
        candidate
            .sealed_text
            .as_deref()
            .and_then(|text| text.opposing_party.as_deref())
    } else {
        candidate.name.as_deref()
    }
}

fn indexes(encrypter: &Encrypter, firm_id: i64, document: Option<&str>) -> Vec<String> {
    document
        .map(|digits| {
            encrypter
                .keys()
                .map(|key| firm_index(key, DOCUMENT_LABEL, firm_id, digits))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Serialize)]
struct Comparison {
    #[serde(skip)]
    candidate: usize,
    #[serde(skip)]
    party_id: i64,
    left: String,
    right: String,
}

fn hit(
    encrypter: &Encrypter,
    opportunity: &Opportunity,
    comparison: &Comparison,
    candidate: &Candidate,
    kind: MatchKind,
) -> Hit {
    let value = json!([
        opportunity.id,
        comparison.party_id,
        candidate.source,
        candidate.id,
        kind,
        comparison.left,
        comparison.right,
        candidate.document
    ])
    .to_string();
    let fingerprints = encrypter
        .keys()
        .map(|key| firm_index(key, HIT_LABEL, opportunity.firm_id, &value))
        .collect();
    Hit {
        fingerprints,
        kind,
        candidate: comparison.candidate,
        cleared: false,
    }
}

async fn visible_hits(
    actor: &User,
    firm_id: i64,
    candidates: &[Candidate],
    hits: Vec<Hit>,
    redact_sealed: bool,
) -> laravel::Result<Vec<VisibleHit>> {
    let can_view_cases = hits
        .iter()
        .any(|hit| candidates[hit.candidate].source.starts_with("case_"))
        && LegalCasePolicy::view_any(actor, firm_id).await;
    let visible_cases: HashSet<_> =
        if can_view_cases && !redact_sealed && hits.iter().any(|hit| candidates[hit.candidate].sealed) {
            LegalCase::visible_ids(actor.id, firm_id)
                .pluck::<i64>(LegalCase::id)
                .await?
                .into_iter()
                .collect()
        } else {
            HashSet::new()
        };
    let mut visible = Vec::new();
    let mut hidden_cleared = None;
    for hit in hits {
        let candidate = &candidates[hit.candidate];
        if candidate.sealed && !visible_cases.contains(&candidate.id) {
            hidden_cleared = Some(hidden_cleared.unwrap_or(true) && hit.cleared);
            continue;
        }
        visible.push(VisibleHit {
            kind: Some(hit.kind),
            source: candidate.source.clone(),
            name: candidate_name(candidate).unwrap_or_default().to_owned(),
            case_id: (can_view_cases && candidate.source.starts_with("case_")).then_some(candidate.id),
            cleared: hit.cleared,
        });
    }
    if let Some(cleared) = hidden_cleared {
        visible.push(VisibleHit {
            kind: None,
            source: "sealed_case".to_owned(),
            name: "Possível conflito com processo sigiloso".to_owned(),
            case_id: None,
            cleared,
        });
    }
    Ok(visible)
}
