//! A list of deadlines that has to be cut (#519): the open ones come first, the nearest fatal date on top, then the
//! closed ones, the latest first. So a cut takes away old work and never a deadline that is still running, and the
//! caller gets the total to say that there is more.

use laravel::db::Condition;

use crate::models::Deadline;

pub struct Listed {
    pub deadlines: Vec<Deadline>,
    pub total: u64,
}

impl Listed {
    pub fn truncated(&self) -> bool {
        self.total > self.deadlines.len() as u64
    }
}

/// At most `limit` deadlines of `scope`.
pub async fn open_first(scope: Condition, limit: u64) -> laravel::Result<Listed> {
    let open = Deadline::completed_at.is_null() & Deadline::cancelled_at.is_null();
    let closed = Deadline::completed_at.is_not_null() | Deadline::cancelled_at.is_not_null();
    let total = Deadline::query().filter(scope.clone()).count().await?;
    let mut deadlines = Deadline::query()
        .filter(scope.clone() & open)
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(limit)
        .get()
        .await?;
    let room = limit.saturating_sub(deadlines.len() as u64);
    if room > 0 {
        let latest = Deadline::query()
            .filter(scope & closed)
            .order_by(Deadline::fatal_deadline.desc())
            .order_by(Deadline::id.desc())
            .limit(room)
            .get()
            .await?;
        deadlines.extend(latest);
    }
    Ok(Listed { deadlines, total })
}
