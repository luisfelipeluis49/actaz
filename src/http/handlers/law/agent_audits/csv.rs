use super::*;

const HEADER: &str = "tipo_evento,id,run_id,subtask_id,papel_ou_ferramenta,tier,requested_tier,routing_purpose,routing_reason_code,routing_capped,routing_degraded,routing_escalated,fallback_used,provider,model,finish_reason,tokens_total,latency_ms,request_id,argument_ids,cited_refs,touched_case_ids,outcome,fabricated_citations,plan_auto_approved,decided_by_id,executed_record,created_at";
const COLUMNS: usize = 28;

// Column positions in `HEADER`.
const KIND: usize = 0;
const ID: usize = 1;
const RUN_ID: usize = 2;
const SUBTASK_ID: usize = 3;
const ROLE: usize = 4;
const TIER: usize = 5;
const REQUESTED_TIER: usize = 6;
const ROUTING_PURPOSE: usize = 7;
const ROUTING_REASON: usize = 8;
const ROUTING_CAPPED: usize = 9;
const ROUTING_DEGRADED: usize = 10;
const ROUTING_ESCALATED: usize = 11;
const FALLBACK_USED: usize = 12;
const PROVIDER: usize = 13;
const MODEL: usize = 14;
const FINISH_REASON: usize = 15;
const TOKENS: usize = 16;
const LATENCY: usize = 17;
const REQUEST_ID: usize = 18;
const ARGUMENT_IDS: usize = 19;
const CITED_REFS: usize = 20;
const TOUCHED_CASES: usize = 21;
const OUTCOME: usize = 22;
const FABRICATED: usize = 23;
const AUTO_APPROVED: usize = 24;
const DECIDED_BY: usize = 25;
const EXECUTED_RECORD: usize = 26;
const CREATED_AT: usize = 27;

pub async fn export_csv(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
) -> laravel::Result<Download> {
    let export = prepare_export(&user, session_id, run_id, "csv").await?;
    let view = &export.view;
    let mut csv = vec![HEADER.to_string()];
    csv.extend(view.llm_calls.iter().map(|call| llm_call_row(view.id, call)));
    csv.extend(view.tool_calls.iter().map(|tc| tool_call_row(view.id, tc)));
    csv.extend(view.plan_revisions.iter().map(|rev| revision_row(view, rev)));
    csv.extend(view.proposals.iter().map(|prop| proposal_row(view.id, prop)));
    csv.push(summary_row(view));

    let row_count = csv.len().saturating_sub(1);
    crate::services::export_guard::record_export(export.firm_id, user.id, "agent_audit_csv", row_count).await?;
    let body = (csv.join("\r\n") + "\r\n").into_bytes();
    Ok(export_download(
        format!("auditoria-execucao-{run_id}.csv"),
        "text/csv; charset=utf-8",
        body,
    ))
}

fn llm_call_row(run_id: i64, call: &LlmCallAudit) -> String {
    csv_line(&[
        (KIND, "llm_call"),
        (ID, &call.id.to_string()),
        (RUN_ID, &run_id.to_string()),
        (SUBTASK_ID, &call.subtask_id.map(|v| v.to_string()).unwrap_or_default()),
        (ROLE, &call.role),
        (TIER, call.tier.as_deref().unwrap_or("")),
        (REQUESTED_TIER, call.requested_tier.as_deref().unwrap_or("")),
        (ROUTING_PURPOSE, call.routing_purpose.as_deref().unwrap_or("")),
        (ROUTING_REASON, call.routing_reason_code.as_deref().unwrap_or("")),
        (ROUTING_CAPPED, bool_cell(call.routing_capped)),
        (ROUTING_DEGRADED, bool_cell(call.routing_degraded)),
        (ROUTING_ESCALATED, bool_cell(call.routing_escalated)),
        (FALLBACK_USED, bool_cell(call.fallback_used)),
        (PROVIDER, call.provider.as_deref().unwrap_or("")),
        (MODEL, call.model.as_deref().unwrap_or("")),
        (FINISH_REASON, call.finish_reason.as_deref().unwrap_or("")),
        (TOKENS, &call.total_tokens.map(|v| v.to_string()).unwrap_or_default()),
        (LATENCY, &call.latency_ms.map(|v| v.to_string()).unwrap_or_default()),
        (REQUEST_ID, call.request_id.as_deref().unwrap_or("")),
        (CREATED_AT, &call.created_at),
    ])
}

fn tool_call_row(run_id: i64, tc: &ToolCallAudit) -> String {
    let cases = tc
        .touched_case_ids
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(";");
    csv_line(&[
        (KIND, "tool_call"),
        (ID, &tc.id.to_string()),
        (RUN_ID, &run_id.to_string()),
        (SUBTASK_ID, &tc.subtask_id.to_string()),
        (ROLE, &tc.tool_name),
        (ARGUMENT_IDS, &tc.argument_ids.to_string()),
        (CITED_REFS, &tc.cited_refs.join(";")),
        (TOUCHED_CASES, &cases),
        (OUTCOME, &tc.outcome),
        (CREATED_AT, &tc.created_at),
    ])
}

fn revision_row(view: &RunAuditView, rev: &PlanRevisionAudit) -> String {
    csv_line(&[
        (KIND, "plan_revision"),
        (ID, &rev.id.to_string()),
        (RUN_ID, &view.id.to_string()),
        (ROLE, &format!("rev_{}", rev.revision)),
        (OUTCOME, &rev.action),
        (AUTO_APPROVED, bool_cell(view.plan_auto_approved)),
        (DECIDED_BY, &rev.user_id.to_string()),
        (CREATED_AT, &rev.created_at),
    ])
}

fn proposal_row(run_id: i64, prop: &ProposalAudit) -> String {
    let executed_record = match (&prop.executed_record_type, prop.executed_record_id) {
        (Some(t), Some(id)) => format!("{t}:{id}"),
        _ => String::new(),
    };
    csv_line(&[
        (KIND, "proposal"),
        (ID, &prop.id.to_string()),
        (RUN_ID, &run_id.to_string()),
        (SUBTASK_ID, &prop.subtask_id.to_string()),
        (ROLE, &prop.kind),
        (
            TOUCHED_CASES,
            &prop.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
        ),
        (OUTCOME, &prop.status),
        (
            DECIDED_BY,
            &prop.decided_by_id.map(|v| v.to_string()).unwrap_or_default(),
        ),
        (EXECUTED_RECORD, &executed_record),
        (CREATED_AT, &prop.created_at),
    ])
}

fn summary_row(view: &RunAuditView) -> String {
    let citation_refs = view
        .citations
        .iter()
        .map(|c| c.ref_key.as_str())
        .collect::<Vec<_>>()
        .join(";");
    csv_line(&[
        (KIND, "run_summary"),
        (ID, &view.id.to_string()),
        (RUN_ID, &view.id.to_string()),
        (ROLE, "synthesis"),
        (TOKENS, &view.tokens_used.to_string()),
        (CITED_REFS, &citation_refs),
        (
            TOUCHED_CASES,
            &view.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
        ),
        (OUTCOME, &view.status),
        (FABRICATED, &view.fabricated_citations.join(";")),
        (AUTO_APPROVED, bool_cell(view.plan_auto_approved)),
        (CREATED_AT, &view.created_at),
    ])
}

fn bool_cell(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

/// Builds one CSV row of `COLUMNS` cells; columns that are not listed stay empty.
fn csv_line(cells: &[(usize, &str)]) -> String {
    let mut row = [""; COLUMNS];
    for (column, value) in cells {
        row[*column] = value;
    }
    row.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",")
}
