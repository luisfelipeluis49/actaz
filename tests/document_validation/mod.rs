use crate::common::agents::app_with_gemini;
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    AgentRun, AgentSession, AgentSubtask, Contact, DocumentRequirement, Firm, FirmUser, LegalCase, Profile, User,
    VaultDocument,
};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::tools::execute_tool;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
    ToolCall,
};
use app::services::vault::{NewDocument, store_bytes};
use laravel::crypt;
use laravel::model::create;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Mutex;

mod findings;
mod lifecycle;
mod redirects;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    #[allow(dead_code)]
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move { next.unwrap_or_else(|| Ok(default_completion())) })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn default_completion() -> AgentCompletion {
    AgentCompletion {
        content: json!({
            "detected_kind": "comprovante_residencia",
            "legibility": "ok",
            "detected_issue_date": "2026-11-20",
            "detected_expiry_date": null,
            "holder_name_matches": "match",
            "completeness": "complete",
            "confidence": "high",
            "issues": [],
            "summary": "Comprovante de residência legível e compatível."
        })
        .to_string(),
        provider: "fake".to_string(),
        model: "fake-fast-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(120),
            output_tokens: Some(45),
            thought_tokens: None,
            total_tokens: Some(165),
        }),
        request_id: Some("req-doc-val-1".to_string()),
        continuation: None,
    }
}

fn minimal_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj<</Type/Catalog>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec()
}

/// Stores the standard test PDF as a case document uploaded by `admin_id`.
async fn store_case_pdf(
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    admin_id: i64,
    title: &str,
) -> laravel::Result<VaultDocument> {
    store_bytes(
        firm_id,
        NewDocument {
            title,
            kind: "other",
            legal_case_id: Some(case_id),
            contact_id: Some(contact_id),
            uploaded_by_id: Some(admin_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await
}

/// Creates a pending requirement with no document, reviewer, or notes.
async fn seed_requirement(
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    admin_id: i64,
    label: &str,
    expected_kind: &str,
    max_age_days: Option<i32>,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: case_id,
        contact_id: contact_id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string(label)?,
        expected_kind: expected_kind.to_string(),
        max_age_days: max_age_days,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_id),
    })
    .await
}

async fn call_documentos_exigidos(
    user: &User,
    firm_id: i64,
    case_id: i64,
    provider: &dyn LlmProvider,
) -> laravel::Result<app::services::agent_runtime::tools::ToolExecutionOutput> {
    let (run_id, subtask_id) = seed_documentos_run(user, firm_id, case_id).await?;
    execute_tool(
        user,
        firm_id,
        run_id,
        subtask_id,
        SubagentType::Documentos,
        Some(case_id),
        provider,
        "fake-embedding-v1",
        &ToolCall {
            id: "doc-req-1".to_string(),
            name: "documentos_exigidos".to_string(),
            arguments: json!({ "legal_case_id": case_id }),
        },
    )
    .await
}

/// Seeds a running documentos agent session, run, and subtask; returns the run and subtask ids.
async fn seed_documentos_run(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<(i64, i64)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user.id,
        legal_case_id: Some(case_id),
        title_encrypted: crypt::encrypt_string("Sessão")?,
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: Some(case_id),
        status: "running".to_string(),
        prompt_encrypted: crypt::encrypt_string("Documentos")?,
        plan_json_encrypted: None::<crypt::Encrypted<String>>,
        answer_encrypted: None::<crypt::Encrypted<String>>,
        citations_json_encrypted: None::<crypt::Encrypted<String>>,
        error_code: None::<String>,
        token_budget: 10_000,
        tokens_used: 0,
        started_at: None::<laravel::time::Timestamp>,
        finished_at: None::<laravel::time::Timestamp>,
    })
    .await?;
    let subtask_id = seed_running_subtask(firm_id, run.id).await?;
    Ok((run.id, subtask_id))
}

async fn seed_running_subtask(firm_id: i64, run_id: i64) -> laravel::Result<i64> {
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run_id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: crypt::encrypt_string("Listar exigências")?,
        output_encrypted: None::<crypt::Encrypted<String>>,
        error_message: None::<String>,
        steps_used: 0,
        tokens_used: 0,
        started_at: None::<laravel::time::Timestamp>,
        finished_at: None::<laravel::time::Timestamp>,
    })
    .await?;
    Ok(subtask.id)
}

async fn setup_fixture(enable_ai: bool) -> laravel::Result<(Firm, User, User, Firm, User, Contact, LegalCase)> {
    let mut firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    if enable_ai {
        enable_document_ai(&mut firm_a, &admin_a).await?;
    }

    let (firm_b, admin_b) = seed_firm_b().await?;

    let (contact, legal_case) = seed_contact_and_case(firm_a.id).await?;

    Ok((firm_a, admin_a, collaborator, firm_b, admin_b, contact, legal_case))
}

/// The contact (with email and phone, which must never reach the provider) and their case.
async fn seed_contact_and_case(firm_id: i64) -> laravel::Result<(Contact, LegalCase)> {
    let contact = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Maria Clara Oliveira",
        email: Some("maria@cliente.com.br".to_string()),
        phone: Some("11999990000".to_string()),
    })
    .await?;

    let legal_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        contact_id: Some(contact.id),
        title: "Ação de Cobrança",
        case_number: Some("1000222-33.2026.8.26.0100".to_string()),
    })
    .await?;
    Ok((contact, legal_case))
}

/// Turns on the document-validation AI gate for the firm (transfer mechanism, opt-in, confirmation).
async fn enable_document_ai(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    laravel::model::update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// Second firm with its own administrator, used by cross-firm isolation checks.
async fn seed_firm_b() -> laravel::Result<(Firm, User)> {
    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    let admin_b = create!(User::factory() {
        email: "admin-b@escritoriob.com.br",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok((firm_b, admin_b))
}
