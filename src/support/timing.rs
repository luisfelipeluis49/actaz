//! Answers that must not tell, by the time they take, what the server found.

use std::time::{Duration, Instant};

use laravel::config::app::Environment;

/// Waits until `floor` has passed since `started`. The automated tests do not wait.
pub async fn answer_not_before(started: Instant, floor: Duration) {
    if laravel::config().app.env == Environment::Testing {
        return;
    }
    if let Some(remaining) = floor.checked_sub(started.elapsed()) {
        tokio::time::sleep(remaining).await;
    }
}
