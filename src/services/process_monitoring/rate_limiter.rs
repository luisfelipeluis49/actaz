//! Per-provider request spacing for process monitoring (#70, ADR 0073).
//!
//! Judit publishes 180 requests a minute per key (60 s sliding window, <https://docs.judit.io/essentialConcepts/rate-limits>).
//! One fetch costs up to two upstream requests (create, then read), so the spacing is [`SPACING`] per fetch: at most
//! about 85 fetches, so about 170 upstream requests, a minute, under the published limit. The sweep also stops for
//! the day on the first HTTP 429 instead of sleeping for minutes inside a job.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::Mutex;

use crate::services::publications::rate_limiter::{Clock, SystemClock};

/// Minimum time between two fetches.
pub const SPACING: Duration = Duration::from_millis(700);
/// How long every fetch of this process waits after a 429.
pub const PAUSE_AFTER_429: Duration = Duration::from_secs(60);

pub struct ProviderLimiter {
    clock: Arc<dyn Clock>,
    spacing: Duration,
    next_at: Mutex<Duration>,
}

impl ProviderLimiter {
    pub fn new(clock: Arc<dyn Clock>, spacing: Duration) -> Self {
        Self {
            clock,
            spacing,
            next_at: Mutex::new(Duration::ZERO),
        }
    }

    /// Waits until the next fetch may start, then reserves the slot. Serialised: one caller sleeps at a time.
    pub async fn acquire(&self) {
        let mut next_at = self.next_at.lock().await;
        let now = self.clock.now();
        if *next_at > now {
            self.clock.sleep(*next_at - now).await;
        }
        *next_at = self.clock.now() + self.spacing;
    }

    /// After a 429 no fetch of this process starts for [`PAUSE_AFTER_429`].
    pub async fn pause(&self) {
        let mut next_at = self.next_at.lock().await;
        let until = self.clock.now() + PAUSE_AFTER_429;
        if until > *next_at {
            *next_at = until;
        }
    }
}

static PROCESS_LIMITER: LazyLock<Arc<ProviderLimiter>> =
    LazyLock::new(|| Arc::new(ProviderLimiter::new(Arc::new(SystemClock::default()), SPACING)));

/// The process-wide limiter. Production code must always use this one instance.
pub fn shared() -> Arc<ProviderLimiter> {
    PROCESS_LIMITER.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::publications::rate_limiter::FakeClock;

    #[tokio::test]
    async fn spaces_fetches_and_pauses_after_429() {
        let clock = Arc::new(FakeClock::default());
        let limiter = ProviderLimiter::new(clock.clone(), SPACING);

        limiter.acquire().await;
        assert!(clock.sleeps().is_empty(), "the first fetch goes straight away");
        limiter.acquire().await;
        assert_eq!(clock.sleeps(), vec![SPACING]);

        limiter.pause().await;
        limiter.acquire().await;
        assert_eq!(clock.sleeps().last().copied(), Some(PAUSE_AFTER_429));
    }
}
