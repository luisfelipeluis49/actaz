//! Assistente de IA no ERP (#52, ADR 0048).

use std::collections::HashMap;
use std::future::IntoFuture;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue::dispatch;
use laravel::storage;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde_json::{Value, json};

use crate::config::filesystems::VAULT_DISK;
use crate::config::services::Gemini;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::jobs::RunAgentSession;
use crate::models::agent_runtime::{
    AUDIT_AGENTS_PERMISSION, RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_CANCELLED, RUN_STATUS_QUEUED,
};
use crate::models::{
    AgentMessageRecord, AgentPlanRevision, AgentProposal, AgentRun, AgentRunAttachment, AgentSession,
    AgentSessionPolicy, AgentSubtask, FirmUser, LegalCase, LegalCasePolicy, User,
};
use crate::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose, UserRoutingMode,
};
use crate::services::agent_runtime::{
    DEFAULT_TOKEN_BUDGET, MAX_SUBTASKS, StoredCitations, SubagentType, SubtaskPlan, effective_erp_ai_enabled,
    list_visible_cases_for_picker, proposals, run_has_inaccessible_case,
};
use crate::services::connectors::ConnectorTransport;
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};

use super::secure_upload::{self, SecureFile, SecureMultipartRequest};

const BASE_PATH: &str = "/erp/juridico/agentes";
pub const MAX_ATTACHMENTS_PER_RUN: usize = 5;
pub const MAX_INLINE_REQUEST_RAW_BYTES: usize = 15 * 1024 * 1024;

pub async fn index(Authenticated(user): Authenticated<User>, gemini: Section<Gemini>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::view_any, ctx.firm.id).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let sessions = AgentSession::query()
        .filter(AgentSession::firm_id.eq(ctx.firm.id) & AgentSession::user_id.eq(user.id))
        .order_by(AgentSession::updated_at.desc())
        .limit(50)
        .get()
        .await?;

    let session_items: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title_encrypted.as_str(),
                "legal_case_id": s.legal_case_id,
                "created_at": s.created_at.to_string(),
                "updated_at": s.updated_at.to_string(),
            })
        })
        .collect();

    let cases = list_visible_cases_for_picker(&user, ctx.firm.id).await?;
    let can_audit = FirmUser::user_has_permission(user.id, ctx.firm.id, AUDIT_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);
    let audit_sessions: Vec<Value> = if can_audit {
        AgentSession::query()
            .filter(AgentSession::firm_id.eq(ctx.firm.id))
            .order_by(AgentSession::updated_at.desc())
            .limit(30)
            .get()
            .await?
            .into_iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "user_id": s.user_id,
                    "legal_case_id": s.legal_case_id,
                    "updated_at": s.updated_at.to_string(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "Erp/Law/Assistente",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            sessions => session_items,
            cases => cases,
            can_audit => can_audit,
            audit_sessions => audit_sessions,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    gemini: Section<Gemini>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::create, ctx.firm.id).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "prompt",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let firm_id = ctx.firm.id;
    let (session_id, run_id) = Box::pin(prepare_and_create_session(&user, &ctx.firm, request)).await?;
    drop(ctx);

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{session_id}")))
}

