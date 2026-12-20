//! Per-`(court_code, channel)` token-bucket rate limiter with injectable clock (#359, ADR 0079).
//!
//! Enforces tribunal rate caps without sleeping or multi-IP evasion: burst exhaustion immediately
//! returns `CourtFilerError { code: "court_rate_limited", handoff_required: true, retryable: true }`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::services::court_filing::CourtFilerError;

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self { origin: Instant::now() }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

pub struct FakeClock {
    now: AtomicU64,
}

impl FakeClock {
    pub fn new(initial_ms: u64) -> Self {
        Self {
            now: AtomicU64::new(initial_ms),
        }
    }

    pub fn advance_ms(&self, delta_ms: u64) {
        self.now.fetch_add(delta_ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

struct Bucket {
    tokens: u32,
    last_refill_ms: u64,
}

pub struct CourtFilingRateLimiter {
    capacity: u32,
    refill_interval_ms: u64,
    clock: Arc<dyn Clock>,
    buckets: Mutex<HashMap<(String, String), Bucket>>,
}

impl CourtFilingRateLimiter {
    pub fn new(capacity: u32, refill_interval_ms: u64, clock: Arc<dyn Clock>) -> Self {
        Self {
            capacity: capacity.max(1),
            refill_interval_ms: refill_interval_ms.max(1),
            clock,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn try_acquire(&self, court_code: &str, channel: &str) -> Result<(), CourtFilerError> {
        let now = self.clock.now_ms();
        let key = (court_code.to_uppercase(), channel.to_string());
        let mut guard = self.buckets.lock().expect("court filing rate limiter lock");
        let bucket = guard.entry(key).or_insert_with(|| Bucket {
            tokens: self.capacity,
            last_refill_ms: now,
        });
        refill_bucket(bucket, now, self.capacity, self.refill_interval_ms);
        if bucket.tokens == 0 {
            return Err(CourtFilerError {
                code: "court_rate_limited",
                handoff_required: true,
                retryable: true,
            });
        }
        bucket.tokens -= 1;
        Ok(())
    }
}

fn refill_bucket(bucket: &mut Bucket, now_ms: u64, capacity: u32, interval_ms: u64) {
    let elapsed = now_ms.saturating_sub(bucket.last_refill_ms);
    let added = elapsed / interval_ms;
    if added > 0 {
        let added_u32 = u32::try_from(added).unwrap_or(u32::MAX);
        bucket.tokens = bucket.tokens.saturating_add(added_u32).min(capacity);
        bucket.last_refill_ms = bucket.last_refill_ms.saturating_add(added.saturating_mul(interval_ms));
    }
}

/// Process-wide conservative default limiter (10 burst, 1 token every 6 seconds per court+channel).
pub fn shared_rate_limiter() -> Arc<CourtFilingRateLimiter> {
    static LIMITER: OnceLock<Arc<CourtFilingRateLimiter>> = OnceLock::new();
    Arc::clone(LIMITER.get_or_init(|| Arc::new(CourtFilingRateLimiter::new(10, 6_000, Arc::new(SystemClock::new())))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_burst_and_refills_per_court_and_channel() {
        let clock = Arc::new(FakeClock::new(1_000));
        let limiter = CourtFilingRateLimiter::new(2, 5_000, clock.clone());

        assert!(limiter.try_acquire("TJSP", "pje_mni").is_ok());
        assert!(limiter.try_acquire("TJSP", "pje_mni").is_ok());
        let err = limiter.try_acquire("TJSP", "pje_mni").unwrap_err();
        assert_eq!(err.code, "court_rate_limited");
        assert!(err.handoff_required);
        assert!(err.retryable);

        // Separate court or channel has its own bucket.
        assert!(limiter.try_acquire("TJRJ", "pje_mni").is_ok());
        assert!(limiter.try_acquire("TJSP", "pje_browser").is_ok());

        // Refill after 1 interval restores 1 token.
        clock.advance_ms(5_000);
        assert!(limiter.try_acquire("TJSP", "pje_mni").is_ok());
        assert!(limiter.try_acquire("TJSP", "pje_mni").is_err());
    }
}
