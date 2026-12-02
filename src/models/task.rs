use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};

#[model]
pub struct Task {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: Option<i64>,
    pub assignee_id: Option<i64>,
    pub area: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub due_on: Option<civil::Date>,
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
