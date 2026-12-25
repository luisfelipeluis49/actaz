//! What a removed member wrote to the assistant, and what it answered.

use laravel::db;

pub(super) async fn scrub_agent_runtime(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    // Agent runtime (#52, ADR 0048): scrub encrypted payloads for the removed member's sessions/runs
    // (including `agent_tool_calls.result_encrypted` via `actaz.erasure`) while keeping metadata rows intact.
    let scrubbed_agent_payload = laravel::crypt::encrypt_string("[removido]")?;
    db::query!(
        "UPDATE agent_tool_calls tc SET result_encrypted = NULL \
         FROM agent_runs r \
         WHERE tc.run_id = r.id AND tc.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed_agent_payload} \
         FROM agent_runs r \
         WHERE pr.run_id = r.id AND pr.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_proposals p SET title_encrypted = {scrubbed_agent_payload}, payload_encrypted = {scrubbed_agent_payload}, \
         updated_at = now() AT TIME ZONE 'UTC' \
         FROM agent_runs r \
         WHERE p.run_id = r.id AND p.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "DELETE FROM agent_run_attachments a \
         USING agent_runs r \
         WHERE a.run_id = r.id AND a.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .delete()
    .await?;
    scrub_agent_conversations(firm_id, user_id, &scrubbed_agent_payload).await
}

async fn scrub_agent_conversations(firm_id: i64, user_id: i64, scrubbed_agent_payload: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_messages m SET content_encrypted = {scrubbed_agent_payload}, attachments_json = NULL \
         FROM agent_runs r \
         WHERE m.run_id = r.id AND m.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_subtasks st SET objective_encrypted = {scrubbed_agent_payload}, output_encrypted = NULL, \
         updated_at = now() AT TIME ZONE 'UTC' \
         FROM agent_runs r \
         WHERE st.run_id = r.id AND st.firm_id = r.firm_id AND r.firm_id = {firm_id} AND r.user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_runs SET prompt_encrypted = {scrubbed_agent_payload}, plan_json_encrypted = NULL, \
         answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC' \
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_sessions SET title_encrypted = {scrubbed_agent_payload}, updated_at = now() AT TIME ZONE 'UTC' \
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}
