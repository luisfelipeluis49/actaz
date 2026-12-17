use std::collections::{HashMap, HashSet};
use std::time::Instant;

use laravel::crypt::Encrypter;
use laravel::db::query;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::{LegalCase, User};
use crate::support::blind_index::firm_index;

use super::candidates::{Source, candidate_name, candidate_page};
use super::disclose::disclose_hits;
use super::matching::{FuzzyName, MatchKind, exact_match};
use super::{
    DOCUMENT_LABEL, HIT_LABEL, Hit, MAX_COMPARISONS, MAX_DOCUMENTS, MAX_MATCHES, MAX_VISIBLE_CASES, MatchedCandidate,
    PAGE_SIZE, PartyKey, SNAPSHOT_LABEL, Screening, normalize_name,
};

async fn set_statement_deadline(deadline: Instant) -> laravel::Result<()> {
    let remaining_ms = deadline.saturating_duration_since(Instant::now()).as_millis().max(1);
    let timeout = format!("{remaining_ms}ms");
    query!("SELECT set_config('statement_timeout', {timeout}, true)")
        .statement()
        .await?;
    Ok(())
}

pub(super) async fn run_screening(
    opportunity: &Opportunity,
    actor: &User,
    redact_sealed: bool,
    deadline: Instant,
) -> laravel::Result<Option<(Screening, serde_json::Value)>> {
    let firm_id = opportunity.firm_id;
    let opportunity_id = opportunity.id;
    let contact_id = opportunity.contact_id;
    set_statement_deadline(deadline).await?;
    let initially_visible = LegalCase::query()
        .filter(LegalCase::disclosure_visibility(actor.id, firm_id))
        .limit(MAX_VISIBLE_CASES + 1)
        .pluck(LegalCase::id)
        .await?;
    if initially_visible.len() as u64 > MAX_VISIBLE_CASES {
        return Ok(None);
    }
    let initially_visible: HashSet<_> = initially_visible.into_iter().collect();
    let similar_names_available = query!("SELECT to_regprocedure('crm_conflict_similarity(text,text)') IS NOT NULL")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let max_candidates = laravel::config()
        .section::<CrmConflicts>()
        .max_candidates
        .clamp(1, 10_000);
    let party_limit = max_candidates + 1;
    let parties = query!(
        "SELECT id, name_key, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id LIMIT {party_limit}"
    )
    .select_as::<PartyKey>()
    .await?;
    if parties.len() as i64 > max_candidates {
        return Ok(None);
    }
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let own_name = query!("SELECT name FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut budget = Budget {
        candidates: max_candidates,
        documents: MAX_DOCUMENTS,
        comparisons: MAX_COMPARISONS,
        matches: MAX_MATCHES,
        deadline,
    };
    let Some(mut own_documents) = contact_documents(firm_id, &[contact_id], &mut budget).await? else {
        return Ok(None);
    };
    let own_indexes = document_indexes(
        &encrypter,
        firm_id,
        own_documents.remove(&contact_id).unwrap_or_default(),
    );

    let mut fuzzy_names = HashMap::new();
    let own_key = normalize_name(&own_name);
    prepare_fuzzy(&mut fuzzy_names, &own_key, similar_names_available);
    for party in &parties {
        prepare_fuzzy(&mut fuzzy_names, &party.name_key, similar_names_available);
    }

    let mut matched = Vec::new();
    for source in Source::ALL {
        if parties.is_empty() && !source.is_opponent() {
            continue;
        }
        let mut cursor = 0;
        loop {
            if Instant::now() >= deadline {
                return Ok(None);
            }
            set_statement_deadline(deadline).await?;
            let limit = PAGE_SIZE.min(budget.candidates + 1);
            let page = candidate_page(source, firm_id, contact_id, cursor, limit).await?;
            budget.candidates -= page.len() as i64;
            if budget.candidates < 0 {
                return Ok(None);
            }
            let has_more = page.len() as i64 >= limit;
            let contact_ids: Vec<_> = page.iter().filter_map(|candidate| candidate.contact_id).collect();
            let Some(documents) = contact_documents(firm_id, &contact_ids, &mut budget).await? else {
                return Ok(None);
            };
            let documents: HashMap<_, _> = documents
                .into_iter()
                .map(|(id, digits)| (id, document_indexes(&encrypter, firm_id, digits)))
                .collect();
            let no_indexes = HashMap::new();
            for candidate in page {
                cursor = candidate.id;
                let name = candidate_name(source, &candidate).unwrap_or_default();
                let key = candidate.name_key.clone().unwrap_or_else(|| normalize_name(name));
                prepare_fuzzy(&mut fuzzy_names, &key, similar_names_available);
                let indexes = candidate
                    .contact_id
                    .and_then(|id| documents.get(&id))
                    .unwrap_or(&no_indexes);
                let forward: &[PartyKey] = if source.is_opponent() { &[] } else { &parties };
                let comparisons = forward
                    .iter()
                    .map(|party| {
                        (
                            party.id,
                            party.name_key.as_str(),
                            party.document_index.as_deref(),
                            indexes,
                        )
                    })
                    .chain((source.is_opponent()).then_some((
                        0,
                        own_key.as_str(),
                        candidate.document_index.as_deref(),
                        &own_indexes,
                    )));
                let mut hits = Vec::new();
                for (party_id, subject, document, other_documents) in comparisons {
                    if budget.comparisons == 0 || Instant::now() >= deadline {
                        return Ok(None);
                    }
                    budget.comparisons -= 1;
                    let matching_document = document.and_then(|index| other_documents.get(index));
                    let matched_index = if matches!(source, Source::FormerLead | Source::FormerClient) {
                        candidate.document_index.as_deref()
                    } else {
                        matching_document.and(document)
                    };
                    let kind = exact_match(subject, document, &key, matched_index).or_else(|| {
                        let left = fuzzy_names.get(subject)?.as_ref()?;
                        let right = fuzzy_names.get(&key)?.as_ref()?;
                        left.is_similar(right).then_some(MatchKind::SimilarName)
                    });
                    let Some(kind) = kind else { continue };
                    if budget.matches == 0 {
                        return Ok(None);
                    }
                    budget.matches -= 1;
                    let value = json!([
                        opportunity_id,
                        party_id,
                        source.label(&candidate),
                        candidate.id,
                        kind,
                        subject,
                        key,
                        if source.is_record() {
                            matched_index
                        } else {
                            matching_document.map(String::as_str)
                        }
                    ])
                    .to_string();
                    hits.push(Hit {
                        fingerprints: encrypter
                            .keys()
                            .map(|key| firm_index(key, HIT_LABEL, firm_id, &value))
                            .collect(),
                        kind,
                        cleared: false,
                    });
                }
                if !hits.is_empty() {
                    matched.push(MatchedCandidate {
                        id: candidate.id,
                        source,
                        label: source.label(&candidate),
                        was_sealed: candidate.sealed,
                        name: if source.is_record() {
                            String::new()
                        } else {
                            name.to_owned()
                        },
                        hits,
                    });
                }
            }
            if !has_more {
                break;
            }
        }
    }

    set_statement_deadline(deadline).await?;
    let keys = json!(
        matched
            .iter()
            .flat_map(|candidate| &candidate.hits)
            .flat_map(|hit| &hit.fingerprints)
            .collect::<Vec<_>>()
    );
    let cleared: HashSet<_> = query!(
        "SELECT DISTINCT fingerprint
         FROM conflict_clearances CROSS JOIN LATERAL jsonb_array_elements_text(fingerprints) AS f(fingerprint)
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND fingerprint IN (SELECT jsonb_array_elements_text({keys}::jsonb))"
    )
    .select_as::<(String,)>()
    .await?
    .into_iter()
    .map(|(fingerprint,)| fingerprint)
    .collect();
    for hit in matched.iter_mut().flat_map(|candidate| &mut candidate.hits) {
        hit.cleared = hit.fingerprints.iter().any(|fingerprint| cleared.contains(fingerprint));
    }
    let can_clear = OpportunityPolicy::clear_conflicts(actor, opportunity).await;
    set_statement_deadline(deadline).await?;
    let (mut screening, metadata) =
        disclose_hits(opportunity, actor, matched, &initially_visible, redact_sealed).await?;
    screening.report.similar_names_available = similar_names_available;
    screening.report.can_clear = can_clear && !screening.fingerprints.is_empty();
    screening.report.snapshot = firm_index(
        encrypter.key(),
        SNAPSHOT_LABEL,
        firm_id,
        &format!("{opportunity_id}:{}", screening.fingerprints.join(",")),
    );
    Ok(Some((screening, metadata)))
}

