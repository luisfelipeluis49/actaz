use laravel::{
    auth::{Access, policy},
    model::model,
};

use crate::models::{FirmUser, Profile, User};

#[model]
pub struct IntakeChecklistTemplate {
    pub id: i64,
    pub firm_id: i64,
    pub name: String,
    pub practice_area: Option<String>,
    pub items: serde_json::Value,
}

pub struct IntakeChecklistTemplatePolicy;

#[policy]
impl IntakeChecklistTemplatePolicy {
    pub async fn manage(user: &User, firm_id: i64) -> laravel::Result<Access> {
        if let Some(member) = FirmUser::active_in_firm(user.id, firm_id).await?
            && Profile::find_or_fail(member.profile_id).await?.name == "Administrator"
        {
            return Ok(Access::allow());
        }
        Ok(Access::deny(
            "Apenas administradores podem gerenciar modelos de checklist.",
        ))
    }
}
