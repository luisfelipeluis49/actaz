//! One process-wide limiter for DJEN requests (ADR 0013; spike 0007 §"Global rate limiter"; #107).
//!
//! DJEN's OpenAPI spec (`djen.yml` v1.0.4): "As consultas estão sujeitas a controle de taxa de requisições por IP
//! […] Ao receber um erro 429 orienta-se aguardar 1 minuto […] A utilização de múltiplos IPs por um mesmo
//! cliente para contornar o controle da taxa de requisições é considerado uso abusivo". So every request goes
//! through one serialised limiter, one at a time, from one egress IP, and the limiter:
//! - is a **token bucket** of [`BURST`] requests refilled at one per [`SPACING`] (20 a minute, the budget seen in
//!   spike 0007), so it stays under the limit even when DJEN sends no `x-ratelimit-remaining` header;
//! - waits [`PAUSE`] once `x-ratelimit-remaining` reaches zero (the window length is undocumented; about one
//!   minute was observed in spike 0007);
//! - backs off **exponentially** after consecutive 429s: [`PAUSE`], then twice that, and so on up to
//!   [`MAX_PAUSE`], never less than the minute the spec asks for. Any other answer resets the backoff.

use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard};

use crate::services::agents::BoxFuture;

/// Wait after a 429, or after the window's budget is spent.
pub const PAUSE: Duration = Duration::from_secs(60);
/// Longest wait after repeated 429s.
pub const MAX_PAUSE: Duration = Duration::from_secs(16 * 60);
/// Requests that may go out back to back (the bucket's capacity).
pub const BURST: u32 = 20;
/// One token is added every `SPACING`: [`BURST`] requests a minute on average.
pub const SPACING: Duration = Duration::from_secs(3);

/// Monotonic time and sleeping, injectable so tests never wait.
pub trait Clock: Send + Sync {
    /// Time elapsed since an arbitrary, fixed origin.
    fn now(&self) -> Duration;
    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()>;
}

/// Real clock backed by `tokio::time`.
pub struct SystemClock {
    origin: tokio::time::Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            origin: tokio::time::Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// Test clock: `sleep` advances time instantly and records how long was asked for.
#[derive(Default)]
pub struct FakeClock {
    now: StdMutex<Duration>,
    sleeps: StdMutex<Vec<Duration>>,
}

impl FakeClock {
    pub fn advance(&self, by: Duration) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) += by;
    }

    pub fn sleeps(&self) -> Vec<Duration> {
        self.sleeps.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        self.sleeps.lock().unwrap_or_else(|e| e.into_inner()).push(duration);
        self.advance(duration);
        Box::pin(async {})
    }
}

#[derive(Debug, Default)]
struct State {
    /// No request may start before this instant (a 429 or an exhausted window).
    blocked_until: Option<Duration>,
    /// Token bucket as a "theoretical arrival time": the bucket is full whenever `bucket_at <= now`, and each
    /// request moves it [`SPACING`] later.
    bucket_at: Duration,
    /// 429s in a row, for the exponential backoff.
    consecutive_429: u32,
}

impl State {
    /// How long the next request must wait for a token.
    fn bucket_wait(&self, now: Duration) -> Duration {
        let allowance = SPACING * (BURST - 1);
        self.bucket_at.saturating_sub(now).saturating_sub(allowance)
    }
}

/// The wait after the `n`th 429 in a row: [`PAUSE`] · 2^(n-1), capped at [`MAX_PAUSE`].
pub fn backoff(consecutive_429: u32) -> Duration {
    let exponent = consecutive_429.saturating_sub(1).min(16);
    PAUSE.saturating_mul(1 << exponent).min(MAX_PAUSE)
}

/// Serialises requests and enforces the waits. Hold the [`Permit`] for the whole request.
pub struct RateLimiter {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

/// The process-wide DJEN limiter. Production code must always use this one instance.
pub static DJEN_LIMITER: LazyLock<Arc<RateLimiter>> =
    LazyLock::new(|| Arc::new(RateLimiter::new(Arc::new(SystemClock::default()))));

impl RateLimiter {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            state: Mutex::new(State::default()),
        }
    }

    /// Waits for the previous request to finish and for any pause to end, then grants the next request.
    pub async fn acquire(&self) -> Permit<'_> {
        let mut guard = self.state.lock().await;
        let now = self.clock.now();
        if let Some(until) = guard.blocked_until
            && until > now
        {
            self.clock.sleep(until - now).await;
        }
        let now = self.clock.now();
        let wait = guard.bucket_wait(now);
        if !wait.is_zero() {
            self.clock.sleep(wait).await;
        }
        let now = self.clock.now();
        guard.bucket_at = guard.bucket_at.max(now) + SPACING;

        Permit {
            clock: self.clock.as_ref(),
            guard,
        }
    }
}

