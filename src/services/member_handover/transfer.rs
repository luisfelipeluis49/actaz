//! The hand-over itself. It runs inside the transaction that removes the member.

use std::collections::BTreeMap;

use laravel::db;

use super::history::{self, Change};
use super::successors::{Successor, successors};
use super::work::{OpenWork, Table, open_work, visible_cases};
use super::{Answer, Answers, Moved, WorkKind};
use crate::models::{CaseMember, FirmUser, LegalCase};
use crate::support::validation::field_error;

/// Gives the open work of `member` to the people whom the administrator chose, and writes it in the history of each case.
///
/// The work is read again here: the numbers on the page may be old. When something appeared that has no answer yet, the
/// removal is refused and the page asks again. Returns what the administrator may see of it.
pub async fn hand_over(actor_id: i64, member: &FirmUser, answers: &Answers) -> laravel::Result<Moved> {
    let items = open_work(member).await?;
    let team = successors(member).await?;
    let seen = visible_cases(actor_id, member.firm_id, &items).await?;
    let (shown, hidden): (Vec<OpenWork>, Vec<OpenWork>) = items
        .into_iter()
        .partition(|item| item.legal_case_id.is_none_or(|id| seen.contains(&id)));

    let mut moved = Moved::new();
    let mut changes = Vec::new();
    for kind in WorkKind::ALL {
        let mine: Vec<OpenWork> = shown.iter().filter(|item| item.kind() == kind).copied().collect();
        if mine.is_empty() {
            continue;
        }
        let successor = chosen(kind, answers, &team)?;
        if let Some(successor) = successor {
            ensure_access(successor, member.firm_id, kind, &mine).await?;
        }
        assign(member, actor_id, successor, &mine).await?;
        moved.insert(kind, mine.len());
        changes.extend(mine.into_iter().map(|item| Change::new(item, successor)));
    }
    for item in hidden {
        let keeper = keeper(member, &team, &item).await?;
        assign(member, actor_id, keeper, &[item]).await?;
        changes.push(Change::new(item, keeper));
    }
    history::write(actor_id, member, &changes).await?;
    Ok(moved)
}

/// The person chosen for this kind; `None` is "sem responsável".
fn chosen<'a>(kind: WorkKind, answers: &Answers, team: &'a [Successor]) -> laravel::Result<Option<&'a Successor>> {
    match answers.get(&kind) {
        None => Err(field_error(kind.as_str(), "Escolha quem assume antes de remover.")),
        Some(Answer::Nobody) if kind.needs_a_person() => {
            Err(field_error(kind.as_str(), "Um prazo não pode ficar sem responsável."))
        }
        Some(Answer::Nobody) => Ok(None),
        Some(Answer::Person(user_id)) => team
            .iter()
            .find(|successor| successor.user_id == *user_id && successor.may_take(kind))
            .map(Some)
            .ok_or_else(|| {
                field_error(
                    kind.as_str(),
                    "Escolha um membro ativo que possa assumir este trabalho.",
                )
            }),
    }
}

/// Access to a sealed case is a decision of its own, so a hand-over never gives it. Whoever becomes responsible for a
/// case that is only confidential may see it from then on, as on the page of the case.
async fn ensure_access(successor: &Successor, firm_id: i64, kind: WorkKind, items: &[OpenWork]) -> laravel::Result<()> {
    let seen = visible_cases(successor.user_id, firm_id, items).await?;
    let mut closed: Vec<i64> = items
        .iter()
        .filter_map(|item| item.legal_case_id)
        .filter(|id| !seen.contains(id))
        .collect();
    closed.sort_unstable();
    closed.dedup();
    if kind == WorkKind::Cases && !closed.is_empty() {
        closed = only_sealed(firm_id, closed).await?;
    }
    if closed.is_empty() {
        return Ok(());
    }
    let count = match closed.len() {
        1 => "1 processo sigiloso ou confidencial".to_owned(),
        many => format!("{many} processos sigilosos ou confidenciais"),
    };
    let name = &successor.name;
    Err(field_error(
        kind.as_str(),
        &format!("{name} não tem acesso a {count}. Dê o acesso na página do processo ou escolha outra pessoa."),
    ))
}

async fn only_sealed(firm_id: i64, cases: Vec<i64>) -> laravel::Result<Vec<i64>> {
    let sealed = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.is_in(cases) & LegalCase::is_sealed.eq(true))
        .get()
        .await?;
    Ok(sealed.into_iter().map(|legal_case| legal_case.id).collect())
}

/// Who takes an item that the administrator may not know about: somebody who may already see its case, first the
/// responsible lawyer, then the people on its list. Only a deadline without any such person stops the removal, and the
/// message does not say why.
async fn keeper<'a>(
    member: &FirmUser,
    team: &'a [Successor],
    item: &OpenWork,
) -> laravel::Result<Option<&'a Successor>> {
    let Some(case_id) = item.legal_case_id else {
        return Ok(None);
    };
    let legal_case = LegalCase::find_or_fail(case_id).await?;
    let listed: Vec<i64> = CaseMember::for_case(case_id)
        .await?
        .into_iter()
        .map(|entry| entry.user_id)
        .collect();
    let mut able: Vec<&Successor> = team
        .iter()
        .filter(|successor| successor.may_take(item.kind()))
        .collect();
    able.sort_by_key(|successor| {
        let responsible = legal_case.responsible_user_id == Some(successor.user_id);
        (!responsible, !listed.contains(&successor.user_id))
    });
    for successor in able {
        if LegalCase::can_view_id(successor.user_id, member.firm_id, Some(case_id)).await? {
            return Ok(Some(successor));
        }
    }
    if item.kind().needs_a_person() {
        return Err(field_error(
            "member",
            "Não foi possível remover este membro. Peça a um administrador que vê todos os processos do escritório.",
        ));
    }
    Ok(None)
}

