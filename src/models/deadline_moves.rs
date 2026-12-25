//! A deadline whose publication went to another case (#519, `docs/domain/publications.md`). Nothing about the
//! deadline changes: its link to the publication carries a mark until a person says the deadline belongs where it is.
//! While the mark stands, the page asks for that check and the client portal does not show the deadline.

use std::collections::HashSet;

use laravel::db::{Builder, Condition};

use crate::models::{Deadline, PublicationDeadline};

impl Deadline {
    /// Ids of the firm's deadlines that carry the mark.
    pub fn with_moved_publication(firm_id: i64) -> Builder {
        PublicationDeadline::query()
            .filter(PublicationDeadline::firm_id.eq(firm_id) & PublicationDeadline::moved_at.is_not_null())
            .select_column(PublicationDeadline::deadline_id)
    }

    /// The firm's deadlines that are released to the client portal. Every portal reader goes through this: one that
    /// waits for the check may be another person's matter.
    pub fn released_to_portal(firm_id: i64) -> Condition {
        Deadline::firm_id.eq(firm_id)
            & Deadline::portal_visible.eq(true)
            & Deadline::cancelled_at.is_null()
            & Deadline::id.is_not_in(Deadline::with_moved_publication(firm_id))
    }

    /// The same ids, loaded, for a list of deadlines the caller already scoped to what the user sees.
    pub async fn moved_publication_ids(firm_id: i64) -> laravel::Result<HashSet<i64>> {
        Ok(PublicationDeadline::query()
            .filter(PublicationDeadline::firm_id.eq(firm_id) & PublicationDeadline::moved_at.is_not_null())
            .get()
            .await?
            .into_iter()
            .map(|link| link.deadline_id)
            .collect())
    }

    pub async fn has_moved_publication(&self) -> laravel::Result<bool> {
        PublicationDeadline::query()
            .filter(
                PublicationDeadline::firm_id.eq(self.firm_id)
                    & PublicationDeadline::deadline_id.eq(self.id)
                    & PublicationDeadline::moved_at.is_not_null(),
            )
            .exists()
            .await
    }

    /// Whether the mark is still a warning: a filed, met or cancelled deadline asks for nothing more. A filing that is
    /// returned brings the warning back.
    pub fn warns_of_moved_publication(&self) -> bool {
        self.change_refusal().is_none()
    }
}
