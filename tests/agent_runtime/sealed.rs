use super::{app_with_gemini, completion, enable_erp_ai, setup_firm_and_admin};
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::{
    AgentMessageRecord, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, CaseFeeAgreement,
    CourtCredential, FirmUser, LegalCase, Permission, ProfilePermission, Publication, User,
};
use app::services::agent_runtime::{RuntimeLlmOverride, SEALED_PLACEHOLDER};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, ToolCall,
};
use app::services::vault::{NewDocument, store_bytes};
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;
use std::sync::{Arc, Mutex};

const SECRET_TITLE: &str = "SIGILO_ULTRA_SECRETO_XYZ";
const SECRET_CNJ: &str = "0009999-88.2026.8.26.0100";
const FORBIDDEN_SECRETS: [&str; 10] = [
    SECRET_TITLE,
    SECRET_CNJ,
    "PARTE_CONTRARIA_SECRETA_ABC",
    "LOGIN_TRIBUNAL_SECRETO",
    "ASSUNTO_SECRETO",
    "DESCRICAO_SECRETA",
    "PUBLICACAO_SIGILOSA_SECRETA",
    "PRAZO_SIGILOSO_SECRETO",
    "987654",
    "DOCUMENTO_SIGILOSO_SECRETO",
];

/// Specialist system-prompt marker, request id and the (call id, tool name) pairs of its first turn.
type ToolStep = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

const SEALED_TOOL_STEPS: [ToolStep; 4] = [
    (
        "especializado em Processos",
        "s-proc-1",
        &[("tc-sum", "get_case_summary"), ("tc-pub", "list_case_publications")],
    ),
    (
        "especializado em Prazos",
        "s-prazos-1",
        &[("tc-dl", "list_case_deadlines")],
    ),
    (
        "especializado Financeiro",
        "s-fin-1",
        &[("tc-fin", "get_case_financial_summary")],
    ),
    (
        "especializado em Documentos",
        "s-doc-1",
        &[("tc-doc", "list_case_documents")],
    ),
];

struct SealedAllToolsProvider {
    plan_json: String,
    case_id: i64,
    captured: Mutex<Vec<CompletionRequest>>,
}

impl SealedAllToolsProvider {
    fn reply(&self, sys: &str, tool_count: usize) -> Result<AgentCompletion, LlmError> {
        let case_id = self.case_id;
        if sys.contains("orquestrador") {
            return completion(&self.plan_json, vec![], 20, "s-orch");
        }
        if tool_count == 0 {
            for (marker, request_id, calls) in SEALED_TOOL_STEPS {
                if sys.contains(marker) {
                    let calls = calls
                        .iter()
                        .map(|(id, name)| case_tool_call(id, name, case_id))
                        .collect();
                    return completion("", calls, 20, request_id);
                }
            }
        }
        if sys.contains("especializado") {
            return completion(SEALED_PLACEHOLDER, vec![], 20, "s-sub-done");
        }
        completion(
            &format!("{SEALED_PLACEHOLDER} [processo:{case_id}]"),
            vec![],
            20,
            "s-synth",
        )
    }
}

fn case_tool_call(id: &str, name: &str, case_id: i64) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments: json!({ "legal_case_id": case_id }),
    }
}

impl LlmProvider for SealedAllToolsProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured.lock().unwrap().push(request.clone());
        let sys = request
            .turns
            .iter()
            .find_map(|t| match t {
                AgentTurn::Message(m) if m.role == MessageRole::System => Some(m.content.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let tool_count = request
            .turns
            .iter()
            .filter(|t| matches!(t, AgentTurn::ToolResult { .. }))
            .count();
        let res = self.reply(sys, tool_count);
        Box::pin(async move { res })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

async fn create_sealed_case(firm_id: i64) -> laravel::Result<LegalCase> {
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Temp".to_string(),
    })
    .await?;
    sealed_case
        .write_text(
            app::models::legal_case::CaseText {
                title: SECRET_TITLE.to_string(),
                case_number: Some(SECRET_CNJ.to_string()),
                subject: Some("ASSUNTO_SECRETO".to_string()),
                opposing_party: Some("PARTE_CONTRARIA_SECRETA_ABC".to_string()),
                description: Some("DESCRICAO_SECRETA".to_string()),
            },
            true,
        )
        .await?;
    Ok(sealed_case)
}

/// Attaches a credential, publication and deadline to the sealed case.
async fn attach_case_records(firm_id: i64, admin_id: i64, sealed_case: &LegalCase) -> laravel::Result<()> {
    create!(CourtCredential {
        firm_id: firm_id,
        legal_case_id: Some(sealed_case.id),
        court_ref: Some("8.26".to_string()),
        portal_name: "e-SAJ TJSP".to_string(),
        login: "LOGIN_TRIBUNAL_SECRETO".to_string(),
        password: "SENHA_SECRETA".to_string(),
    })
    .await?;
    create!(Publication::factory() {
        firm_id: firm_id,
        legal_case_id: Some(sealed_case.id),
        raw_text: "PUBLICACAO_SIGILOSA_SECRETA".to_string(),
        case_number: Some(SECRET_CNJ.to_string()),
    })
    .await?;
    Box::pin(create_deadline_for_case_by(
        sealed_case,
        Some(admin_id),
        NewDeadline {
            title: "PRAZO_SIGILOSO_SECRETO".to_string(),
            assignee_id: Some(admin_id),
            request: sealed_deadline_request(),
        },
    ))
    .await?;
    Ok(())
}

fn sealed_deadline_request() -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::Publication,
        trigger_date: civil::date(2026, 12, 1),
        length: 15,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::default(),
        soft_offset_days: 2,
        alternate_trigger: None,
    }
}

