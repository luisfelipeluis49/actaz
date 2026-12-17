use super::*;

pub async fn export_csv(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
) -> laravel::Result<Download> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (session, is_owner) = authorize_audit(&user, ctx.firm.id, session_id).await?;
    if is_owner {
        crate::services::export_guard::check_rate_limit_only(ctx.firm.id, user.id).await?;
    } else {
        crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    }
    let run = find_run_in_session(ctx.firm.id, session.id, run_id).await?;

    if !is_owner {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "agent_run.audit_exported",
            Some("agent_run"),
            Some(run.id),
            json!({
                "session_id": session.id,
                "session_user_id": session.user_id,
                "run_id": run.id,
                "format": "csv",
            }),
        )
        .await?;
    }

    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let view = build_run_audit(
        ctx.firm.id,
        &user,
        session.legal_case_id,
        &run,
        is_owner,
        &mut case_access_cache,
    )
    .await?;
    let mut csv = vec![
        "tipo_evento,id,run_id,subtask_id,papel_ou_ferramenta,tier,requested_tier,routing_purpose,routing_reason_code,routing_capped,routing_degraded,routing_escalated,fallback_used,provider,model,finish_reason,tokens_total,latency_ms,request_id,argument_ids,cited_refs,touched_case_ids,outcome,fabricated_citations,plan_auto_approved,decided_by_id,executed_record,created_at"
            .to_string(),
    ];

    for call in &view.llm_calls {
        csv.push(csv_row(&[
            "llm_call",
            &call.id.to_string(),
            &view.id.to_string(),
            &call.subtask_id.map(|v| v.to_string()).unwrap_or_default(),
            &call.role,
            call.tier.as_deref().unwrap_or(""),
            call.requested_tier.as_deref().unwrap_or(""),
            call.routing_purpose.as_deref().unwrap_or(""),
            call.routing_reason_code.as_deref().unwrap_or(""),
            if call.routing_capped { "true" } else { "false" },
            if call.routing_degraded { "true" } else { "false" },
            if call.routing_escalated { "true" } else { "false" },
            if call.fallback_used { "true" } else { "false" },
            call.provider.as_deref().unwrap_or(""),
            call.model.as_deref().unwrap_or(""),
            call.finish_reason.as_deref().unwrap_or(""),
            &call.total_tokens.map(|v| v.to_string()).unwrap_or_default(),
            &call.latency_ms.map(|v| v.to_string()).unwrap_or_default(),
            call.request_id.as_deref().unwrap_or(""),
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &call.created_at,
        ]));
    }

    for tc in &view.tool_calls {
        let args_str = tc.argument_ids.to_string();
        let refs_str = tc.cited_refs.join(";");
        let cases_str = tc
            .touched_case_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(";");
        csv.push(csv_row(&[
            "tool_call",
            &tc.id.to_string(),
            &view.id.to_string(),
            &tc.subtask_id.to_string(),
            &tc.tool_name,
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &args_str,
            &refs_str,
            &cases_str,
            &tc.outcome,
            "",
            "",
            "",
            "",
            &tc.created_at,
        ]));
    }

    for rev in &view.plan_revisions {
        csv.push(csv_row(&[
            "plan_revision",
            &rev.id.to_string(),
            &view.id.to_string(),
            "",
            &format!("rev_{}", rev.revision),
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &rev.action,
            "",
            if view.plan_auto_approved { "true" } else { "false" },
            &rev.user_id.to_string(),
            "",
            &rev.created_at,
        ]));
    }

    for prop in &view.proposals {
        let executed_record = match (&prop.executed_record_type, prop.executed_record_id) {
            (Some(t), Some(id)) => format!("{t}:{id}"),
            _ => String::new(),
        };
        csv.push(csv_row(&[
            "proposal",
            &prop.id.to_string(),
            &view.id.to_string(),
            &prop.subtask_id.to_string(),
            &prop.kind,
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &prop.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
            &prop.status,
            "",
            "",
            &prop.decided_by_id.map(|v| v.to_string()).unwrap_or_default(),
            &executed_record,
            &prop.created_at,
        ]));
    }

    let citation_refs = view
        .citations
        .iter()
        .map(|c| c.ref_key.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let fabricated_refs = view.fabricated_citations.join(";");
    csv.push(csv_row(&[
        "run_summary",
        &view.id.to_string(),
        &view.id.to_string(),
        "",
        "synthesis",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        &view.tokens_used.to_string(),
        "",
        "",
        "",
        &citation_refs,
        &view.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
        &view.status,
        &fabricated_refs,
        if view.plan_auto_approved { "true" } else { "false" },
        "",
        "",
        &view.created_at,
    ]));

    let row_count = csv.len().saturating_sub(1);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "agent_audit_csv", row_count).await?;
    let body = (csv.join("\r\n") + "\r\n").into_bytes();
    Ok(Download::new(format!("auditoria-execucao-{run_id}.csv"), body)
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ]))
}

pub(super) fn csv_row(cells: &[&str]) -> String {
    cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",")
}
