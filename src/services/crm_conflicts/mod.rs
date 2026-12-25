//! CED arts. 19–21 and LGPD art. 6º III. Screening is a firm-scoped point-in-time check.
mod budget;
#[doc(hidden)]
pub mod candidates;
mod cases;
mod disclose;
mod documents;
mod frequent;
mod frequent_list;
mod matching;
mod party_names;
mod party_words;
mod places;
mod screening;
mod subject;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use laravel::crypt::{self, Encrypter};
use laravel::db::{self, query};
use serde::Serialize;
use serde_json::json;

use crate::config::services::CrmConflicts;
use crate::models::sealed_case_view::SURFACE_CRM_CONFLICTS;
use crate::models::{SealedCaseView, User};
use crate::support::blind_index::firm_index;

use candidates::Source;
pub use cases::{CONFLICT_RESET, asks_again, check_case, forget_client_checks, save_status};
#[doc(hidden)]
pub use disclose::disclose_hits;
pub use documents::contact_document;
pub use frequent::{FrequentNote, Offer};
pub use frequent_list::{FrequentParty, frequent_parties, mark_frequent, marked_in_case, unmark_frequent};
#[doc(hidden)]
pub use matching::MatchKind;
pub use matching::normalize_name;
use screening::run_screening;
pub use subject::Subject;

const PAGE_SIZE: i64 = 1_000;
/// Pairs of names. An opposing party with ten names against 200,000 rows with ten names each.
const MAX_COMPARISONS: usize = 20_000_000;
const MAX_DOCUMENTS: usize = 200_000;
const MAX_VISIBLE_CASES: u64 = 100_000;
const MAX_MATCHES: usize = 10_000;
pub const INCOMPLETE_MESSAGE: &str = "Verificação de conflitos não concluída.";

/// The fewest characters of a reason that clears a match.
pub const MIN_JUSTIFICATION: usize = 20;

const DOCUMENT_LABEL: &[u8] = b"actaz.crm.conflict-document.v1";
const HIT_LABEL: &[u8] = b"actaz.crm.conflict-hit.v1";
const SNAPSHOT_LABEL: &[u8] = b"actaz.crm.conflict-snapshot.v1";
const BLOCK_MESSAGE: &str = "Conversão bloqueada por possível conflito de interesses.";
const UNREADABLE_MESSAGE: &str = "Um registro do escritório não pôde ser lido e ficou fora da verificação de conflitos. \
     Avise o suporte e tente de novo depois da correção.";
pub const STALE_MESSAGE: &str = "Os resultados mudaram. Verifique os conflitos novamente antes de liberar.";

#[derive(db::FromRow, Serialize)]
pub struct PartySummary {
    id: i64,
    name: String,
    has_document: bool,
}

/// Which side of the subject matched. The two mean opposite things to the lawyer: the firm acts against the person who
/// asks for its help, or it would act against a person it helps.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Contact,
    OpposingParty,
}

#[doc(hidden)]
pub struct Hit {
    pub fingerprints: Vec<String>,
    pub kind: MatchKind,
    pub side: Side,
    pub cleared: bool,
    /// The names of the match that the reader may mark as frequent.
    pub offers: Vec<Offer>,
}

/// One row of the result. A restricted row has only `source`, `name` and `cleared`.
#[derive(Default, Serialize)]
struct VisibleHit {
    kind: Option<MatchKind>,
    side: Option<Side>,
    source: &'static str,
    name: String,
    /// The same for all rows of one person.
    group: usize,
    case_id: Option<i64>,
    title: Option<String>,
    number: Option<String>,
    contact_id: Option<i64>,
    /// Whose opportunity names the person as the opposing party.
    contact_name: Option<String>,
    record_id: Option<i64>,
    cleared: bool,
    /// The names that "do not warn about this party again" may take.
    markable: Vec<String>,
}