#[inline(never)]
async fn prepare_and_create_session(
    user: &User,
    firm: &crate::models::Firm,
    request: SecureMultipartRequest,
) -> laravel::Result<(i64, i64)> {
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
        "Descreva a tarefa ou pergunta para o Assistente.",
    )?;
    let routing_mode = parse_routing_mode(upload.fields.get("routing_mode").map(String::as_str))?;
    Box::pin(ensure_new_run_allowed(
        firm,
        prompt.len(),
        !upload.files.is_empty(),
        routing_mode,
    ))
    .await?;
    let legal_case_id = parse_optional_case_id(upload.fields.get("legal_case_id").map(String::as_str))?;

    let linked_case = if let Some(case_id) = legal_case_id {
        if !LegalCasePolicy::view_any(user, firm_id).await {
            return Err(laravel::abort(404));
        }
        let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if !LegalCasePolicy::view(user, &legal_case).await {
            return Err(laravel::abort(404));
        }
        Some(legal_case)
    } else {
        None
    };

    validate_attachments_for_case(&upload.files, linked_case.as_ref())?;

    let title_preview: String = prompt.chars().take(80).collect();
    let prepared_docs = Box::pin(prepare_run_attachments(firm_id, upload.files)).await?;

    let tx_result = db::transaction(async |tx| {
        let session = create!(AgentSession {
            firm_id: firm_id,
            user_id: user.id,
            legal_case_id: legal_case_id,
            title_encrypted: title_preview,
        })
        .await?;

        let run = create!(AgentRun {
            firm_id: firm_id,
            session_id: session.id,
            user_id: user.id,
            legal_case_id: legal_case_id,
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
            legal_case_id,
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

        Ok((session.id, run.id, doc_ids))
    })
    .await;

    let (session_id, run_id, doc_ids) = match tx_result {
        Ok(ids) => ids,
        Err(err) => {
            cleanup_prepared_objects(&prepared_docs).await;
            return Err(err);
        }
    };

    for doc_id in doc_ids {
        Box::pin(vault::dispatch_rag_index(firm_id, doc_id)).await;
    }

    Ok((session_id, run_id))
}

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
async fn prepare_and_create_followup_run(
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

#[laravel::input]
#[serde(deny_unknown_fields)]
struct PlanSubtaskInput {
    agent_type: String,
    objective: String,
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct UpdatePlanInput {
    plan_revision: Option<i64>,
    subtasks: Vec<PlanSubtaskInput>,
}

impl ValidatesRequest for UpdatePlanInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct PlanDecisionInput {
    plan_revision: Option<i64>,
}

impl ValidatesRequest for PlanDecisionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

pub async fn update_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(update_plan_inner(user, session_id, run_id, request)).await
}

async fn update_plan_inner(user: User, session_id: i64, run_id: i64, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let input: UpdatePlanInput = request.validate().await?;
    if input.subtasks.is_empty() || input.subtasks.len() > MAX_SUBTASKS {
        return Err(invalid_field("plan", "O plano deve conter entre 1 e 4 subtarefas."));
    }

    let mut validated_plan = Vec::with_capacity(input.subtasks.len());
    for item in input.subtasks {
        let Some(agent_type) = SubagentType::from_str_name(&item.agent_type) else {
            return Err(invalid_field("plan", "Tipo de agente inválido no plano."));
        };
        let objective = item.objective.trim().to_string();
        if objective.is_empty() || objective.len() > 2000 {
            return Err(invalid_field(
                "plan",
                "Cada subtarefa deve ter um objetivo entre 1 e 2000 caracteres.",
            ));
        }
        validated_plan.push(SubtaskPlan { agent_type, objective });
    }
    let after_json = serde_json::to_string(&validated_plan).map_err(|_| laravel::abort(500))?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field(
                "plan",
                "Apenas planos aguardando aprovação podem ser editados.",
            ));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "O plano foi alterado em outra aba. Recarregue a página antes de salvar.",
            ));
        }

        let before_json = run.plan_json_encrypted.as_deref().map(|s| s.to_string());
        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "edited".to_string(),
            before_plan_encrypted: before_json,
            after_plan_encrypted: after_json.clone(),
            created_at: now,
        })
        .await?;

        update!(run {
            plan_json_encrypted: Some(after_json),
            plan_revision: next_revision,
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano atualizado."))
}

pub async fn approve_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    gemini: Section<Gemini>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(approve_plan_inner(user, session_id, run_id, gemini, request)).await
}

async fn approve_plan_inner(
    user: User,
    session_id: i64,
    run_id: i64,
    gemini: Section<Gemini>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "plan",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let input: PlanDecisionInput = request.validate().await?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field("plan", "Este plano não está mais aguardando aprovação."));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "Este plano já foi alterado ou aprovado em outra aba. Recarregue a página.",
            ));
        }

        let plan_json = run
            .plan_json_encrypted
            .as_deref()
            .map(|s| s.to_string())
            .ok_or_else(|| invalid_field("plan", "Plano ausente para execução."))?;
        let parsed = serde_json::from_str::<Vec<SubtaskPlan>>(&plan_json)
            .map_err(|_| invalid_field("plan", "Plano inválido para execução."))?;
        if parsed.is_empty() || parsed.len() > MAX_SUBTASKS {
            return Err(invalid_field("plan", "O plano deve conter entre 1 e 4 subtarefas."));
        }

        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "approved".to_string(),
            before_plan_encrypted: Some(plan_json.clone()),
            after_plan_encrypted: plan_json,
            created_at: now,
        })
        .await?;

        update!(run {
            status: RUN_STATUS_QUEUED.to_string(),
            plan_revision: next_revision,
            plan_approved_by_id: Some(user_id),
            plan_approved_at: Some(now),
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await?;

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano aprovado e enviado para execução."))
}

pub async fn cancel_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let input: PlanDecisionInput = request.validate().await?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field("plan", "Este plano não está mais aguardando aprovação."));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "Este plano já foi alterado em outra aba. Recarregue a página.",
            ));
        }

        let plan_json = run
            .plan_json_encrypted
            .as_deref()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "[]".to_string());
        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "cancelled".to_string(),
            before_plan_encrypted: Some(plan_json.clone()),
            after_plan_encrypted: plan_json,
            created_at: now,
        })
        .await?;

        update!(run {
            status: RUN_STATUS_CANCELLED.to_string(),
            plan_revision: next_revision,
            plan_cancelled_by_id: Some(user_id),
            plan_cancelled_at: Some(now),
            finished_at: Some(now),
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano cancelado."))
}

pub async fn approve_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
    connector_transport: Inject<dyn ConnectorTransport>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let proposal = AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(ctx.firm.id)
                & AgentProposal::session_id.eq(session.id)
                & AgentProposal::id.eq(proposal_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    Box::pin(proposals::approve_proposal_with_connector(
        &user,
        ctx.firm.id,
        proposal.id,
        Some(connector_transport.into()),
    ))
    .await?;
    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Proposta aprovada e executada."))
}

pub async fn reject_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let proposal = AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(ctx.firm.id)
                & AgentProposal::session_id.eq(session.id)
                & AgentProposal::id.eq(proposal_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    proposals::reject_proposal(&user, ctx.firm.id, proposal.id).await?;
    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Proposta rejeitada."))
}

fn parse_routing_mode(raw: Option<&str>) -> laravel::Result<UserRoutingMode> {
    let value = raw.unwrap_or("automatico");
    UserRoutingMode::from_str_name(value).ok_or_else(|| invalid_field("routing_mode", "Modo de roteamento inválido."))
}

async fn ensure_new_run_allowed(
    firm: &crate::models::Firm,
    estimated_input_chars: usize,
    has_attachments: bool,
    routing_mode: UserRoutingMode,
) -> laravel::Result<()> {
    let firm_settings = FirmRoutingSettings::from_firm(firm);
    let usage = FirmMonthlyUsage::load(firm.id).await?;
    let is_read_only = firm
        .public_site_identity
        .as_ref()
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only);
    if let Err(blocked) = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            estimated_input_chars,
            has_attachments,
            user_mode: Some(routing_mode),
            is_read_only,
            ..Default::default()
        },
        &firm_settings,
        &usage,
    ) {
        return Err(invalid_field("prompt", blocked.pt_br_message()));
    }
    Ok(())
}

