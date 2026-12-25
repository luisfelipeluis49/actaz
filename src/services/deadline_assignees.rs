//! Who may be responsible for a deadline (#519, ADR 0097): one rule for every place that chooses a person, namely an
//! active member who may work on deadlines (`law.cases.manage`) and may see the case, not only by an emergency access.
//! Anyone else would get a 404 on the deadline and no notice, and nobody would do the work.
//!
//! Access can also end after the choice (taken off the team, case made confidential or sealed, another profile). That
//! is read from the current rules each time, never stored, so no change of access can be missed.

use std::collections::BTreeSet;

use laravel::db::{self, Condition};
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::{MANAGE_PERMISSION, WorkflowStatus, invalid};
use crate::models::{CaseMember, Deadline, FirmUser, LegalCase, LegalCasePolicy, User, record_activity};

const VIEW_PERMISSION: &str = "law.cases.view";
const ADMIN_PERMISSION: &str = "adm.users.manage";

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct Person {
    pub id: i64,
    pub name: String,
}

/// The people a form offers for one case.
#[derive(Default, Serialize)]
pub struct Candidates {
    pub eligible: Vec<Person>,
    /// Members who could take the work but may not see this case, and whom the user may put on its team. Always empty
    /// for a sealed case: its allow-list has its own page and permission.
    pub addable: Vec<Person>,
}

/// The person chosen in a form, and whether to put them on the case's team in the same step.
#[derive(Clone, Copy, Default)]
pub struct Choice {
    pub assignee_id: Option<i64>,
    pub add_to_team: bool,
}

/// Whether this member could do the work of a deadline of this case. An emergency access ends after some hours, long
/// before the deadline, so it is not enough.
pub async fn can_take(user_id: i64, firm_id: i64, legal_case_id: i64) -> laravel::Result<bool> {
    Ok(may_work(user_id, firm_id).await?
        && LegalCase::query()
            .filter(LegalCase::id.eq(legal_case_id) & LegalCase::lastingly_visible_to(user_id, firm_id))
            .exists()
            .await?)
}

async fn may_work(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    Ok(
        FirmUser::user_has_permission(user_id, firm_id, MANAGE_PERMISSION).await?
            && FirmUser::user_has_permission(user_id, firm_id, VIEW_PERMISSION).await?,
    )
}

/// The people to offer to `actor` for a deadline of this case, by name.
pub async fn candidates(actor: &User, legal_case: &LegalCase) -> laravel::Result<Candidates> {
    let may_add = may_add_to_team(actor, legal_case).await;
    let mut found = Candidates::default();
    for person in members_with(legal_case.firm_id, MANAGE_PERMISSION).await? {
        if can_take(person.id, legal_case.firm_id, legal_case.id).await? {
            found.eligible.push(person);
        } else if may_add && may_work(person.id, legal_case.firm_id).await? {
            found.addable.push(person);
        }
    }
    Ok(found)
}

/// The members who may answer for a hearing or an examination: they can open the case, whatever their role.
pub async fn members_who_see(legal_case: &LegalCase) -> laravel::Result<Vec<Person>> {
    let mut people = Vec::new();
    for person in members_with(legal_case.firm_id, VIEW_PERMISSION).await? {
        if LegalCase::can_view_id(person.id, legal_case.firm_id, Some(legal_case.id)).await? {
            people.push(person);
        }
    }
    Ok(people)
}

/// The rule of [`members_who_see`] for one person.
pub async fn can_open(user_id: i64, legal_case: &LegalCase) -> laravel::Result<bool> {
    let firm_id = legal_case.firm_id;
    Ok(FirmUser::user_has_permission(user_id, firm_id, VIEW_PERMISSION).await?
        && LegalCase::can_view_id(user_id, firm_id, Some(legal_case.id)).await?)
}

/// Whoever sees the case only by an emergency access may not give access to anybody (#519, ADR 0064).
async fn may_add_to_team(actor: &User, legal_case: &LegalCase) -> bool {
    LegalCasePolicy::manage_access(actor, legal_case).await
}

/// Refuses a person who could not do the work. With `add_to_team`, a member who only lacks access to a case that is
/// not sealed joins its team instead. Call it in the transaction that saves the deadline.
pub async fn settle(actor: &User, legal_case: &LegalCase, choice: Choice) -> laravel::Result<()> {
    let Some(assignee_id) = choice.assignee_id else {
        return Ok(());
    };
    let firm_id = legal_case.firm_id;
    if can_take(assignee_id, firm_id, legal_case.id).await? {
        return Ok(());
    }
    let addable = may_add_to_team(actor, legal_case).await && may_work(assignee_id, firm_id).await?;
    if !addable {
        // The same words whether the person is unknown, may not work on deadlines, or is not on a sealed case.
        return Err(invalid(
            "assignee_id",
            "Selecione um advogado ativo do escritório, com acesso a este processo.",
        ));
    }
    if !choice.add_to_team {
        return Err(invalid(
            "assignee_id",
            "Esta pessoa não tem acesso ao processo. Marque a opção de incluí-la na equipe ou escolha outra.",
        ));
    }
    CaseMember::add(firm_id, legal_case.id, assignee_id, Some(actor.id)).await?;
    record_activity(
        Some(firm_id),
        Some(actor.id),
        "legal_case.member_added",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "user_id": assignee_id }),
    )
    .await?;
    Ok(())
}

