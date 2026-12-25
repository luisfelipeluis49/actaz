//! Questions to the database at the start of a production server, which can start before the database (ADR 0076).

use std::time::Duration;

use tokio::time::{Instant, sleep, timeout_at};

const LIMIT: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_secs(1);

/// The answer of `query`, asked again for up to 30 seconds. A server that cannot check something must not start, so the
/// error stops it. `check` names the question in the log.
pub async fn ask<T, F>(check: &'static str, query: impl Fn() -> F + Send) -> laravel::Result<T>
where
    F: Future<Output = laravel::Result<T>> + Send,
{
    ask_within(LIMIT, PAUSE, check, query).await
}

async fn ask_within<T, F>(
    limit: Duration,
    pause: Duration,
    check: &'static str,
    query: impl Fn() -> F + Send,
) -> laravel::Result<T>
where
    F: Future<Output = laravel::Result<T>> + Send,
{
    let end = Instant::now() + limit;
    let mut last = None;
    while let Ok(answer) = timeout_at(end, query()).await {
        let error = match answer {
            Ok(answer) => return Ok(answer),
            Err(error) => error,
        };
        if last.is_none() {
            tracing::warn!(%error, "{check}: the query failed; trying again for {} seconds", limit.as_secs());
        }
        last = Some(error.to_string());
        if Instant::now() + pause >= end {
            break;
        }
        sleep(pause).await;
    }
    let reason = last.as_deref().unwrap_or("no answer");
    Err(std::io::Error::other(format!(
        "refusing to start: {check}: the database did not answer the question ({reason}); check DATABASE_URL and that \
         `migrate` has run (see docs/deploy.md)"
    ))
    .into())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const SHORT: Duration = Duration::from_millis(200);
    const TICK: Duration = Duration::from_millis(10);

    #[tokio::test]
    async fn a_database_that_starts_later_is_awaited() {
        let asked = AtomicUsize::new(0);
        let answer = ask_within(SHORT, TICK, "test", || async {
            match asked.fetch_add(1, Ordering::SeqCst) {
                0 | 1 => Err(std::io::Error::other("connection refused").into()),
                count => Ok(count),
            }
        });
        assert_eq!(answer.await.expect("answered"), 2);
    }

    #[tokio::test]
    async fn a_database_that_never_answers_stops_the_start() {
        let refused = ask_within(SHORT, TICK, "test", || async {
            Err::<(), _>(std::io::Error::other("connection refused").into())
        });
        let silent = ask_within(SHORT, TICK, "test", std::future::pending::<laravel::Result<()>>);
        for (error, reason) in [
            (refused.await.expect_err("refused"), "(connection refused)"),
            (silent.await.expect_err("silent"), "(no answer)"),
        ] {
            let error = error.to_string();
            assert!(
                error.starts_with("refusing to start: test") && error.contains(reason),
                "{error}"
            );
        }
    }
}