fn validate_prompt(raw: &str, required_msg: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid_field("prompt", required_msg));
    }
    let len = trimmed.chars().count();
    if len < 3 {
        return Err(invalid_field("prompt", "Escreva pelo menos 3 caracteres."));
    }
    if len > 4000 {
        return Err(invalid_field("prompt", "Use no máximo 4000 caracteres."));
    }
    Ok(trimmed.to_string())
}

fn parse_optional_case_id(raw: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    val.parse::<i64>()
        .map(Some)
        .map_err(|_| invalid_field("legal_case_id", "Processo inválido."))
}

fn validate_attachments_for_case(files: &[SecureFile], linked_case: Option<&LegalCase>) -> laravel::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    if linked_case.is_some_and(|c| c.is_sealed) {
        return Err(invalid_field(
            "attachments",
            "Arquivos vinculados a processos em segredo de justiça não podem ser enviados ao Assistente de IA.",
        ));
    }
    for file in files {
        if vault::sniff_multimodal_mime(&file.bytes, file.content_type.as_deref()).is_none() {
            return Err(invalid_field(
                "attachments",
                "Formato de arquivo não suportado. Envie PDF, imagem (JPEG, PNG, WebP, HEIC) ou áudio (MP3, WAV, M4A, OGG, WebM).",
            ));
        }
    }
    Ok(())
}

#[inline(never)]
async fn prepare_run_attachments(
    firm_id: i64,
    files: Vec<SecureFile>,
) -> laravel::Result<Vec<vault::PreparedDocument>> {
    let mut prepared = Vec::with_capacity(files.len());
    for file in files {
        match vault::prepare_attachment_bytes(firm_id, "Anexo do Assistente", file.bytes, file.content_type.as_deref())
            .await
        {
            Ok(doc) => prepared.push(doc),
            Err(err) => {
                cleanup_prepared_objects(&prepared).await;
                return Err(err);
            }
        }
    }
    Ok(prepared)
}

async fn cleanup_prepared_objects(prepared: &[vault::PreparedDocument]) {
    if let Ok(disk) = storage::disk(VAULT_DISK) {
        for doc in prepared {
            let _ = disk.delete(&doc.storage_path).await;
        }
    }
}

#[inline(never)]
async fn insert_run_attachments(
    tx: &mut db::AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    run_id: i64,
    legal_case_id: Option<i64>,
    prepared_docs: &[vault::PreparedDocument],
) -> laravel::Result<Vec<i64>> {
    let mut doc_ids = Vec::with_capacity(prepared_docs.len());
    let doc_input = NewDocument {
        title: "Anexo do Assistente",
        kind: "other",
        legal_case_id,
        contact_id: None,
        uploaded_by_id: Some(user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    for prepared in prepared_docs {
        let doc_id = vault::insert_prepared(tx, prepared, &doc_input, None).await?;
        create!(AgentRunAttachment {
            firm_id,
            session_id,
            run_id,
            vault_document_id: doc_id,
            mime_type: prepared.mime_type.clone(),
            size_bytes: prepared.size_bytes,
        })
        .await?;
        doc_ids.push(doc_id);
    }
    Ok(doc_ids)
}

async fn dispatch_run_or_mark_failed(firm_id: i64, user_id: i64, run_id: i64) -> laravel::Result<()> {
    if let Err(err) = Box::pin(
        dispatch(RunAgentSession {
            firm_id,
            user_id,
            run_id,
        })
        .into_future(),
    )
    .await
    {
        let now = laravel::now().timestamp();
        let _ = db::query!(
            "UPDATE agent_runs
             SET status = 'failed', error_code = 'dispatch_failed', finished_at = {now}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id = {run_id} AND status = 'queued'"
        )
        .update()
        .await;
        return Err(err);
    }
    Ok(())
}

fn invalid_field(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
