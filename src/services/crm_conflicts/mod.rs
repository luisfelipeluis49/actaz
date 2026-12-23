//! CED arts. 19–21 and LGPD art. 6º III. Screening is a firm-scoped point-in-time check.
#[doc(hidden)]
pub mod candidates;
mod disclose;
mod matching;
mod screening;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use laravel::crypt::{self, Encrypter};
use laravel::db::{self, query};
use serde::Serialize;
use serde_json::json;

use crate::models::opportunity::Opportunity;
use crate::models::sealed_case_view::SURFACE_CRM_CONFLICTS;
use crate::models::{SealedCaseView, User, record_activity};
use crate::support::blind_index::firm_index;

use candidates::Source;
#[doc(hidden)]
pub use disclose::disclose_hits;
#[doc(hidden)]
pub use matching::MatchKind;
pub use matching::normalize_name;
use screening::run_screening;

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

#[doc(hidden)]
pub struct Hit {
    pub fingerprints: Vec<String>,
    pub kind: MatchKind,
    pub cleared: bool,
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
    #[doc(hidden)]
    #[serde(skip)]
    pub sealed_disclosures: HashSet<i64>,
}

pub struct Screening {
    pub report: Report,
    #[doc(hidden)]
    pub fingerprints: Vec<String>,
}

/// A match whose case may be sealed between its loading and its disclosure. Public with its parts for the test of
/// exactly that moment (`tests/crm_conflicts/sealing.rs`).
#[doc(hidden)]
pub struct MatchedCandidate {
    pub id: i64,
    pub source: Source,
    pub label: &'static str,
    pub was_sealed: bool,
    pub name: String,
    pub hits: Vec<Hit>,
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
        Err(error) if is_canceled_statement(&error) => None,
        Err(error) => return Err(error),
    };
    let (screening, metadata) = completed.unwrap_or_else(incomplete_screening);
    log(opportunity, actor, "opportunity.conflict_checked", metadata).await?;
    Ok(screening)
}

/// A statement canceled by the time limit (57014) or a lock that could not be taken at once (55P03).
fn is_canceled_statement(error: &laravel::Error) -> bool {
    error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .and_then(|server| server.code.as_deref())
        .is_some_and(|code| matches!(code, "57014" | "55P03"))
}

fn incomplete_screening() -> (Screening, serde_json::Value) {
    let report = Report {
        hits: Vec::new(),
        snapshot: String::new(),
        unresolved: true,
        similar_names_available: false,
        can_clear: false,
        message: Some(INCOMPLETE_MESSAGE),
        sealed_disclosures: HashSet::new(),
    };
    (
        Screening {
            report,
            fingerprints: Vec::new(),
        },
        json!({"completed": false}),
    )
}
