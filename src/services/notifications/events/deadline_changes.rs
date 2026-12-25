//! Notices about a deadline that changed after it was given to someone (#519). The reason of a change is never in them.

use laravel::time::civil::Date;

use crate::models::legal_case::SEALED_TITLE;
use crate::models::{Deadline, LegalCase};
use crate::services::deadline_assignees::{recipients, who_can_decide};
use crate::services::notifications::{NotificationCategory, NotifyPayload, notify_users};
use crate::support::deadlines::format_date_br;

use super::{is_case_sealed, others, recipients_and_checkers, safe_case_label, team_managers};

/// The date moved, or the deadline was corrected without moving it.
pub async fn notify_deadline_date_changed(
    before: &Deadline,
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor_id: i64,
) -> laravel::Result<u64> {
    let people = others(recipients(deadline, legal_case).await?, actor_id);
    let new = format_date_br(deadline.fatal_deadline);
    let change = if before.fatal_deadline == deadline.fatal_deadline {
        format!("O prazo fatal continua em {new}.")
    } else {
        format!("Prazo fatal: de {} para {new}.", format_date_br(before.fatal_deadline))
    };
    send(
        &people,
        deadline,
        legal_case,
        "deadline_changed",
        ("prazo alterado", &change),
        None,
    )
    .await
}

/// The publication the deadline came from is now on another case. One notice for each move; it never says which.
pub async fn notify_publication_moved(
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor_id: i64,
) -> laravel::Result<u64> {
    let people = others(recipients(deadline, legal_case).await?, actor_id);
    let change = "A publicação deste prazo foi movida para outro processo. O prazo continua neste, com a mesma data: \
                  confira.";
    let what = ("prazo: publicação movida", change);
    send(&people, deadline, legal_case, "deadline_changed", what, None).await
}

pub async fn notify_deadline_cancelled(
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor_id: i64,
) -> laravel::Result<u64> {
    let people = others(recipients(deadline, legal_case).await?, actor_id);
    let change = format!("Ele venceria em {}.", format_date_br(deadline.fatal_deadline));
    let what = ("prazo cancelado", change.as_str());
    send(&people, deadline, legal_case, "deadline_cancelled", what, None).await
}

/// Nobody answers for the deadline, or a person who can no longer do the work. Once for each person and fatal date; the
/// reminders go on. When nobody can take it, those who manage the team hear about it too, without the case.
pub async fn notify_needs_assignee(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<u64> {
    let people = recipients(deadline, legal_case).await?;
    let (title, why) = match deadline.assignee_id {
        Some(_) => (
            "prazo precisa de novo responsável",
            "Quem respondia por ele não pode mais atendê-lo.",
        ),
        None => (
            "prazo sem responsável",
            "Ninguém responde por ele ainda: escolha uma pessoa.",
        ),
    };
    let change = format!("{why} Prazo fatal em {}.", format_date_br(deadline.fatal_deadline));
    let once = format!(
        "deadline_needs_assignee:{}:{}:{}",
        deadline.id,
        deadline.assignee_id.unwrap_or(0),
        deadline.fatal_deadline
    );
    let what = (title, change.as_str());
    let kind = "deadline_needs_assignee";
    let sent = send(&people, deadline, legal_case, kind, what, Some(once.clone())).await?;
    if !who_can_decide(legal_case).await?.is_empty() {
        return Ok(sent);
    }
    let mut managers = team_managers(deadline.firm_id).await?;
    managers.retain(|id| !people.contains(id));
    let hidden = without_the_case(deadline, kind, once);
    Ok(sent + notify_users(&managers, &hidden).await?)
}

/// For people who may not know which case it is: only that somebody has to be given access.
fn without_the_case(deadline: &Deadline, kind: &str, once: String) -> NotifyPayload {
    let fatal = format_date_br(deadline.fatal_deadline);
    NotifyPayload {
        firm_id: deadline.firm_id,
        legal_case_id: None,
        category: NotificationCategory::DeadlineWorkflow,
        kind: kind.to_string(),
        title: "Prazo sem responsável".to_string(),
        body: format!(
            "Um prazo com data fatal em {fatal}, em um processo de acesso restrito, está sem responsável. Peça a quem \
             vê todos os processos que escolha alguém."
        ),
        link_url: None,
        dedupe_key: Some(once),
    }
}

/// A portal date of the same act arrived for a deadline whose date stays as it is: set by hand, already filed, or
/// earlier than the new count. Whoever may check a filed one hears it too.
/// `counted` is the fatal date the engine gives with the portal date.
pub async fn notify_portal_date_kept(
    deadline: &Deadline,
    legal_case: &LegalCase,
    communication_id: i64,
    counted: Option<Date>,
) -> laravel::Result<u64> {
    let people = recipients_and_checkers(deadline, legal_case).await?;
    let fatal = format_date_br(deadline.fatal_deadline);
    let why = if deadline.hand_basis.is_some() {
        format!("A data informada manualmente ({fatal}) foi mantida.")
    } else if deadline.awaits_double_check() {
        format!(
            "O prazo já foi protocolado e a data ({fatal}) foi mantida; se ele for devolvido na conferência, corrija a \
             data."
        )
    } else {
        format!("A data em vigor ({fatal}) é mais cedo do que a nova contagem e foi mantida.")
    };
    let count = counted
        .filter(|date| *date != deadline.fatal_deadline)
        .map(|date| {
            format!(
                " Contado também pela ciência no portal, o prazo fatal seria {}.",
                format_date_br(date)
            )
        })
        .unwrap_or_default();
    let change =
        format!("O Domicílio Judicial Eletrônico registrou ciência do mesmo ato. {why}{count} Confira a data.");
    let what = ("ciência no portal: confira o prazo", change.as_str());
    let once = format!("deadline_portal_kept:{}:{communication_id}", deadline.id);
    send(&people, deadline, legal_case, "deadline_portal_kept", what, Some(once)).await
}

/// `what` is the title in lower case and one sentence. A sealed case gives neither its name nor the deadline's.
async fn send(
    people: &[i64],
    deadline: &Deadline,
    legal_case: &LegalCase,
    kind: &str,
    (what, sentence): (&str, &str),
    dedupe_key: Option<String>,
) -> laravel::Result<u64> {
    let (title, body) = if is_case_sealed(legal_case) {
        (
            format!("{SEALED_TITLE} — {what}"),
            format!("Prazo em processo sigiloso. {sentence}"),
        )
    } else {
        let label = safe_case_label(legal_case);
        (
            capitalized(what),
            format!("Prazo \"{}\" ({label}). {sentence}", deadline.title),
        )
    };
    notify_users(
        people,
        &NotifyPayload {
            firm_id: deadline.firm_id,
            legal_case_id: Some(legal_case.id),
            category: NotificationCategory::DeadlineWorkflow,
            kind: kind.to_string(),
            title,
            body,
            link_url: Some(format!("/erp/juridico/prazos/{}", deadline.id)),
            dedupe_key,
        },
    )
    .await
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}
