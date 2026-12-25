//! Which work of a member is still open.

use std::collections::BTreeMap;

use laravel::db;
use serde::Serialize;

use super::sight::{Access, Sight};
use crate::models::FirmUser;

/// The kinds of work, in the order in which they are handed over. Cases come first: whoever becomes responsible for a
/// confidential case may see it, and then may take its deadlines too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    Cases,
    Deadlines,
    Tasks,
    /// Appointments, hearings and expert examinations.
    Agenda,
    /// "Vencimentos e obrigações".
    Obligations,
    Opportunities,
    /// Messages of the capture inbox that wait for an answer.
    Messages,
}

impl WorkKind {
    pub const ALL: [WorkKind; 7] = [
        WorkKind::Cases,
        WorkKind::Deadlines,
        WorkKind::Tasks,
        WorkKind::Agenda,
        WorkKind::Obligations,
        WorkKind::Opportunities,
        WorkKind::Messages,
    ];

    /// The name of the field and of the number on the page.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkKind::Cases => "cases",
            WorkKind::Deadlines => "deadlines",
            WorkKind::Tasks => "tasks",
            WorkKind::Agenda => "agenda",
            WorkKind::Obligations => "obligations",
            WorkKind::Opportunities => "opportunities",
            WorkKind::Messages => "messages",
        }
    }

    /// A missed deadline cannot be repaired, so it never goes without a person.
    pub fn needs_a_person(self) -> bool {
        self == WorkKind::Deadlines
    }
}

/// The table that holds an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Table {
    Cases,
    Deadlines,
    Tasks,
    Appointments,
    Hearings,
    Examinations,
    Obligations,
    Opportunities,
    Messages,
}

impl Table {
    fn parse(name: &str) -> laravel::Result<Self> {
        Ok(match name {
            "legal_cases" => Table::Cases,
            "deadlines" => Table::Deadlines,
            "tasks" => Table::Tasks,
            "appointments" => Table::Appointments,
            "hearings" => Table::Hearings,
            "expert_examinations" => Table::Examinations,
            "document_obligations" => Table::Obligations,
            "opportunities" => Table::Opportunities,
            "channel_capture_entries" => Table::Messages,
            other => return Err(laravel::Error::msg(format!("unknown table of open work: {other}"))),
        })
    }

    fn kind(self) -> WorkKind {
        match self {
            Table::Cases => WorkKind::Cases,
            Table::Deadlines => WorkKind::Deadlines,
            Table::Tasks => WorkKind::Tasks,
            Table::Appointments | Table::Hearings | Table::Examinations => WorkKind::Agenda,
            Table::Obligations => WorkKind::Obligations,
            Table::Opportunities => WorkKind::Opportunities,
            Table::Messages => WorkKind::Messages,
        }
    }
}

/// One open item, and the case and the document that decide who may see it.
#[derive(Clone, Copy, Debug)]
pub struct OpenWork {
    pub(super) table: Table,
    pub id: i64,
    pub legal_case_id: Option<i64>,
    pub document_id: Option<i64>,
}

impl OpenWork {
    pub fn kind(&self) -> WorkKind {
        self.table.kind()
    }
}

/// Everything that waits for this member, also what the administrator may not see.
pub async fn open_work(member: &FirmUser) -> laravel::Result<Vec<OpenWork>> {
    let (firm_id, user_id) = (member.firm_id, member.user_id);
    let mut rows = work_on_cases(firm_id, user_id).await?;
    rows.extend(other_work(firm_id, user_id, member.id).await?);
    let mut items = rows
        .into_iter()
        .map(|(table, id, legal_case_id, document_id)| {
            let table = Table::parse(&table)?;
            Ok(OpenWork {
                table,
                id,
                legal_case_id,
                document_id,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    items.sort_by_key(|item| (item.kind(), item.id));
    Ok(items)
}

type Row = (String, i64, Option<i64>, Option<i64>);

/// A hearing in the past that nobody marked as held is still open, and so is a postponed one.
async fn work_on_cases(firm_id: i64, user_id: i64) -> laravel::Result<Vec<Row>> {
    db::query!(
        "SELECT 'legal_cases', id, id, NULL::bigint FROM legal_cases
         WHERE firm_id = {firm_id} AND responsible_user_id = {user_id} AND status NOT IN ('closed', 'archived')
         UNION ALL
         SELECT 'deadlines', id, legal_case_id, NULL::bigint FROM deadlines
         WHERE firm_id = {firm_id} AND assignee_id = {user_id} AND completed_at IS NULL AND cancelled_at IS NULL
         UNION ALL
         SELECT 'hearings', id, legal_case_id, NULL::bigint FROM hearings
         WHERE firm_id = {firm_id} AND responsible_user_id = {user_id} AND status NOT IN ('held', 'cancelled')
         UNION ALL
         SELECT 'expert_examinations', id, legal_case_id, NULL::bigint FROM expert_examinations
         WHERE firm_id = {firm_id} AND responsible_user_id = {user_id} AND status <> 'concluded'"
    )
    .select_as::<Row>()
    .await
}

/// An obligation of a document follows the document and its case.
async fn other_work(firm_id: i64, user_id: i64, membership_id: i64) -> laravel::Result<Vec<Row>> {
    let now = laravel::now().timestamp();
    db::query!(
        "SELECT 'tasks', id, legal_case_id, NULL::bigint FROM tasks
         WHERE firm_id = {firm_id} AND assignee_id = {user_id} AND status <> 'done'
         UNION ALL
         SELECT 'appointments', id, legal_case_id, NULL::bigint FROM appointments
         WHERE firm_id = {firm_id} AND responsible_user_id = {user_id} AND ends_at >= {now}
         UNION ALL
         SELECT 'document_obligations', o.id, COALESCE(o.legal_case_id, d.legal_case_id), o.vault_document_id
         FROM document_obligations o
         LEFT JOIN vault_documents d ON d.firm_id = o.firm_id AND d.id = o.vault_document_id
         WHERE o.firm_id = {firm_id} AND o.responsible_user_id = {user_id} AND o.status = 'aberta'
         UNION ALL
         SELECT 'opportunities', id, NULL::bigint, NULL::bigint FROM opportunities
         WHERE firm_id = {firm_id} AND responsible_member_id = {membership_id} AND status = 'open'
         UNION ALL
         SELECT 'channel_capture_entries', e.id, r.legal_case_id, NULL::bigint FROM channel_capture_entries e
         LEFT JOIN document_requirements r ON r.firm_id = e.firm_id AND r.id = e.portal_requirement_id
         WHERE e.firm_id = {firm_id} AND e.assigned_user_id = {user_id} AND e.status = 'pending'"
    )
    .select_as::<Row>()
    .await
}

/// How much open work of each kind this member has, counting only what `viewer_id` may see.
pub async fn visible_counts(viewer_id: i64, member: &FirmUser) -> laravel::Result<BTreeMap<WorkKind, usize>> {
    let items = open_work(member).await?;
    let sight = Sight::of(viewer_id, member.firm_id, &items, Access::Now).await?;
    let mut counts = BTreeMap::new();
    for item in items.iter().filter(|item| sight.covers(item)) {
        *counts.entry(item.kind()).or_insert(0) += 1;
    }
    Ok(counts)
}
