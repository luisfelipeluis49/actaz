use std::collections::{BTreeSet, HashSet};
use std::time::Instant;

use laravel::crypt::Encrypter;
use laravel::db::query;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::{LegalCase, User};
use crate::support::blind_index::firm_index;

use super::budget::{Budget, set_statement_deadline};
use super::candidates::{Candidate, Names, Own, Source, candidate_names, candidate_page};
use super::disclose::disclose_hits;
use super::documents::{DocumentIndexes, Documents};
use super::frequent::{Marks, Silenced};
use super::matching::{MatchKind, Name, exact_match};
use super::party_names::person_names;
use super::party_words::is_distinctive;
use super::subject::{Party, Subject};
use marked::{OwnDocument, PartyMarks, Verdict, own_party, verdict};

mod marked;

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
    let report = &mut screening.report;
    screener
        .add_notes(report, actor, &initially_visible, redact_sealed)
        .await?;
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
    parties: Vec<OwnParty>,
    contact: Option<OwnContact>,
    /// Of the contact, and of the candidates when an opposing party has a document to compare.
    documents: Documents,
    marks: Marks,
    /// The cases that a mark left without a warning.
    silenced: Vec<Silenced>,
    unreadable_record: bool,
    unnamed_party: bool,
    budget: Budget,
}

/// An opposing party of the subject.
struct OwnParty {
    id: i64,
    /// As the subject writes it.
    text: String,
    names: Vec<Name>,
    document: OwnDocument,
    document_index: Option<String>,
    /// What stays of the party beside the marked names, when it holds one.
    marked: Option<PartyMarks>,
}

/// The contact of the subject: their name and documents are compared with everybody on the other side of a matter.
struct OwnContact {
    names: Vec<Name>,
    indexes: DocumentIndexes,
}

