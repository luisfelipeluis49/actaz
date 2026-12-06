//! Assistente de IA no ERP (#52, ADR 0048).

use std::future::IntoFuture;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue::dispatch;
use laravel::validation::{InvalidInput, Rule, Rules, ValidatesRequest};
use serde_json::{Value, json};

use crate::config::services::Gemini;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::jobs::RunAgentSession;
use crate::models::agent_runtime::{AUDIT_AGENTS_PERMISSION, RUN_STATUS_QUEUED};
use crate::models::{
    AgentMessageRecord, AgentRun, AgentSession, AgentSessionPolicy, AgentSubtask, FirmUser, LegalCase, LegalCasePolicy,
    User,
};
use crate::services::agent_runtime::{
    DEFAULT_TOKEN_BUDGET, StoredCitations, SubagentType, effective_erp_ai_enabled, list_visible_cases_for_picker,
};

const BASE_PATH: &str = "/erp/juridico/agentes";

#[laravel::input]
#[serde(deny_unknown_fields)]
struct CreateSessionInput {
    prompt: String,
    legal_case_id: Option<i64>,
}

impl ValidatesRequest for CreateSessionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "prompt",
            [
                Rule::required().message("Descreva a tarefa ou pergunta para o Assistente."),
                Rule::min_length(3).message("Escreva pelo menos 3 caracteres."),
                Rule::max_length(4000).message("Use no máximo 4000 caracteres."),
            ],
        ))
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct RunPromptInput {
    prompt: String,
}

impl ValidatesRequest for RunPromptInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "prompt",
            [
                Rule::required().message("Descreva a próxima solicitação para o Assistente."),
                Rule::min_length(3).message("Escreva pelo menos 3 caracteres."),
                Rule::max_length(4000).message("Use no máximo 4000 caracteres."),
            ],
        ))
    }
}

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
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::create, ctx.firm.id).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "prompt",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let input: CreateSessionInput = request.validate().await?;
    let prompt = input.prompt.trim().to_string();
    if prompt.is_empty() {
        return Err(invalid_field(
            "prompt",
            "Descreva a tarefa ou pergunta para o Assistente.",
        ));
    }

    if let Some(case_id) = input.legal_case_id
        && (!LegalCasePolicy::view_any(&user, ctx.firm.id).await
            || !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?)
    {
        return Err(laravel::abort(404));
    }

    let title_preview: String = prompt.chars().take(80).collect();

    let session = create!(AgentSession {
        firm_id: ctx.firm.id,
        user_id: user.id,
        legal_case_id: input.legal_case_id,
        title_encrypted: title_preview,
    })
    .await?;

    let run = create!(AgentRun {
        firm_id: ctx.firm.id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: input.legal_case_id,
        status: RUN_STATUS_QUEUED.to_string(),
        prompt_encrypted: prompt.clone(),
        token_budget: DEFAULT_TOKEN_BUDGET as i64,
        tokens_used: 0,
    })
    .await?;

    create!(AgentMessageRecord {
        firm_id: ctx.firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: None,
        role: "user".to_string(),
        content_encrypted: prompt,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Box::pin(
        dispatch(RunAgentSession {
            firm_id: ctx.firm.id,
            user_id: user.id,
            run_id: run.id,
        })
        .into_future(),
    )
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)))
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

    let mut run_items = Vec::with_capacity(runs.len());
    for run in runs {
        let subtasks = AgentSubtask::query()
            .filter(AgentSubtask::firm_id.eq(ctx.firm.id) & AgentSubtask::run_id.eq(run.id))
            .order_by(AgentSubtask::id.asc())
            .get()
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
                    "objective": st.objective_encrypted.as_str(),
                    "output": st.output_encrypted.as_deref().map(String::as_str),
                    "error_message": st.error_message,
                    "steps_used": st.steps_used,
                    "tokens_used": st.tokens_used,
                })
            })
            .collect();

        let citations_data: StoredCitations = run
            .citations_json_encrypted
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();

        run_items.push(json!({
            "id": run.id,
            "status": run.status,
            "prompt": run.prompt_encrypted.as_str(),
            "answer": run.answer_encrypted.as_deref().map(String::as_str),
            "citations": citations_data.citations,
            "has_uncited_claims": citations_data.has_uncited_claims,
            "fabricated_citations": citations_data.fabricated_citations,
            "error_code": run.error_code,
            "tokens_used": run.tokens_used,
            "token_budget": run.token_budget,
            "created_at": run.created_at.to_string(),
            "finished_at": run.finished_at.map(|t| t.to_string()),
            "subtasks": subtask_items,
        }));
    }

    Ok(inertia::render(
        "Erp/Law/AssistenteSession",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            session => json!({
                "id": session.id,
                "title": session.title_encrypted.as_str(),
                "legal_case_id": session.legal_case_id,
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
    request: Request,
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

    let input: RunPromptInput = request.validate().await?;
    let prompt = input.prompt.trim().to_string();
    if prompt.is_empty() {
        return Err(invalid_field(
            "prompt",
            "Descreva a próxima solicitação para o Assistente.",
        ));
    }

    let run = create!(AgentRun {
        firm_id: ctx.firm.id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: session.legal_case_id,
        status: RUN_STATUS_QUEUED.to_string(),
        prompt_encrypted: prompt.clone(),
        token_budget: DEFAULT_TOKEN_BUDGET as i64,
        tokens_used: 0,
    })
    .await?;

    create!(AgentMessageRecord {
        firm_id: ctx.firm.id,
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

    Box::pin(
        dispatch(RunAgentSession {
            firm_id: ctx.firm.id,
            user_id: user.id,
            run_id: run.id,
        })
        .into_future(),
    )
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)))
}

fn invalid_field(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
