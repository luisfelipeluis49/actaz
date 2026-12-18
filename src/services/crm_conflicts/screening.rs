use std::collections::{HashMap, HashSet};
use std::time::Instant;

use laravel::crypt::Encrypter;
use laravel::db::query;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::{LegalCase, User};
use crate::support::blind_index::firm_index;

use super::candidates::{Candidate, Source, candidate_name, candidate_page};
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
    set_statement_deadline(deadline).await?;
    let Some(initially_visible) = visible_cases(actor, opportunity.firm_id).await? else {
        return Ok(None);
    };
    let Some(mut screener) = Screener::prepare(opportunity, deadline).await? else {
        return Ok(None);
    };
    let Some(mut matched) = screener.collect_matches().await? else {
        return Ok(None);
    };
    screener.mark_cleared(&mut matched).await?;
    let can_clear = OpportunityPolicy::clear_conflicts(actor, opportunity).await;
    set_statement_deadline(deadline).await?;
    let (mut screening, metadata) =
        disclose_hits(opportunity, actor, matched, &initially_visible, redact_sealed).await?;
    screener.fill_report(&mut screening, can_clear);
    Ok(Some((screening, metadata)))
}

/// The cases the actor can see up front; `None` when there are too many to screen.
async fn visible_cases(actor: &User, firm_id: i64) -> laravel::Result<Option<HashSet<i64>>> {
    let visible = LegalCase::query()
        .filter(LegalCase::disclosure_visibility(actor.id, firm_id))
        .limit(MAX_VISIBLE_CASES + 1)
        .pluck(LegalCase::id)
        .await?;
    if visible.len() as u64 > MAX_VISIBLE_CASES {
        return Ok(None);
    }
    Ok(Some(visible.into_iter().collect()))
}

/// Everything one screening run reads while comparing the opportunity against the candidates.
struct Screener {
    firm_id: i64,
    opportunity_id: i64,
    contact_id: i64,
    deadline: Instant,
    similar_names_available: bool,
    encrypter: Encrypter,
    parties: Vec<PartyKey>,
    own_key: String,
    own_indexes: HashMap<String, String>,
    fuzzy_names: HashMap<String, Option<FuzzyName>>,
    budget: Budget,
}

/// One name (and document) to compare a candidate against, with the documents the other side holds.
struct Comparison<'a> {
    party_id: i64,
    subject: &'a str,
    document: Option<&'a str>,
    other_documents: &'a HashMap<String, String>,
}

impl<'a> Comparison<'a> {
    fn new(
        party_id: i64,
        subject: &'a str,
        document: Option<&'a str>,
        other_documents: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            party_id,
            subject,
            document,
            other_documents,
        }
    }
}

