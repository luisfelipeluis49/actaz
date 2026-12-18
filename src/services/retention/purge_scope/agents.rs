use laravel::db;

use super::Scope;

/// Agent runtime (#52, #54, ADR 0048, ADR 0051): scrub encrypted payloads for erased cases
/// (both directly linked and touched via `agent_tool_call_cases`, including
/// `agent_tool_calls.result_encrypted` via `actaz.erasure`) while keeping metadata intact.
pub(super) async fn scrub(s: &Scope) -> laravel::Result<()> {
    let scrubbed_agent_payload = laravel::crypt::encrypt_string("[eliminado]")?;
    scrub_calls_and_plans(s, &scrubbed_agent_payload).await?;
    scrub_proposals_and_attachments(s, &scrubbed_agent_payload).await?;
    scrub_messages_and_subtasks(s, &scrubbed_agent_payload).await?;
    scrub_runs_and_sessions(s, &scrubbed_agent_payload).await?;
    scrub_document_validation(s).await?;
    Ok(())
}

async fn scrub_calls_and_plans(s: &Scope, scrubbed_agent_payload: &str) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "UPDATE agent_tool_calls tc SET result_encrypted = NULL \
             FROM agent_runs r, legal_cases c \
             WHERE tc.run_id = r.id AND tc.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await?;
    db::query!(
            "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed_agent_payload} \
             FROM agent_runs r, legal_cases c \
             WHERE pr.run_id = r.id AND pr.firm_id = r.firm_id AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               ) OR EXISTS ( \
                   SELECT 1 FROM agent_proposals p \
                   WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await
}

async fn scrub_proposals_and_attachments(s: &Scope, scrubbed_agent_payload: &str) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
            "UPDATE agent_proposals p SET title_encrypted = {scrubbed_agent_payload}, payload_encrypted = {scrubbed_agent_payload}, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM agent_runs r, legal_cases c \
             WHERE p.run_id = r.id AND p.firm_id = r.firm_id AND p.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR p.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
    db::query!(
        "DELETE FROM agent_run_attachments a \
             USING agent_runs r, legal_cases c \
             WHERE a.run_id = r.id AND a.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               ) OR EXISTS ( \
                   SELECT 1 FROM agent_proposals p \
                   WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .delete()
    .await
}

async fn scrub_messages_and_subtasks(s: &Scope, scrubbed_agent_payload: &str) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "UPDATE agent_messages m SET content_encrypted = {scrubbed_agent_payload}, attachments_json = NULL \
             FROM agent_runs r, legal_cases c \
             WHERE m.run_id = r.id AND m.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_subtasks st SET objective_encrypted = {scrubbed_agent_payload}, output_encrypted = NULL, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM agent_runs r, legal_cases c \
             WHERE st.run_id = r.id AND st.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await
}

async fn scrub_runs_and_sessions(s: &Scope, scrubbed_agent_payload: &str) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "UPDATE agent_runs r SET prompt_encrypted = {scrubbed_agent_payload}, plan_json_encrypted = NULL, \
             answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_sessions s SET title_encrypted = {scrubbed_agent_payload}, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE s.firm_id = c.firm_id \
               AND (s.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_runs r \
                   JOIN agent_tool_call_cases tcc ON tcc.firm_id = r.firm_id AND tcc.run_id = r.id \
                   WHERE r.session_id = s.id AND r.firm_id = s.firm_id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await
}

/// Document validation (#60, ADR 0054): scrub encrypted labels, notes, findings, and dates on case erasure.
async fn scrub_document_validation(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    let scrubbed_doc_issues = laravel::crypt::encrypt_string("[eliminado]")?;
    let scrubbed_doc_issues_json = laravel::crypt::encrypt_string("[\"[eliminado]\"]")?;
    db::query!(
            "UPDATE document_validation_results r \
             SET issues_json_encrypted = {scrubbed_doc_issues_json}, \
                 summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_doc_issues} ELSE NULL END, \
                 detected_issue_date = NULL, \
                 detected_expiry_date = NULL \
             FROM document_requirements req, legal_cases c \
             WHERE r.firm_id = req.firm_id \
               AND r.requirement_id = req.id \
               AND req.firm_id = c.firm_id \
               AND req.legal_case_id = c.id \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
    db::query!(
            "UPDATE document_requirements req \
             SET label_encrypted = {scrubbed_doc_issues}, \
                 review_notes_encrypted = CASE WHEN req.review_notes_encrypted IS NOT NULL THEN {scrubbed_doc_issues} ELSE NULL END, \
                 updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE req.firm_id = c.firm_id \
               AND req.legal_case_id = c.id \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await
}
