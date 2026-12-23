use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, LegalCase, User};

/// Areas that share the Agenda & Tasks board (`docs/domain/agenda.md`).
pub const AGENDA_AREAS: [&str; 3] = ["crm", "law", "adm"];
/// Kanban columns, in board order.
pub const TASK_STATUSES: [&str; 3] = ["todo", "in_progress", "done"];
pub const TASK_PRIORITIES: [&str; 3] = ["low", "normal", "high"];

pub const AGENDA_VIEW_PERMISSION: &str = "agenda.view";
pub const AGENDA_MANAGE_PERMISSION: &str = "agenda.manage";
pub const CASES_VIEW_PERMISSION: &str = "law.cases.view";

#[model]
pub struct Task {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: Option<i64>,
    pub collection_title_id: Option<i64>,
    pub assignee_id: Option<i64>,
    pub area: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub due_on: Option<civil::Date>,
    #[default]
    pub priority: String,
    pub completed_at: Option<Timestamp>,
    pub created_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct TaskPolicy;

#[policy]
impl TaskPolicy {
    pub async fn view(user: &User, task: &Task) -> bool {
        FirmUser::active_in_firm(user.id, task.firm_id)
            .await
            .map(|m| m.is_some())
            .unwrap_or(false)
            && can_view_linked_case(user.id, task.firm_id, task.legal_case_id).await
    }

    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, AGENDA_VIEW_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, AGENDA_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, task: &Task) -> bool {
        has_permission(user.id, task.firm_id, AGENDA_MANAGE_PERMISSION).await
            && can_view_linked_case(user.id, task.firm_id, task.legal_case_id).await
    }

    pub async fn delete(user: &User, task: &Task) -> bool {
        has_permission(user.id, task.firm_id, AGENDA_MANAGE_PERMISSION).await
            && can_view_linked_case(user.id, task.firm_id, task.legal_case_id).await
    }
}

/// Whether the user has the permission in this firm. An error counts as no.
pub async fn has_permission(user_id: i64, firm_id: i64, key: &str) -> bool {
    FirmUser::user_has_permission(user_id, firm_id, key)
        .await
        .unwrap_or(false)
}

/// Agenda items linked to a case are only visible to users who may view cases (`law.cases.view`) and, for a
/// sealed case, are on its allow-list (`LegalCase::can_view_id`, #28).
pub async fn can_view_linked_case(user_id: i64, firm_id: i64, legal_case_id: Option<i64>) -> bool {
    match legal_case_id {
        None => true,
        Some(_) => {
            has_permission(user_id, firm_id, CASES_VIEW_PERMISSION).await
                && LegalCase::can_view_id(user_id, firm_id, legal_case_id)
                    .await
                    .unwrap_or(false)
        }
    }
}

#[factory(Task)]
pub struct TaskFactory;

impl TaskFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Task> {
        create!(Task {
            firm_id: 1,
            area: "law",
            title: format!("Tarefa {}", fake.word()),
            status: "todo",
        })
    }
}
