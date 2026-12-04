use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;

use crate::models::{ContactPolicy, FirmUser, Profile, User};

#[model]
pub struct Proposal {
    pub id: i64,
    pub firm_id: i64,
    pub opportunity_id: i64,
    pub series_id: Option<i64>,
    pub version: i32,
    pub created_by: i64,
    pub status: String,
    pub currency: String,
    #[serde(skip)]
    pub terms: String,
    #[serde(skip)]
    pub issuance: Option<String>,
    pub sent_on: Option<Date>,
    pub valid_until: Option<Date>,
    pub resolved_on: Option<Date>,
    pub created_at: Timestamp,
}

pub struct ProposalPolicy;

#[policy]
impl ProposalPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        // TODO(#124): define permissions and the supervising lawyer requirement for interns.
        Self::view_any(user, firm_id).await
            && matches!(
                profile_name(user, firm_id).await.as_deref(),
                Some("Administrator" | "AutonomousLawyer")
            )
    }
}

pub(super) async fn profile_name(user: &User, firm_id: i64) -> Option<String> {
    let membership = FirmUser::active_in_firm(user.id, firm_id).await.ok()??;
    Some(Profile::find_or_fail(membership.profile_id).await.ok()?.name)
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalEventKind {
    Created,
    Sent,
    Accepted,
    Rejected,
    Expired,
    Confirmed,
}

impl ProposalEventKind {
    pub fn action(self) -> &'static str {
        match self {
            Self::Created => "proposal.created",
            Self::Sent => "proposal.sent",
            Self::Accepted => "proposal.accepted",
            Self::Rejected => "proposal.rejected",
            Self::Expired => "proposal.expired",
            Self::Confirmed => "proposal.confirmed",
        }
    }
}
