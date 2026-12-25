use laravel::db;

use crate::models::deadline_workflow::{DOUBLE_CHECK_PERMISSION, MANAGE_PERMISSION};
use crate::models::legal_case::SEALED_TITLE;
use crate::models::{
    Deadline, DeadlineReview, LEVEL_SIGILOSO, LegalCase, Publication, PublicationReview, StagnationAlert,
};
use crate::support::deadlines::format_date_br;

use super::{NotificationCategory, NotifyPayload, notify_users};

pub fn is_case_sealed(legal_case: &LegalCase) -> bool {
    legal_case.is_sealed || legal_case.effective_confidentiality_level() == LEVEL_SIGILOSO
}

pub fn safe_case_label(legal_case: &LegalCase) -> String {
    if is_case_sealed(legal_case) {
        return SEALED_TITLE.to_string();
    }
    let text = legal_case.text();
    if !text.title.trim().is_empty() {
        return text.title;
    }
    text.case_number
        .unwrap_or_else(|| format!("Processo #{}", legal_case.id))
}

async fn find_case(firm_id: i64, case_id: i64) -> laravel::Result<Option<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await
}

pub(crate) async fn active_users_with_permission(firm_id: i64, permission: &str) -> laravel::Result<Vec<i64>> {
    let rows = db::query!(
        "SELECT DISTINCT fu.user_id
         FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id}
           AND fu.active = true
           AND fu.status = 'ativo'
           AND fu.removed_at IS NULL
           AND p.key = {permission}
         ORDER BY fu.user_id ASC"
    )
    .select_as::<(i64,)>()
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// (a) Publication review opened or updated (#91, #101).
pub async fn notify_publication_review(
    publication: &Publication,
    deadline: &Deadline,
    review: &PublicationReview,
    updated: bool,
) -> laravel::Result<u64> {
    let Some(legal_case) = find_case(deadline.firm_id, deadline.legal_case_id).await? else {
        return Ok(0);
    };
    let sealed =
        is_case_sealed(&legal_case) || Publication::case_is_sealed(deadline.firm_id, publication.legal_case_id).await?;
    let recipients = publication_review_recipients(deadline, &legal_case).await?;
    let (title, body) = publication_review_copy(deadline, &legal_case, review, updated, sealed);

    notify_users(
        &recipients,
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::PublicationReview,
            kind: "publication_review".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/revisoes-publicacao/{}", review.id)),
            dedupe_key: None,
        },
    )
    .await
}

async fn publication_review_recipients(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    if let Some(id) = deadline.assignee_id.or(legal_case.responsible_user_id) {
        return Ok(vec![id]);
    }
    active_users_with_permission(deadline.firm_id, "adm.users.manage").await
}

fn publication_review_copy(
    deadline: &Deadline,
    legal_case: &LegalCase,
    review: &PublicationReview,
    updated: bool,
    sealed: bool,
) -> (String, String) {
    let verb = if updated { "atualizada" } else { "aberta" };
    if sealed {
        return (
            format!("{SEALED_TITLE} — revisão de publicação {verb}"),
            format!(
                "Uma publicação vinculada a um processo sigiloso sofreu alteração (prazo fatal em {}). Acesse o ActaZ para revisar.",
                format_date_br(deadline.fatal_deadline)
            ),
        );
    }
    let change = if review.kind == "cancelled" {
        "cancelada"
    } else {
        "alterada"
    };
    let label = safe_case_label(legal_case);
    (
        format!("Revisão de publicação {verb}"),
        format!(
            "A publicação do prazo \"{}\" ({label}) foi {change}. Prazo fatal atual em {}.",
            deadline.title,
            format_date_br(deadline.fatal_deadline)
        ),
    )
}

