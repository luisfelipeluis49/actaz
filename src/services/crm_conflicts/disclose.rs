use std::collections::{HashMap, HashSet};

use laravel::db;
use serde_json::json;

use crate::models::opportunity::OpportunityPolicy;
use crate::models::profile::FirmUserPolicy;
use crate::models::{ContactPolicy, LegalCase, User};

use super::candidates::Source;
use super::places::Places;
use super::subject::Subject;
use super::{Hit, MatchedCandidate, Report, Screening, VisibleHit, normalize_name};

pub async fn disclose_hits(
    subject: Subject<'_>,
    actor: &User,
    matched: Vec<MatchedCandidate>,
    initially_visible: &HashSet<i64>,
    redact_sealed: bool,
) -> laravel::Result<(Screening, serde_json::Value)> {
    let firm_id = subject.firm_id();
    let current = current_case_state(firm_id, actor, &matched).await?;
    let access = CrmAccess::of(actor, firm_id).await;
    let viewed: Vec<_> = matched
        .into_iter()
        .map(|candidate| {
            let view = if candidate.source.is_case() {
                let state = current.get(&candidate.id).copied().unwrap_or((true, false));
                case_view(&candidate, state, initially_visible, redact_sealed)
            } else {
                access.view(candidate.source)
            };
            (candidate, view)
        })
        .collect();
    let shown = |wanted: fn(Source) -> bool| {
        let visible = viewed
            .iter()
            .filter(|(candidate, view)| !view.hidden && wanted(candidate.source));
        visible.map(|(candidate, _)| candidate.id).collect::<Vec<_>>()
    };
    let is_lead_opponent = |source| source == Source::LeadOpponent;
    let places = Places::load(firm_id, shown(Source::is_case), shown(is_lead_opponent)).await?;
    let mut disclosure = Disclosure::new(places, access.records);
    for (mut candidate, view) in viewed {
        for hit in std::mem::take(&mut candidate.hits) {
            disclosure.add_hit(&candidate, view, hit);
        }
    }
    Ok(disclosure.finish())
}

/// A case is shown to who may see it now and could see it when the check began. Everybody else learns only that a
/// restricted case exists: `LegalCase::visible_to` decides this for sealed and for confidential cases.
fn case_view(
    candidate: &MatchedCandidate,
    (sealed, visible): (bool, bool),
    initially_visible: &HashSet<i64>,
    redact_sealed: bool,
) -> View {
    let seal_changed = sealed != candidate.was_sealed;
    let may_view = visible && initially_visible.contains(&candidate.id) && !seal_changed;
    let sealed = sealed || candidate.was_sealed;
    let withheld = may_view && sealed && redact_sealed;
    View {
        sealed,
        hidden: !may_view || withheld,
        withheld,
    }
}

/// What the actor may read in the CRM. Who checks an opportunity may read all of it; who saves a case may not.
struct CrmAccess {
    contacts: bool,
    triage: bool,
    records: bool,
}

impl CrmAccess {
    async fn of(actor: &User, firm_id: i64) -> Self {
        Self {
            contacts: ContactPolicy::view_any(actor, firm_id).await,
            triage: OpportunityPolicy::manage_conflicts(actor, firm_id).await,
            records: FirmUserPolicy::view_crm_conflict_records(actor, firm_id).await,
        }
    }

    fn view(&self, source: Source) -> View {
        let may_view = if source == Source::Contact {
            self.contacts
        } else {
            self.triage
        };
        View {
            sealed: false,
            hidden: !may_view,
            withheld: false,
        }
    }
}

/// The current `(sealed, visible)` state of every matched case. The rows stay locked through serialization, without
/// waiting on a case writer that may need the contact lock.
async fn current_case_state(
    firm_id: i64,
    actor: &User,
    matched: &[MatchedCandidate],
) -> laravel::Result<HashMap<i64, (bool, bool)>> {
    let case_ids: HashSet<_> = matched
        .iter()
        .filter(|candidate| candidate.source.is_case())
        .map(|candidate| candidate.id)
        .collect();
    let disclosure_query = db::table("legal_cases")
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.is_in(case_ids.into_iter().collect::<Vec<_>>()))
        .select((
            LegalCase::id,
            LegalCase::is_sealed,
            db::expr(LegalCase::disclosure_visibility(actor.id, firm_id)).alias("visible"),
        ));
    // Hold the seal state through serialization without waiting on a case writer that may need the contact lock.
    Ok(disclosure_query
        .shared_lock()
        .no_wait()
        .get::<(i64, bool, Option<bool>)>()
        .await?
        .into_iter()
        // NULL for a restricted case without a responsible lawyer: nobody was let in by that rule.
        .map(|(id, sealed, visible)| (id, (sealed, visible == Some(true))))
        .collect())
}

/// How one matched candidate is shown: whether its case is sealed, and whether this actor learns nothing about it.
#[derive(Clone, Copy)]
struct View {
    sealed: bool,
    hidden: bool,
    /// Hidden only here, in the refusal of a win: the check itself shows it to this actor.
    withheld: bool,
}

