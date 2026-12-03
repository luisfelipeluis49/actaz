//! Dashboard widget for publication operations (#91; #90 adds tribunal freshness). One prop, computed here.

use serde::Serialize;

use crate::http::handlers::law::publication_reviews::{PublicationReviewRow, pending_rows};
use crate::models::{PublicationReviewPolicy, User};

const LISTED: usize = 5;

#[derive(Serialize)]
pub struct PublicationOpsWidget {
    /// Pending publication reviews of deadlines assigned to the user (#91).
    pub my_pending_reviews: usize,
    /// The first of them, by fatal date.
    pub my_reviews: Vec<PublicationReviewRow>,
}

/// `None` when the user may not view cases, so the widget is not rendered.
pub async fn widget(user: &User, firm_id: i64) -> laravel::Result<Option<PublicationOpsWidget>> {
    if !PublicationReviewPolicy::view_any(user, firm_id).await {
        return Ok(None);
    }

    let mine: Vec<PublicationReviewRow> = pending_rows(user, firm_id)
        .await?
        .into_iter()
        .filter(|row| row.assignee_id == Some(user.id))
        .collect();

    Ok(Some(PublicationOpsWidget {
        my_pending_reviews: mine.len(),
        my_reviews: mine.into_iter().take(LISTED).collect(),
    }))
}
