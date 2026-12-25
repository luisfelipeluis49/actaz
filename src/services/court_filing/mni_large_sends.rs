//! The few places for large MNI sends, shared fairly between firms (#457).
//!
//! One large petition (up to 30 MiB) is several times that size in memory while it is signed and encoded, so
//! only `MAX_CONCURRENT_LARGE_MNI_SENDS` run at once. A firm waits for a place of its own first and holds at
//! most `MAX_LARGE_MNI_SENDS_PER_FIRM`, so a firm that files many petitions leaves room for the others.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::services::court_filing::CourtFilerError;

const LARGE_MNI_PACKAGE_THRESHOLD_BYTES: i64 = 1024 * 1024;
const MAX_CONCURRENT_LARGE_MNI_SENDS: usize = 4;
const MAX_LARGE_MNI_SENDS_PER_FIRM: usize = 2;
const LARGE_MNI_WAIT_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct LargeSendGate {
    places: Arc<Semaphore>,
    per_firm: usize,
    firms: Mutex<HashMap<i64, Arc<Semaphore>>>,
    wait_timeout: Duration,
}

/// Both places are free again when it is dropped.
#[derive(Debug)]
pub(super) struct LargeSendPlace {
    _of_server: OwnedSemaphorePermit,
    _of_firm: OwnedSemaphorePermit,
}

impl LargeSendGate {
    fn new(places: usize, per_firm: usize, wait_timeout: Duration) -> Self {
        Self {
            places: Arc::new(Semaphore::new(places)),
            per_firm,
            firms: Mutex::new(HashMap::new()),
            wait_timeout,
        }
    }

    /// Nothing has left the server when it answers `mni_server_busy`.
    pub(super) async fn acquire_if_large(
        &self,
        firm_id: i64,
        total_bytes: i64,
    ) -> Result<Option<LargeSendPlace>, CourtFilerError> {
        if total_bytes < LARGE_MNI_PACKAGE_THRESHOLD_BYTES {
            return Ok(None);
        }
        // One limit for the two waits. The firm comes first: a place of the server is never held while waiting.
        let both = async {
            let of_firm = self.firm_places(firm_id).acquire_owned().await.ok()?;
            let of_server = self.places.clone().acquire_owned().await.ok()?;
            Some(LargeSendPlace {
                _of_server: of_server,
                _of_firm: of_firm,
            })
        };
        match tokio::time::timeout(self.wait_timeout, both).await {
            Ok(Some(place)) => Ok(Some(place)),
            _ => Err(CourtFilerError::failure("mni_server_busy", true)),
        }
    }

    fn firm_places(&self, firm_id: i64) -> Arc<Semaphore> {
        let mut firms = self.firms.lock().unwrap_or_else(PoisonError::into_inner);
        // A place and a waiter both keep the firm's entry alive, so only idle firms are forgotten.
        firms.retain(|_, places| Arc::strong_count(places) > 1);
        firms
            .entry(firm_id)
            .or_insert_with(|| Arc::new(Semaphore::new(self.per_firm)))
            .clone()
    }
}

pub(super) fn shared_large_send_gate() -> &'static LargeSendGate {
    static GATE: OnceLock<LargeSendGate> = OnceLock::new();
    GATE.get_or_init(|| {
        LargeSendGate::new(
            MAX_CONCURRENT_LARGE_MNI_SENDS,
            MAX_LARGE_MNI_SENDS_PER_FIRM,
            LARGE_MNI_WAIT_TIMEOUT,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: i64 = LARGE_MNI_PACKAGE_THRESHOLD_BYTES;

    fn gate() -> LargeSendGate {
        LargeSendGate::new(4, 2, Duration::from_millis(20))
    }

    #[tokio::test]
    async fn one_firm_cannot_hold_every_place_of_the_server() {
        let gate = gate();
        let first = gate.acquire_if_large(1, LARGE).await.unwrap().expect("a place");
        let _second = gate.acquire_if_large(1, LARGE).await.unwrap().expect("a place");
        let busy = gate.acquire_if_large(1, LARGE).await.expect_err("the firm has two");
        assert_eq!(busy, CourtFilerError::failure("mni_server_busy", true));
        assert!(!busy.handoff_required, "nothing left the server");
        assert!(gate.acquire_if_large(2, LARGE).await.unwrap().is_some());
        assert!(gate.acquire_if_large(1, LARGE - 1).await.unwrap().is_none());

        drop(first);
        assert!(gate.acquire_if_large(1, LARGE).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn the_server_still_has_a_limit_and_forgets_idle_firms() {
        let gate = gate();
        let mut held = Vec::new();
        for firm in [1, 1, 2, 2] {
            held.push(gate.acquire_if_large(firm, LARGE).await.unwrap().expect("a place"));
        }
        gate.acquire_if_large(3, LARGE).await.expect_err("all four are taken");
        held.clear();
        assert!(gate.acquire_if_large(3, LARGE).await.unwrap().is_some());
        assert_eq!(gate.firms.lock().unwrap().len(), 1);
    }
}
