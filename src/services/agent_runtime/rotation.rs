//! Key rotation for encrypted agent runtime tables (`sealed:rotate-keys`, ADR 0048).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};

#[derive(FromRow)]
struct EncryptedSingle {
    id: i64,
    firm_id: i64,
    value: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct EncryptedRunRow {
    id: i64,
    firm_id: i64,
    prompt_encrypted: Encrypted<String>,
    plan_json_encrypted: Option<Encrypted<String>>,
    answer_encrypted: Option<Encrypted<String>>,
    citations_json_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct EncryptedSubtaskRow {
    id: i64,
    firm_id: i64,
    objective_encrypted: Encrypted<String>,
    output_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct EncryptedPlanRevisionRow {
    id: i64,
    firm_id: i64,
    before_plan_encrypted: Option<Encrypted<String>>,
    after_plan_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct EncryptedProposalRow {
    id: i64,
    firm_id: i64,
    title_encrypted: Encrypted<String>,
    payload_encrypted: Encrypted<String>,
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut total = 0;

    total += db::transaction(async |tx| {
        rotate_single_column(
            tx,
            "SELECT id, firm_id, title_encrypted AS value FROM agent_sessions WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE agent_sessions SET title_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await
    })
    .await?;

    total += db::transaction(rotate_runs).await?;
    total += db::transaction(rotate_subtasks).await?;

    total += db::transaction(async |tx| {
        rotate_single_column(
            tx,
            "SELECT id, firm_id, content_encrypted AS value FROM agent_messages WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE agent_messages SET content_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await
    })
    .await?;

    total += db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
            .select_one()
            .await?;
        let rotated = rotate_single_column(
            tx,
            "SELECT id, firm_id, result_encrypted AS value FROM agent_tool_calls WHERE id > $1 AND result_encrypted IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE agent_tool_calls SET result_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await;
        let _ = tx
            .query("SELECT set_config('actaz.agent_key_rotation', 'off', true)")
            .select_one()
            .await;
        rotated
    })
    .await?;

    total += db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
            .select_one()
            .await?;
        let rotated = rotate_plan_revisions(tx).await;
        let _ = tx
            .query("SELECT set_config('actaz.agent_key_rotation', 'off', true)")
            .select_one()
            .await;
        rotated
    })
    .await?;

    total += db::transaction(rotate_proposals).await?;

    Ok(total)
}

async fn rotate_single_column(
    tx: &mut AnyTransaction<'_>,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx.query(select).bind(after_id).select_as::<EncryptedSingle>().await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if let Some(rewrapped) = rewrap(row.value)? {
                tx.query(update)
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }
    }
}

async fn rotate_runs(tx: &mut AnyTransaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, prompt_encrypted, plan_json_encrypted, answer_encrypted, citations_json_encrypted
                 FROM agent_runs WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<EncryptedRunRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            let prompt = rewrap(Some(row.prompt_encrypted))?;
            let plan = rewrap(row.plan_json_encrypted)?;
            let answer = rewrap(row.answer_encrypted)?;
            let citations = rewrap(row.citations_json_encrypted)?;
            if prompt.is_some() || plan.is_some() || answer.is_some() || citations.is_some() {
                tx.query(
                    "UPDATE agent_runs
                     SET prompt_encrypted = COALESCE($1, prompt_encrypted),
                         plan_json_encrypted = COALESCE($2, plan_json_encrypted),
                         answer_encrypted = COALESCE($3, answer_encrypted),
                         citations_json_encrypted = COALESCE($4, citations_json_encrypted)
                     WHERE firm_id = $5 AND id = $6",
                )
                .bind(prompt)
                .bind(plan)
                .bind(answer)
                .bind(citations)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}

async fn rotate_subtasks(tx: &mut AnyTransaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, objective_encrypted, output_encrypted
                 FROM agent_subtasks WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<EncryptedSubtaskRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            let objective = rewrap(Some(row.objective_encrypted))?;
            let output = rewrap(row.output_encrypted)?;
            if objective.is_some() || output.is_some() {
                tx.query(
                    "UPDATE agent_subtasks
                     SET objective_encrypted = COALESCE($1, objective_encrypted),
                         output_encrypted = COALESCE($2, output_encrypted)
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(objective)
                .bind(output)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}

fn rewrap(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(Encrypted::uses_previous_key)
        .map(|value| crypt::encrypt_string(value.as_str()))
        .transpose()
}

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

    let result = async {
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

        Ok::<(), laravel::Error>(())
    }
    .await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = db::query!("SELECT set_config('actaz.erasure', {restore}, true)")
        .select_one()
        .await;

    result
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
    tx: &mut AnyTransaction<'_>,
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

    let result = async {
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

        tx.query(
            "UPDATE agent_messages m SET content_encrypted = $4, attachments_json = NULL
             FROM agent_tool_call_sources tcs
             WHERE m.firm_id = tcs.firm_id AND m.run_id = tcs.run_id
               AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
        )
        .bind(firm_id)
        .bind(source_type)
        .bind(source_id)
        .bind(&scrubbed)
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
        .bind(&scrubbed)
        .update()
        .await?;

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
        .bind(&scrubbed)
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
        .bind(&scrubbed)
        .update()
        .await?;

        tx.query(
            "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = $4
             FROM agent_tool_call_sources tcs
             WHERE pr.firm_id = tcs.firm_id AND pr.run_id = tcs.run_id
               AND tcs.firm_id = $1 AND tcs.source_type = $2 AND tcs.source_id = $3",
        )
        .bind(firm_id)
        .bind(source_type)
        .bind(source_id)
        .bind(&scrubbed)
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
        .bind(&scrubbed)
        .update()
        .await?;

        Ok::<(), laravel::Error>(())
    }
    .await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = tx
        .query("SELECT set_config('actaz.erasure', $1, true)")
        .bind(restore)
        .select_one()
        .await;

    result
}

async fn rotate_plan_revisions(tx: &mut AnyTransaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, before_plan_encrypted, after_plan_encrypted
                 FROM agent_plan_revisions WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<EncryptedPlanRevisionRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            let before = rewrap(row.before_plan_encrypted)?;
            let after = rewrap(Some(row.after_plan_encrypted))?;
            if before.is_some() || after.is_some() {
                tx.query(
                    "UPDATE agent_plan_revisions
                     SET before_plan_encrypted = COALESCE($1, before_plan_encrypted),
                         after_plan_encrypted = COALESCE($2, after_plan_encrypted)
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(before)
                .bind(after)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}

async fn rotate_proposals(tx: &mut AnyTransaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, title_encrypted, payload_encrypted
                 FROM agent_proposals WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<EncryptedProposalRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            let title = rewrap(Some(row.title_encrypted))?;
            let payload = rewrap(Some(row.payload_encrypted))?;
            if title.is_some() || payload.is_some() {
                tx.query(
                    "UPDATE agent_proposals
                     SET title_encrypted = COALESCE($1, title_encrypted),
                         payload_encrypted = COALESCE($2, payload_encrypted)
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(title)
                .bind(payload)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}