/// One side of the subject to compare with a candidate, with the documents the other side holds.
struct Comparison<'a> {
    party_id: i64,
    /// `None` for the contact.
    party: Option<&'a OwnParty>,
    side: Side,
    names: &'a [Name],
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
        let max_rows = laravel::config().section::<CrmConflicts>().max_rows.max(1);
        let Some(parties) = subject.parties(max_rows).await? else {
            return Ok(None);
        };
        let unnamed_party = subject.has_unnamed_party() || parties.iter().any(Party::is_unknown);
        let encrypter = Encrypter::from_config(&laravel::config().app)?;
        let marks = Marks::load(&encrypter, subject.firm_id()).await?;
        let parties = parties
            .into_iter()
            .map(|party| own_party(party, &marks, similar_names_available));
        let mut screener = Self {
            subject,
            similar_names_available,
            encrypter,
            parties: parties.collect(),
            contact: None,
            documents: Documents::default(),
            marks,
            silenced: Vec::new(),
            unreadable_record: subject.has_unreadable_party(),
            unnamed_party,
            budget: Budget::new(max_rows, deadline),
        };
        Ok(screener.load_contact().await?.then_some(screener))
    }

    /// The contact of the subject, when it has one; `false` when a limit is exceeded.
    async fn load_contact(&mut self) -> laravel::Result<bool> {
        let (firm_id, Some(contact_id)) = (self.subject.firm_id(), self.subject.contact_id()) else {
            return Ok(true);
        };
        let name = query!("SELECT name FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !self.load_documents([contact_id].into_iter()).await? {
            return Ok(false);
        }
        self.contact = Some(OwnContact {
            names: names_of(person_names(normalize_name(&name)), self.similar_names_available),
            indexes: self.documents.of(Some(contact_id)).cloned().unwrap_or_default(),
        });
        Ok(true)
    }

    async fn load_documents(&mut self, contact_ids: impl Iterator<Item = i64>) -> laravel::Result<bool> {
        let firm_id = self.subject.firm_id();
        self.documents
            .load(&self.encrypter, firm_id, contact_ids, &mut self.budget)
            .await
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
        let has_party_document = self.parties.iter().any(|party| party.document_index.is_some());
        let needs_documents = has_party_document && source.compares_parties();
        let mut rows_left = self.budget.max_rows;
        loop {
            if Instant::now() >= self.budget.deadline {
                return Ok(false);
            }
            set_statement_deadline(self.budget.deadline).await?;
            let limit = PAGE_SIZE.min(rows_left + 1);
            let page = candidate_page(source, firm_id, own, cursor, limit).await?;
            rows_left -= page.len() as i64;
            if rows_left < 0 {
                return Ok(false);
            }
            let contact_ids = page.iter().filter_map(|candidate| candidate.contact_id);
            if needs_documents && !self.load_documents(contact_ids).await? {
                return Ok(false);
            }
            let has_more = page.len() as i64 >= limit;
            for candidate in page {
                cursor = candidate.id;
                if !self.compare_candidate(source, &candidate, matched) {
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
        matched: &mut Vec<MatchedCandidate>,
    ) -> bool {
        let Names {
            shown,
            keys,
            is_unreadable,
        } = candidate_names(source, candidate);
        self.unreadable_record |= is_unreadable;
        let names = names_of(keys, self.similar_names_available);
        let Some((hits, silent)) = self.compare_sides(source, candidate, shown.as_deref(), &names) else {
            return false;
        };
        if !hits.is_empty() {
            matched.push(MatchedCandidate {
                id: candidate.id,
                contact_id: candidate.contact_id,
                source,
                label: source.label(candidate),
                was_sealed: candidate.sealed,
                name: shown.filter(|_| !source.is_record()).unwrap_or_default(),
                hits,
            });
        } else if !silent.is_empty() {
            self.silenced.push(Silenced {
                case_id: candidate.id,
                sealed: candidate.sealed,
                marks: silent,
            });
        }
        true
    }

    /// Compares the candidate with the opposing parties and with the contact, whichever its source is compared with: the
    /// matches, and the marks that left some out. `None` when a limit or the deadline was hit.
    fn compare_sides(
        &mut self,
        source: Source,
        candidate: &Candidate,
        text: Option<&str>,
        others: &[Name],
    ) -> Option<(Vec<Hit>, BTreeSet<i64>)> {
        let no_indexes = DocumentIndexes::new();
        let indexes = self.documents.of(candidate.contact_id).unwrap_or(&no_indexes);
        let comparisons = comparisons(source, candidate, &self.parties, self.contact.as_ref(), indexes);
        let (mut hits, mut silent) = (Vec::new(), BTreeSet::new());
        for comparison in comparisons {
            if !self.budget.spend_comparisons(comparison.names.len() * others.len()) {
                return None;
            }
            let Some(found) = find_match(source, candidate, others, &comparison) else {
                continue;
            };
            let similar = self.similar_names_available;
            let (kind, offers) = match verdict(&self.marks, source, comparison.party, text, others, found.kind, similar)
            {
                Verdict::Shown(kind, offers) => (kind, offers),
                Verdict::Silent(marks) => {
                    silent.extend(marks);
                    continue;
                }
            };
            if !self.budget.spend_match() {
                return None;
            }
            // The fingerprint stays that of the first match, so a mark never undoes a clearance.
            let hit = self.new_hit(source, candidate, &comparison, &found);
            hits.push(Hit { kind, offers, ..hit });
        }
        Some((hits, silent))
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
            offers: Vec::new(),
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
        screening.report.unreadable_record = self.unreadable_record || self.documents.is_unreadable;
        screening.report.unreadable_party = self.subject.has_unreadable_party();
        screening.report.unnamed_party = self.unnamed_party;
        screening.report.can_clear = can_clear && !screening.fingerprints.is_empty();
        if !can_clear {
            screening.report.forget_offers();
        }
        screening.report.snapshot = firm_index(
            self.encrypter.key(),
            SNAPSHOT_LABEL,
            self.subject.firm_id(),
            &format!("{}:{}", self.subject.snapshot_scope(), screening.fingerprints.join(",")),
        );
    }
}

/// Each opposing party and the contact of the subject, whichever the source is compared with.
fn comparisons<'a>(
    source: Source,
    candidate: &'a Candidate,
    parties: &'a [OwnParty],
    contact: Option<&'a OwnContact>,
    indexes: &'a DocumentIndexes,
) -> impl Iterator<Item = Comparison<'a>> {
    let parties: &[OwnParty] = if source.compares_parties() { parties } else { &[] };
    let parties = parties.iter().map(move |party| Comparison {
        party_id: party.id,
        party: Some(party),
        side: Side::OpposingParty,
        names: &party.names,
        document: party.document_index.as_deref(),
        other_documents: indexes,
    });
    let contact = contact.filter(|_| source.compares_contact());
    parties.chain(contact.map(|contact| Comparison {
        party_id: 0,
        party: None,
        side: Side::Contact,
        names: &contact.names,
        document: candidate.document_index.as_deref(),
        other_documents: &contact.indexes,
    }))
}

/// The whole text comes first. A part of it that only holds common words is compared with equal names only.
/// Somebody without a name keeps an empty one, which equals no other: their document is compared with it.
fn names_of(mut keys: Vec<String>, with_similar: bool) -> Vec<Name> {
    if keys.is_empty() {
        keys.push(String::new());
    }
    let names = keys.into_iter().enumerate().map(|(index, key)| {
        let is_searched = with_similar && (index == 0 || is_distinctive(&key));
        Name::new(key, is_searched)
    });
    names.collect()
}

/// The strongest match of the pair: the document, then an equal name, then a similar one.
fn find_match<'m>(
    source: Source,
    candidate: &'m Candidate,
    others: &'m [Name],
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
        let names = comparison.names.iter();
        names.flat_map(|name| others.iter().map(move |other| (name, other)))
    };
    let exact = pairs().find_map(|(name, other)| {
        exact_match(&name.key, document, &other.key, matched_index).map(|kind| (kind, name, other))
    });
    let (kind, name, other) = exact.or_else(|| {
        let mut similar = pairs().filter(|(name, other)| name.is_similar(other));
        similar
            .next()
            .map(|(name, other)| (MatchKind::SimilarName, name, other))
    })?;
    let value_index = if source.is_record() {
        matched_index
    } else {
        matching_document.map(String::as_str)
    };
    Some(Match {
        kind,
        name: &name.key,
        other_name: &other.key,
        value_index,
    })
}
