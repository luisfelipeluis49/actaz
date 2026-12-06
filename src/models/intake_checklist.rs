use laravel::auth::{Access, policy};

use crate::models::{ContactPolicy, User};

pub struct IntakeChecklistPolicy;

#[policy]
impl IntakeChecklistPolicy {
    pub async fn manage(user: &User, firm_id: i64) -> Access {
        if ContactPolicy::create(user, firm_id).await {
            Access::allow()
        } else {
            Access::deny("Você precisa de permissão para editar contatos para alterar checklists.")
        }
    }
}