/// Changes the responsible person of `items`, which are all of one kind.
async fn assign(
    member: &FirmUser,
    actor_id: i64,
    successor: Option<&Successor>,
    items: &[OpenWork],
) -> laravel::Result<()> {
    let mut tables: BTreeMap<Table, Vec<i64>> = BTreeMap::new();
    for item in items {
        tables.entry(item.table).or_default().push(item.id);
    }
    let user_id = successor.map(|successor| successor.user_id);
    let membership_id = successor.map(|successor| successor.membership_id);
    for (table, ids) in tables {
        match table {
            Table::Cases => assign_cases(member.firm_id, user_id, &ids).await?,
            Table::Opportunities => assign_opportunities(member.firm_id, membership_id, &ids).await?,
            Table::Messages => assign_messages(member.firm_id, actor_id, user_id, &ids).await?,
            Table::Obligations => assign_obligations(member.firm_id, actor_id, user_id, &ids).await?,
            Table::Deadlines | Table::Tasks => assign_to_do(member.firm_id, table, user_id, &ids).await?,
            Table::Appointments | Table::Hearings | Table::Examinations => {
                assign_dates(member.firm_id, table, user_id, &ids).await?;
            }
        }
    }
    Ok(())
}

/// The open "sem movimentação" alerts of a case go to the same person.
async fn assign_cases(firm_id: i64, user_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE legal_cases SET responsible_user_id = {user_id}, updated_at = {now}
         WHERE firm_id = {firm_id} AND id IN ({...ids})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE stagnation_alerts SET responsible_user_id = {user_id}, updated_at = {now}
         WHERE firm_id = {firm_id} AND legal_case_id IN ({...ids}) AND status = 'open'"
    )
    .update()
    .await?;
    Ok(())
}

/// A deadline keeps its place in the workflow: work that was started goes on with the new person.
async fn assign_to_do(firm_id: i64, table: Table, user_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let query = if table == Table::Deadlines {
        db::query!(
            "UPDATE deadlines SET assignee_id = {user_id}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids})"
        )
    } else {
        db::query!(
            "UPDATE tasks SET assignee_id = {user_id}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids})"
        )
    };
    query.update().await?;
    Ok(())
}

/// `updated_at` stays: for `services::stagnation` a change of a hearing or an examination is movement of the case, and
/// a new responsible person is not.
async fn assign_dates(firm_id: i64, table: Table, user_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    let query = match table {
        Table::Hearings => db::query!(
            "UPDATE hearings SET responsible_user_id = {user_id} WHERE firm_id = {firm_id} AND id IN ({...ids})"
        ),
        Table::Examinations => db::query!(
            "UPDATE expert_examinations SET responsible_user_id = {user_id}
             WHERE firm_id = {firm_id} AND id IN ({...ids})"
        ),
        _ => db::query!(
            "UPDATE appointments SET responsible_user_id = {user_id} WHERE firm_id = {firm_id} AND id IN ({...ids})"
        ),
    };
    query.update().await?;
    Ok(())
}

async fn assign_obligations(firm_id: i64, actor_id: i64, user_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    db::query!(
        "UPDATE document_obligations SET responsible_user_id = {user_id}, updated_by_user_id = {actor_id},
             revision = revision + 1, updated_at = now()
         WHERE firm_id = {firm_id} AND id IN ({...ids})"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO document_obligation_events (firm_id, obligation_id, action, actor_user_id)
         SELECT firm_id, id, 'reassigned', {actor_id}::bigint FROM document_obligations
         WHERE firm_id = {firm_id} AND id IN ({...ids})"
    )
    .statement()
    .await?;
    Ok(())
}

/// The follow-ups of an opportunity go along by a trigger.
async fn assign_opportunities(firm_id: i64, membership_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    db::query!(
        "UPDATE opportunities SET responsible_member_id = {membership_id}, updated_at = now()
         WHERE firm_id = {firm_id} AND id IN ({...ids})"
    )
    .update()
    .await?;
    Ok(())
}

async fn assign_messages(firm_id: i64, actor_id: i64, user_id: Option<i64>, ids: &[i64]) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let assigned_by = user_id.map(|_| actor_id);
    let assigned_at = user_id.map(|_| now);
    db::query!(
        "UPDATE channel_capture_entries SET assigned_user_id = {user_id}, assigned_by_user_id = {assigned_by},
             assigned_at = {assigned_at}, revision = revision + 1, updated_at = {now}
         WHERE firm_id = {firm_id} AND id IN ({...ids})"
    )
    .update()
    .await?;
    Ok(())
}
