//! Follow-ups (#36, ADR 0024): up to three internal reminders to contact a lead who asked for service and has not
//! replied (CRM legal rules, rule 7). Nothing here is ever sent to the lead.

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::opportunity::find_opportunity;
use crate::models::{ContactPolicy, FirmUser, Profile, User};

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_DUE: &str = "due";
pub const STATUS_DONE: &str = "done";
pub const STATUS_CANCELLED: &str = "cancelled";

/// Why a follow-up stopped before it was done.
pub const CANCEL_REPLIED: &str = "replied";
pub const CANCEL_LOST: &str = "lost";
pub const CANCEL_WON: &str = "won";
pub const CANCEL_CASE_OPENED: &str = "case_opened";
pub const CANCEL_MANUAL: &str = "manual";

pub const SUBJECT_TYPE: &str = "FollowUp";

#[model]
pub struct FollowUp {
    pub id: i64,
    pub firm_id: i64,
    pub opportunity_id: i64,
    pub contact_id: i64,
    pub sequence: i16,
    pub due_on: civil::Date,
    #[default]
    pub status: String,
    pub cancel_reason: Option<String>,
    pub responsible_member_id: Option<i64>,
    /// The last entry and the last case of the firm when the series of a known contact began: older ones are no answer.
    pub after_interaction_id: Option<i64>,
    pub after_case_id: Option<i64>,
    pub reminded_at: Option<Timestamp>,
    pub done_by_id: Option<i64>,
    pub done_at: Option<Timestamp>,
    pub cancelled_by_id: Option<i64>,
    pub cancelled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FollowUp {
    /// Still waiting to be done: pending (not due yet) or due.
    pub fn is_open(&self) -> bool {
        self.status == STATUS_PENDING || self.status == STATUS_DUE
    }
}

pub struct FollowUpPolicy;

#[policy]
impl FollowUpPolicy {
    /// Anyone who can see contacts sees their follow-ups, Collaborators included.
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    /// Administrators see every follow-up of the firm on the follow-ups page; everyone else sees their own.
    pub async fn view_all(user: &User, firm_id: i64) -> bool {
        Self::view_any(user, firm_id).await
            && matches!(profile_in(user.id, firm_id).await, Some((_, name)) if name == "Administrator")
    }

    /// Completing or cancelling a follow-up is part of the legal handling of the lead (rule 6; EOAB art. 1º II): only
    /// the responsible lawyer or an Administrator may do it. Unassigned follow-ups go to the Administrators.
    pub async fn handle(user: &User, follow_up: &FollowUp) -> bool {
        let Ok(opportunity) = find_opportunity(follow_up.firm_id, follow_up.opportunity_id).await else {
            return false;
        };
        Self::handle_assignment(user, follow_up, &opportunity).await
    }
}

/// Which follow-ups of a firm a user may complete or cancel (rule 6), worked out once per request so lists can flag
/// every row without a query each. [`FollowUpPolicy::handle`] uses the same rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlingScope {
    Assistant(i64),
    None,
    /// An AutonomousLawyer: the follow-ups this membership is responsible for.
    Responsible(i64),
    /// An Administrator: every follow-up of the firm.
    All,
}

impl HandlingScope {
    pub async fn for_user(user: &User, firm_id: i64) -> Self {
        let Some((member_id, profile)) = profile_in(user.id, firm_id).await else {
            return Self::None;
        };
        if profile == "SupervisedLawyer" && ContactPolicy::view_any(user, firm_id).await {
            return Self::Assistant(member_id);
        }
        if !ContactPolicy::create(user, firm_id).await {
            return Self::None;
        }
        match profile.as_str() {
            "Administrator" => Self::All,
            "AutonomousLawyer" => Self::Responsible(member_id),
            _ => Self::None,
        }
    }

    pub fn allows(self, responsible_member_id: Option<i64>, assistant_membership_id: Option<i64>) -> bool {
        match self {
            Self::None => false,
            Self::Assistant(id) => assistant_membership_id == Some(id),
            Self::Responsible(member_id) => responsible_member_id == Some(member_id),
            Self::All => true,
        }
    }
}

/// The active membership id and profile name of the user in the firm.
async fn profile_in(user_id: i64, firm_id: i64) -> Option<(i64, String)> {
    let member = FirmUser::active_in_firm(user_id, firm_id).await.ok()??;
    let profile = Profile::find(member.profile_id).await.ok()??;
    Some((member.id, profile.name))
}

impl FollowUpPolicy {
    pub async fn handle_assignment(
        user: &User,
        follow_up: &FollowUp,
        opportunity: &crate::models::opportunity::Opportunity,
    ) -> bool {
        match HandlingScope::for_user(user, follow_up.firm_id).await {
            HandlingScope::Assistant(_) => {
                crate::models::opportunity::OpportunityPolicy::assist(user, opportunity).await
            }
            scope => scope.allows(follow_up.responsible_member_id, None),
        }
    }
}
