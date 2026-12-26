use laravel::time::Timestamp;

use super::run_rows::{ActivityRow, RevisionRow, RunParts, RunRows};
use super::*;
use crate::models::agent_runtime::PROPOSAL_KIND_SAVE_VAULT_DRAFT;
use crate::services::agent_run_control;
use crate::services::agent_runtime::tools::tool_title;
use crate::services::draft_lint::{self, DraftLintConfig, DraftLintHint};

const REDACTED_CASE_PLACEHOLDER: &str = "Conteúdo oculto por restrição de acesso ao processo.";

/// The session page and panel entries of `runs`, in the given order. Content of runs that touch a sealed or
/// inaccessible case is redacted.
pub(super) async fn run_items(user: &User, firm_id: i64, runs: Vec<AgentRun>) -> laravel::Result<Vec<Value>> {
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = Box::pin(RunRows::load(user, firm_id, &runs)).await?;
    let now = laravel::now().timestamp();
    let items = runs.into_iter().map(|run| {
        let parts = rows.take(&run);
        run_json(run, parts, now)
    });
    Ok(items.collect())
}

pub(super) async fn run_item(user: &User, firm_id: i64, run: AgentRun) -> laravel::Result<Value> {
    let mut items = run_items(user, firm_id, vec![run]).await?;
    items.pop().ok_or_else(|| laravel::abort(404))
}

fn stored_citations(run: &AgentRun, is_redacted: bool) -> StoredCitations {
    if is_redacted {
        return StoredCitations::default();
    }
    match run.citations_json() {
        Ok(raw) => raw.and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or_default(),
        // Nobody can tell what the answer rests on, so the page warns as for an answer without sources (#519).
        Err(_) => StoredCitations {
            has_uncited_claims: true,
            ..StoredCitations::default()
        },
    }
}

fn redacted_answer(run: &AgentRun, is_redacted: bool) -> Option<&str> {
    if is_redacted {
        return run.answer_encrypted.is_some().then_some(REDACTED_CASE_PLACEHOLDER);
    }
    run.answer().unwrap_or(Some(UNREADABLE_TEXT))
}

fn attach_workflow_fields(value: &mut Value, run: &AgentRun) {
    let workflow = workflow_spec_from_opt(run.workflow_key.as_deref());
    if let Some(obj) = value.as_object_mut() {
        obj.insert("workflow_key".to_string(), json!(run.workflow_key));
        obj.insert("workflow_label".to_string(), json!(workflow.map(|s| s.label_pt)));
        obj.insert("prompt_version".to_string(), json!(run.prompt_version));
        obj.insert(
            "draft_disclaimer".to_string(),
            json!(workflow.map(|s| s.draft_disclaimer_pt)),
        );
    }
}

fn run_json(run: AgentRun, parts: RunParts, now: Timestamp) -> Value {
    let is_redacted = parts.is_redacted;
    let citations_data = stored_citations(&run, is_redacted);
    let panel_fields = panel_fields(&run, &parts, now);
    let mut activity = activity_by_subtask(parts.activity, is_redacted);
    let subtasks = parts.subtasks.into_iter().map(|st| {
        let activity = activity.remove(&st.id).unwrap_or_default();
        subtask_item(st, activity, is_redacted)
    });
    let proposals = parts.proposals.into_iter();
    let mut item = json!({
        "id": run.id,
        "status": run.status,
        "prompt": shown(&run.prompt_encrypted, "agent_runs", run.id),
        "plan_revision": run.plan_revision,
        "plan": plan_items(&run, is_redacted),
        "plan_unreadable": run.plan_json_encrypted.is_unreadable(),
        "plan_revisions": parts.revisions.into_iter().map(revision_item).collect::<Vec<_>>(),
        "proposals": proposals.map(|(p, url)| proposal_item(p, url, is_redacted)).collect::<Vec<_>>(),
        "answer": redacted_answer(&run, is_redacted),
        "draft_lint_hints": answer_lint_hints(&run, is_redacted),
        "citations": citations_data.citations,
        "has_uncited_claims": citations_data.has_uncited_claims,
        "fabricated_citations": citations_data.fabricated_citations,
        "error_code": run.error_code,
        "tokens_used": run.tokens_used,
        "token_budget": run.token_budget,
        "created_at": run.created_at.to_string(),
        "finished_at": run.finished_at.map(|t| t.to_string()),
        "subtasks": subtasks.collect::<Vec<_>>(),
        "attachments": parts.attachments.into_iter().map(attachment_item).collect::<Vec<_>>(),
    });
    attach_workflow_fields(&mut item, &run);
    attach_fields(&mut item, panel_fields);
    item
}

/// What the panel needs beyond the session page: where the run belongs, its clock and whether it can be stopped.
fn panel_fields(run: &AgentRun, parts: &RunParts, now: Timestamp) -> Value {
    json!({
        "session_id": run.session_id,
        "session_title": parts.session_title,
        "case": parts.case,
        "contact": contact_item(parts),
        "started_at": execution_started_at(run).map(|t| t.to_string()),
        "stalled": agent_run_control::is_stalled(run, now),
        "can_stop": agent_run_control::can_stop(run),
    })
}

/// A restricted run names no contact at all: with its id, anyone with CRM access could tell who a sealed case is about.
fn contact_item(parts: &RunParts) -> Option<Value> {
    let (id, name) = parts.contact.as_ref().filter(|_| !parts.is_redacted)?;
    let restricted = || format!("Contato restrito (#{id})");
    Some(json!({ "id": id, "label": name.clone().unwrap_or_else(restricted) }))
}

