//! What one check may use up before it stops and says that it is incomplete.

use std::time::Instant;

use laravel::db::query;

use super::{MAX_COMPARISONS, MAX_DOCUMENTS, MAX_MATCHES};

pub(super) struct Budget {
    /// The most rows of one source.
    pub(super) max_rows: i64,
    pub(super) documents: usize,
    comparisons: usize,
    matches: usize,
    pub(super) deadline: Instant,
}

impl Budget {
    pub(super) fn new(max_rows: i64, deadline: Instant) -> Self {
        Self {
            max_rows,
            documents: MAX_DOCUMENTS,
            comparisons: MAX_COMPARISONS,
            matches: MAX_MATCHES,
            deadline,
        }
    }

    /// Takes the comparisons of one pair from the budget; `false` when too few are left or the deadline passed.
    pub(super) fn spend_comparisons(&mut self, count: usize) -> bool {
        if self.comparisons < count || Instant::now() >= self.deadline {
            return false;
        }
        self.comparisons -= count;
        true
    }

    /// Takes one match from the budget; `false` when none is left.
    pub(super) fn spend_match(&mut self) -> bool {
        if self.matches == 0 {
            return false;
        }
        self.matches -= 1;
        true
    }
}

pub(super) async fn set_statement_deadline(deadline: Instant) -> laravel::Result<()> {
    let remaining_ms = deadline.saturating_duration_since(Instant::now()).as_millis().max(1);
    let timeout = format!("{remaining_ms}ms");
    query!("SELECT set_config('statement_timeout', {timeout}, true)")
        .statement()
        .await?;
    Ok(())
}
