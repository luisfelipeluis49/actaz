//! CED arts. 19–21 and LGPD art. 6º III. Screening is a firm-scoped point-in-time check.
mod candidates;
mod matching;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use laravel::crypt::{self, Encrypter};
use laravel::db::{self, query};
use serde::Serialize;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::sealed_case_view::SURFACE_CRM_CONFLICTS;
use crate::models::{LegalCase, SealedCaseView, User, record_activity};
use crate::support::blind_index::firm_index;

use candidates::{Source, candidate_name, candidate_page};
pub use matching::normalize_name;
use matching::{FuzzyName, MatchKind, exact_match};

const PAGE_SIZE: i64 = 128;
const MAX_COMPARISONS: usize = 100_000;
const MAX_DOCUMENTS: usize = 20_000;
const MAX_VISIBLE_CASES: u64 = 100_000;
const MAX_MATCHES: usize = 10_000;
const TIME_LIMIT: Duration = Duration::from_secs(2);
pub const INCOMPLETE_MESSAGE: &str = "Verificação de conflitos não concluída.";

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

struct Hit {
    fingerprints: Vec<String>,
    kind: MatchKind,
    cleared: bool,
}

#[derive(Serialize)]
struct VisibleHit {
    kind: Option<MatchKind>,
    source: &'static str,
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
    pub can_clear: bool,
    pub message: Option<&'static str>,
    #[serde(skip)]
    sealed_disclosures: HashSet<i64>,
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
        if hit.kind.is_some() {
            hit.cleared = true;
        }
    }
    report.unresolved = report.hits.iter().any(|hit| !hit.cleared);
    report.can_clear = false;
    report.snapshot.clear();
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

impl Report {
    pub async fn record_disclosures(&self, firm_id: i64, actor_id: i64) -> laravel::Result<()> {
        for &case_id in &self.sealed_disclosures {
            SealedCaseView::record_disclosure(firm_id, case_id, actor_id, SURFACE_CRM_CONFLICTS).await?;
        }
        Ok(())
    }
}

pub async fn screen(opportunity: &Opportunity, actor: &User, redact_sealed: bool) -> laravel::Result<Screening> {
    let deadline = Instant::now() + TIME_LIMIT;
    // A savepoint recovers a canceled statement so the enclosing write can still audit the blocked check.
    let result = Box::pin(db::transaction(async |_| {
        let previous_timeout = query!("SHOW statement_timeout").scalar::<String>().await?.unwrap();
        let result = Box::pin(run_screening(opportunity, actor, redact_sealed, deadline)).await?;
        query!("SELECT set_config('statement_timeout', {previous_timeout}, true)")
            .statement()
            .await?;
        Ok(result.filter(|_| Instant::now() < deadline))
    }))
    .await;
    let completed = match result {
        Ok(completed) => completed,
        Err(error)
            if error
                .downcast_ref::<db::DatabaseError>()
                .and_then(db::DatabaseError::as_server_error)
                .and_then(|server| server.code.as_deref())
                .is_some_and(|code| matches!(code, "57014" | "55P03")) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let (screening, metadata) = completed.unwrap_or_else(|| {
        (
            Screening {
                report: Report {
                    hits: Vec::new(),
                    snapshot: String::new(),
                    unresolved: true,
                    similar_names_available: false,
                    can_clear: false,
                    message: Some(INCOMPLETE_MESSAGE),
                    sealed_disclosures: HashSet::new(),
                },
                fingerprints: Vec::new(),
            },
            json!({"completed": false}),
        )
    });
    log(opportunity, actor, "opportunity.conflict_checked", metadata).await?;
    Ok(screening)
}

async fn set_statement_deadline(deadline: Instant) -> laravel::Result<()> {
    let remaining_ms = deadline.saturating_duration_since(Instant::now()).as_millis().max(1);
    let timeout = format!("{remaining_ms}ms");
    query!("SELECT set_config('statement_timeout', {timeout}, true)")
        .statement()
        .await?;
    Ok(())
}

async fn run_screening(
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

struct MatchedCandidate {
    id: i64,
    source: Source,
    label: &'static str,
    was_sealed: bool,
    name: String,
    hits: Vec<Hit>,
}

async fn disclose_hits(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::legal_case::CaseText;
    use crate::models::{Contact, Firm};
    use laravel::model::create;
    use laravel::testing::prelude::*;

    #[laravel::test(app = crate::testing::create)]
    async fn sealing_after_candidate_load_redacts_before_disclosure(app: Application) -> laravel::Result<()> {
        app.seed(crate::seeders::database).await;
        let firm = Firm::query()
            .filter(Firm::slug.eq("gammaro-goncalves"))
            .first_or_fail()
            .await?;
        let actor = User::query()
            .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
            .first_or_fail()
            .await?;
        let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
        db::transaction(async |tx| {
            super::super::crm_funnel::lock_funnel(tx, firm.id).await?;
            let firm_id = firm.id;
            let contact_id = contact.id;
            query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
                .scalar::<i64>()
                .await?;
            super::super::crm_funnel::create_initial_opportunity(
                tx,
                firm_id,
                contact_id,
                laravel::time::civil::date(2026, 12, 4),
                None,
                "outro",
            )
            .await
        })
        .await?;
        let opportunity = Opportunity::query()
            .filter(Opportunity::firm_id.eq(firm.id) & Opportunity::contact_id.eq(contact.id))
            .first_or_fail()
            .await?;
        let name = "Companhia Acácia";
        let mut legal_case = create!(LegalCase::factory() { firm_id: firm.id, opposing_party: name }).await?;
        let candidate = candidate_page(Source::CaseOpponent, firm.id, contact.id, legal_case.id - 1, 1)
            .await?
            .pop()
            .unwrap();
        assert!(!candidate.sealed);
        let initially_visible = HashSet::from([legal_case.id]);

        legal_case
            .write_text(
                CaseText {
                    title: "Título protegido".into(),
                    opposing_party: Some(name.into()),
                    ..Default::default()
                },
                true,
            )
            .await?;

        for redact_sealed in [false, true] {
            let (screening, metadata) = disclose_hits(
                &opportunity,
                &actor,
                vec![MatchedCandidate {
                    id: candidate.id,
                    source: Source::CaseOpponent,
                    label: "case_opponent",
                    was_sealed: candidate.sealed,
                    name: candidate.name.clone().unwrap(),
                    hits: vec![Hit {
                        fingerprints: vec!["fixture".into()],
                        kind: MatchKind::ExactName,
                        cleared: false,
                    }],
                }],
                &initially_visible,
                redact_sealed,
            )
            .await?;
            assert!(screening.report.unresolved);
            assert!(screening.fingerprints.is_empty());
            assert!(screening.report.sealed_disclosures.is_empty());
            assert_eq!(metadata, json!({"hits":1,"unresolved":1}));
            let report = json!(screening.report);
            assert_eq!(report["hits"][0]["source"], "sealed_case");
            assert_eq!(report["hits"][0]["case_id"], serde_json::Value::Null);
            assert!(!report.to_string().contains(name));
        }
        Ok(())
    }
}