impl Screener {
    /// Loads the opportunity's parties and own documents; `None` when a limit is already exceeded.
    async fn prepare(opportunity: &Opportunity, deadline: Instant) -> laravel::Result<Option<Self>> {
        let (firm_id, opportunity_id, contact_id) = (opportunity.firm_id, opportunity.id, opportunity.contact_id);
        let similar_names_available =
            query!("SELECT to_regprocedure('crm_conflict_similarity(text,text)') IS NOT NULL")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
        let max_candidates = laravel::config()
            .section::<CrmConflicts>()
            .max_candidates
            .clamp(1, 10_000);
        let Some(parties) = load_parties(firm_id, opportunity_id, max_candidates).await? else {
            return Ok(None);
        };
        let encrypter = Encrypter::from_config(&laravel::config().app)?;
        let own_name = query!("SELECT name FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let mut budget = Budget::new(max_candidates, deadline);
        let Some(own_indexes) = own_indexes(&encrypter, firm_id, contact_id, &mut budget).await? else {
            return Ok(None);
        };
        let own_key = normalize_name(&own_name);
        let fuzzy_names = fuzzy_prepared(&own_key, &parties, similar_names_available);
        Ok(Some(Self {
            firm_id,
            opportunity_id,
            contact_id,
            deadline,
            similar_names_available,
            encrypter,
            parties,
            own_key,
            own_indexes,
            fuzzy_names,
            budget,
        }))
    }

    /// Compares every candidate source; `None` when a limit or the deadline was hit.
    async fn collect_matches(&mut self) -> laravel::Result<Option<Vec<MatchedCandidate>>> {
        let mut matched = Vec::new();
        for source in Source::ALL {
            if self.parties.is_empty() && !source.is_opponent() {
                continue;
            }
            if !self.scan_source(source, &mut matched).await? {
                return Ok(None);
            }
        }
        Ok(Some(matched))
    }

    /// Pages through one source; `false` when a limit or the deadline was hit.
    async fn scan_source(&mut self, source: Source, matched: &mut Vec<MatchedCandidate>) -> laravel::Result<bool> {
        let mut cursor = 0;
        loop {
            if Instant::now() >= self.deadline {
                return Ok(false);
            }
            set_statement_deadline(self.deadline).await?;
            let limit = PAGE_SIZE.min(self.budget.candidates + 1);
            let page = candidate_page(source, self.firm_id, self.contact_id, cursor, limit).await?;
            self.budget.candidates -= page.len() as i64;
            if self.budget.candidates < 0 {
                return Ok(false);
            }
            let has_more = page.len() as i64 >= limit;
            let Some(documents) = self.page_documents(&page).await? else {
                return Ok(false);
            };
            for candidate in page {
                cursor = candidate.id;
                if !self.compare_candidate(source, &candidate, &documents, matched) {
                    return Ok(false);
                }
            }
            if !has_more {
                return Ok(true);
            }
        }
    }

    async fn page_documents(
        &mut self,
        page: &[Candidate],
    ) -> laravel::Result<Option<HashMap<i64, HashMap<String, String>>>> {
        let contact_ids: Vec<_> = page.iter().filter_map(|candidate| candidate.contact_id).collect();
        let Some(documents) = contact_documents(self.firm_id, &contact_ids, &mut self.budget).await? else {
            return Ok(None);
        };
        Ok(Some(
            documents
                .into_iter()
                .map(|(id, digits)| (id, document_indexes(&self.encrypter, self.firm_id, digits)))
                .collect(),
        ))
    }

    /// Records the candidate when any comparison matched; `false` when a limit or the deadline was hit.
    fn compare_candidate(
        &mut self,
        source: Source,
        candidate: &Candidate,
        documents: &HashMap<i64, HashMap<String, String>>,
        matched: &mut Vec<MatchedCandidate>,
    ) -> bool {
        let name = candidate_name(source, candidate).unwrap_or_default();
        let key = candidate.name_key.clone().unwrap_or_else(|| normalize_name(name));
        prepare_fuzzy(&mut self.fuzzy_names, &key, self.similar_names_available);
        let no_indexes = HashMap::new();
        let indexes = candidate
            .contact_id
            .and_then(|id| documents.get(&id))
            .unwrap_or(&no_indexes);
        let Some(hits) = self.compare_parties(source, candidate, &key, indexes) else {
            return false;
        };
        if !hits.is_empty() {
            matched.push(MatchedCandidate {
                id: candidate.id,
                source,
                label: source.label(candidate),
                was_sealed: candidate.sealed,
                name: if source.is_record() {
                    String::new()
                } else {
                    name.to_owned()
                },
                hits,
            });
        }
        true
    }

    /// Compares the candidate against the opportunity's parties (or, for an opponent source, the own contact).
    fn compare_parties(
        &mut self,
        source: Source,
        candidate: &Candidate,
        key: &str,
        indexes: &HashMap<String, String>,
    ) -> Option<Vec<Hit>> {
        let forward: &[PartyKey] = if source.is_opponent() { &[] } else { &self.parties };
        let own = (source.is_opponent())
            .then(|| Comparison::new(0, &self.own_key, candidate.document_index.as_deref(), &self.own_indexes));
        let comparisons = forward
            .iter()
            .map(|party| Comparison::new(party.id, &party.name_key, party.document_index.as_deref(), indexes))
            .chain(own);
        let mut hits = Vec::new();
        for comparison in comparisons {
            if !self.budget.spend_comparison() {
                return None;
            }
            let Some((kind, value_index)) = self.match_kind(source, candidate, key, &comparison) else {
                continue;
            };
            if !self.budget.spend_match() {
                return None;
            }
            hits.push(self.new_hit(source, candidate, key, &comparison, (kind, value_index)));
        }
        Some(hits)
    }

    /// The kind of match between `subject` and the candidate, plus the document index that is part of the hit value.
    fn match_kind<'a>(
        &self,
        source: Source,
        candidate: &'a Candidate,
        key: &str,
        comparison: &Comparison<'a>,
    ) -> Option<(MatchKind, Option<&'a str>)> {
        let Comparison {
            subject,
            document,
            other_documents,
            ..
        } = *comparison;
        let matching_document = document.and_then(|index| other_documents.get(index));
        let matched_index = if matches!(source, Source::FormerLead | Source::FormerClient) {
            candidate.document_index.as_deref()
        } else {
            matching_document.and(document)
        };
        let kind = exact_match(subject, document, key, matched_index).or_else(|| {
            let left = self.fuzzy_names.get(subject)?.as_ref()?;
            let right = self.fuzzy_names.get(key)?.as_ref()?;
            left.is_similar(right).then_some(MatchKind::SimilarName)
        })?;
        let value_index = if source.is_record() {
            matched_index
        } else {
            matching_document.map(String::as_str)
        };
        Some((kind, value_index))
    }

