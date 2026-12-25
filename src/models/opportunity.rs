use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{ContactPolicy, FirmUser, Profile, User};

pub const PRACTICE_AREAS: [&str; 9] = [
    "civel",
    "trabalhista",
    "previdenciario",
    "criminal",
    "familia",
    "tributario",
    "empresarial",
    "consumidor",
    "outro",
];

pub const LOSS_REASONS: [&str; 7] = [
    "preco",
    "concorrencia",
    "fora_do_escopo",
    "conflito_interesses",
    "sem_retorno",
    "desistencia",
    "outro",
];

#[model]
pub struct Opportunity {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    pub stage_id: i64,
    pub title: String,
    #[default]
    pub practice_area: String,
    pub responsible_member_id: Option<i64>,
    pub assistant_membership_id: Option<i64>,
    #[default]
    pub status: String,
    pub won_at: Option<Timestamp>,
    pub lost_at: Option<Timestamp>,
    pub loss_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Opportunity {
    /// The practice area (`support::practice_areas`) of a case that comes from this opportunity. `None` for `outro`, which
    /// has no single area.
    pub fn case_area(&self) -> Option<&'static str> {
        case_area(&self.practice_area)
    }
}

fn case_area(funnel_area: &str) -> Option<&'static str> {
    match funnel_area {
        "civel" => Some("direito-civil"),
        "trabalhista" => Some("direito-do-trabalho"),
        "previdenciario" => Some("direito-previdenciario"),
        "criminal" => Some("direito-penal"),
        "familia" => Some("direito-de-familia-e-sucessoes"),
        "tributario" => Some("direito-tributario"),
        "empresarial" => Some("direito-empresarial"),
        "consumidor" => Some("direito-do-consumidor"),
        _ => None,
    }
}

pub async fn find_opportunity(firm_id: i64, id: i64) -> laravel::Result<Opportunity> {
    Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm_id) & Opportunity::id.eq(id))
        .first_or_fail()
        .await
}

pub struct OpportunityPolicy;

#[policy]
impl OpportunityPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    pub async fn assist(user: &User, opportunity: &Opportunity) -> bool {
        Self::view_any(user, opportunity.firm_id).await
            && FirmUser::active_in_firm(user.id, opportunity.firm_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|member| {
                    member.supervision_kind.is_some()
                        && opportunity.assistant_membership_id == Some(member.id)
                        && member.supervisor_membership_id.is_some()
                        && member.supervisor_membership_id == opportunity.responsible_member_id
                })
    }

    pub async fn set_assistant(user: &User, opportunity: &Opportunity) -> bool {
        match Self::conflict_role(user, opportunity.firm_id).await {
            Some((_, true)) => true,
            Some((id, false)) => opportunity.responsible_member_id == Some(id),
            None => false,
        }
    }

    pub async fn manage_conflicts(user: &User, firm_id: i64) -> bool {
        ContactPolicy::create(user, firm_id).await && Self::conflict_role(user, firm_id).await.is_some()
    }

    pub async fn clear_conflicts(user: &User, opportunity: &Opportunity) -> bool {
        if !ContactPolicy::create(user, opportunity.firm_id).await {
            return false;
        }
        match Self::conflict_role(user, opportunity.firm_id).await {
            Some((_, true)) => true,
            Some((membership_id, false)) => opportunity.responsible_member_id == Some(membership_id),
            None => false,
        }
    }

    async fn conflict_role(user: &User, firm_id: i64) -> Option<(i64, bool)> {
        let membership = FirmUser::active_in_firm(user.id, firm_id).await.ok()??;
        let profile = Profile::find_or_fail(membership.profile_id).await.ok()?;
        match profile.name.as_str() {
            "Administrator" => Some((membership.id, true)),
            "AutonomousLawyer" => Some((membership.id, false)),
            // TODO(#40): A registered intern needs a supervising lawyer and the required notice.
            _ => None,
        }
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        Self::view_any(user, firm_id).await
            && FirmUser::user_has_permission(user.id, firm_id, "crm.funnel.manage")
                .await
                .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::{PRACTICE_AREAS, case_area};
    use crate::support::practice_areas::is_practice_area;

    #[test]
    fn every_area_of_the_funnel_except_other_has_one_area_of_a_case() {
        for area in PRACTICE_AREAS {
            assert_eq!(case_area(area).is_some_and(is_practice_area), area != "outro", "{area}");
        }
    }
}