/// (b) Stagnation alert opened (#31, #101).
pub async fn notify_stagnation_alert(legal_case: &LegalCase, alert: &StagnationAlert) -> laravel::Result<u64> {
    let Some(recipient_id) = alert.responsible_user_id.or(legal_case.responsible_user_id) else {
        return Ok(0);
    };
    let (title, body) = stagnation_alert_copy(legal_case, alert);

    notify_users(
        &[recipient_id],
        &NotifyPayload {
            firm_id: alert.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::StagnationAlert,
            kind: "stagnation_alert".to_string(),
            title,
            body,
            link_url: Some("/erp/juridico/processos-parados".to_string()),
            dedupe_key: Some(format!("stagnation_alert:{}", alert.id)),
        },
    )
    .await
}

fn stagnation_alert_copy(legal_case: &LegalCase, alert: &StagnationAlert) -> (String, String) {
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — alerta de processo parado"),
            format!(
                "Um processo sigiloso atingiu {} dias sem movimentação. Acesse o ActaZ para verificar.",
                alert.days_without_movement
            ),
        );
    }
    let label = safe_case_label(legal_case);
    (
        "Alerta de processo parado".to_string(),
        format!(
            "O processo \"{label}\" atingiu {} dias sem movimentação (limite de {} dias).",
            alert.days_without_movement, alert.threshold_days
        ),
    )
}

/// (c1) Deadline assigned (or created with assignee != actor).
pub async fn notify_deadline_assigned(
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor_id: i64,
    assignee_id: i64,
) -> laravel::Result<u64> {
    if actor_id == assignee_id {
        return Ok(0);
    }
    let (title, body) = deadline_assigned_copy(deadline, legal_case);

    notify_users(
        &[assignee_id],
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::DeadlineWorkflow,
            kind: "deadline_assigned".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
            dedupe_key: None,
        },
    )
    .await
}

/// (c1b) A deadline came into being without a person, because the responsible person of its case left the firm. It goes
/// to those who can assign it and may see the case. When there is nobody like that, those who manage the team hear it
/// without the case.
pub async fn notify_deadline_without_person(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<u64> {
    let fatal = format_date_br(deadline.fatal_deadline);
    let mut payload = NotifyPayload {
        firm_id: deadline.firm_id,
        legal_case_id: Some(legal_case.id),
        category: NotificationCategory::DeadlineWorkflow,
        kind: "deadline_without_person".to_string(),
        title: "Prazo sem responsável".to_string(),
        body: format!("Um prazo com data fatal em {fatal} foi criado sem responsável. Abra o prazo e escolha alguém."),
        link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
        dedupe_key: Some(format!("deadline_without_person:{}", deadline.id)),
    };
    let assigners = people_who_assign(deadline).await?;
    if !assigners.is_empty() {
        return notify_users(&assigners, &payload).await;
    }
    payload.legal_case_id = None;
    payload.link_url = None;
    payload.body = format!(
        "Um prazo com data fatal em {fatal}, em um processo de acesso restrito, está sem responsável. Peça a quem vê \
         todos os processos que escolha alguém."
    );
    let managers = active_users_with_permission(deadline.firm_id, "adm.users.manage").await?;
    notify_users(&managers, &payload).await
}

/// The active members who may assign this deadline: they manage cases and may see this one.
pub(super) async fn people_who_assign(deadline: &Deadline) -> laravel::Result<Vec<i64>> {
    let mut able = Vec::new();
    for user_id in active_users_with_permission(deadline.firm_id, MANAGE_PERMISSION).await? {
        if LegalCase::can_view_id(user_id, deadline.firm_id, Some(deadline.legal_case_id)).await? {
            able.push(user_id);
        }
    }
    Ok(able)
}

fn deadline_assigned_copy(deadline: &Deadline, legal_case: &LegalCase) -> (String, String) {
    let fatal = format_date_br(deadline.fatal_deadline);
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — prazo atribuído"),
            format!("Um prazo em processo sigiloso foi atribuído a você (prazo fatal em {fatal})."),
        );
    }
    let label = safe_case_label(legal_case);
    (
        "Prazo atribuído a você".to_string(),
        format!(
            "O prazo \"{}\" ({label}) foi atribuído a você. Prazo fatal em {fatal}.",
            deadline.title
        ),
    )
}