/// Whether the deadline waits for someone to answer for it: it has nobody, or a person who can no longer do its work.
/// A filed deadline waits for the double check, not for them; if it is returned, it needs someone again.
pub async fn needs_new_assignee(deadline: &Deadline) -> laravel::Result<bool> {
    let open = deadline.cancelled_at.is_none()
        && !matches!(deadline.workflow(), WorkflowStatus::Filed | WorkflowStatus::Completed);
    if !open {
        return Ok(false);
    }
    match deadline.assignee_id {
        Some(assignee_id) => Ok(!can_take(assignee_id, deadline.firm_id, deadline.legal_case_id).await?),
        None => Ok(true),
    }
}

/// The firm's deadlines in `scope` that need a responsible person ([`needs_new_assignee`]), the nearest fatal date
/// first.
pub async fn stranded(firm_id: i64, scope: Condition) -> laravel::Result<Vec<Deadline>> {
    let waiting = Deadline::firm_id.eq(firm_id)
        & Deadline::completed_at.is_null()
        & Deadline::cancelled_at.is_null()
        & (Deadline::workflow_status.is_null() | Deadline::workflow_status.ne(WorkflowStatus::Filed))
        & scope;
    let mut found = Deadline::query()
        .filter(waiting.clone() & Deadline::assignee_id.is_null())
        .get()
        .await?;
    let assignees: BTreeSet<i64> = Deadline::query()
        .filter(waiting.clone() & Deadline::assignee_id.is_not_null())
        .pluck(Deadline::assignee_id)
        .await?
        .into_iter()
        .flatten()
        .collect();
    for assignee_id in assignees {
        let mut theirs = waiting.clone() & Deadline::assignee_id.eq(assignee_id);
        if may_work(assignee_id, firm_id).await? {
            let theirs_to_see = LegalCase::query()
                .filter(LegalCase::lastingly_visible_to(assignee_id, firm_id))
                .select_column(LegalCase::id);
            theirs &= Deadline::legal_case_id.is_not_in(theirs_to_see);
        }
        found.extend(Deadline::query().filter(theirs).get().await?);
    }
    found.sort_by_key(|deadline| (deadline.fatal_deadline, deadline.id));
    Ok(found)
}

/// Who hears about a deadline: its responsible person and, when they can't do the work or nobody is responsible, the
/// people who can take it or give it to someone. Someone who can only read about it never hears it alone.
pub async fn recipients(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    let mut people = Vec::new();
    if let Some(assignee_id) = deadline.assignee_id {
        if can_take(assignee_id, legal_case.firm_id, legal_case.id).await? {
            return Ok(vec![assignee_id]);
        }
        if sees(assignee_id, legal_case).await? {
            people.push(assignee_id);
        }
    }
    let mut others = who_can_decide(legal_case).await?;
    if others.is_empty() {
        others = who_hears(None, legal_case).await?;
    }
    people.extend(others.into_iter().filter(|id| deadline.assignee_id != Some(*id)));
    Ok(people)
}

/// The people who can take a deadline of this case or give it to someone, which needs the same rights: the lawyer of
/// the case, else the administrators, else everybody who can. Empty when nobody can: then the managers of the team have
/// to give someone access (`notify_needs_assignee`).
pub async fn who_can_decide(legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    let (firm_id, case_id) = (legal_case.firm_id, legal_case.id);
    if let Some(lawyer_id) = legal_case.responsible_user_id
        && can_take(lawyer_id, firm_id, case_id).await?
    {
        return Ok(vec![lawyer_id]);
    }
    for permission in [ADMIN_PERMISSION, MANAGE_PERMISSION] {
        let mut people = Vec::new();
        for member in members_with(firm_id, permission).await? {
            if can_take(member.id, firm_id, case_id).await? {
                people.push(member.id);
            }
        }
        if !people.is_empty() {
            return Ok(people);
        }
    }
    Ok(Vec::new())
}

/// Who hears about a hearing or an examination: `person` while they see the case, else its lawyer, else the
/// administrators, else anyone who works on cases. Never nobody while someone may see the case.
pub async fn who_hears(person: Option<i64>, legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    for user_id in [person, legal_case.responsible_user_id].into_iter().flatten() {
        if sees(user_id, legal_case).await? {
            return Ok(vec![user_id]);
        }
    }
    for permission in [ADMIN_PERMISSION, MANAGE_PERMISSION] {
        let mut people = Vec::new();
        for member in members_with(legal_case.firm_id, permission).await? {
            if sees(member.id, legal_case).await? {
                people.push(member.id);
            }
        }
        if !people.is_empty() {
            return Ok(people);
        }
    }
    Ok(Vec::new())
}

async fn sees(user_id: i64, legal_case: &LegalCase) -> laravel::Result<bool> {
    Ok(FirmUser::active_in_firm(user_id, legal_case.firm_id).await?.is_some()
        && LegalCase::can_view_id(user_id, legal_case.firm_id, Some(legal_case.id)).await?)
}

/// The firm's active members whose profile holds `permission`, by name.
async fn members_with(firm_id: i64, permission: &str) -> laravel::Result<Vec<Person>> {
    db::query!(
        "SELECT DISTINCT u.id, u.name, lower(u.name) AS sorted
         FROM firm_user fu
         JOIN users u ON u.id = fu.user_id
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id}
           AND fu.active = true
           AND fu.status = 'ativo'
           AND fu.removed_at IS NULL
           AND p.key = {permission}
         ORDER BY sorted, u.id"
    )
    .select_as::<Person>()
    .await
}
