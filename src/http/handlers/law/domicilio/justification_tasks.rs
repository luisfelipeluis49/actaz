//! The internal task J4 suggests for a private company's citation not confirmed in 3 business days: document the
//! justa causa (CPC Art. 246 §1º-B) to avoid the fine of up to 5% (§1º-C). Created on a lawyer's click.

use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use super::{communication_path, field_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::domicilio::{
    DomicilioCommunication, DomicilioPolicy, OUTCOME_CITATION_NOT_CONFIRMED, SUBJECT_COMMUNICATION,
};
use crate::models::{LegalCase, Task, User, record_activity};
use crate::services::domicilio::evaluation::JUSTIFICATION_TASK_TITLE;

/// For the lawyer of the case, or for whoever clicked when that lawyer left, is suspended or may not see the case
/// (#519).
async fn create_task(user: &User, firm_id: i64, communication: &DomicilioCommunication) -> laravel::Result<Task> {
    let responsible = match communication.legal_case_id {
        Some(case_id) => {
            let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
            legal_case.active_responsible().await?
        }
        None => None,
    };
    create!(Task {
        firm_id: firm_id,
        legal_case_id: communication.legal_case_id,
        assignee_id: responsible.or(Some(user.id)),
        area: "law".to_string(),
        title: JUSTIFICATION_TASK_TITLE.to_string(),
        description: Some(
            "Citação eletrônica de pessoa jurídica de direito privado não confirmada em 3 dias úteis no Domicílio \
             Judicial Eletrônico. Sem justa causa, multa de até 5% do valor da causa (art. 246, § 1º-C, CPC)."
                .to_string()
        ),
        status: "todo".to_string(),
        due_on: communication.suggested_task_due_on,
        priority: "high".to_string(),
        created_by_id: Some(user.id),
    })
    .await
}

pub async fn store(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut communication = DomicilioCommunication::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(DomicilioPolicy::work, &communication).await?;
    if communication.outcome != OUTCOME_CITATION_NOT_CONFIRMED {
        return Err(field_error(
            "task",
            "Esta comunicação não tem alerta de citação não confirmada.",
        ));
    }
    if communication.task_id.is_some() {
        return Err(field_error("task", "A tarefa já foi criada."));
    }

    let task = create_task(&user, ctx.firm.id, &communication).await?;
    update!(communication { task_id: Some(task.id) }).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "domicilio.justification_task_created",
        Some(SUBJECT_COMMUNICATION),
        Some(communication.id),
        json!({ "task_id": task.id }),
    )
    .await?;

    Ok(Redirect::to(communication_path(communication.id)).with("status", "Tarefa criada."))
}
