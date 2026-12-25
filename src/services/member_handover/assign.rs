//! The change of the responsible person, table by table.
//!
//! Each statement names the old person and the open state again. Between the reading of the work and its hand-over a
//! colleague may have finished an item or given it to somebody else, and that stays as they left it.

use std::collections::{BTreeMap, HashSet};

use laravel::db;

use super::successors::Successor;
use super::work::{OpenWork, Table};
use crate::models::FirmUser;

/// Who gives, who decided it, and who receives (`None` is "sem responsável").
pub(super) struct HandOver<'a> {
    pub member: &'a FirmUser,
    pub actor_id: i64,
    pub to: Option<&'a Successor>,
}

impl HandOver<'_> {
    /// Hands `items` over and returns those that did change hands.
    pub(super) async fn assign(&self, items: &[OpenWork]) -> laravel::Result<Vec<OpenWork>> {
        let mut tables: BTreeMap<Table, Vec<i64>> = BTreeMap::new();
        for item in items {
            tables.entry(item.table).or_default().push(item.id);
        }
        let mut changed = HashSet::new();
        for (table, ids) in tables {
            let done = match table {
                Table::Cases => self.cases(&ids).await?,
                Table::Deadlines => self.deadlines(&ids).await?,
                Table::Tasks => self.tasks(&ids).await?,
                Table::Appointments => self.appointments(&ids).await?,
                Table::Hearings => self.hearings(&ids).await?,
                Table::Examinations => self.examinations(&ids).await?,
                Table::Obligations => self.obligations(&ids).await?,
                Table::Opportunities => self.opportunities(&ids).await?,
                Table::Messages => self.messages(&ids).await?,
            };
            changed.extend(done.into_iter().map(|id| (table, id)));
        }
        let changed = items.iter().filter(|item| changed.contains(&(item.table, item.id)));
        Ok(changed.copied().collect())
    }

    /// Firm, old person and new person.
    fn people(&self) -> (i64, i64, Option<i64>) {
        let to = self.to.map(|successor| successor.user_id);
        (self.member.firm_id, self.member.user_id, to)
    }

    /// The open "sem movimentação" alerts of a case go to the same person.
    async fn cases(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let ((firm_id, from, to), now) = (self.people(), laravel::now().timestamp());
        let changed = db::query!(
            "UPDATE legal_cases SET responsible_user_id = {to}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids})
               AND responsible_user_id = {from} AND status NOT IN ('closed', 'archived')
             RETURNING id"
        )
        .select_as::<i64>()
        .await?;
        if !changed.is_empty() {
            let ids = changed.as_slice();
            db::query!(
                "UPDATE stagnation_alerts SET responsible_user_id = {to}, updated_at = {now}
                 WHERE firm_id = {firm_id} AND legal_case_id IN ({...ids}) AND status = 'open'"
            )
            .update()
            .await?;
        }
        Ok(changed)
    }

    /// A deadline keeps its place in the workflow: work that was started goes on with the new person.
    async fn deadlines(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let ((firm_id, from, to), now) = (self.people(), laravel::now().timestamp());
        db::query!(
            "UPDATE deadlines SET assignee_id = {to}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids})
               AND assignee_id = {from} AND completed_at IS NULL AND cancelled_at IS NULL
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    async fn tasks(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let ((firm_id, from, to), now) = (self.people(), laravel::now().timestamp());
        db::query!(
            "UPDATE tasks SET assignee_id = {to}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids}) AND assignee_id = {from} AND status <> 'done'
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    async fn appointments(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let (firm_id, from, to) = self.people();
        db::query!(
            "UPDATE appointments SET responsible_user_id = {to}
             WHERE firm_id = {firm_id} AND id IN ({...ids}) AND responsible_user_id = {from}
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    /// `updated_at` stays, here and for an examination: for `services::stagnation` its change is movement of the case,
    /// and a new responsible person is not.
    async fn hearings(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let (firm_id, from, to) = self.people();
        db::query!(
            "UPDATE hearings SET responsible_user_id = {to}
             WHERE firm_id = {firm_id} AND id IN ({...ids})
               AND responsible_user_id = {from} AND status NOT IN ('held', 'cancelled')
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    async fn examinations(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let (firm_id, from, to) = self.people();
        db::query!(
            "UPDATE expert_examinations SET responsible_user_id = {to}
             WHERE firm_id = {firm_id} AND id IN ({...ids})
               AND responsible_user_id = {from} AND status <> 'concluded'
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    async fn obligations(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let ((firm_id, from, to), actor_id) = (self.people(), self.actor_id);
        let changed = db::query!(
            "UPDATE document_obligations SET responsible_user_id = {to}, updated_by_user_id = {actor_id},
                 revision = revision + 1, updated_at = now()
             WHERE firm_id = {firm_id} AND id IN ({...ids}) AND responsible_user_id = {from} AND status = 'aberta'
             RETURNING id"
        )
        .select_as::<i64>()
        .await?;
        if !changed.is_empty() {
            let ids = changed.as_slice();
            db::query!(
                "INSERT INTO document_obligation_events (firm_id, obligation_id, action, actor_user_id)
                 SELECT firm_id, id, 'reassigned', {actor_id}::bigint FROM document_obligations
                 WHERE firm_id = {firm_id} AND id IN ({...ids})"
            )
            .statement()
            .await?;
        }
        Ok(changed)
    }

    /// The follow-ups of an opportunity go along by a trigger.
    async fn opportunities(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let (firm_id, from) = (self.member.firm_id, self.member.id);
        let to = self.to.map(|successor| successor.membership_id);
        db::query!(
            "UPDATE opportunities SET responsible_member_id = {to}, updated_at = now()
             WHERE firm_id = {firm_id} AND id IN ({...ids}) AND responsible_member_id = {from} AND status = 'open'
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }

    async fn messages(&self, ids: &[i64]) -> laravel::Result<Vec<i64>> {
        let ((firm_id, from, to), now) = (self.people(), laravel::now().timestamp());
        let assigned_by = to.map(|_| self.actor_id);
        let assigned_at = to.map(|_| now);
        db::query!(
            "UPDATE channel_capture_entries SET assigned_user_id = {to}, assigned_by_user_id = {assigned_by},
                 assigned_at = {assigned_at}, revision = revision + 1, updated_at = {now}
             WHERE firm_id = {firm_id} AND id IN ({...ids}) AND assigned_user_id = {from} AND status = 'pending'
             RETURNING id"
        )
        .select_as::<i64>()
        .await
    }
}
