//! Moving a task card between Kanban columns.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use super::tasks::find_for_user;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{TaskPolicy, User, record_activity};

#[laravel::input]
#[validate(authenticated)]
pub struct TaskStatusForm {
    #[validate(
        required.message("Selecione uma coluna válida."),
        one_of(["todo", "in_progress", "done"]).message("Selecione uma coluna válida.")
    )]
    pub status: String,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(task_id): Params<i64>,
    Valid(form): Valid<TaskStatusForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut task = find_for_user(&user, ctx.firm.id, task_id).await?;
    user.authorize(TaskPolicy::update, &task).await?;

    let from = task.status.clone();
    if from == form.status {
        return Ok(Redirect::back());
    }

    let completed_at = if form.status == "done" {
        Some(laravel::now().timestamp())
    } else {
        None
    };

    update!(task {
        status: form.status,
        completed_at: completed_at,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "task.status_changed",
        Some("Task"),
        Some(task.id),
        json!({ "from": from, "to": task.status }),
    )
    .await?;

    Ok(Redirect::back())
}
