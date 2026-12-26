use std::collections::HashSet;

use laravel::time::Timestamp;

use super::record_links::RecordLinks;
use super::*;
use crate::services::agent_run_access::RunCaseAccess;
use crate::services::agent_runtime::CasePickerItem;

/// The rows behind a list of runs, loaded with one query per table whatever the number of runs: the panel polls them
/// every other second.
pub(super) struct RunRows {
    sessions: HashMap<i64, AgentSession>,
    access: RunCaseAccess,
    contact_names: HashMap<i64, String>,
    links: RecordLinks,
    subtasks: HashMap<i64, Vec<AgentSubtask>>,
    activity: HashMap<i64, Vec<ActivityRow>>,
    proposals: HashMap<i64, Vec<AgentProposal>>,
    revisions: HashMap<i64, Vec<RevisionRow>>,
    attachments: HashMap<i64, Vec<AgentRunAttachment>>,
}

/// The rows of one run.
pub(super) struct RunParts {
    pub session_title: String,
    pub case: Option<CasePickerItem>,
    /// Id and name; no name when the user may not see contacts.
    pub contact: Option<(i64, Option<String>)>,
    pub subtasks: Vec<AgentSubtask>,
    pub activity: Vec<ActivityRow>,
    /// Each proposal with the page of the record it created.
    pub proposals: Vec<(AgentProposal, Option<String>)>,
    pub revisions: Vec<RevisionRow>,
    pub attachments: Vec<AgentRunAttachment>,
    pub is_redacted: bool,
}

/// A plan revision without its encrypted plans, which the run cards never show.
#[derive(db::FromRow)]
pub(super) struct RevisionRow {
    pub id: i64,
    pub run_id: i64,
    pub revision: i64,
    pub action: String,
    pub created_at: Timestamp,
}

/// A finished tool call without its arguments and its result.
#[derive(db::FromRow)]
pub(super) struct ActivityRow {
    pub id: i64,
    pub run_id: i64,
    pub subtask_id: i64,
    pub tool_name: String,
    pub outcome: String,
    pub created_at: Timestamp,
}

impl RunRows {
    pub async fn load(user: &User, firm_id: i64, runs: &[AgentRun]) -> laravel::Result<Self> {
        let run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
        let sessions = sessions(firm_id, runs).await?;
        let proposals = proposals(firm_id, &run_ids).await?;
        let linked_cases = linked_cases(runs, &sessions, &proposals);
        Ok(Self {
            access: Box::pin(RunCaseAccess::load(user, firm_id, linked_cases)).await?,
            contact_names: contact_names(user, firm_id, runs).await?,
            links: Box::pin(RecordLinks::load(firm_id, &proposals)).await?,
            subtasks: by_run(subtasks(firm_id, &run_ids).await?, |row| row.run_id),
            activity: by_run(activity(firm_id, &run_ids).await?, |row| row.run_id),
            revisions: by_run(revisions(firm_id, &run_ids).await?, |row| row.run_id),
            attachments: by_run(attachments(firm_id, &run_ids).await?, |row| row.run_id),
            proposals: by_run(proposals, |row| row.run_id),
            sessions,
        })
    }

    pub fn take(&mut self, run: &AgentRun) -> RunParts {
        let session = self.sessions.get(&run.session_id);
        let proposals = self.proposals.remove(&run.id).unwrap_or_default();
        RunParts {
            session_title: session
                .map(|s| shown(&s.title_encrypted, "agent_sessions", s.id))
                .unwrap_or_default(),
            case: run.legal_case_id.map(|id| self.access.case_item(id)),
            contact: run.contact_id.map(|id| (id, self.contact_names.get(&id).cloned())),
            subtasks: self.subtasks.remove(&run.id).unwrap_or_default(),
            activity: self.activity.remove(&run.id).unwrap_or_default(),
            proposals: proposals.into_iter().map(|p| self.with_link(p)).collect(),
            revisions: self.revisions.remove(&run.id).unwrap_or_default(),
            attachments: self.attachments.remove(&run.id).unwrap_or_default(),
            is_redacted: self.access.is_restricted(run.id),
        }
    }

    fn with_link(&self, proposal: AgentProposal) -> (AgentProposal, Option<String>) {
        let url = self.links.url(&proposal);
        (proposal, url)
    }
}

fn by_run<T>(rows: Vec<T>, run_id: impl Fn(&T) -> i64) -> HashMap<i64, Vec<T>> {
    let mut grouped: HashMap<i64, Vec<T>> = HashMap::new();
    for row in rows {
        grouped.entry(run_id(&row)).or_default().push(row);
    }
    grouped
}

/// Per run: the cases of its session, of the run itself and of its proposals.
fn linked_cases(
    runs: &[AgentRun],
    sessions: &HashMap<i64, AgentSession>,
    proposals: &[AgentProposal],
) -> HashMap<i64, HashSet<i64>> {
    let mut linked: HashMap<i64, HashSet<i64>> = HashMap::new();
    for run in runs {
        let session_case = sessions.get(&run.session_id).and_then(|s| s.legal_case_id);
        linked
            .entry(run.id)
            .or_default()
            .extend(session_case.into_iter().chain(run.legal_case_id));
    }
    for proposal in proposals {
        linked
            .entry(proposal.run_id)
            .or_default()
            .extend(proposal.legal_case_id);
    }
    linked
}

async fn sessions(firm_id: i64, runs: &[AgentRun]) -> laravel::Result<HashMap<i64, AgentSession>> {
    let session_ids: HashSet<i64> = runs.iter().map(|run| run.session_id).collect();
    let sessions = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id) & AgentSession::id.is_in(session_ids.into_iter().collect::<Vec<_>>()))
        .get()
        .await?;
    Ok(sessions.into_iter().map(|session| (session.id, session)).collect())
}

/// Names of the linked contacts; none when the user may not see contacts.
async fn contact_names(user: &User, firm_id: i64, runs: &[AgentRun]) -> laravel::Result<HashMap<i64, String>> {
    let contact_ids: Vec<i64> = runs.iter().filter_map(|run| run.contact_id).collect();
    if contact_ids.is_empty() || !ContactPolicy::view_any(user, firm_id).await {
        return Ok(HashMap::new());
    }
    let names = db::query!("SELECT id, name FROM contacts WHERE firm_id = {firm_id} AND id IN ({...contact_ids})")
        .select_as::<(i64, String)>()
        .await?;
    Ok(names.into_iter().collect())
}

async fn subtasks(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<AgentSubtask>> {
    AgentSubtask::query()
        .filter(AgentSubtask::firm_id.eq(firm_id) & AgentSubtask::run_id.is_in(run_ids))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await
}

async fn proposals(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<AgentProposal>> {
    AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::run_id.is_in(run_ids))
        .order_by(AgentProposal::id.asc())
        .get()
        .await
}

async fn attachments(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<AgentRunAttachment>> {
    AgentRunAttachment::query()
        .filter(AgentRunAttachment::firm_id.eq(firm_id) & AgentRunAttachment::run_id.is_in(run_ids))
        .order_by(AgentRunAttachment::id.asc())
        .get()
        .await
}

async fn revisions(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<RevisionRow>> {
    db::query!(
        "SELECT id, run_id, revision, action, created_at FROM agent_plan_revisions
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids}) ORDER BY id"
    )
    .select_as::<RevisionRow>()
    .await
}

async fn activity(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<ActivityRow>> {
    db::query!(
        "SELECT id, run_id, subtask_id, tool_name, outcome, created_at FROM agent_tool_calls
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids}) ORDER BY id"
    )
    .select_as::<ActivityRow>()
    .await
}
