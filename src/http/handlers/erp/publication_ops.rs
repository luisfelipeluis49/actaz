//! Dashboard widget for publication operations: deadline reviews (#91) and tribunal freshness (#90). One prop,
//! computed here.

use serde::Serialize;

use crate::http::handlers::law::publication_reviews::{PublicationReviewRow, pending_rows};
use crate::models::{DjenTribunalPolicy, PublicationReviewPolicy, User};
use crate::services::publications::freshness::{StaleTribunal, stale_tribunals_today, unsearched_cases};

const LISTED: usize = 5;

#[derive(Serialize)]
pub struct PublicationOpsWidget {
    /// Pending publication reviews of deadlines assigned to the user (#91).
    pub my_pending_reviews: usize,
    /// The first of them, by fatal date.
    pub my_reviews: Vec<PublicationReviewRow>,
    /// Tribunals of the user's active cases without a DJEN batch for N business days (#90); needs
    /// `law.publications.view`.
    pub stale_tribunals: Vec<StaleTribunal>,
    /// The user's cases that the import cannot search for by number (#519); needs the same permission.
    pub unsearched_cases: usize,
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

    let (stale_tribunals, unsearched_cases) = if DjenTribunalPolicy::view_any(user, firm_id).await {
        let stale = stale_tribunals_today(user.id, firm_id).await?;
        (stale, unsearched_cases(user.id, firm_id).await?)
    } else {
        (Vec::new(), 0)
    };

    Ok(Some(PublicationOpsWidget {
        my_pending_reviews: mine.len(),
        my_reviews: mine.into_iter().take(LISTED).collect(),
        stale_tribunals,
        unsearched_cases,
    }))
}
