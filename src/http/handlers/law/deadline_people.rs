//! The people a form may offer for one case (#519): they can see it, and for a deadline they can do its work.

use laravel::auth::Authenticated;
use laravel::prelude::Enum;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::http::handlers::deadlines::find_firm_case;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DeadlinePolicy, User};
use crate::services::deadline_assignees::{Candidates, candidates, members_who_see};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Deadline,
    /// A hearing or an expert examination: the person only has to see the case.
    CourtEvent,
}

#[laravel::query]
pub struct PeopleQuery {
    pub legal_case_id: i64,
    pub purpose: Option<Purpose>,
}

/// Read-only. Asked by the forms when a case is chosen; the server checks the person again when the form is saved.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<PeopleQuery>,
) -> laravel::Result<Json<Candidates>> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;
    let legal_case = find_firm_case(&user, ctx.firm.id, query.legal_case_id).await?;
    let people = match query.purpose.unwrap_or(Purpose::Deadline) {
        Purpose::Deadline => candidates(&user, &legal_case).await?,
        Purpose::CourtEvent => Candidates {
            eligible: members_who_see(&legal_case).await?,
            addable: Vec::new(),
        },
    };
    Ok(Json(people))
}
