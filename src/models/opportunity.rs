use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{ContactPolicy, FirmUser, User};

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
    #[default]
    pub status: String,
    pub won_at: Option<Timestamp>,
    pub lost_at: Option<Timestamp>,
    pub loss_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct OpportunityPolicy;

#[policy]
impl OpportunityPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        ContactPolicy::view_any(user, firm_id).await
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        Self::view_any(user, firm_id).await
            && FirmUser::user_has_permission(user.id, firm_id, "crm.funnel.manage")
                .await
                .unwrap_or(false)
    }
}
