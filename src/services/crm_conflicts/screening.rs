use std::collections::{HashMap, HashSet};
use std::time::Instant;

use laravel::crypt::Encrypter;
use laravel::db::query;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::{LegalCase, User};
use crate::support::blind_index::firm_index;

use super::budget::{Budget, set_statement_deadline};
use super::candidates::{Candidate, Own, Source, candidate_keys, candidate_name, candidate_page};
use super::disclose::disclose_hits;
use super::documents::{DocumentIndexes, contact_indexes};
use super::matching::{FuzzyName, MatchKind, exact_match};
use super::subject::{Party, Subject};
use super::{
    HIT_LABEL, Hit, MAX_VISIBLE_CASES, MatchedCandidate, PAGE_SIZE, SNAPSHOT_LABEL, Screening, Side, normalize_name,
};

pub(super) async fn run_screening(
    subject: Subject<'_>,
    actor: &User,
    redact_sealed: bool,
    deadline: Instant,
) -> laravel::Result<Option<(Screening, serde_json::Value)>> {
    set_statement_deadline(deadline).await?;
    let Some(initially_visible) = visible_cases(actor, subject.firm_id()).await? else {
        return Ok(None);
    };
    let Some(mut screener) = Screener::prepare(subject, deadline).await? else {
        return Ok(None);
    };
    let Some(mut matched) = screener.collect_matches().await? else {
        return Ok(None);
    };
    screener.mark_cleared(&mut matched).await?;
    let can_clear = subject.can_clear(actor).await;
    set_statement_deadline(deadline).await?;
    let (mut screening, metadata) = disclose_hits(subject, actor, matched, &initially_visible, redact_sealed).await?;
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

/// Everything one screening run reads while it compares the subject with the candidates.
struct Screener<'a> {
    subject: Subject<'a>,
    similar_names_available: bool,
    encrypter: Encrypter,
    parties: Vec<Party>,
    contact: Option<OwnContact>,
    fuzzy_names: HashMap<String, Option<FuzzyName>>,
    budget: Budget,
}

/// The contact of the subject: their name and documents are compared with everybody on the other side of a matter.
struct OwnContact {
    name_keys: Vec<String>,
    indexes: DocumentIndexes,
}

/// One side of the subject to compare with a candidate, with the documents the other side holds.
struct Comparison<'a> {
    party_id: i64,
    side: Side,
    names: &'a [String],
    document: Option<&'a str>,
    other_documents: &'a DocumentIndexes,
}

/// How a pair matched: the names that did it, and the document that is part of the fingerprint.
struct Match<'a> {
    kind: MatchKind,
    name: &'a str,
    other_name: &'a str,
    value_index: Option<&'a str>,
}

impl<'a> Screener<'a> {
    /// Loads the parties and the contact of the subject; `None` when a limit is already exceeded.
    async fn prepare(subject: Subject<'a>, deadline: Instant) -> laravel::Result<Option<Self>> {
        let similar_names_available =
            query!("SELECT to_regprocedure('crm_conflict_similarity(text,text)') IS NOT NULL")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
        let max_candidates = laravel::config()
            .section::<CrmConflicts>()
            .max_candidates
            .clamp(1, 10_000);
        let Some(parties) = subject.parties(max_candidates).await? else {
            return Ok(None);
        };
        let encrypter = Encrypter::from_config(&laravel::config().app)?;
        let mut budget = Budget::new(max_candidates, deadline);
        let Some(contact) = own_contact(&encrypter, subject, &mut budget).await? else {
            return Ok(None);
        };
        let mut screener = Self {
            subject,
            similar_names_available,
            encrypter,
            parties: Vec::new(),
            contact: None,
            fuzzy_names: HashMap::new(),
            budget,
        };
        let own_names = contact.iter().flat_map(|contact| &contact.name_keys);
        let names = own_names.chain(parties.iter().flat_map(|party| &party.name_keys));
        screener.prepare_fuzzy(names);
        screener.parties = parties;
        screener.contact = contact;
        Ok(Some(screener))
    }