#[derive(Serialize)]
pub struct Report {
    hits: Vec<VisibleHit>,
    pub snapshot: String,
    pub unresolved: bool,
    similar_names_available: bool,
    pub can_clear: bool,
    pub message: Option<&'static str>,
    /// A stored name or number that no key opens was left out. The rest was compared.
    unreadable_record: bool,
    /// It is the opposing party of the subject itself, so no clearance answers for it (#519).
    #[serde(skip)]
    unreadable_party: bool,
    /// The text of an opposing party names nobody, "-" or "não informado", so it was not compared.
    unnamed_party: bool,
    /// The marked parties that the subject names.
    frequent: Vec<FrequentNote>,
    #[serde(skip)]
    offers: Vec<Offer>,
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
    /// The contact that the candidate is, when it is one.
    pub contact_id: Option<i64>,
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
    subject: impl Into<Subject<'_>>,
    actor: &User,
    screening: Screening,
    justification: &str,
) -> laravel::Result<Report> {
    let subject = subject.into();
    let (firm_id, actor_id) = (subject.firm_id(), actor.id);
    let (opportunity_id, case_id) = (subject.opportunity_id(), subject.case_id());
    let encrypted = crypt::encrypt_string(justification)?;
    let fingerprints = json!(screening.fingerprints);
    let id = query!(
        "INSERT INTO conflict_clearances
             (firm_id, opportunity_id, legal_case_id, actor_user_id, fingerprints, justification)
        VALUES ({firm_id}, {opportunity_id}, {case_id}, {actor_id}, {fingerprints}, {encrypted}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    subject
        .log(actor, "conflict_cleared", json!({"clearance_id": id}))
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

impl Report {
    /// Why the opportunity may not be won yet, and its contact not become a client: a match that nobody cleared, a check that found nothing out, or a record
    /// that was not compared.
    pub fn win_refusal(&self) -> Option<&'static str> {
        if self.unresolved {
            return Some(self.message.unwrap_or(BLOCK_MESSAGE));
        }
        self.unreadable_record.then_some(UNREADABLE_MESSAGE)
    }

    /// The name among those that the report offers to mark.
    pub fn offer(&self, name: &str) -> Option<&Offer> {
        let key = normalize_name(name);
        self.offers.iter().find(|offer| offer.key == key)
    }

    /// For a reader who may not mark.
    fn forget_offers(&mut self) {
        self.offers.clear();
        self.hits.iter_mut().for_each(|hit| hit.markable.clear());
    }

    pub async fn record_disclosures(&self, firm_id: i64, actor_id: i64) -> laravel::Result<()> {
        for &case_id in &self.sealed_disclosures {
            SealedCaseView::record_disclosure(firm_id, case_id, actor_id, SURFACE_CRM_CONFLICTS).await?;
        }
        Ok(())
    }
}

/// Compares the subject with the records of the firm and writes the outcome to the audit log. A check that hits a limit or
/// fails says so in its report: it is never "no conflict", and it never stops the write around it.
pub async fn screen(subject: impl Into<Subject<'_>>, actor: &User, redact_sealed: bool) -> laravel::Result<Screening> {
    let subject = subject.into();
    let time_limit = laravel::config().section::<CrmConflicts>().time_limit_ms;
    let deadline = Instant::now() + Duration::from_millis(time_limit);
    // A savepoint recovers a canceled statement so the enclosing write can still audit the blocked check.
    let result = Box::pin(db::transaction(async |_| {
        let previous_timeout = query!("SHOW statement_timeout").scalar::<String>().await?.unwrap();
        let result = Box::pin(run_screening(subject, actor, redact_sealed, deadline)).await?;
        query!("SELECT set_config('statement_timeout', {previous_timeout}, true)")
            .statement()
            .await?;
        Ok(result.filter(|_| Instant::now() < deadline))
    }))
    .await;
    let completed = match result {
        Ok(completed) => completed,
        Err(error) => {
            log_failure(subject, &error);
            None
        }
    };
    let (screening, metadata) = completed.unwrap_or_else(incomplete_screening);
    subject.log(actor, "conflict_checked", metadata).await?;
    Ok(screening)
}

/// The ids and the code of the database: the text of an error may repeat a name. A statement canceled by the time limit
/// (57014) and a lock that could not be taken at once (55P03) belong to daily work.
fn log_failure(subject: Subject<'_>, error: &laravel::Error) {
    let code = error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .and_then(|server| server.code.clone())
        .unwrap_or_else(|| "none".to_owned());
    let (firm_id, case_id, opportunity_id) = (subject.firm_id(), subject.case_id(), subject.opportunity_id());
    if matches!(code.as_str(), "57014" | "55P03") {
        tracing::warn!(firm_id, case_id, opportunity_id, code, "conflict check stopped");
    } else {
        tracing::error!(firm_id, case_id, opportunity_id, code, "conflict check failed");
    }
}

fn incomplete_screening() -> (Screening, serde_json::Value) {
    let report = Report {
        hits: Vec::new(),
        snapshot: String::new(),
        unresolved: true,
        similar_names_available: false,
        can_clear: false,
        message: Some(INCOMPLETE_MESSAGE),
        unreadable_record: false,
        unreadable_party: false,
        unnamed_party: false,
        frequent: Vec::new(),
        offers: Vec::new(),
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
