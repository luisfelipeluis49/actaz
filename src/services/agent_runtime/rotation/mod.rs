//! Key rotation for encrypted agent runtime tables (`sealed:rotate-keys`, ADR 0048).

use laravel::db::{self, FromRow, Transaction};

use crate::support::key_rotation::{rewrap, rotate_column_in_batches};

mod scrub;

pub use scrub::*;

#[derive(FromRow)]
struct EncryptedRunRow {
    id: i64,
    firm_id: i64,
    prompt_encrypted: String,
    plan_json_encrypted: Option<String>,
    answer_encrypted: Option<String>,
    citations_json_encrypted: Option<String>,
}

#[derive(FromRow)]
struct EncryptedSubtaskRow {
    id: i64,
    firm_id: i64,
    objective_encrypted: String,
    output_encrypted: Option<String>,
}

#[derive(FromRow)]
struct EncryptedPlanRevisionRow {
    id: i64,
    firm_id: i64,
    before_plan_encrypted: Option<String>,
    after_plan_encrypted: String,
}

#[derive(FromRow)]
struct EncryptedProposalRow {
    id: i64,
    firm_id: i64,
    title_encrypted: String,
    payload_encrypted: String,
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut total = 0;
    total += db::transaction(rotate_sessions).await?;
    total += db::transaction(rotate_runs).await?;
    total += db::transaction(rotate_subtasks).await?;
    total += db::transaction(rotate_messages).await?;
    total += db::transaction(rotate_tool_call_results).await?;
    total += db::transaction(rotate_plan_revisions).await?;
    total += db::transaction(rotate_proposals).await?;
    Ok(total)
}

async fn rotate_sessions(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    rotate_column_in_batches(
        tx,
        "agent_sessions",
        "SELECT id, firm_id, title_encrypted FROM agent_sessions WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE agent_sessions SET title_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await
}

async fn rotate_messages(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    rotate_column_in_batches(
        tx,
        "agent_messages",
        "SELECT id, firm_id, content_encrypted FROM agent_messages WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE agent_messages SET content_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await
}

async fn set_key_rotation_on(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
        .select_one()
        .await?;
    Ok(())
}

async fn reset_key_rotation(tx: &mut Transaction<'_>) {
    let _ = tx
        .query("SELECT set_config('actaz.agent_key_rotation', 'off', true)")
        .select_one()
        .await;
}

async fn rotate_tool_call_results(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    set_key_rotation_on(tx).await?;
    let rotated = rotate_column_in_batches(
        tx,
        "agent_tool_calls",
        "SELECT id, firm_id, result_encrypted FROM agent_tool_calls WHERE id > $1 AND result_encrypted IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE agent_tool_calls SET result_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await;
    reset_key_rotation(tx).await;
    rotated
}

async fn rotate_plan_revisions(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    set_key_rotation_on(tx).await?;
    let rotated = rotate_plan_revision_rows(tx).await;
    reset_key_rotation(tx).await;
    rotated
}

async fn rotate_runs(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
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
            if rotate_run_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_run_row(tx: &mut Transaction<'_>, row: EncryptedRunRow) -> laravel::Result<bool> {
    let prompt = rewrap("agent_runs", row.id, Some(&row.prompt_encrypted))?;
    let plan = rewrap("agent_runs", row.id, row.plan_json_encrypted.as_deref())?;
    let answer = rewrap("agent_runs", row.id, row.answer_encrypted.as_deref())?;
    let citations = rewrap("agent_runs", row.id, row.citations_json_encrypted.as_deref())?;
    if prompt.is_none() && plan.is_none() && answer.is_none() && citations.is_none() {
        return Ok(false);
    }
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
    Ok(true)
}

async fn rotate_subtasks(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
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
            let objective = rewrap("agent_subtasks", row.id, Some(&row.objective_encrypted))?;
            let output = rewrap("agent_subtasks", row.id, row.output_encrypted.as_deref())?;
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

async fn rotate_plan_revision_rows(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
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
            let before = rewrap("agent_plan_revisions", row.id, row.before_plan_encrypted.as_deref())?;
            let after = rewrap("agent_plan_revisions", row.id, Some(&row.after_plan_encrypted))?;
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

async fn rotate_proposals(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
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
            let title = rewrap("agent_proposals", row.id, Some(&row.title_encrypted))?;
            let payload = rewrap("agent_proposals", row.id, Some(&row.payload_encrypted))?;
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
