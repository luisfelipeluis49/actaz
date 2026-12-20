use super::*;
use crate::models::agent_runtime::PROPOSAL_KIND_SAVE_VAULT_DRAFT;
use crate::services::draft_lint::{self, DraftLintConfig, DraftLintHint};

const REDACTED_CASE_PLACEHOLDER: &str = "Conteúdo oculto por restrição de acesso ao processo.";

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
    gemini: Section<Gemini>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let run_items = recent_run_items(&user, ctx.firm.id, &session).await?;
    let session_case_is_sealed = session_case_is_sealed(&user, ctx.firm.id, &session).await;
    Ok(inertia::render(
        "Erp/Law/AssistenteSession",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            agent_types => agent_types(),
            session => json!({
                "id": session.id,
                "title": session.title_encrypted.as_str(),
                "legal_case_id": session.legal_case_id,
                "is_sealed": session_case_is_sealed,
                "created_at": session.created_at.to_string(),
            }),
            runs => run_items,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn recent_run_items(user: &User, firm_id: i64, session: &AgentSession) -> laravel::Result<Vec<Value>> {
    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;
    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let mut run_items = Vec::with_capacity(runs.len());
    for run in runs {
        let cache = &mut case_access_cache;
        run_items.push(run_item(user, firm_id, session.legal_case_id, run, cache).await?);
    }
    Ok(run_items)
}

fn agent_types() -> Vec<Value> {
    SubagentType::ALL
        .into_iter()
        .map(|t| json!({ "value": t.as_str(), "label": t.label_pt() }))
        .collect()
}

async fn session_case_is_sealed(user: &User, firm_id: i64, session: &AgentSession) -> bool {
    match session.legal_case_id {
        Some(case_id) => LegalCase::find_visible(user.id, firm_id, case_id)
            .await
            .map(|c| c.is_sealed)
            .unwrap_or(false),
        None => false,
    }
}

/// The rows that make up one run on the session page.
struct RunParts {
    subtasks: Vec<AgentSubtask>,
    proposals: Vec<AgentProposal>,
    revisions: Vec<AgentPlanRevision>,
    attachments: Vec<AgentRunAttachment>,
}

async fn load_run_parts(firm_id: i64, run_id: i64) -> laravel::Result<RunParts> {
    let subtasks = AgentSubtask::query()
        .filter(AgentSubtask::firm_id.eq(firm_id) & AgentSubtask::run_id.eq(run_id))
        .order_by(AgentSubtask::id.asc())
        .get()
        .await?;
    let proposals = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::run_id.eq(run_id))
        .order_by(AgentProposal::id.asc())
        .get()
        .await?;
    let revisions = AgentPlanRevision::query()
        .filter(AgentPlanRevision::firm_id.eq(firm_id) & AgentPlanRevision::run_id.eq(run_id))
        .order_by(AgentPlanRevision::id.asc())
        .get()
        .await?;
    let attachments = AgentRunAttachment::query()
        .filter(AgentRunAttachment::firm_id.eq(firm_id) & AgentRunAttachment::run_id.eq(run_id))
        .order_by(AgentRunAttachment::id.asc())
        .get()
        .await?;
    Ok(RunParts {
        subtasks,
        proposals,
        revisions,
        attachments,
    })
}

/// The session page entry for one run; content of runs touching inaccessible cases is redacted.
async fn run_item(
    user: &User,
    firm_id: i64,
    session_case_id: Option<i64>,
    run: AgentRun,
    case_access_cache: &mut HashMap<i64, bool>,
) -> laravel::Result<Value> {
    let parts = load_run_parts(firm_id, run.id).await?;
    let proposal_case_ids: Vec<i64> = parts.proposals.iter().filter_map(|p| p.legal_case_id).collect();
    let is_redacted = run_has_inaccessible_case(
        user,
        firm_id,
        session_case_id,
        run.legal_case_id,
        run.id,
        &proposal_case_ids,
        case_access_cache,
    )
    .await?;
    Ok(run_json(run, parts, is_redacted))
}

fn stored_citations(run: &AgentRun, is_redacted: bool) -> StoredCitations {
    if is_redacted {
        return StoredCitations::default();
    }
    run.citations_json_encrypted
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}

fn redacted_answer(run: &AgentRun, is_redacted: bool) -> Option<&str> {
    if is_redacted {
        run.answer_encrypted.as_ref().map(|_| REDACTED_CASE_PLACEHOLDER)
    } else {
        run.answer_encrypted.as_deref().map(String::as_str)
    }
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

fn run_json(run: AgentRun, parts: RunParts, is_redacted: bool) -> Value {
    let citations_data = stored_citations(&run, is_redacted);
    let mut item = json!({
        "id": run.id,
        "status": run.status,
        "prompt": run.prompt_encrypted.as_str(),
        "plan_revision": run.plan_revision,
        "plan": plan_items(&run, is_redacted),
        "plan_revisions": parts.revisions.into_iter().map(revision_item).collect::<Vec<_>>(),
        "proposals": parts.proposals.into_iter().map(|p| proposal_item(p, is_redacted)).collect::<Vec<_>>(),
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
        "subtasks": parts.subtasks.into_iter().map(|st| subtask_item(st, is_redacted)).collect::<Vec<_>>(),
        "attachments": parts.attachments.into_iter().map(attachment_item).collect::<Vec<_>>(),
    });
    attach_workflow_fields(&mut item, &run);
    item
}

fn agent_label(agent_type: &str) -> &'static str {
    SubagentType::from_str_name(agent_type)
        .map(SubagentType::label_pt)
        .unwrap_or("Agente")
}

fn subtask_item(st: AgentSubtask, is_redacted: bool) -> Value {
    json!({
        "id": st.id,
        "agent_type": st.agent_type,
        "agent_label": agent_label(&st.agent_type),
        "status": st.status,
        "objective": if is_redacted { REDACTED_CASE_PLACEHOLDER } else { st.objective_encrypted.as_str() },
        "output": if is_redacted {
            st.output_encrypted.as_ref().map(|_| REDACTED_CASE_PLACEHOLDER)
        } else {
            st.output_encrypted.as_deref().map(String::as_str)
        },
        "error_message": st.error_message,
        "steps_used": st.steps_used,
        "tokens_used": st.tokens_used,
    })
}

fn plan_items(run: &AgentRun, is_redacted: bool) -> Vec<Value> {
    run.plan_json_encrypted
        .as_deref()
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

fn revision_item(rev: AgentPlanRevision) -> Value {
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
    run.answer_encrypted
        .as_deref()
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

fn proposal_item(p: AgentProposal, is_redacted: bool) -> Value {
    let payload: Value = if is_redacted {
        json!({ "redacted": REDACTED_CASE_PLACEHOLDER })
    } else {
        serde_json::from_str(p.payload_encrypted.as_str()).unwrap_or_else(|_| json!({}))
    };
    let draft_lint_hints = proposal_lint_hints(&p.kind, &payload, is_redacted);
    json!({
        "id": p.id,
        "agent_type": p.agent_type,
        "agent_label": agent_label(&p.agent_type),
        "kind": p.kind,
        "status": p.status,
        "title": if is_redacted { REDACTED_CASE_PLACEHOLDER } else { p.title_encrypted.as_str() },
        "legal_case_id": p.legal_case_id,
        "payload": payload,
        "draft_lint_hints": draft_lint_hints,
        "executed_record_type": p.executed_record_type,
        "executed_record_id": p.executed_record_id,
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

pub async fn store_run(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
    gemini: Section<Gemini>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "prompt",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let run_id = Box::pin(prepare_and_create_followup_run(&user, &ctx.firm, &mut session, request)).await?;

    let firm_id = ctx.firm.id;
    drop(ctx);
    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)))
}

#[inline(never)]
async fn prepare_and_create_followup_run(
    user: &User,
    firm: &crate::models::Firm,
    session: &mut AgentSession,
    request: SecureMultipartRequest,
) -> laravel::Result<i64> {
    let firm_id = firm.id;
    let req = Box::pin(parse_run_request(
        firm,
        request,
        "Descreva a próxima solicitação para o Assistente.",
    ))
    .await?;
    if req
        .upload
        .fields
        .get("workflow_key")
        .is_some_and(|v| !v.trim().is_empty())
    {
        return Err(invalid_field(
            "workflow_key",
            "Fluxos jurídicos especializados devem ser iniciados em uma nova sessão.",
        ));
    }
    let linked_case = match session.legal_case_id {
        Some(case_id) => Some(LegalCase::find_visible(user.id, firm_id, case_id).await?),
        None => None,
    };
    let prepared_docs = prepare_attachments(firm_id, req.upload.files, linked_case.as_ref()).await?;
    let tx_result = insert_followup_run(
        firm_id,
        user.id,
        session,
        (req.prompt, req.routing_mode),
        &prepared_docs,
    )
    .await;
    finish_run_transaction(firm_id, &prepared_docs, tx_result).await
}

async fn insert_followup_run(
    firm_id: i64,
    user_id: i64,
    session: &mut AgentSession,
    (prompt, routing_mode): (String, UserRoutingMode),
    prepared_docs: &[vault::PreparedDocument],
) -> laravel::Result<(i64, Vec<i64>)> {
    db::transaction(async |tx| {
        let new_run = NewRun {
            firm_id,
            user_id,
            session_id: session.id,
            legal_case_id: session.legal_case_id,
            prompt,
            routing_mode,
            workflow_key: None,
            prompt_version: None,
            prepared_docs,
        };
        let (run_id, doc_ids) = insert_run(tx, new_run).await?;
        update!(session {
            updated_at: laravel::now().timestamp(),
        })
        .await?;
        Ok((run_id, doc_ids))
    })
    .await
}
