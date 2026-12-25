//! Which hosts belong to a firm, answered from memory (#486, ADR 0090).
//!
//! Every request of a production server asks this. So the database is asked for all domains at once, at most once in a
//! while, however many made-up hosts arrive.

use std::collections::HashSet;
use std::pin::Pin;
use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};

use laravel::db;

/// How long the domains count without a new look. A domain that a firm gives up is served this long.
const KEEP: Duration = Duration::from_secs(60);
/// The shortest time between two looks. A new firm works at once, or this much later while unknown hosts arrive.
const PAUSE: Duration = Duration::from_secs(1);
const PAUSE_AFTER_FAILURE: Duration = Duration::from_secs(10);
const PATIENCE: Duration = Duration::from_secs(2);

type Domains = Pin<Box<dyn Future<Output = laravel::Result<Vec<String>>> + Send>>;

/// One per application.
pub struct FirmHosts {
    read: Box<dyn Fn() -> Domains + Send + Sync>,
    known: RwLock<Known>,
    /// Held while the database is asked, so that the other requests wait for the same answer.
    turn: tokio::sync::Mutex<()>,
}

impl Default for FirmHosts {
    fn default() -> Self {
        Self::reading(|| Box::pin(domains()))
    }
}

async fn domains() -> laravel::Result<Vec<String>> {
    db::query!("SELECT domain FROM firms WHERE domain IS NOT NULL")
        .select_as::<String>()
        .await
}

impl FirmHosts {
    /// Takes the domains from `read`. Tests use it to stand in for the database.
    pub fn reading(read: impl Fn() -> Domains + Send + Sync + 'static) -> Self {
        Self {
            read: Box::new(read),
            known: RwLock::default(),
            turn: tokio::sync::Mutex::default(),
        }
    }

    /// True when `host`, in the form of `firms.domain`, belongs to a firm. Also true while the database cannot say it:
    /// nothing of a firm works then, but static files must not fail.
    pub async fn serves(&self, host: &str) -> bool {
        if let Some(answer) = self.answer(host) {
            return answer;
        }
        let _turn = self.turn.lock().await;
        if let Some(answer) = self.answer(host) {
            return answer;
        }
        self.look().await;
        self.answer(host).unwrap_or_default()
    }

    fn answer(&self, host: &str) -> Option<bool> {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.answer(host, Instant::now())
    }

    async fn look(&self) {
        let found = match tokio::time::timeout(PATIENCE, (self.read)()).await {
            Ok(Ok(domains)) => Some(domains),
            Ok(Err(error)) => {
                tracing::warn!(%error, "the domains of the firms could not be read; no host is refused");
                None
            }
            Err(_) => {
                tracing::warn!("the database did not answer in time for the domains of the firms; no host is refused");
                None
            }
        };
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
        known.learn(found, Instant::now());
    }
}

#[derive(Default)]
struct Known {
    domains: HashSet<String>,
    learned: Option<Instant>,
    looked: Option<Instant>,
    failed: bool,
}

impl Known {
    /// `None` when the database has to be asked.
    fn answer(&self, host: &str, now: Instant) -> Option<bool> {
        let within = |time: Option<Instant>, limit| time.is_some_and(|time| now.duration_since(time) < limit);
        let known = self.domains.contains(host);
        if known && within(self.learned, KEEP) {
            return Some(true);
        }
        let pause = if self.failed { PAUSE_AFTER_FAILURE } else { PAUSE };
        within(self.looked, pause).then_some(known || self.failed)
    }

    fn learn(&mut self, found: Option<Vec<String>>, now: Instant) {
        self.looked = Some(now);
        self.failed = found.is_none();
        if let Some(domains) = found {
            self.domains = domains.into_iter().collect();
            self.learned = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knowing(domain: &str, now: Instant) -> Known {
        let mut known = Known::default();
        known.learn(Some(vec![domain.to_owned()]), now);
        known
    }

    #[test]
    fn a_known_domain_needs_no_look_for_a_minute() {
        let start = Instant::now();
        let known = knowing("um.test", start);
        assert_eq!(known.answer("um.test", start + KEEP - PAUSE), Some(true));
        assert_eq!(known.answer("um.test", start + KEEP), None);
    }

    #[test]
    fn made_up_hosts_cause_one_look_per_second() {
        let start = Instant::now();
        let known = knowing("um.test", start);
        assert_eq!(known.answer("evil.test", start + PAUSE / 2), Some(false));
        assert_eq!(known.answer("novo.test", start + PAUSE), None);
    }

    #[test]
    fn nothing_is_refused_while_the_database_is_silent() {
        let start = Instant::now();
        let mut known = knowing("um.test", start);
        let later = start + KEEP * 2;
        known.learn(None, later);
        for host in ["um.test", "novo.test"] {
            assert_eq!(known.answer(host, later + PAUSE), Some(true), "{host}");
            assert_eq!(known.answer(host, later + PAUSE_AFTER_FAILURE), None, "{host}");
        }
    }
}