/// (c2) Deadline filed and awaiting double-check (notifies eligible reviewers except the filer).
pub async fn notify_deadline_filed(deadline: &Deadline, legal_case: &LegalCase, filer_id: i64) -> laravel::Result<u64> {
    let recipients: Vec<i64> = active_users_with_permission(deadline.firm_id, DOUBLE_CHECK_PERMISSION)
        .await?
        .into_iter()
        .filter(|&id| id != filer_id)
        .collect();
    let (title, body) = deadline_filed_copy(deadline, legal_case);

    notify_users(
        &recipients,
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::DeadlineWorkflow,
            kind: "deadline_filed".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
            dedupe_key: None,
        },
    )
    .await
}

fn deadline_filed_copy(deadline: &Deadline, legal_case: &LegalCase) -> (String, String) {
    let fatal = format_date_br(deadline.fatal_deadline);
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — prazo aguardando conferência"),
            format!("Um protocolo em processo sigiloso aguarda dupla conferência (prazo fatal em {fatal})."),
        );
    }
    let label = safe_case_label(legal_case);
    (
        "Prazo aguardando dupla conferência".to_string(),
        format!(
            "O prazo \"{}\" ({label}) foi protocolado e aguarda conferência. Prazo fatal em {fatal}.",
            deadline.title
        ),
    )
}

/// (c3) Deadline filing returned to work. NEVER includes the return `reason` text!
pub async fn notify_deadline_returned(
    deadline: &Deadline,
    legal_case: &LegalCase,
    reviewer_id: i64,
) -> laravel::Result<u64> {
    let Some(assignee_id) = deadline.assignee_id.filter(|&id| id != reviewer_id) else {
        return Ok(0);
    };
    let (title, body) = deadline_returned_copy(deadline, legal_case);

    notify_users(
        &[assignee_id],
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::DeadlineWorkflow,
            kind: "deadline_returned".to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
            dedupe_key: None,
        },
    )
    .await
}

fn deadline_returned_copy(deadline: &Deadline, legal_case: &LegalCase) -> (String, String) {
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — protocolo devolvido"),
            "O protocolo de um prazo em processo sigiloso foi devolvido na conferência. Acesse o ActaZ para ver os detalhes."
                .to_string(),
        );
    }
    let label = safe_case_label(legal_case);
    (
        "Protocolo devolvido na conferência".to_string(),
        format!(
            "O protocolo do prazo \"{}\" ({label}) foi devolvido para ajustes. Acesse o ActaZ para consultar o motivo.",
            deadline.title
        ),
    )
}

/// (e) Court-calendar recalculation proposal created (#25, #101).
pub async fn notify_calendar_proposal(deadline: &Deadline, review: &DeadlineReview) -> laravel::Result<u64> {
    let Some(legal_case) = find_case(deadline.firm_id, deadline.legal_case_id).await? else {
        return Ok(0);
    };
    let Some(recipient_id) = deadline.assignee_id.or(legal_case.responsible_user_id) else {
        return Ok(0);
    };
    let (title, body) = calendar_proposal_copy(deadline, &legal_case, review);

    notify_users(
        &[recipient_id],
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::CalendarProposal,
            kind: "calendar_proposal".to_string(),
            title,
            body,
            link_url: Some("/erp/juridico/prazos".to_string()),
            dedupe_key: Some(format!("calendar_proposal:{}", review.id)),
        },
    )
    .await
}

fn calendar_proposal_copy(deadline: &Deadline, legal_case: &LegalCase, review: &DeadlineReview) -> (String, String) {
    let proposed = format_date_br(review.proposed_fatal_deadline);
    if is_case_sealed(legal_case) {
        return (
            format!("{SEALED_TITLE} — revisão de calendário forense"),
            format!(
                "Uma alteração no calendário forense propõe novo prazo fatal em {proposed}. Acesse o ActaZ para revisar."
            ),
        );
    }
    let label = safe_case_label(legal_case);
    let previous = format_date_br(review.previous_fatal_deadline);
    (
        "Proposta de recálculo por calendário forense".to_string(),
        format!(
            "O prazo \"{}\" ({label}) recebeu proposta de alteração do prazo fatal de {previous} para {proposed}.",
            deadline.title
        ),
    )
}
