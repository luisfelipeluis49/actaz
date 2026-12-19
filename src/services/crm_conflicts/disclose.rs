use std::collections::{HashMap, HashSet};

use laravel::db;
use serde_json::json;

use crate::models::opportunity::Opportunity;
use crate::models::{LegalCase, User};

use super::{Hit, MatchedCandidate, Report, Screening, VisibleHit};

pub(super) async fn disclose_hits(
    opportunity: &Opportunity,
    actor: &User,
    matched: Vec<MatchedCandidate>,
    initially_visible: &HashSet<i64>,
    redact_sealed: bool,
) -> laravel::Result<(Screening, serde_json::Value)> {
    let current = current_case_state(opportunity.firm_id, actor, &matched).await?;
    let mut disclosure = Disclosure::default();
    for mut candidate in matched {
        let (sealed, may_view) = if candidate.source.is_case() {
            current.get(&candidate.id).copied().unwrap_or((true, false))
        } else {
            (false, false)
        };
        let may_view = may_view && initially_visible.contains(&candidate.id);
        let seal_changed = sealed != candidate.was_sealed;
        let sealed = sealed || candidate.was_sealed;
        let hidden = sealed && (redact_sealed || !may_view || seal_changed);
        let view = View {
            sealed,
            hidden,
            may_view,
        };
        for hit in std::mem::take(&mut candidate.hits) {
            disclosure.add_hit(&candidate, view, hit);
        }
    }
    Ok(disclosure.finish())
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
        .get::<(i64, bool, bool)>()
        .await?
        .into_iter()
        .map(|(id, sealed, visible)| (id, (sealed, visible)))
        .collect())
}

/// How one matched candidate is shown: whether its case is sealed, hidden from this actor, and viewable.
#[derive(Clone, Copy)]
struct View {
    sealed: bool,
    hidden: bool,
    may_view: bool,
}

/// What the disclosure collects while it walks the hits: the visible rows, the sealed-case summary and the audit counts.
#[derive(Default)]
struct Disclosure {
    visible_hits: Vec<VisibleHit>,
    hidden_unresolved: Option<bool>,
    sealed_unresolved: Option<bool>,
    audit_hits: usize,
    audit_unresolved: usize,
    sealed_disclosures: HashSet<i64>,
    fingerprints: Vec<String>,
}

impl Disclosure {
    fn add_hit(&mut self, candidate: &MatchedCandidate, view: View, hit: Hit) {
        if view.sealed {
            self.sealed_unresolved = Some(self.sealed_unresolved.unwrap_or(false) || !hit.cleared);
        } else {
            self.audit_hits += 1;
            self.audit_unresolved += usize::from(!hit.cleared);
        }
        if view.hidden {
            self.hidden_unresolved = Some(self.hidden_unresolved.unwrap_or(false) || !hit.cleared);
            return;
        }
        if view.sealed {
            self.sealed_disclosures.insert(candidate.id);
        }
        if !hit.cleared {
            self.fingerprints.push(hit.fingerprints[0].clone());
        }
        self.visible_hits.push(VisibleHit {
            kind: Some(hit.kind),
            source: candidate.label,
            name: candidate.name.clone(),
            case_id: view.may_view.then_some(candidate.id),
            cleared: hit.cleared,
        });
    }

    fn finish(mut self) -> (Screening, serde_json::Value) {
        if let Some(unresolved) = self.hidden_unresolved {
            self.visible_hits.push(VisibleHit {
                kind: None,
                source: "sealed_case",
                name: "Possível conflito com processo sigiloso".to_owned(),
                case_id: None,
                cleared: !unresolved,
            });
        }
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
