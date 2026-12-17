use std::collections::{HashMap, HashSet};

use laravel::db;
use serde_json::json;

use crate::models::opportunity::Opportunity;
use crate::models::{LegalCase, User};

use super::{MatchedCandidate, Report, Screening, VisibleHit};

pub(super) async fn disclose_hits(
    opportunity: &Opportunity,
    actor: &User,
    matched: Vec<MatchedCandidate>,
    initially_visible: &HashSet<i64>,
    redact_sealed: bool,
) -> laravel::Result<(Screening, serde_json::Value)> {
    let firm_id = opportunity.firm_id;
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
    let current: HashMap<_, _> = disclosure_query
        .shared_lock()
        .no_wait()
        .get::<(i64, bool, bool)>()
        .await?
        .into_iter()
        .map(|(id, sealed, visible)| (id, (sealed, visible)))
        .collect();
    let mut visible_hits = Vec::new();
    let mut hidden_unresolved = None;
    let mut sealed_unresolved = None;
    let mut audit_hits = 0;
    let mut audit_unresolved = 0;
    let mut sealed_disclosures = HashSet::new();
    let mut fingerprints = Vec::new();
    for candidate in matched {
        let (sealed, may_view) = if candidate.source.is_case() {
            current.get(&candidate.id).copied().unwrap_or((true, false))
        } else {
            (false, false)
        };
        let may_view = may_view && initially_visible.contains(&candidate.id);
        let seal_changed = sealed != candidate.was_sealed;
        let sealed = sealed || candidate.was_sealed;
        let hidden = sealed && (redact_sealed || !may_view || seal_changed);

        for hit in candidate.hits {
            if sealed {
                sealed_unresolved = Some(sealed_unresolved.unwrap_or(false) || !hit.cleared);
            } else {
                audit_hits += 1;
                audit_unresolved += usize::from(!hit.cleared);
            }
            if hidden {
                hidden_unresolved = Some(hidden_unresolved.unwrap_or(false) || !hit.cleared);
                continue;
            }
            if sealed {
                sealed_disclosures.insert(candidate.id);
            }
            if !hit.cleared {
                fingerprints.push(hit.fingerprints[0].clone());
            }
            visible_hits.push(VisibleHit {
                kind: Some(hit.kind),
                source: candidate.label,
                name: candidate.name.clone(),
                case_id: may_view.then_some(candidate.id),
                cleared: hit.cleared,
            });
        }
    }
    if let Some(unresolved) = hidden_unresolved {
        visible_hits.push(VisibleHit {
            kind: None,
            source: "sealed_case",
            name: "Possível conflito com processo sigiloso".to_owned(),
            case_id: None,
            cleared: !unresolved,
        });
    }
    if let Some(unresolved) = sealed_unresolved {
        audit_hits += 1;
        audit_unresolved += usize::from(unresolved);
    }
    fingerprints.sort_unstable();
    Ok((
        Screening {
            report: Report {
                unresolved: visible_hits.iter().any(|hit| !hit.cleared),
                hits: visible_hits,
                snapshot: String::new(),
                similar_names_available: false,
                can_clear: false,
                message: None,
                sealed_disclosures,
            },
            fingerprints,
        },
        json!({"hits": audit_hits, "unresolved": audit_unresolved}),
    ))
}