    fn prepare_fuzzy<'n>(&mut self, keys: impl IntoIterator<Item = &'n String>) {
        if !self.similar_names_available {
            return;
        }
        for key in keys {
            if !self.fuzzy_names.contains_key(key) {
                self.fuzzy_names.insert(key.clone(), FuzzyName::new(key));
            }
        }
    }

    /// Whether the subject has anybody to compare with this source.
    fn compares(&self, source: Source) -> bool {
        (source.compares_parties() && !self.parties.is_empty()) || (source.compares_contact() && self.contact.is_some())
    }

    /// Compares every candidate source; `None` when a limit or the deadline was hit.
    async fn collect_matches(&mut self) -> laravel::Result<Option<Vec<MatchedCandidate>>> {
        let mut matched = Vec::new();
        for source in Source::ALL {
            if self.compares(source) && !self.scan_source(source, &mut matched).await? {
                return Ok(None);
            }
        }
        Ok(Some(matched))
    }

    /// Pages through one source; `false` when a limit or the deadline was hit.
    async fn scan_source(&mut self, source: Source, matched: &mut Vec<MatchedCandidate>) -> laravel::Result<bool> {
        let (firm_id, mut cursor) = (self.subject.firm_id(), 0);
        let own = Own {
            contact_id: self.subject.contact_id(),
            case_id: self.subject.case_id(),
        };
        loop {
            if Instant::now() >= self.budget.deadline {
                return Ok(false);
            }
            set_statement_deadline(self.budget.deadline).await?;
            let limit = PAGE_SIZE.min(self.budget.candidates + 1);
            let page = candidate_page(source, firm_id, own, cursor, limit).await?;
            self.budget.candidates -= page.len() as i64;
            if self.budget.candidates < 0 {
                return Ok(false);
            }
            let has_more = page.len() as i64 >= limit;
            let contact_ids: Vec<_> = page.iter().filter_map(|candidate| candidate.contact_id).collect();
            let Some(documents) = contact_indexes(&self.encrypter, firm_id, &contact_ids, &mut self.budget).await?
            else {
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

    /// Records the candidate when any comparison matched; `false` when a limit or the deadline was hit.
    fn compare_candidate(
        &mut self,
        source: Source,
        candidate: &Candidate,
        documents: &HashMap<i64, DocumentIndexes>,
        matched: &mut Vec<MatchedCandidate>,
    ) -> bool {
        let keys = candidate_keys(source, candidate);
        self.prepare_fuzzy(&keys);
        let no_indexes = DocumentIndexes::new();
        let indexes = candidate
            .contact_id
            .and_then(|id| documents.get(&id))
            .unwrap_or(&no_indexes);
        let Some(hits) = self.compare_sides(source, candidate, &keys, indexes) else {
            return false;
        };
        if !hits.is_empty() {
            let name = candidate_name(source, candidate).filter(|_| !source.is_record());
            matched.push(MatchedCandidate {
                id: candidate.id,
                contact_id: candidate.contact_id,
                source,
                label: source.label(candidate),
                was_sealed: candidate.sealed,
                name: name.unwrap_or_default().to_owned(),
                hits,
            });
        }
        true
    }

    /// Compares the candidate with the opposing parties and with the contact, whichever its source is compared with.
    fn compare_sides(
        &mut self,
        source: Source,
        candidate: &Candidate,
        keys: &[String],
        indexes: &DocumentIndexes,
    ) -> Option<Vec<Hit>> {
        let parties: &[Party] = if source.compares_parties() { &self.parties } else { &[] };
        let contact = self.contact.as_ref().filter(|_| source.compares_contact());
        let comparisons = parties
            .iter()
            .map(|party| Comparison {
                party_id: party.id,
                side: Side::OpposingParty,
                names: &party.name_keys,
                document: party.document_index.as_deref(),
                other_documents: indexes,
            })
            .chain(contact.map(|contact| Comparison {
                party_id: 0,
                side: Side::Contact,
                names: &contact.name_keys,
                document: candidate.document_index.as_deref(),
                other_documents: &contact.indexes,
            }));
        let mut hits = Vec::new();
        for comparison in comparisons {
            if !self.budget.spend_comparisons(comparison.names.len() * keys.len()) {
                return None;
            }
            let Some(found) = self.find_match(source, candidate, keys, &comparison) else {
                continue;
            };
            if !self.budget.spend_match() {
                return None;
            }
            hits.push(self.new_hit(source, candidate, &comparison, &found));
        }
        Some(hits)
    }

    /// The strongest match of the pair: the document, then an equal name, then a similar one.
    fn find_match<'m>(
        &self,
        source: Source,
        candidate: &'m Candidate,
        keys: &'m [String],
        comparison: &Comparison<'m>,
    ) -> Option<Match<'m>> {
        let document = comparison.document;
        let matching_document = document.and_then(|index| comparison.other_documents.get(index));
        let matched_index = if matches!(source, Source::FormerLead | Source::FormerClient) {
            candidate.document_index.as_deref()
        } else {
            matching_document.and(document)
        };
        let pairs = || {
            comparison
                .names
                .iter()
                .flat_map(|name| keys.iter().map(move |key| (name, key)))
        };
        let exact = pairs()
            .find_map(|(name, key)| exact_match(name, document, key, matched_index).map(|kind| (kind, name, key)));
        let (kind, name, other_name) = exact.or_else(|| {
            let mut similar = pairs().filter(|(name, key)| self.is_similar(name, key));
            similar.next().map(|(name, key)| (MatchKind::SimilarName, name, key))
        })?;
        let value_index = if source.is_record() {
            matched_index
        } else {
            matching_document.map(String::as_str)
        };
        Some(Match {
            kind,
            name,
            other_name,
            value_index,
        })
    }

    fn is_similar(&self, name: &str, other: &str) -> bool {
        let fuzzy = |key| self.fuzzy_names.get(key).and_then(Option::as_ref);
        fuzzy(name)
            .zip(fuzzy(other))
            .is_some_and(|(left, right)| left.is_similar(right))
    }

    fn new_hit(&self, source: Source, candidate: &Candidate, comparison: &Comparison<'_>, found: &Match<'_>) -> Hit {
        let value = json!([
            self.subject.fingerprint_scope(),
            comparison.party_id,
            source.label(candidate),
            candidate.id,
            found.kind,
            found.name,
            found.other_name,
            found.value_index
        ])
        .to_string();
        let fingerprints = self
            .encrypter
            .keys()
            .map(|key| firm_index(key, HIT_LABEL, self.subject.firm_id(), &value));
        Hit {
            fingerprints: fingerprints.collect(),
            kind: found.kind,
            side: comparison.side,
            cleared: false,
        }
    }

    /// Marks the hits an earlier clearance already covers.
    async fn mark_cleared(&self, matched: &mut [MatchedCandidate]) -> laravel::Result<()> {
        set_statement_deadline(self.budget.deadline).await?;
        let firm_id = self.subject.firm_id();
        let (opportunity_id, case_id) = (self.subject.opportunity_id(), self.subject.case_id());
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
         WHERE firm_id = {firm_id} AND (opportunity_id = {opportunity_id} OR legal_case_id = {case_id})
           AND fingerprint IN (SELECT jsonb_array_elements_text({keys}::jsonb))"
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
            self.subject.firm_id(),
            &format!("{}:{}", self.subject.snapshot_scope(), screening.fingerprints.join(",")),
        );
    }
}

/// The contact of the subject, `Some(None)` when it has none; `None` when a limit is exceeded.
async fn own_contact(
    encrypter: &Encrypter,
    subject: Subject<'_>,
    budget: &mut Budget,
) -> laravel::Result<Option<Option<OwnContact>>> {
    let (firm_id, Some(contact_id)) = (subject.firm_id(), subject.contact_id()) else {
        return Ok(Some(None));
    };
    let name = query!("SELECT name FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let Some(mut indexes) = contact_indexes(encrypter, firm_id, &[contact_id], budget).await? else {
        return Ok(None);
    };
    Ok(Some(Some(OwnContact {
        name_keys: vec![normalize_name(&name)],
        indexes: indexes.remove(&contact_id).unwrap_or_default(),
    })))
}