    fn new_hit(
        &self,
        source: Source,
        candidate: &Candidate,
        key: &str,
        comparison: &Comparison<'_>,
        (kind, value_index): (MatchKind, Option<&str>),
    ) -> Hit {
        let value = json!([
            self.opportunity_id,
            comparison.party_id,
            source.label(candidate),
            candidate.id,
            kind,
            comparison.subject,
            key,
            value_index
        ])
        .to_string();
        let fingerprints = self
            .encrypter
            .keys()
            .map(|key| firm_index(key, HIT_LABEL, self.firm_id, &value));
        Hit {
            fingerprints: fingerprints.collect(),
            kind,
            cleared: false,
        }
    }

    /// Marks the hits an earlier clearance already covers.
    async fn mark_cleared(&self, matched: &mut [MatchedCandidate]) -> laravel::Result<()> {
        set_statement_deadline(self.deadline).await?;
        let (firm_id, opportunity_id) = (self.firm_id, self.opportunity_id);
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
        Ok(())
    }

    fn fill_report(&self, screening: &mut Screening, can_clear: bool) {
        screening.report.similar_names_available = self.similar_names_available;
        screening.report.can_clear = can_clear && !screening.fingerprints.is_empty();
        screening.report.snapshot = firm_index(
            self.encrypter.key(),
            SNAPSHOT_LABEL,
            self.firm_id,
            &format!("{}:{}", self.opportunity_id, screening.fingerprints.join(",")),
        );
    }
}

fn fuzzy_prepared(own_key: &str, parties: &[PartyKey], enabled: bool) -> HashMap<String, Option<FuzzyName>> {
    let mut names = HashMap::new();
    prepare_fuzzy(&mut names, own_key, enabled);
    for party in parties {
        prepare_fuzzy(&mut names, &party.name_key, enabled);
    }
    names
}

async fn own_indexes(
    encrypter: &Encrypter,
    firm_id: i64,
    contact_id: i64,
    budget: &mut Budget,
) -> laravel::Result<Option<HashMap<String, String>>> {
    let Some(mut documents) = contact_documents(firm_id, &[contact_id], budget).await? else {
        return Ok(None);
    };
    Ok(Some(document_indexes(
        encrypter,
        firm_id,
        documents.remove(&contact_id).unwrap_or_default(),
    )))
}

/// The opportunity's opposing parties; `None` when there are more than `max_candidates`.
async fn load_parties(
    firm_id: i64,
    opportunity_id: i64,
    max_candidates: i64,
) -> laravel::Result<Option<Vec<PartyKey>>> {
    let party_limit = max_candidates + 1;
    let parties = query!(
        "SELECT id, name_key, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id LIMIT {party_limit}"
    )
    .select_as::<PartyKey>()
    .await?;
    Ok((parties.len() as i64 <= max_candidates).then_some(parties))
}

impl Budget {
    fn new(candidates: i64, deadline: Instant) -> Self {
        Self {
            candidates,
            documents: MAX_DOCUMENTS,
            comparisons: MAX_COMPARISONS,
            matches: MAX_MATCHES,
            deadline,
        }
    }

    /// Takes one comparison from the budget; `false` when none is left or the deadline passed.
    fn spend_comparison(&mut self) -> bool {
        if self.comparisons == 0 || Instant::now() >= self.deadline {
            return false;
        }
        self.comparisons -= 1;
        true
    }

    /// Takes one match from the budget; `false` when none is left.
    fn spend_match(&mut self) -> bool {
        if self.matches == 0 {
            return false;
        }
        self.matches -= 1;
        true
    }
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
