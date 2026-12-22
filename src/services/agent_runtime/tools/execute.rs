//! Running a tool for an assistant run: the agent's allowlist, the call itself and its append-only record.

use super::*;

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool_with_mode_and_connector(
        user,
        firm_id,
        run_id,
        None,
        subtask_id,
        agent_type,
        default_case_id,
        provider,
        embedding_model,
        None,
        call,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_with_mode(
    user: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    call: &ToolCall,
    allow_proposals: bool,
) -> laravel::Result<ToolExecutionOutput> {
    execute_tool_with_mode_and_connector(
        user,
        firm_id,
        run_id,
        None,
        subtask_id,
        agent_type,
        default_case_id,
        provider,
        embedding_model,
        None,
        call,
        allow_proposals,
    )
    .await
}

/// `run_contact_id` is the contact the run was about when the call started.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_with_mode_and_connector(
    user: &User,
    firm_id: i64,
    run_id: i64,
    run_contact_id: Option<i64>,
    subtask_id: i64,
    agent_type: SubagentType,
    default_case_id: Option<i64>,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    connector_transport: Option<std::sync::Arc<dyn ConnectorTransport>>,
    call: &ToolCall,
    allow_proposals: bool,
) -> laravel::Result<ToolExecutionOutput> {
    let ctx = ToolContext {
        user,
        firm_id,
        run_id,
        subtask_id,
        agent_type,
        default_case_id,
        provider,
        embedding_model,
        connector_transport,
        unsealed_only: false,
    };
    let output = match denied_by_policy(agent_type, &call.name, allow_proposals) {
        Some(denied) => denied,
        None => Box::pin(spec::call(&ctx, &call.name, &call.arguments)).await?,
    };

    record_call(&ctx, run_contact_id, call, &output).await?;
    Ok(output)
}

/// Records the call and what it touched. When the run's contact was erased while the tool worked, the result is left
/// out, as the erasure does with earlier ones. The ids of the cases and sources stay: the redaction rule needs them.
async fn record_call(
    ctx: &ToolContext<'_>,
    run_contact_id: Option<i64>,
    call: &ToolCall,
    output: &ToolExecutionOutput,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let erased = agent_run_control::erased_placeholder(tx, ctx.firm_id, ctx.run_id, run_contact_id).await?;
        let result = erased.is_none().then(|| output.result.to_string());
        let tool_call_id = record_tool_call(ctx, call, output, result).await?;
        record_touched_cases(ctx, tool_call_id, output).await?;
        record_touched_sources(ctx, tool_call_id, output).await
    })
    .await
}

/// Returns a `denied` output when the agent may not call this tool in the current mode.
fn denied_by_policy(agent_type: SubagentType, name: &str, allow_proposals: bool) -> Option<ToolExecutionOutput> {
    if !agent_type.allowed_tools().contains(&name) {
        return Some(denied_output("Ferramenta não permitida para este agente."));
    }
    let proposes = find(name).is_some_and(|spec| spec.effect == ToolEffect::Propose);
    if proposes && !allow_proposals {
        return Some(denied_output(PROPOSALS_DISABLED));
    }
    None
}

async fn record_tool_call(
    ctx: &ToolContext<'_>,
    call: &ToolCall,
    output: &ToolExecutionOutput,
    result: Option<String>,
) -> laravel::Result<i64> {
    let mut cited_refs: Vec<String> = output.citations.iter().map(|c| c.ref_key.clone()).collect();
    cited_refs.sort();
    cited_refs.dedup();
    let cited_refs_json = serde_json::to_string(&cited_refs).unwrap_or_else(|_| "[]".to_string());
    // Only the case id is kept in plain text; the other arguments may hold personal data.
    let argument_ids = match ctx.case_id(&call.arguments) {
        Some(id) => json!({ "legal_case_id": id }),
        None => json!({}),
    };

    let tool_call = create!(AgentToolCall {
        firm_id: ctx.firm_id,
        run_id: ctx.run_id,
        subtask_id: ctx.subtask_id,
        tool_name: call.name.clone(),
        argument_ids_json: argument_ids.to_string(),
        cited_refs_json: Some(cited_refs_json),
        outcome: output.outcome.to_string(),
        result_encrypted: result,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(tool_call.id)
}

async fn record_touched_cases(
    ctx: &ToolContext<'_>,
    tool_call_id: i64,
    output: &ToolExecutionOutput,
) -> laravel::Result<()> {
    let (firm_id, run_id) = (ctx.firm_id, ctx.run_id);
    let mut touched_cases = output.touched_case_ids.clone();
    touched_cases.sort_unstable();
    touched_cases.dedup();
    for case_id in touched_cases {
        db::query!(
            "INSERT INTO agent_tool_call_cases (firm_id, tool_call_id, run_id, legal_case_id, created_at)
             VALUES ({firm_id}, {tool_call_id}, {run_id}, {case_id}, now())
             ON CONFLICT DO NOTHING"
        )
        .statement()
        .await?;
    }
    Ok(())
}

async fn record_touched_sources(
    ctx: &ToolContext<'_>,
    tool_call_id: i64,
    output: &ToolExecutionOutput,
) -> laravel::Result<()> {
    let (firm_id, run_id) = (ctx.firm_id, ctx.run_id);
    let mut touched_sources = output.touched_sources.clone();
    touched_sources.sort();
    touched_sources.dedup();
    for (source_type, source_id, legal_case_id) in touched_sources {
        db::query!(
            "INSERT INTO agent_tool_call_sources (firm_id, tool_call_id, run_id, source_type, source_id, legal_case_id, created_at)
             VALUES ({firm_id}, {tool_call_id}, {run_id}, {source_type}, {source_id}, {legal_case_id}, now())
             ON CONFLICT DO NOTHING"
        )
        .statement()
        .await?;
    }
    Ok(())
}
