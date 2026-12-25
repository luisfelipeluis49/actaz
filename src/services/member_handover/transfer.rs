//! The hand-over itself. It runs inside the transaction that removes the member.

use super::assign::HandOver;
use super::history::{self, Change};
use super::sight::{Access, Sight};
use super::successors::{Successor, successors};
use super::work::{OpenWork, open_work};
use super::{Answer, Answers, Moved, WorkKind};
use crate::models::{CaseMember, FirmUser, LEVEL_CONFIDENCIAL, LegalCase};
use crate::support::validation::field_error;

/// Gives the open work of `member` to the people whom the administrator chose, and writes it in the history of each case.
///
/// The work is read again here: the numbers on the page may be old. When something appeared that has no answer yet, the
/// removal is refused and the page asks again. Returns what the administrator may see of it.
pub async fn hand_over(actor_id: i64, member: &FirmUser, answers: &Answers) -> laravel::Result<Moved> {
    let items = open_work(member).await?;
    let team = successors(member).await?;
    let sight = Sight::of(actor_id, member.firm_id, &items, Access::Now).await?;
    let (shown, hidden): (Vec<OpenWork>, Vec<OpenWork>) = items.into_iter().partition(|item| sight.covers(item));

    let mut moved = Moved::new();
    let mut changes = Vec::new();
    for kind in WorkKind::ALL {
        let mine: Vec<OpenWork> = shown.iter().filter(|item| item.kind() == kind).copied().collect();
        if mine.is_empty() {
            continue;
        }
        let to = chosen(kind, answers, &team)?;
        let opened = match to {
            Some(successor) => ensure_access(successor, member.firm_id, kind, &mine).await?,
            None => Vec::new(),
        };
        let done = HandOver { member, actor_id, to }.assign(&mine).await?;
        if kind == WorkKind::Cases && to.is_none() {
            ensure_somebody_sees(member, &done).await?;
        }
        if !done.is_empty() {
            moved.insert(kind, done.len());
        }
        changes.extend(done.into_iter().map(|item| Change::new(item, to, &opened)));
    }
    changes.extend(hand_hidden_work_over(actor_id, member, &team, hidden).await?);
    history::write(actor_id, member, &changes).await?;
    Ok(moved)
}

/// Work that the administrator may not see. When some of it stays without a person, those who manage the team hear
/// that it happened, without a case and without a number: nobody else would ever look for it.
async fn hand_hidden_work_over(
    actor_id: i64,
    member: &FirmUser,
    team: &[Successor],
    hidden: Vec<OpenWork>,
) -> laravel::Result<Vec<Change>> {
    let mut changes = Vec::new();
    let mut nobody = false;
    for item in hidden {
        let to = keeper(member, team, &item).await?;
        let done = HandOver { member, actor_id, to }.assign(&[item]).await?;
        nobody |= to.is_none() && !done.is_empty();
        changes.extend(done.into_iter().map(|item| Change::new(item, to, &[])));
    }
    if nobody {
        history::tell_that_work_is_left(member).await?;
    }
    Ok(changes)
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

/// Refuses a successor who may not see an item, and returns the confidential cases that open for them.
///
/// Access to a sealed case is a decision of its own, so a hand-over never gives it. Whoever becomes responsible for a
/// case that is only confidential sees it from then on, as on the page of the case; the dialog says so before.
async fn ensure_access(
    successor: &Successor,
    firm_id: i64,
    kind: WorkKind,
    items: &[OpenWork],
) -> laravel::Result<Vec<i64>> {
    let sight = Sight::of(successor.user_id, firm_id, items, Access::Lasting).await?;
    let mut closed: Vec<i64> = items
        .iter()
        .filter(|item| !sight.covers_case(item))
        .filter_map(|item| item.legal_case_id)
        .collect();
    closed.sort_unstable();
    closed.dedup();
    let mut opened = Vec::new();
    if kind == WorkKind::Cases && !closed.is_empty() {
        let sealed = only_sealed(firm_id, &closed).await?;
        opened = closed.into_iter().filter(|id| !sealed.contains(id)).collect();
        closed = sealed;
    }
    let name = &successor.name;
    if !closed.is_empty() {
        let cases = match closed.len() {
            1 => "1 processo sigiloso ou confidencial".to_owned(),
            many => format!("{many} processos sigilosos ou confidenciais"),
        };
        let message =
            format!("{name} não tem acesso a {cases}. Dê o acesso na página do processo ou escolha outra pessoa.");
        return Err(field_error(kind.as_str(), &message));
    }
    if items.iter().any(|item| !sight.covers_document(item)) {
        let message = format!("{name} não pode ver um dos documentos deste trabalho. Escolha outra pessoa.");
        return Err(field_error(kind.as_str(), &message));
    }
    Ok(opened)
}

/// "Sem responsável" may not leave a confidential case without anybody of its team, as on the page of the case.
async fn ensure_somebody_sees(member: &FirmUser, cases: &[OpenWork]) -> laravel::Result<()> {
    let ids: Vec<i64> = cases.iter().map(|item| item.id).collect();
    let confidential = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(member.firm_id)
                & LegalCase::id.is_in(ids)
                & LegalCase::is_sealed.eq(false)
                & LegalCase::confidentiality_level.eq(LEVEL_CONFIDENCIAL),
        )
        .get()
        .await?;
    for legal_case in confidential {
        // The leaver is still a member here, and may be on the team as well.
        let team = CaseMember::with_access(&legal_case).await?;
        if team.iter().all(|user_id| *user_id == member.user_id) {
            return Err(field_error(
                WorkKind::Cases.as_str(),
                "Um processo confidencial ficaria sem nenhuma pessoa que o veja. Escolha quem assume os processos.",
            ));
        }
    }
    Ok(())
}

async fn only_sealed(firm_id: i64, cases: &[i64]) -> laravel::Result<Vec<i64>> {
    let sealed = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.is_in(cases.to_vec()) & LegalCase::is_sealed.eq(true))
        .get()
        .await?;
    Ok(sealed.into_iter().map(|legal_case| legal_case.id).collect())
}

/// Who takes an item that the administrator may not know about: somebody who may already see it, first the responsible
/// lawyer of its case, then the people on its list. Only a deadline without any such person stops the removal, and the
/// message does not say why.
async fn keeper<'a>(
    member: &FirmUser,
    team: &'a [Successor],
    item: &OpenWork,
) -> laravel::Result<Option<&'a Successor>> {
    let (responsible, listed) = people_of_case(item).await?;
    let mut able: Vec<&Successor> = team
        .iter()
        .filter(|successor| successor.may_take(item.kind()))
        .collect();
    able.sort_by_key(|successor| {
        let first = responsible == Some(successor.user_id);
        (!first, !listed.contains(&successor.user_id))
    });
    for successor in able {
        let sight = Sight::of(successor.user_id, member.firm_id, &[*item], Access::Lasting).await?;
        if sight.covers(item) {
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

/// The responsible lawyer of the item's case, and the people on its list.
async fn people_of_case(item: &OpenWork) -> laravel::Result<(Option<i64>, Vec<i64>)> {
    let Some(case_id) = item.legal_case_id else {
        return Ok((None, Vec::new()));
    };
    let responsible = LegalCase::find_or_fail(case_id).await?.responsible_user_id;
    let listed = CaseMember::for_case(case_id).await?;
    Ok((responsible, listed.into_iter().map(|entry| entry.user_id).collect()))
}