/// When the current execution began. The column keeps the first planning time, so a run whose plan a person approved
/// counts from that approval.
fn execution_started_at(run: &AgentRun) -> Option<Timestamp> {
    let approved_at = run.plan_approved_at.filter(|_| !run.plan_auto_approved);
    run.started_at.max(approved_at)
}

fn attach_fields(item: &mut Value, fields: Value) {
    if let (Some(item), Value::Object(fields)) = (item.as_object_mut(), fields) {
        item.extend(fields);
    }
}

/// The finished tool calls per subtask, oldest first; none at all for a restricted run.
fn activity_by_subtask(activity: Vec<ActivityRow>, is_redacted: bool) -> HashMap<i64, Vec<Value>> {
    let mut by_subtask: HashMap<i64, Vec<Value>> = HashMap::new();
    for call in activity.into_iter().filter(|_| !is_redacted) {
        by_subtask.entry(call.subtask_id).or_default().push(json!({
            "id": call.id,
            "tool": call.tool_name,
            "title": tool_title(&call.tool_name),
            "outcome": call.outcome,
            "at": call.created_at.to_string(),
        }));
    }
    by_subtask
}

fn agent_label(agent_type: &str) -> &'static str {
    SubagentType::from_str_name(agent_type)
        .map(SubagentType::label_pt)
        .unwrap_or("Agente")
}

fn subtask_item(st: AgentSubtask, activity: Vec<Value>, is_redacted: bool) -> Value {
    let hidden = || REDACTED_CASE_PLACEHOLDER.to_owned();
    let objective = if is_redacted {
        hidden()
    } else {
        shown(&st.objective_encrypted, "agent_subtasks", st.id)
    };
    let output = if is_redacted {
        st.output_encrypted.is_some().then(hidden)
    } else {
        st.output_encrypted.shown("agent_subtasks", st.id)
    };
    json!({
        "id": st.id,
        "agent_type": st.agent_type,
        "agent_label": agent_label(&st.agent_type),
        "status": st.status,
        "objective": objective,
        "output": output,
        "error_message": st.error_message,
        "steps_used": st.steps_used,
        "tokens_used": st.tokens_used,
        "started_at": st.started_at.map(|t| t.to_string()),
        "finished_at": st.finished_at.map(|t| t.to_string()),
        "activity": activity,
    })
}

fn plan_items(run: &AgentRun, is_redacted: bool) -> Vec<Value> {
    run.plan_json()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<SubtaskPlan>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            json!({
                "agent_type": item.agent_type.as_str(),
                "agent_label": item.agent_type.label_pt(),
                "objective": if is_redacted { REDACTED_CASE_PLACEHOLDER.to_string() } else { item.objective },
            })
        })
        .collect()
}

fn revision_item(rev: RevisionRow) -> Value {
    json!({
        "id": rev.id,
        "revision": rev.revision,
        "action": rev.action,
        "created_at": rev.created_at.to_string(),
    })
}

fn answer_lint_hints(run: &AgentRun, is_redacted: bool) -> Vec<DraftLintHint> {
    if is_redacted {
        return Vec::new();
    }
    run.answer()
        .ok()
        .flatten()
        .map(|answer| draft_lint::lint_pt_br(answer, &DraftLintConfig::default()))
        .unwrap_or_default()
}

fn proposal_lint_hints(kind: &str, payload: &Value, is_redacted: bool) -> Vec<DraftLintHint> {
    if is_redacted || kind != PROPOSAL_KIND_SAVE_VAULT_DRAFT {
        return Vec::new();
    }
    payload
        .get("content")
        .and_then(Value::as_str)
        .map(|content| draft_lint::lint_pt_br(content, &DraftLintConfig::default()))
        .unwrap_or_default()
}

/// The card shows no facts of a payload that is hidden or cannot be opened.
fn proposal_payload(p: &AgentProposal, is_redacted: bool) -> Value {
    if is_redacted {
        return json!({ "redacted": REDACTED_CASE_PLACEHOLDER });
    }
    match p.payload_encrypted.read("agent_proposals", p.id) {
        Ok(raw) => raw
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_else(|| json!({})),
        Err(_) => json!({ "redacted": UNREADABLE_TEXT }),
    }
}

fn proposal_item(p: AgentProposal, executed_url: Option<String>, is_redacted: bool) -> Value {
    let payload = proposal_payload(&p, is_redacted);
    let title = if is_redacted {
        REDACTED_CASE_PLACEHOLDER.to_owned()
    } else {
        shown(&p.title_encrypted, "agent_proposals", p.id)
    };
    let draft_lint_hints = proposal_lint_hints(&p.kind, &payload, is_redacted);
    json!({
        "id": p.id,
        "agent_type": p.agent_type,
        "agent_label": agent_label(&p.agent_type),
        "kind": p.kind,
        "status": p.status,
        "title": title,
        "legal_case_id": p.legal_case_id,
        "payload": payload,
        "draft_lint_hints": draft_lint_hints,
        "executed_record_type": p.executed_record_type,
        "executed_record_id": p.executed_record_id,
        "executed_url": executed_url.filter(|_| !is_redacted),
        "created_at": p.created_at.to_string(),
        "decided_at": p.decided_at.map(|t| t.to_string()),
    })
}

fn attachment_item(att: AgentRunAttachment) -> Value {
    json!({
        "id": att.id,
        "vault_document_id": att.vault_document_id,
        "mime_type": att.mime_type,
        "size_bytes": att.size_bytes,
    })
}
