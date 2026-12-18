use super::*;

pub async fn scrub_runs_for_case(firm_id: i64, case_id: i64, placeholder: &str) -> laravel::Result<()> {
    let scrubbed = crypt::encrypt_string(placeholder)?;

    let previous = db::query!("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    db::query!("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;

    let result = scrub_case_rows(firm_id, case_id, scrubbed).await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = db::query!("SELECT set_config('actaz.erasure', {restore}, true)")
        .select_one()
        .await;

    result
}

async fn scrub_case_rows(firm_id: i64, case_id: i64, scrubbed: String) -> laravel::Result<()> {
    scrub_case_tool_outputs(firm_id, case_id).await?;
    scrub_case_messages_and_subtasks(firm_id, case_id, scrubbed.clone()).await?;
    scrub_case_runs_and_sessions(firm_id, case_id, scrubbed.clone()).await?;
    scrub_case_plans_and_proposals(firm_id, case_id, scrubbed).await
}

async fn scrub_case_tool_outputs(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_tool_calls tc SET result_encrypted = NULL
         FROM agent_runs r
         WHERE tc.run_id = r.id AND tc.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;

    db::query!(
        "DELETE FROM agent_run_attachments a
         USING agent_runs r
         WHERE a.run_id = r.id AND a.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ) OR EXISTS (
               SELECT 1 FROM agent_proposals p
               WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = {case_id}
           ))"
    )
    .delete()
    .await?;
    Ok(())
}

async fn scrub_case_messages_and_subtasks(firm_id: i64, case_id: i64, scrubbed: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_messages m SET content_encrypted = {scrubbed}, attachments_json = NULL
         FROM agent_runs r
         WHERE m.run_id = r.id AND m.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ) OR EXISTS (
               SELECT 1 FROM agent_proposals p
               WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE agent_subtasks st SET objective_encrypted = {scrubbed}, output_encrypted = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_runs r
         WHERE st.run_id = r.id AND st.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;
    Ok(())
}

async fn scrub_case_runs_and_sessions(firm_id: i64, case_id: i64, scrubbed: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_runs r SET prompt_encrypted = {scrubbed}, plan_json_encrypted = NULL,
             answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE agent_sessions s SET title_encrypted = {scrubbed},
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE s.firm_id = {firm_id}
           AND (s.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_runs r
               JOIN agent_tool_call_cases tcc ON tcc.firm_id = r.firm_id AND tcc.run_id = r.id
               WHERE r.session_id = s.id AND r.firm_id = s.firm_id AND tcc.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;
    Ok(())
}

async fn scrub_case_plans_and_proposals(firm_id: i64, case_id: i64, scrubbed: String) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed}
         FROM agent_runs r
         WHERE pr.run_id = r.id AND pr.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ) OR EXISTS (
               SELECT 1 FROM agent_proposals p
               WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE agent_proposals p SET title_encrypted = {scrubbed}, payload_encrypted = {scrubbed},
             updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_runs r
         WHERE p.run_id = r.id AND p.firm_id = r.firm_id AND r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR p.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ))"
    )
    .update()
    .await?;
    Ok(())
}

/// Scrubs encrypted payloads for all runs that touched `(source_type, source_id)` via
/// `agent_tool_call_sources` (A3a: unlinked RAG hits).
pub async fn scrub_runs_for_source(
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    placeholder: &str,
) -> laravel::Result<()> {
    let source_type_owned = source_type.to_string();
    let placeholder_owned = placeholder.to_string();
    Box::pin(db::transaction(async |tx| {
        scrub_runs_for_source_in(tx, firm_id, &source_type_owned, source_id, &placeholder_owned).await
    }))
    .await
}

/// Transaction-scoped variant of [`scrub_runs_for_source`]; callers that already hold a
/// transaction MUST use this so `set_config('actaz.erasure', 'on', true)` applies to the same tx
/// and commits atomically with the source deletion/erasure.
pub async fn scrub_runs_for_source_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    placeholder: &str,
) -> laravel::Result<()> {
    let scrubbed = crypt::encrypt_string(placeholder)?;

    let previous = tx
        .query("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;

    let result = scrub_source_rows(tx, firm_id, source_type, source_id, &scrubbed).await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = tx
        .query("SELECT set_config('actaz.erasure', $1, true)")
        .bind(restore)
        .select_one()
        .await;

    result
}

async fn scrub_source_rows(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    scrubbed: &str,
) -> laravel::Result<()> {
    scrub_source_tool_outputs(tx, firm_id, source_type, source_id).await?;
    scrub_source_messages_and_subtasks(tx, firm_id, source_type, source_id, scrubbed).await?;
    scrub_source_runs_and_sessions(tx, firm_id, source_type, source_id, scrubbed).await?;
    scrub_source_plans_and_proposals(tx, firm_id, source_type, source_id, scrubbed).await
}

async fn scrub_source_tool_outputs(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_tool_calls tc SET result_encrypted = NULL
         FROM agent_tool_call_sources tcs
         WHERE tc.firm_id = tcs.firm_id AND tc.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .update()
    .await?;

    tx.query(
        "DELETE FROM agent_run_attachments a
         USING agent_tool_call_sources tcs
         WHERE a.firm_id = tcs.firm_id AND a.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .delete()
    .await?;
    Ok(())
}

async fn scrub_source_messages_and_subtasks(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    scrubbed: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_messages m SET content_encrypted = $4, attachments_json = NULL
         FROM agent_tool_call_sources tcs
         WHERE m.firm_id = tcs.firm_id AND m.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;

    tx.query(
        "UPDATE agent_subtasks st SET objective_encrypted = $4, output_encrypted = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_tool_call_sources tcs
         WHERE st.firm_id = tcs.firm_id AND st.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

async fn scrub_source_runs_and_sessions(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    scrubbed: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_runs r SET prompt_encrypted = $4, plan_json_encrypted = NULL,
             answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_tool_call_sources tcs
         WHERE r.firm_id = tcs.firm_id AND r.id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;

    tx.query(
        "UPDATE agent_sessions s SET title_encrypted = $4,
             updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_runs r
         JOIN agent_tool_call_sources tcs ON tcs.firm_id = r.firm_id AND tcs.run_id = r.id
         WHERE r.session_id = s.id AND r.firm_id = s.firm_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

async fn scrub_source_plans_and_proposals(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    scrubbed: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = $4
         FROM agent_tool_call_sources tcs
         WHERE pr.firm_id = tcs.firm_id AND pr.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;

    tx.query(
        "UPDATE agent_proposals p SET title_encrypted = $4, payload_encrypted = $4,
             updated_at = now() AT TIME ZONE 'UTC'
         FROM agent_tool_call_sources tcs
         WHERE p.firm_id = tcs.firm_id AND p.run_id = tcs.run_id
           AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
    )
    .bind(firm_id)
    .bind(source_type)
    .bind(source_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}