/// Attaches a fee agreement and a vault document to the sealed case.
async fn attach_financial_records(firm_id: i64, admin_id: i64, sealed_case: &LegalCase) -> laravel::Result<()> {
    let admin_membership = FirmUser::active_in_firm(admin_id, firm_id).await?.unwrap();
    create!(CaseFeeAgreement {
        firm_id: firm_id,
        legal_case_id: sealed_case.id,
        version: 1,
        fee_kind: "contratual_fixo".to_string(),
        amount_cents: Some(987_654),
        effective_on: civil::date(2026, 12, 1),
        created_by: admin_membership.id,
    })
    .await?;
    Box::pin(store_bytes(
        firm_id,
        NewDocument {
            title: "DOCUMENTO_SIGILOSO_SECRETO",
            kind: "contract",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n%secret\n".to_vec(),
    ))
    .await?;
    Ok(())
}

fn sealed_plan_json() -> String {
    json!({
        "subtasks": [
            { "agent_type": "processo", "objective": "Consultar processo e publicações" },
            { "agent_type": "prazos", "objective": "Consultar prazos" },
            { "agent_type": "financeiro", "objective": "Consultar financeiro" },
            { "agent_type": "documentos", "objective": "Consultar documentos" }
        ]
    })
    .to_string()
}

fn assert_secret_free(text: &str, location: &str) {
    for secret in FORBIDDEN_SECRETS {
        assert!(!text.contains(secret), "sealed secret {secret} leaked into {location}");
    }
}

/// Decrypts stored agent_runs, agent_messages and agent_tool_calls and verifies zero leakage.
async fn assert_stored_agent_rows_secret_free() -> laravel::Result<()> {
    for r in &AgentRun::query().get().await? {
        assert_secret_free(
            r.answer_encrypted.as_ref().map(|e| e.as_str()).unwrap_or(""),
            "agent_runs",
        );
    }
    for m in &AgentMessageRecord::query().get().await? {
        assert_secret_free(m.content_encrypted.as_str(), "agent_messages");
    }
    let tool_calls = AgentToolCall::query().get().await?;
    assert_eq!(tool_calls.len(), 5);
    for tc in &tool_calls {
        assert_eq!(tc.outcome, "sealed_placeholder");
        assert_secret_free(
            tc.result_encrypted.as_ref().map(|e| e.as_str()).unwrap_or(""),
            "agent_tool_calls",
        );
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn sealed_case_never_leaks_to_provider_requests(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let sealed_case = create_sealed_case(firm.id).await?;
    attach_case_records(firm.id, admin.id, &sealed_case).await?;
    attach_financial_records(firm.id, admin.id, &sealed_case).await?;

    let scripted = Arc::new(SealedAllToolsProvider {
        plan_json: sealed_plan_json(),
        case_id: sealed_case.id,
        captured: Mutex::new(Vec::new()),
    });
    app.swap(RuntimeLlmOverride(Some(scripted.clone())));

    Box::pin(
        app.post("/erp/juridico/agentes")
            .json(json!({
                "prompt": "Qual o resumo do processo?",
                "legal_case_id": sealed_case.id
            }))
            .acting_as(&admin)
            .into_future(),
    )
    .await
    .assert_redirect();

    let requests = scripted.captured.lock().unwrap().clone();
    assert!(!requests.is_empty());
    let serialized = serde_json::to_string(&requests).unwrap();
    assert_secret_free(&serialized, "provider request!");
    assert!(serialized.contains(SEALED_PLACEHOLDER));

    assert_stored_agent_rows_secret_free().await
}

async fn grant_agent_use(firm_id: i64, lawyer: &User) -> laravel::Result<()> {
    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let lawyer_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(lawyer.id))
        .first()
        .await?
        .expect("lawyer membership");
    create!(ProfilePermission {
        profile_id: lawyer_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;
    Ok(())
}

async fn seed_subtask_and_proposal(
    firm_id: i64,
    case_id: i64,
    session: &AgentSession,
    run: &AgentRun,
) -> laravel::Result<()> {
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo sensível do caso".to_string(),
        output_encrypted: Some("Saída sensível da subtarefa".to_string()),
        steps_used: 1,
        tokens_used: 20,
    })
    .await?;
    create!(AgentProposal {
        firm_id: firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: Some(case_id),
        agent_type: "processo".to_string(),
        kind: "create_task".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Título secreto da proposta".to_string(),
        payload_encrypted: r#"{"title":"Dados secretos da proposta"}"#.to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

async fn seed_agent_session_for_case(
    firm_id: i64,
    lawyer: &User,
) -> laravel::Result<(LegalCase, AgentSession, AgentRun)> {
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Caso com acesso revogado".to_string(),
        status: "active".to_string(),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: lawyer.id,
        legal_case_id: Some(case.id),
        title_encrypted: "Sessão do advogado".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: lawyer.id,
        legal_case_id: Some(case.id),
        status: "completed".to_string(),
        prompt_encrypted: "Analisar processo".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Objetivo sensível do caso"}]).to_string(),
        ),
        answer_encrypted: Some("Resposta sensível sobre o processo".to_string()),
        token_budget: 10_000,
        tokens_used: 40,
    })
    .await?;
    seed_subtask_and_proposal(firm_id, case.id, &session, &run).await?;
    Ok((case, session, run))
}

fn assert_session_body_redacted(body: &str) {
    assert!(body.contains("Conteúdo oculto por restrição de acesso ao processo."));
    assert!(!body.contains("Resposta sensível sobre o processo"));
    assert!(!body.contains("Objetivo sensível do caso"));
    assert!(!body.contains("Saída sensível da subtarefa"));
    assert!(!body.contains("Dados secretos da proposta"));
}

async fn assert_audit_json_redacted(app: &Application, lawyer: &User, session: &AgentSession, run: &AgentRun) {
    let audit_json_text = app
        .get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
            session.id, run.id
        ))
        .acting_as(lawyer)
        .await
        .assert_status(200)
        .text();
    let audit_json: serde_json::Value = serde_json::from_str(&audit_json_text).unwrap();
    assert!(audit_json.get("prompt").is_none());
    assert!(audit_json.get("answer").is_none());
    assert_eq!(audit_json["plan"][0]["objective"], serde_json::Value::Null);
    assert!(!audit_json_text.contains("Objetivo sensível do caso"));
}