/// What the disclosure collects while it walks the hits: the visible rows, the restricted ones and the audit counts.
struct Disclosure {
    places: Places,
    may_open_records: bool,
    visible_hits: Vec<VisibleHit>,
    people: HashMap<String, usize>,
    restricted_case: Option<bool>,
    withheld_case: Option<bool>,
    restricted_crm: Option<bool>,
    sealed_unresolved: Option<bool>,
    audit_hits: usize,
    audit_unresolved: usize,
    sealed_disclosures: HashSet<i64>,
    fingerprints: Vec<String>,
}

fn add_unresolved(bucket: &mut Option<bool>, hit: &Hit) {
    *bucket = Some(bucket.unwrap_or(false) || !hit.cleared);
}

impl Disclosure {
    fn new(places: Places, may_open_records: bool) -> Self {
        Self {
            places,
            may_open_records,
            visible_hits: Vec::new(),
            people: HashMap::new(),
            restricted_case: None,
            withheld_case: None,
            restricted_crm: None,
            sealed_unresolved: None,
            audit_hits: 0,
            audit_unresolved: 0,
            sealed_disclosures: HashSet::new(),
            fingerprints: Vec::new(),
        }
    }

    fn add_hit(&mut self, candidate: &MatchedCandidate, view: View, hit: Hit) {
        if view.sealed {
            add_unresolved(&mut self.sealed_unresolved, &hit);
        } else {
            self.audit_hits += 1;
            self.audit_unresolved += usize::from(!hit.cleared);
        }
        if view.hidden {
            let bucket = if view.withheld {
                &mut self.withheld_case
            } else if candidate.source.is_case() {
                &mut self.restricted_case
            } else {
                &mut self.restricted_crm
            };
            return add_unresolved(bucket, &hit);
        }
        if view.sealed {
            self.sealed_disclosures.insert(candidate.id);
        }
        if !hit.cleared {
            self.fingerprints.push(hit.fingerprints[0].clone());
        }
        let row = self.row(candidate, &hit);
        self.visible_hits.push(row);
    }

    fn row(&mut self, candidate: &MatchedCandidate, hit: &Hit) -> VisibleHit {
        let group = self.group_of(candidate);
        let is_case = candidate.source.is_case();
        let text = self.places.case(candidate.id).filter(|_| is_case);
        let lead = self
            .places
            .lead(candidate.id)
            .filter(|_| candidate.source == Source::LeadOpponent);
        let contact_id = (candidate.source == Source::Contact).then_some(candidate.id);
        VisibleHit {
            kind: Some(hit.kind),
            side: Some(hit.side),
            source: candidate.label,
            name: candidate.name.clone(),
            group,
            case_id: is_case.then_some(candidate.id),
            title: text.and_then(|text| text.title.clone()),
            number: text.and_then(|text| text.number.clone()),
            contact_id: contact_id.or(lead.map(|(id, _)| *id)),
            contact_name: lead.map(|(_, name)| name.clone()),
            record_id: (candidate.source.is_record() && self.may_open_records).then_some(candidate.id),
            cleared: hit.cleared,
        }
    }

    /// The same number for all hits of one person. Two contacts stay two people, also when their names are equal; people
    /// without a contact are one person when their names are.
    fn group_of(&mut self, candidate: &MatchedCandidate) -> usize {
        let person = match candidate.contact_id {
            Some(id) => format!("contact:{id}"),
            None if candidate.source.is_record() => format!("record:{}", candidate.id),
            None => format!("name:{}", normalize_name(&candidate.name)),
        };
        self.group_number(person)
    }

    fn group_number(&mut self, person: String) -> usize {
        let next = self.people.len();
        *self.people.entry(person).or_insert(next)
    }

    fn add_restricted_rows(&mut self) {
        for (bucket, source, name) in [
            (
                self.restricted_case,
                "restricted_case",
                "Possível conflito com processo restrito",
            ),
            (
                self.withheld_case,
                "withheld_case",
                "Possível conflito com processo sigiloso",
            ),
            (
                self.restricted_crm,
                "restricted_crm",
                "Possível conflito com atendimento restrito",
            ),
        ] {
            let Some(unresolved) = bucket else { continue };
            let group = self.group_number(source.to_owned());
            self.visible_hits.push(VisibleHit {
                source,
                name: name.to_owned(),
                group,
                cleared: !unresolved,
                ..VisibleHit::default()
            });
        }
    }

    fn finish(mut self) -> (Screening, serde_json::Value) {
        self.add_restricted_rows();
        if let Some(unresolved) = self.sealed_unresolved {
            self.audit_hits += 1;
            self.audit_unresolved += usize::from(unresolved);
        }
        self.fingerprints.sort_unstable();
        let metadata = json!({"hits": self.audit_hits, "unresolved": self.audit_unresolved});
        let report = Report {
            unresolved: self.visible_hits.iter().any(|hit| !hit.cleared),
            hits: self.visible_hits,
            snapshot: String::new(),
            similar_names_available: false,
            can_clear: false,
            message: None,
            unreadable_record: false,
            unnamed_party: false,
            sealed_disclosures: self.sealed_disclosures,
        };
        (
            Screening {
                report,
                fingerprints: self.fingerprints,
            },
            metadata,
        )
    }
}
