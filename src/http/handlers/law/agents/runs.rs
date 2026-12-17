use super::*;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
    gemini: Section<Gemini>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(ctx.firm.id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;

    const REDACTED_CASE_PLACEHOLDER: &str = "Conteúdo oculto por restrição de acesso ao processo.";
    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let mut run_items = Vec::with_capacity(runs.len());
    for run in runs {
        let subtasks = AgentSubtask::query()
            .filter(AgentSubtask::firm_id.eq(ctx.firm.id) & AgentSubtask::run_id.eq(run.id))
            .order_by(AgentSubtask::id.asc())
            .get()
            .await?;

        let run_proposals = AgentProposal::query()
            .filter(AgentProposal::firm_id.eq(ctx.firm.id) & AgentProposal::run_id.eq(run.id))
            .order_by(AgentProposal::id.asc())
            .get()
            .await?;

        let proposal_case_ids: Vec<i64> = run_proposals.iter().filter_map(|p| p.legal_case_id).collect();
        let is_redacted = run_has_inaccessible_case(
            &user,
            ctx.firm.id,
            session.legal_case_id,
            run.legal_case_id,
            run.id,
            &proposal_case_ids,
            &mut case_access_cache,
        )
        .await?;

        let subtask_items: Vec<Value> = subtasks
            .into_iter()
            .map(|st| {
                let label = SubagentType::from_str_name(&st.agent_type)
                    .map(SubagentType::label_pt)
                    .unwrap_or("Agente");
                json!({
                    "id": st.id,
                    "agent_type": st.agent_type,
                    "agent_label": label,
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
            })
            .collect();

        let citations_data: StoredCitations = if is_redacted {
            StoredCitations::default()
        } else {
            run.citations_json_encrypted
                .as_deref()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default()
        };

        let plan_items: Vec<Value> = run
            .plan_json_encrypted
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
            .collect();

        let revisions = AgentPlanRevision::query()
            .filter(AgentPlanRevision::firm_id.eq(ctx.firm.id) & AgentPlanRevision::run_id.eq(run.id))
            .order_by(AgentPlanRevision::id.asc())
            .get()
            .await?;
        let revision_items: Vec<Value> = revisions
            .into_iter()
            .map(|rev| {
                json!({
                    "id": rev.id,
                    "revision": rev.revision,
                    "action": rev.action,
                    "created_at": rev.created_at.to_string(),
                })
            })
            .collect();

        let proposal_items: Vec<Value> = run_proposals
            .into_iter()
            .map(|p| {
                let agent_label = SubagentType::from_str_name(&p.agent_type)
                    .map(SubagentType::label_pt)
                    .unwrap_or("Agente");
                let payload: Value = if is_redacted {
                    json!({ "redacted": REDACTED_CASE_PLACEHOLDER })
                } else {
                    serde_json::from_str(p.payload_encrypted.as_str()).unwrap_or_else(|_| json!({}))
                };
                json!({
                    "id": p.id,
                    "agent_type": p.agent_type,
                    "agent_label": agent_label,
                    "kind": p.kind,
                    "status": p.status,
                    "title": if is_redacted { REDACTED_CASE_PLACEHOLDER } else { p.title_encrypted.as_str() },
                    "legal_case_id": p.legal_case_id,
                    "payload": payload,
                    "executed_record_type": p.executed_record_type,
                    "executed_record_id": p.executed_record_id,
                    "created_at": p.created_at.to_string(),
                    "decided_at": p.decided_at.map(|t| t.to_string()),
                })
            })
            .collect();

        let attachments = AgentRunAttachment::query()
            .filter(AgentRunAttachment::firm_id.eq(ctx.firm.id) & AgentRunAttachment::run_id.eq(run.id))
            .order_by(AgentRunAttachment::id.asc())
            .get()
            .await?;
        let attachment_items: Vec<Value> = attachments
            .into_iter()
            .map(|att| {
                json!({
                    "id": att.id,
                    "vault_document_id": att.vault_document_id,
                    "mime_type": att.mime_type,
                    "size_bytes": att.size_bytes,
                })
            })
            .collect();

        run_items.push(json!({
            "id": run.id,
            "status": run.status,
            "prompt": run.prompt_encrypted.as_str(),
            "plan_revision": run.plan_revision,
            "plan": plan_items,
            "plan_revisions": revision_items,
            "proposals": proposal_items,
            "answer": if is_redacted {
                run.answer_encrypted.as_ref().map(|_| REDACTED_CASE_PLACEHOLDER)
            } else {
                run.answer_encrypted.as_deref().map(String::as_str)
            },
            "citations": citations_data.citations,
            "has_uncited_claims": citations_data.has_uncited_claims,
            "fabricated_citations": citations_data.fabricated_citations,
            "error_code": run.error_code,
            "tokens_used": run.tokens_used,
            "token_budget": run.token_budget,
            "created_at": run.created_at.to_string(),
            "finished_at": run.finished_at.map(|t| t.to_string()),
            "subtasks": subtask_items,
            "attachments": attachment_items,
        }));
    }

    let agent_types: Vec<Value> = SubagentType::ALL
        .into_iter()
        .map(|t| json!({ "value": t.as_str(), "label": t.label_pt() }))
        .collect();

    let session_case_is_sealed = match session.legal_case_id {
        Some(case_id) => LegalCase::find_visible(user.id, ctx.firm.id, case_id)
            .await
            .map(|c| c.is_sealed)
            .unwrap_or(false),
        None => false,
    };

    Ok(inertia::render(
        "Erp/Law/AssistenteSession",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            agent_types => agent_types,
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
pub(super) async fn prepare_and_create_followup_run(
    user: &User,
    firm: &crate::models::Firm,
    session: &mut AgentSession,
    request: SecureMultipartRequest,
) -> laravel::Result<i64> {
    let firm_id = firm.id;
    let upload = Box::pin(secure_upload::parse_multi(
        request,
        "attachments",
        MAX_DOCUMENT_BYTES,
        MAX_ATTACHMENTS_PER_RUN,
        MAX_INLINE_REQUEST_RAW_BYTES,
    ))
    .await?;

    let prompt = validate_prompt(
        upload.fields.get("prompt").map(String::as_str).unwrap_or(""),
        "Descreva a próxima solicitação para o Assistente.",
    )?;
    let routing_mode = parse_routing_mode(upload.fields.get("routing_mode").map(String::as_str))?;
    Box::pin(ensure_new_run_allowed(
        firm,
        prompt.len(),
        !upload.files.is_empty(),
        routing_mode,
    ))
    .await?;

    let linked_case = match session.legal_case_id {
        Some(case_id) => Some(LegalCase::find_visible(user.id, firm_id, case_id).await?),
        None => None,
    };
    validate_attachments_for_case(&upload.files, linked_case.as_ref())?;

    let prepared_docs = Box::pin(prepare_run_attachments(firm_id, upload.files)).await?;

    let tx_result = db::transaction(async |tx| {
        let run = create!(AgentRun {
            firm_id: firm_id,
            session_id: session.id,
            user_id: user.id,
            legal_case_id: session.legal_case_id,
            status: RUN_STATUS_QUEUED.to_string(),
            prompt_encrypted: prompt.clone(),
            routing_mode: routing_mode.as_str().to_string(),
            token_budget: DEFAULT_TOKEN_BUDGET as i64,
            tokens_used: 0,
        })
        .await?;

        let doc_ids = Box::pin(insert_run_attachments(
            tx,
            firm_id,
            user.id,
            session.id,
            run.id,
            session.legal_case_id,
            &prepared_docs,
        ))
        .await?;

        create!(AgentMessageRecord {
            firm_id: firm_id,
            session_id: session.id,
            run_id: run.id,
            subtask_id: None,
            role: "user".to_string(),
            content_encrypted: prompt,
            created_at: laravel::now().timestamp(),
        })
        .await?;

        update!(session {
            updated_at: laravel::now().timestamp(),
        })
        .await?;

        Ok((run.id, doc_ids))
    })
    .await;

    let (run_id, doc_ids) = match tx_result {
        Ok(ids) => ids,
        Err(err) => {
            cleanup_prepared_objects(&prepared_docs).await;
            return Err(err);
        }
    };

    for doc_id in doc_ids {
        Box::pin(vault::dispatch_rag_index(firm_id, doc_id)).await;
    }

    Ok(run_id)
}