pub struct Permit<'a> {
    clock: &'a dyn Clock,
    guard: MutexGuard<'a, State>,
}

impl Permit<'_> {
    /// Records the response that this permit's request received.
    pub fn record(mut self, status: u16, remaining: Option<u32>) {
        let now = self.clock.now();
        if status == 429 {
            self.guard.consecutive_429 += 1;
            self.guard.blocked_until = Some(now + backoff(self.guard.consecutive_429));
        } else {
            self.guard.consecutive_429 = 0;
            self.guard.blocked_until = (remaining == Some(0)).then(|| now + PAUSE);
        }
    }
}

/// Parses `x-ratelimit-remaining`; anything unreadable counts as unknown.
pub fn parse_remaining(header: Option<&str>) -> Option<u32> {
    header.and_then(|value| value.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter() -> (Arc<FakeClock>, RateLimiter) {
        let clock = Arc::new(FakeClock::default());
        (clock.clone(), RateLimiter::new(clock))
    }

    #[tokio::test]
    async fn requests_with_budget_left_do_not_wait() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(200, Some(19));
        limiter.acquire().await.record(200, Some(18));
        limiter.acquire().await.record(200, None);

        assert!(clock.sleeps().is_empty());
    }

    #[tokio::test]
    async fn waits_sixty_seconds_after_a_429_as_the_djen_spec_advises() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(429, None);
        limiter.acquire().await.record(200, Some(19));

        assert_eq!(clock.sleeps(), vec![Duration::from_secs(60)]);
    }

    #[tokio::test]
    async fn waits_when_x_ratelimit_remaining_reaches_zero() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(200, Some(0));
        limiter.acquire().await.record(200, Some(19));

        assert_eq!(clock.sleeps(), vec![Duration::from_secs(60)]);
    }

    #[tokio::test]
    async fn waits_only_for_what_remains_of_the_pause() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(429, None);
        clock.advance(Duration::from_secs(45));
        limiter.acquire().await.record(200, Some(10));

        assert_eq!(clock.sleeps(), vec![Duration::from_secs(15)]);
    }

    #[tokio::test]
    async fn a_pause_that_already_elapsed_costs_nothing() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(200, Some(0));
        clock.advance(Duration::from_secs(61));
        limiter.acquire().await.record(200, Some(19));

        assert!(clock.sleeps().is_empty());
    }

    #[tokio::test]
    async fn consecutive_429s_back_off_exponentially_and_success_resets() {
        let (clock, limiter) = limiter();

        limiter.acquire().await.record(429, None);
        limiter.acquire().await.record(429, None);
        limiter.acquire().await.record(429, None);
        limiter.acquire().await.record(200, Some(10));
        limiter.acquire().await.record(429, None);
        limiter.acquire().await.record(200, Some(10));

        let minutes: Vec<u64> = clock.sleeps().iter().map(|d| d.as_secs() / 60).collect();
        assert_eq!(minutes, vec![1, 2, 4, 1]);
    }

    #[test]
    fn the_backoff_starts_at_one_minute_and_is_capped() {
        assert_eq!(backoff(1), PAUSE);
        assert_eq!(backoff(2), PAUSE * 2);
        assert_eq!(backoff(5), PAUSE * 16);
        assert_eq!(backoff(6), MAX_PAUSE);
        assert_eq!(backoff(100), MAX_PAUSE);
    }

    #[tokio::test]
    async fn the_bucket_spaces_requests_without_a_rate_header() {
        let (clock, limiter) = limiter();

        // A full bucket lets BURST requests go out at once...
        for _ in 0..BURST {
            limiter.acquire().await.record(200, None);
        }
        assert!(clock.sleeps().is_empty());

        // ...then one more waits for a token.
        limiter.acquire().await.record(200, None);
        assert_eq!(clock.sleeps(), vec![SPACING]);

        // A quiet minute refills it.
        clock.advance(Duration::from_secs(60));
        for _ in 0..(BURST - 1) {
            limiter.acquire().await.record(200, None);
        }
        assert_eq!(clock.sleeps(), vec![SPACING]);
    }

    #[test]
    fn parses_the_remaining_header() {
        assert_eq!(parse_remaining(Some("19")), Some(19));
        assert_eq!(parse_remaining(Some(" 0 ")), Some(0));
        assert_eq!(parse_remaining(Some("abc")), None);
        assert_eq!(parse_remaining(None), None);
    }
}