async fn assert_audit_exports_redacted(app: &Application, lawyer: &User, session: &AgentSession, run: &AgentRun) {
    // Owner who lost case access also gets redacted audit HTML, JSON, and CSV exports (A8 audit parity).
    let audit_html = app
        .get(format!("/erp/juridico/agentes/{}/auditoria", session.id))
        .acting_as(lawyer)
        .await
        .assert_status(200)
        .text();
    assert!(!audit_html.contains("Analisar processo"));
    assert!(!audit_html.contains("Resposta sensível sobre o processo"));
    assert!(!audit_html.contains("Objetivo sensível do caso"));
    assert!(!audit_html.contains("Título secreto da proposta"));
    assert!(!audit_html.contains("Dados secretos da proposta"));
    assert_audit_json_redacted(app, lawyer, session, run).await;
    let audit_csv = app
        .get(format!(
            "/erp/juridico/agentes/{}/runs/{}/auditoria.csv",
            session.id, run.id
        ))
        .acting_as(lawyer)
        .await
        .assert_status(200)
        .text();
    assert!(!audit_csv.contains("Resposta sensível sobre o processo"));
    assert!(!audit_csv.contains("Objetivo sensível do caso"));
    assert!(!audit_csv.contains("Dados secretos da proposta"));
}

#[laravel::test(app = app_with_gemini)]
async fn session_show_redacts_run_when_case_access_is_revoked_or_sealed(app: Application) -> laravel::Result<()> {
    let (firm, _admin, _) = setup_firm_and_admin().await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");

    grant_agent_use(firm.id, &lawyer).await?;
    let (mut case, session, run) = seed_agent_session_for_case(firm.id, &lawyer).await?;

    // Seal the case (or revoke access) -> session show must redact answer, subtask output, plan objective, and proposal payload.
    case.write_text(
        app::models::legal_case::CaseText {
            title: "Caso selado".to_string(),
            case_number: None,
            description: Some("Sigilo".to_string()),
            subject: None,
            opposing_party: None,
        },
        true,
    )
    .await?;

    let body = app
        .get(format!("/erp/juridico/agentes/{}", session.id))
        .acting_as(&lawyer)
        .await
        .assert_status(200)
        .text();
    assert_session_body_redacted(&body);

    assert_audit_exports_redacted(&app, &lawyer, &session, &run).await;
    Ok(())
}
