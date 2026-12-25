//! Notices about a deadline that changed after it was given to someone (#519). The reason of a change is never in them.

use crate::models::legal_case::SEALED_TITLE;
use crate::models::{Deadline, LegalCase};
use crate::services::deadline_assignees::recipients;
use crate::services::notifications::{NotificationCategory, NotifyPayload, notify_users};
use crate::support::deadlines::format_date_br;

use super::{is_case_sealed, others, safe_case_label};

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

/// The responsible person can no longer do the work. Once for each person and fatal date; the reminders go on.
pub async fn notify_needs_assignee(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<u64> {
    let people = recipients(deadline, legal_case).await?;
    let change = format!(
        "Quem respondia por ele não pode mais atendê-lo. Prazo fatal em {}.",
        format_date_br(deadline.fatal_deadline)
    );
    let once = format!(
        "deadline_needs_assignee:{}:{}:{}",
        deadline.id,
        deadline.assignee_id.unwrap_or(0),
        deadline.fatal_deadline
    );
    let what = ("prazo precisa de novo responsável", change.as_str());
    send(
        &people,
        deadline,
        legal_case,
        "deadline_needs_assignee",
        what,
        Some(once),
    )
    .await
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
            format!("Um prazo em processo sigiloso mudou. {sentence}"),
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
