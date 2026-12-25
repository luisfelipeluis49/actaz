use super::*;
use laravel::crypt;

use crate::services::agent_run_control;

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
    lock_case_runs(firm_id, case_id).await?;
    scrub_case_tool_outputs(firm_id, case_id).await?;
    scrub_case_messages_and_subtasks(firm_id, case_id, scrubbed.clone()).await?;
    scrub_case_runs_and_sessions(firm_id, case_id, scrubbed.clone()).await?;
    scrub_case_plans_and_proposals(firm_id, case_id, scrubbed).await
}

/// Takes the runs before the rows that belong to them, in the lock order of `crm_retention::hold_contact`.
async fn lock_case_runs(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    db::query!(
        "SELECT r.id FROM agent_runs r
         WHERE r.firm_id = {firm_id}
           AND (r.legal_case_id = {case_id} OR EXISTS (
               SELECT 1 FROM agent_tool_call_cases tcc
               WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = {case_id}
           ) OR EXISTS (
               SELECT 1 FROM agent_proposals p
               WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = {case_id}
           ))
         ORDER BY r.id FOR UPDATE OF r"
    )
    .select()
    .await?;
    Ok(())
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
    let run_ids = tx
        .query(
            "SELECT DISTINCT run_id FROM agent_tool_call_sources
             WHERE firm_id = $1 AND source_type = $2 AND source_id = $3",
        )
        .bind(firm_id)
        .bind(source_type)
        .bind(source_id)
        .select_as::<i64>()
        .await?;
    scrub_runs_in(tx, firm_id, &run_ids, placeholder).await
}

/// Erases what the assistant holds about a contact (#393, ADR 0083): scrubs the runs made about them, closes what is
/// still open in these runs and cuts the link.
pub async fn scrub_runs_for_contact(firm_id: i64, contact_id: i64, placeholder: &str) -> laravel::Result<()> {
    let placeholder = placeholder.to_string();
    Box::pin(db::transaction(async |tx| {
        scrub_runs_for_contact_in(tx, firm_id, contact_id, &placeholder).await
    }))
    .await
}

/// Transaction-scoped variant of [`scrub_runs_for_contact`]. The caller has locked the contact, so no run about them can
/// be added meanwhile. Results of a call in flight wait for the lock on the run and are then stored without content
/// (`agent_run_control::erased_placeholder`).
pub async fn scrub_runs_for_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    placeholder: &str,
) -> laravel::Result<()> {
    let run_ids = tx
        .query("SELECT id FROM agent_runs WHERE firm_id = $1 AND contact_id = $2 ORDER BY id FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<i64>()
        .await?;
    Box::pin(agent_run_control::close_erased_runs(firm_id, &run_ids)).await?;
    scrub_runs_in(tx, firm_id, &run_ids, placeholder).await?;

    db::query!("UPDATE agent_runs SET contact_id = NULL WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .update()
        .await?;
    db::query!("UPDATE agent_sessions SET contact_id = NULL WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .update()
        .await?;
    Ok(())
}

/// Scrubs the encrypted payloads of `run_ids`, with the erasure setting the append-only agent tables ask for.
async fn scrub_runs_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    run_ids: &[i64],
    placeholder: &str,
) -> laravel::Result<()> {
    if run_ids.is_empty() {
        return Ok(());
    }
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

    let result = scrub_run_rows(firm_id, run_ids, &scrubbed).await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = tx
        .query("SELECT set_config('actaz.erasure', $1, true)")
        .bind(restore)
        .select_one()
        .await;

    result
}

async fn scrub_run_rows(firm_id: i64, run_ids: &[i64], scrubbed: &str) -> laravel::Result<()> {
    db::query!("SELECT id FROM agent_runs WHERE firm_id = {firm_id} AND id IN ({...run_ids}) ORDER BY id FOR UPDATE")
        .select()
        .await?;
    scrub_tool_outputs(firm_id, run_ids).await?;
    scrub_messages_and_subtasks(firm_id, run_ids, scrubbed).await?;
    scrub_runs_and_sessions(firm_id, run_ids, scrubbed).await?;
    scrub_plans_and_proposals(firm_id, run_ids, scrubbed).await
}

async fn scrub_tool_outputs(firm_id: i64, run_ids: &[i64]) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_tool_calls SET result_encrypted = NULL
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .update()
    .await?;
    db::query!("DELETE FROM agent_run_attachments WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})")
        .delete()
        .await?;
    Ok(())
}

async fn scrub_messages_and_subtasks(firm_id: i64, run_ids: &[i64], scrubbed: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_messages SET content_encrypted = {scrubbed}, attachments_json = NULL
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_subtasks SET objective_encrypted = {scrubbed}, output_encrypted = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .update()
    .await?;
    Ok(())
}

async fn scrub_runs_and_sessions(firm_id: i64, run_ids: &[i64], scrubbed: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_runs SET prompt_encrypted = {scrubbed}, plan_json_encrypted = NULL,
             answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = {firm_id} AND id IN ({...run_ids})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_sessions SET title_encrypted = {scrubbed}, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = {firm_id}
           AND id IN (SELECT session_id FROM agent_runs WHERE firm_id = {firm_id} AND id IN ({...run_ids}))"
    )
    .update()
    .await?;
    Ok(())
}

async fn scrub_plans_and_proposals(firm_id: i64, run_ids: &[i64], scrubbed: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE agent_plan_revisions SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed}
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE agent_proposals SET title_encrypted = {scrubbed}, payload_encrypted = {scrubbed},
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .update()
    .await?;
    Ok(())
}
