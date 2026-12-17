use super::*;

pub struct CalendarEntryPolicy;

#[policy]
impl CalendarEntryPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, CALENDAR_VIEW_PERMISSION).await
    }

    /// Global entries are readable by every firm; firm entries only by their firm.
    pub async fn view(user: &User, entry: &CalendarEntry) -> bool {
        match entry.firm_id {
            Some(firm_id) => has(user, firm_id, CALENDAR_VIEW_PERMISSION).await,
            None => match FirmUser::active_for_user(user.id).await {
                Ok(Some(membership)) => has(user, membership.firm_id, CALENDAR_VIEW_PERMISSION).await,
                _ => false,
            },
        }
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await
    }

    /// Revising or revoking: only the owning firm's entries. Global reference data is read-only for firms.
    pub async fn update(user: &User, entry: &CalendarEntry) -> bool {
        match entry.firm_id {
            Some(firm_id) => entry.is_current && has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await,
            None => false,
        }
    }

    /// Approving or rejecting a suggestion for the user's own firm.
    pub async fn review_suggestion(user: &User, entry: &CalendarEntry) -> bool {
        if !entry.is_current || entry.status != CalendarEntryStatus::Suggested {
            return false;
        }
        let firm_id = match entry.firm_id {
            Some(firm_id) => firm_id,
            None => match FirmUser::active_for_user(user.id).await {
                Ok(Some(membership)) => membership.firm_id,
                _ => return false,
            },
        };
        has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await
    }
}

pub(super) async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
    FirmUser::user_has_permission(user.id, firm_id, permission)
        .await
        .unwrap_or(false)
}
