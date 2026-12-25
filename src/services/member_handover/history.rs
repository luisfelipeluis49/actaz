//! What the hand-over leaves in the history of the cases, and the message to the people who took work over.

use std::collections::BTreeMap;

use serde_json::json;

use super::WorkKind;
use super::successors::Successor;
use super::work::OpenWork;
use crate::models::{FirmUser, record_activity};
use crate::services::notifications::events::active_users_with_permission;
use crate::services::notifications::{NotificationCategory, NotifyPayload, notify_users};

/// End of every action that a hand-over logs. `services::stagnation` leaves these rows out: a new responsible person is
/// not movement of the case.
pub const HANDED_OVER: &str = "handed_over";

/// Of the case itself, when its responsible lawyer changes (`services::member_handover` and the form of the case).
pub const RESPONSIBLE_CHANGED: &str = "legal_case.responsible_changed";

/// One item and its new person.
pub(super) struct Change {
    item: OpenWork,
    to_user_id: Option<i64>,
    /// The person sees this confidential case only because they are responsible for it now.
    gives_access: bool,
}

impl Change {
    /// `opened`: the confidential cases that open for the successor by this hand-over.
    pub(super) fn new(item: OpenWork, successor: Option<&Successor>, opened: &[i64]) -> Self {
        Self {
            item,
            to_user_id: successor.map(|successor| successor.user_id),
            gives_access: item.kind() == WorkKind::Cases && opened.contains(&item.id),
        }
    }
}

type Counts = BTreeMap<WorkKind, usize>;

pub(super) async fn write(actor_id: i64, member: &FirmUser, changes: &[Change]) -> laravel::Result<()> {
    let mut by_case: BTreeMap<(i64, Option<i64>), Counts> = BTreeMap::new();
    let mut by_person: BTreeMap<i64, Counts> = BTreeMap::new();
    for change in changes {
        let kind = change.item.kind();
        if kind == WorkKind::Cases {
            log_new_responsible(actor_id, member, change).await?;
        } else if let Some(case_id) = change.item.legal_case_id {
            let counts = by_case.entry((case_id, change.to_user_id)).or_default();
            *counts.entry(kind).or_insert(0) += 1;
        }
        if let Some(user_id) = change.to_user_id {
            *by_person.entry(user_id).or_default().entry(kind).or_insert(0) += 1;
        }
        log_item(actor_id, member, change).await?;
    }
    for ((case_id, to_user_id), counts) in by_case {
        let metadata = json!({ "from_user_id": member.user_id, "to_user_id": to_user_id, "work": counts });
        let action = format!("legal_case.{HANDED_OVER}");
        log(actor_id, member, &action, ("LegalCase", case_id), metadata).await?;
    }
    for (user_id, counts) in by_person {
        tell(actor_id, member, user_id, &counts).await?;
    }
    Ok(())
}

/// The same entry as when somebody changes the responsible lawyer on the page of the case, because it is a change of
/// access. `member_removed` keeps it out of `services::stagnation`.
async fn log_new_responsible(actor_id: i64, member: &FirmUser, change: &Change) -> laravel::Result<()> {
    let metadata = json!({
        "from": member.user_id, "to": change.to_user_id, "member_removed": true, "gives_access": change.gives_access,
    });
    let subject = ("LegalCase", change.item.id);
    log(actor_id, member, RESPONSIBLE_CHANGED, subject, metadata).await
}

/// Work with a history of its own, or without a case, gets its own entry.
async fn log_item(actor_id: i64, member: &FirmUser, change: &Change) -> laravel::Result<()> {
    let (subject, name) = match change.item.kind() {
        WorkKind::Deadlines => ("deadline", "deadline"),
        WorkKind::Tasks => ("Task", "task"),
        WorkKind::Opportunities => ("Opportunity", "opportunity"),
        _ => return Ok(()),
    };
    let metadata = json!({
        "legal_case_id": change.item.legal_case_id,
        "from_user_id": member.user_id,
        "to_user_id": change.to_user_id,
    });
    let action = format!("{name}.{HANDED_OVER}");
    log(actor_id, member, &action, (subject, change.item.id), metadata).await
}

async fn log(
    actor_id: i64,
    member: &FirmUser,
    action: &str,
    (subject, id): (&str, i64),
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(member.firm_id),
        Some(actor_id),
        action,
        Some(subject),
        Some(id),
        metadata,
    )
    .await?;
    Ok(())
}

/// One message with the numbers. It names no case, so it is safe for the sealed ones.
async fn tell(actor_id: i64, member: &FirmUser, user_id: i64, counts: &Counts) -> laravel::Result<()> {
    if user_id == actor_id {
        return Ok(());
    }
    let work: Vec<String> = counts.iter().map(|(kind, count)| in_words(*kind, *count)).collect();
    let payload = NotifyPayload {
        firm_id: member.firm_id,
        legal_case_id: None,
        category: NotificationCategory::DeadlineWorkflow,
        kind: "work_handed_over".to_owned(),
        title: "Trabalho transferido para você".to_owned(),
        body: format!(
            "Você assumiu o trabalho em aberto de uma pessoa que saiu do escritório: {}.",
            work.join(", ")
        ),
        link_url: Some("/erp".to_owned()),
        dedupe_key: None,
    };
    notify_users(&[user_id], &payload).await?;
    Ok(())
}

/// Some hidden work has no person any more. The people who manage the team cannot see it, so this names nothing.
pub(super) async fn tell_that_work_is_left(member: &FirmUser) -> laravel::Result<()> {
    let mut managers = active_users_with_permission(member.firm_id, "adm.users.manage").await?;
    managers.retain(|user_id| *user_id != member.user_id);
    let payload = NotifyPayload {
        firm_id: member.firm_id,
        legal_case_id: None,
        category: NotificationCategory::DeadlineWorkflow,
        kind: "hidden_work_left".to_owned(),
        title: "Trabalho sem responsável".to_owned(),
        body:
            "Uma pessoa saiu do escritório e parte do trabalho dela, de acesso restrito, ficou sem responsável. Peça \
               a quem vê todos os processos que escolha alguém."
                .to_owned(),
        link_url: None,
        dedupe_key: None,
    };
    notify_users(&managers, &payload).await?;
    Ok(())
}

fn in_words(kind: WorkKind, count: usize) -> String {
    let (one, many) = match kind {
        WorkKind::Cases => ("processo", "processos"),
        WorkKind::Deadlines => ("prazo", "prazos"),
        WorkKind::Tasks => ("tarefa", "tarefas"),
        WorkKind::Agenda => ("compromisso", "compromissos"),
        WorkKind::Obligations => ("vencimento", "vencimentos"),
        WorkKind::Opportunities => ("oportunidade", "oportunidades"),
        WorkKind::Messages => ("mensagem", "mensagens"),
    };
    format!("{count} {}", if count == 1 { one } else { many })
}