struct Budget {
    candidates: i64,
    documents: usize,
    comparisons: usize,
    matches: usize,
    deadline: Instant,
}

async fn contact_documents(
    firm_id: i64,
    contact_ids: &[i64],
    budget: &mut Budget,
) -> laravel::Result<Option<HashMap<i64, Vec<String>>>> {
    let mut documents = HashMap::<i64, Vec<String>>::new();
    if !contact_ids.is_empty() {
        set_statement_deadline(budget.deadline).await?;
        let limit = budget.documents as i64 + 1;
        let rows = query!(
            "SELECT contact_id, cnpj FROM domicilio_clients
             WHERE firm_id = {firm_id} AND contact_id IN ({...contact_ids}) LIMIT {limit}"
        )
        .select_as::<(i64, String)>()
        .await?;
        if rows.len() > budget.documents {
            return Ok(None);
        }
        budget.documents -= rows.len();
        for (id, digits) in rows {
            documents.entry(id).or_default().push(digits);
        }
    }
    Ok(Some(documents))
}

fn document_indexes(encrypter: &Encrypter, firm_id: i64, documents: Vec<String>) -> HashMap<String, String> {
    let mut indexes = HashMap::new();
    for digits in documents {
        for key in encrypter.keys() {
            indexes.insert(firm_index(key, DOCUMENT_LABEL, firm_id, &digits), digits.clone());
        }
    }
    indexes
}

fn prepare_fuzzy(names: &mut HashMap<String, Option<FuzzyName>>, key: &str, enabled: bool) {
    if enabled && !names.contains_key(key) {
        names.insert(key.to_owned(), FuzzyName::new(key));
    }
}
