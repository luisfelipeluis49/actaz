//! The moment a petition leaves for the court (#457, ADR 0079).
//!
//! Before that moment nothing can have reached the court, so any delay or error is a plain failure. After
//! it, silence means "check the court". Both sides must agree on the moment: the filer marks it right
//! before the request goes out, and the time limits of `send_within_limits` hang on it.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use laravel::db;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::models::filing_package::STATUS_SUBMITTING;
use crate::services::court_filing::{CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult};

/// Longest time for everything that happens before the request leaves: reading and signing the documents and
/// waiting for the certificate reader. Together with the answer limit it stays below the stale sweep, and the
/// sweep's clock starts again when the request leaves.
pub const PREPARATION_TIMEOUT_SECS: u64 = 120;

pub const CODE_PREPARATION_TIMEOUT: &str = "preparation_timeout";
pub const CODE_CLAIM_LOST: &str = "claim_lost_before_send";

const PREPARING: u8 = 0;
const LEFT: u8 = 1;
const CLOSED: u8 = 2;

struct Claim {
    firm_id: i64,
    package_id: i64,
    revision: i64,
}

/// One per attempt. It goes from "preparing" to either "left" or "closed", and never back.
pub struct Departure {
    claim: Option<Claim>,
    state: AtomicU8,
    left: Notify,
}

impl Departure {
    pub(super) fn for_claim(firm_id: i64, package_id: i64, revision: i64) -> Self {
        Self::with_claim(Some(Claim {
            firm_id,
            package_id,
            revision,
        }))
    }

    /// For a filer called without a package claim.
    pub fn unclaimed() -> Self {
        Self::with_claim(None)
    }

    fn with_claim(claim: Option<Claim>) -> Self {
        Self {
            claim,
            state: AtomicU8::new(PREPARING),
            left: Notify::new(),
        }
    }

    /// Makes sure that the package still belongs to this attempt and restarts the clock of the stale sweep. When the
    /// sweep already took the package, the lawyer may have acted on it, so the request must not leave.
    pub async fn hold_claim(&self) -> Result<(), CourtFilerError> {
        let Some(claim) = &self.claim else {
            return Ok(());
        };
        let (firm_id, package_id, revision) = (claim.firm_id, claim.package_id, claim.revision);
        let held = db::query!(
            "UPDATE filing_packages SET updated_at = NOW()
             WHERE firm_id = {firm_id} AND id = {package_id} AND status = {STATUS_SUBMITTING} AND revision = {revision}"
        )
        .update()
        .await
        .map_err(|_| CourtFilerError::failure("claim_check_failed", true))?;
        if held == 0 {
            return Err(CourtFilerError::failure(CODE_CLAIM_LOST, true));
        }
        Ok(())
    }

    /// Call it with nothing left to wait for between this line and the request.
    pub fn mark_left(&self) -> Result<(), CourtFilerError> {
        let moved = self
            .state
            .compare_exchange(PREPARING, LEFT, Ordering::AcqRel, Ordering::Acquire);
        if moved == Err(CLOSED) {
            return Err(CourtFilerError::failure(CODE_PREPARATION_TIMEOUT, true));
        }
        self.left.notify_one();
        Ok(())
    }

    pub fn has_left(&self) -> bool {
        self.state.load(Ordering::Acquire) == LEFT
    }

    /// Forbids the departure. False when the request had already left.
    fn close(&self) -> bool {
        self.state
            .compare_exchange(PREPARING, CLOSED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

/// Runs the filer with one limit until the request leaves and another one, counted from there, for the answer.
pub(super) async fn send_within_limits(
    filer: &dyn CourtFiler,
    request: &FilingRequest,
    departure: &Departure,
    preparation: Duration,
    answer: Duration,
) -> Result<FilingSubmissionResult, CourtFilerError> {
    let mut sending = filer.submit_tracked(request, departure);
    tokio::select! {
        biased;
        done = &mut sending => return done,
        () = departure.left.notified() => {}
        () = tokio::time::sleep(preparation) => {
            if departure.close() {
                return Err(CourtFilerError::failure(CODE_PREPARATION_TIMEOUT, true));
            }
        }
    }
    tokio::time::timeout_at(Instant::now() + answer, sending)
        .await
        .unwrap_or_else(|_| Err(CourtFilerError::handoff("submit_timeout")))
}
