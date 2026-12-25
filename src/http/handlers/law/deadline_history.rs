//! The changes of a deadline's dates, as its page shows them (#519). Who sees the deadline sees its history.

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use super::deadline_details::member_name;
use crate::http::handlers::deadlines::MemberOption;
use crate::models::{Deadline, DeadlineChange, DeadlineChangeKind, User};

#[derive(Serialize)]
pub struct ChangeRow {
    id: i64,
    kind: DeadlineChangeKind,
    changed_at: Timestamp,
    /// `None` when the system made the change.
    changed_by_name: Option<String>,
    reason: Option<String>,
    previous_fatal_deadline: civil::Date,
    fatal_deadline: civil::Date,
    previous_soft_deadline: civil::Date,
    soft_deadline: civil::Date,
}

pub async fn change_rows(deadline: &Deadline, members: &[MemberOption]) -> laravel::Result<Vec<ChangeRow>> {
    let changes = DeadlineChange::all_for(deadline).await?;
    let mut rows = Vec::with_capacity(changes.len());
    for change in changes {
        rows.push(ChangeRow {
            id: change.id,
            kind: change.kind,
            changed_at: change.created_at,
            changed_by_name: author(change.changed_by_id, members).await?,
            reason: change.reason(),
            previous_fatal_deadline: change.previous_fatal_deadline,
            fatal_deadline: change.fatal_deadline,
            previous_soft_deadline: change.previous_soft_deadline,
            soft_deadline: change.soft_deadline,
        });
    }
    Ok(rows)
}

/// Someone who left the firm still answers for what they changed.
async fn author(id: Option<i64>, members: &[MemberOption]) -> laravel::Result<Option<String>> {
    match (member_name(members, id), id) {
        (None, Some(id)) => Ok(User::find(id).await?.map(|user| user.name)),
        (name, _) => Ok(name),
    }
}
