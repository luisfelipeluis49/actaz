use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::task::can_view_linked_case;
use crate::models::{Task, TaskPolicy, User, record_activity};
use crate::services::agenda::{ensure_linkable_case, ensure_member};

#[laravel::input]
#[validate(authenticated)]
pub struct TaskForm {
    #[validate(
        required.message("Informe o título da tarefa."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(max_length(5000).message("Use no máximo :max caracteres."))]
    pub description: Option<String>,
    #[validate(
        required.message("Selecione uma área válida."),
        one_of(["crm", "law", "adm"]).message("Selecione uma área válida.")
    )]
    pub area: String,
    #[validate(
        required.message("Selecione uma prioridade válida."),
        one_of(["low", "normal", "high"]).message("Selecione uma prioridade válida.")
    )]
    pub priority: String,
    pub assignee_id: Option<i64>,
    #[validate(date.message("Informe uma data válida."))]
    pub due_on: Option<civil::Date>,
    pub legal_case_id: Option<i64>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<TaskForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaskPolicy::create, ctx.firm.id).await?;
    ensure_member(ctx.firm.id, form.assignee_id, "assignee_id").await?;
    ensure_linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;
    let task = create!(Task {
        firm_id: ctx.firm.id,
        legal_case_id: form.legal_case_id,
        assignee_id: form.assignee_id,
        area: form.area,
        title: form.title,
        description: form.description,
        status: "todo",
        due_on: form.due_on,
        priority: form.priority,
        created_by_id: Some(user.id),
    })
    .await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "task.created",
        Some("Task"),
        Some(task.id),
        json!({
            "area": task.area,
            "status": task.status,
            "priority": task.priority,
            "assignee_id": task.assignee_id,
            "legal_case_id": task.legal_case_id,
            "due_on": task.due_on,
        }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Tarefa criada."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(task_id): Params<i64>,
    Valid(form): Valid<TaskForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut task = find_for_user(&user, ctx.firm.id, task_id).await?;
    user.authorize(TaskPolicy::update, &task).await?;
    ensure_member(ctx.firm.id, form.assignee_id, "assignee_id").await?;
    ensure_linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;

    let changed = changed_fields(&task, &form);

    update!(task {
        title: form.title,
        description: form.description,
        area: form.area,
        priority: form.priority,
        assignee_id: form.assignee_id,
        due_on: form.due_on,
        legal_case_id: form.legal_case_id,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "task.updated",
        Some("Task"),
        Some(task.id),
        json!({ "fields": changed }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Tarefa atualizada."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(task_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let task = find_for_user(&user, ctx.firm.id, task_id).await?;
    user.authorize(TaskPolicy::delete, &task).await?;

    let (id, title, status) = (task.id, task.title.clone(), task.status.clone());
    task.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "task.deleted",
        Some("Task"),
        Some(id),
        json!({ "title": title, "status": status }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Tarefa excluída."))
}

/// The firm's task, or `404` when it belongs to another firm or is linked to a case the user may not view.
pub async fn find_for_user(user: &User, firm_id: i64, task_id: i64) -> laravel::Result<Task> {
    let Some(task) = Task::query()
        .filter(Task::id.eq(task_id) & Task::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if !can_view_linked_case(user.id, firm_id, task.legal_case_id).await {
        return Err(laravel::abort(404));
    }

    Ok(task)
}

fn changed_fields(task: &Task, form: &TaskForm) -> Vec<&'static str> {
    [
        ("title", task.title != form.title),
        ("description", task.description != form.description),
        ("area", task.area != form.area),
        ("priority", task.priority != form.priority),
        ("assignee_id", task.assignee_id != form.assignee_id),
        ("due_on", task.due_on != form.due_on),
        ("legal_case_id", task.legal_case_id != form.legal_case_id),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect()
}
