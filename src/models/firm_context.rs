use crate::models::{Firm, FirmUser, User};

/// The firm a request or a job works in, with the user's active membership in it.
pub struct FirmContext {
    pub firm: Firm,
    pub membership: FirmUser,
}

impl FirmContext {
    pub async fn resolve_for_user(user: &User) -> laravel::Result<Self> {
        let Some(membership) = Box::pin(FirmUser::active_for_user(user.id)).await? else {
            return Err(laravel::abort(403));
        };

        let firm = Box::pin(Firm::find_or_fail(membership.firm_id)).await?;

        Ok(Self { firm, membership })
    }

    /// The user's active membership in this firm, for work that already knows its firm (a job, the assistant): the
    /// user's first active firm may be another one by then.
    pub async fn resolve_in_firm(user: &User, firm_id: i64) -> laravel::Result<Self> {
        let Some(membership) = Box::pin(FirmUser::active_in_firm(user.id, firm_id)).await? else {
            return Err(laravel::abort(403));
        };
        let firm = Box::pin(Firm::find_or_fail(firm_id)).await?;

        Ok(Self { firm, membership })
    }
}
