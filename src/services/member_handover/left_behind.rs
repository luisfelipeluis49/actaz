//! Open work of people who were removed before the hand-over existed, or that came to them since (#519).
//!
//! Nothing gives this work to somebody by itself: the software can't know who that should be. The page of the team shows
//! that it exists, and an administrator hands it over with the questions of the removal.

use laravel::db;

use super::{Answers, Moved, hand_over, visible_counts};
use crate::models::FirmUser;
use crate::services::user_lifecycle::member_error;

/// Whether `member` was removed and still has open work that `viewer_id` may see.
pub async fn left_work_behind(viewer_id: i64, member: &FirmUser) -> laravel::Result<bool> {
    Ok(is_gone(member).await? && !visible_counts(viewer_id, member).await?.is_empty())
}

/// Hands the open work of a removed member over. The lock of the firm makes it wait for a removal at the same time, so
/// nothing goes to somebody who is leaving. Its strength is that of `member_removal`, for the same reason.
pub async fn hand_left_work_over(actor_id: i64, member: &FirmUser, answers: &Answers) -> laravel::Result<Moved> {
    db::transaction(async |_| {
        db::query!("SELECT id FROM firms WHERE id = {member.firm_id} FOR NO KEY UPDATE")
            .scalar::<i64>()
            .await?;
        if !is_gone(member).await? {
            return Err(member_error("Esta pessoa ainda faz parte do escritório."));
        }
        hand_over(actor_id, member, answers).await
    })
    .await
}

/// Removed, and not back with a second membership, whose work is their own.
async fn is_gone(member: &FirmUser) -> laravel::Result<bool> {
    let here = db::query!(
        "SELECT 1 FROM firm_user
         WHERE firm_id = {member.firm_id} AND user_id = {member.user_id} AND removed_at IS NULL LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(here.is_none())
}
