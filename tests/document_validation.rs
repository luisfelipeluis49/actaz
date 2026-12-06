use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    AgentRun, AgentSession, AgentSubtask, Contact, DocumentRequirement, DocumentValidationResult, Firm, FirmUser,
    LegalCase, Profile, User, VaultDocument,
};
use app::services::agent_runtime::{RuntimeLlmOverride, SEALED_PLACEHOLDER, SubagentType, tools::execute_tool};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, ContentPart, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    TokenUsage, ToolCall,
};
use app::services::document_validation::{self, ModelValidationOutput, evaluate_findings};
use app::services::vault::{NewDocument, store_bytes};
use app::services::{crm_retention, member_removal, retention};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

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
        Box::pin(async move {
            next.unwrap_or_else(|| {
                Ok(AgentCompletion {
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
                })
            })
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn minimal_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj<</Type/Catalog>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec()
}

async fn call_documentos_exigidos(
    user: &User,
    firm_id: i64,
    case_id: i64,
    provider: &dyn LlmProvider,
) -> laravel::Result<app::services::agent_runtime::tools::ToolExecutionOutput> {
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
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run.id,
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
    execute_tool(
        user,
        firm_id,
        run.id,
        subtask.id,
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

async fn setup_fixture(
    app: &Application,
    enable_ai: bool,
) -> laravel::Result<(Firm, User, User, Firm, User, Contact, LegalCase)> {
    app.seed(app::seeders::database).await;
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
        let mut identity = firm_a.public_site_identity.clone().unwrap_or_default();
        identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
        identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
        identity.erp_ai_enabled = true;
        identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
        identity.erp_ai_confirmed_by = Some(admin_a.id);
        laravel::model::update!(firm_a {
            public_site_identity: Some(identity)
        })
        .await?;
    }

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

    let contact = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Maria Clara Oliveira",
        email: Some("maria@cliente.com.br".to_string()),
        phone: Some("11999990000".to_string()),
    })
    .await?;

    let legal_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        contact_id: Some(contact.id),
        title: "Ação de Cobrança",
        case_number: Some("1000222-33.2026.8.26.0100".to_string()),
    })
    .await?;

    Ok((firm_a, admin_a, collaborator, firm_b, admin_b, contact, legal_case))
}

#[test]
fn deterministic_age_kind_and_indeterminado_evaluation() {
    let today: civil::Date = "2026-12-06".parse().unwrap();

    // 1. Within max_age_days -> ok
    let ok_output = ModelValidationOutput {
        detected_kind: "comprovante_residencia".to_string(),
        legibility: "ok".to_string(),
        detected_issue_date: Some("2026-10-01".to_string()),
        detected_expiry_date: None,
        holder_name_matches: "match".to_string(),
        completeness: "complete".to_string(),
        confidence: "high".to_string(),
        issues: vec![],
        summary: "OK".to_string(),
    };
    let eval = evaluate_findings("comprovante_residencia", Some(90), &ok_output, today);
    assert_eq!(eval.outcome, "ok");
    assert_eq!(eval.kind_matches, Some(true));
    assert_eq!(eval.age_days, Some(66));
    assert_eq!(eval.within_max_age, Some(true));

    // 2. Older than max_age_days -> requer_atencao
    let old_output = ModelValidationOutput {
        detected_issue_date: Some("2026-08-01".to_string()),
        ..ok_output.clone()
    };
    let eval_old = evaluate_findings("comprovante_residencia", Some(90), &old_output, today);
    assert_eq!(eval_old.outcome, "requer_atencao");
    assert_eq!(eval_old.age_days, Some(127));
    assert_eq!(eval_old.within_max_age, Some(false));

    // 3. Kind mismatch -> requer_atencao
    let mismatch_output = ModelValidationOutput {
        detected_kind: "cpf".to_string(),
        ..ok_output.clone()
    };
    let eval_mismatch = evaluate_findings("comprovante_residencia", Some(90), &mismatch_output, today);
    assert_eq!(eval_mismatch.outcome, "requer_atencao");
    assert_eq!(eval_mismatch.kind_matches, Some(false));

    // 4. Indeterminado -> never guessed, flagged for staff
    let indet_output = ModelValidationOutput {
        detected_kind: "indeterminado".to_string(),
        legibility: "indeterminado".to_string(),
        detected_issue_date: None,
        detected_expiry_date: None,
        holder_name_matches: "indeterminado".to_string(),
        completeness: "indeterminado".to_string(),
        confidence: "indeterminado".to_string(),
        issues: vec![],
        summary: "".to_string(),
    };
    let eval_indet = evaluate_findings("rg_cnh", Some(90), &indet_output, today);
    assert_eq!(eval_indet.outcome, "requer_atencao");
    assert_eq!(eval_indet.kind_matches, None);
    assert_eq!(eval_indet.within_max_age, None);
    assert!(!eval_indet.issues.is_empty());

    // 5. Future detected_issue_date is flagged even when max_age_days is None
    let future_output = ModelValidationOutput {
        detected_kind: "rg_cnh".to_string(),
        detected_issue_date: Some("2026-12-10".to_string()),
        ..ok_output.clone()
    };
    let eval_future = evaluate_findings("rg_cnh", None, &future_output, today);
    assert_eq!(eval_future.outcome, "requer_atencao");
    assert_eq!(eval_future.within_max_age, Some(false));
    assert!(
        eval_future
            .issues
            .iter()
            .any(|i| i.contains("Data de emissão posterior à data atual.")),
        "future issue date must be flagged even when max_age_days is None"
    );

    // 6. Issues count and lengths are bounded
    let many_issues_output = ModelValidationOutput {
        issues: (0..30)
            .map(|idx| format!("Problema #{idx}: {}", "x".repeat(400)))
            .collect(),
        summary: "s".repeat(1500),
        ..ok_output
    };
    let eval_bounded = evaluate_findings("comprovante_residencia", Some(90), &many_issues_output, today);
    assert!(eval_bounded.issues.len() <= 20);
    assert!(eval_bounded.issues.iter().all(|i| i.chars().count() <= 300));
    assert!(eval_bounded.summary.chars().count() <= 1000);
}

#[laravel::test]
async fn policy_and_cross_firm_isolation_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, collaborator, _firm_b, admin_b, contact, legal_case) = setup_fixture(&app, true).await?;

    // Collaborator without `documentos.validar` gets 403
    app.post(format!("/erp/juridico/processos/{}/documentos-exigidos", legal_case.id))
        .json(json!({
            "label": "RG",
            "expected_kind": "rg_cnh",
            "max_age_days": null,
            "contact_id": contact.id,
        }))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    // Admin A creates requirement
    app.post(format!("/erp/juridico/processos/{}/documentos-exigidos", legal_case.id))
        .json(json!({
            "label": "Comprovante de residência",
            "expected_kind": "comprovante_residencia",
            "max_age_days": 90,
            "contact_id": contact.id,
        }))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    let req = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_a.id) & DocumentRequirement::legal_case_id.eq(legal_case.id))
        .first()
        .await?
        .expect("created requirement");

    // Cross-firm Admin B gets 404 on every endpoint
    app.post(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/decisao",
        legal_case.id, req.id
    ))
    .json(json!({ "status": "validado" }))
    .acting_as(&admin_b)
    .await
    .assert_not_found();

    app.delete(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}",
        legal_case.id, req.id
    ))
    .acting_as(&admin_b)
    .await
    .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn ai_gate_off_uses_manual_validation_with_zero_provider_calls(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(&app, false).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Comprovante")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Comprovante",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Manual);
    assert!(
        provider.requests().is_empty(),
        "zero provider calls when AI gate is off"
    );

    let refreshed = DocumentRequirement::find_or_fail(req.id).await?;
    assert!(refreshed.manual_validation);
    assert_eq!(refreshed.status, "recebido");

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn sealed_case_never_sends_document_or_case_data_to_provider(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, mut legal_case) = setup_fixture(&app, true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let text = legal_case.text();
    legal_case.write_text(text, true).await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("RG sigiloso")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "RG",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Sealed);
    assert!(
        provider.requests().is_empty(),
        "sealed case must never reach LLM provider"
    );

    // Agent tool `documentos_exigidos` also returns SEALED_PLACEHOLDER
    let tool_out = call_documentos_exigidos(&admin_a, firm_a.id, legal_case.id, provider.as_ref()).await?;
    assert_eq!(tool_out.outcome, "sealed_placeholder");
    assert_eq!(tool_out.result["message"], SEALED_PLACEHOLDER);

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn validation_is_append_only_minimal_pii_and_staff_confirmed(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(&app, true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider.clone())));

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Comprovante de residência")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Conta de Luz",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let outcome = document_validation::validate(&admin_a, &mut req, &doc).await?;
    assert_eq!(outcome, document_validation::ValidateDispatchOutcome::Queued);

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let user_msg = format!("{:?}", requests[0].turns);
    assert!(user_msg.contains("Maria Clara Oliveira"), "contact name sent");
    assert!(!user_msg.contains("maria@cliente.com.br"), "email must not be sent");
    assert!(!user_msg.contains("11999990000"), "phone must not be sent");
    assert!(!user_msg.contains("1000222-33.2026.8.26.0100"), "CNJ must not be sent");
    assert!(matches!(
        requests[0].turns[1],
        app::services::agents::AgentTurn::Message(ref m) if m.parts.iter().any(|p| matches!(p, ContentPart::Document { .. }))
    ));

    // Status is `recebido` (never auto-validated)
    let refreshed = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(refreshed.status, "recebido");

    // Re-validation creates a second append-only result
    let mut req = refreshed;
    document_validation::validate(&admin_a, &mut req, &doc).await?;
    let results = DocumentValidationResult::query()
        .filter(DocumentValidationResult::firm_id.eq(firm_a.id) & DocumentValidationResult::requirement_id.eq(req.id))
        .order_by(DocumentValidationResult::id.asc())
        .get()
        .await?;
    assert_eq!(results.len(), 2);

    // Append-only trigger rejects plain UPDATE and DELETE
    let first_id = results[0].id;
    let upd_err = db::query!("UPDATE document_validation_results SET outcome = 'error' WHERE id = {first_id}")
        .update()
        .await;
    assert!(upd_err.is_err());
    let del_err = db::query!("DELETE FROM document_validation_results WHERE id = {first_id}")
        .delete()
        .await;
    assert!(del_err.is_err());

    // Staff confirms `validado`
    app.post(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/decisao",
        legal_case.id, req.id
    ))
    .json(json!({ "status": "validado", "notes": "Conferido pela equipe." }))
    .acting_as(&admin_a)
    .await
    .assert_redirect();

    let decided = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(decided.status, "validado");
    assert_eq!(decided.reviewed_by_id, Some(admin_a.id));
    assert!(decided.reviewed_at.is_some());

    // Agent tool `documentos_exigidos` exposes statuses and findings (no file bytes)
    let tool_out = call_documentos_exigidos(&admin_a, firm_a.id, legal_case.id, provider.as_ref()).await?;
    assert_eq!(tool_out.outcome, "ok");
    assert_eq!(tool_out.result["requirements"][0]["status"], "validado");

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn scrubs_on_sealing_erasure_contact_erasure_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collaborator, _firm_b, _admin_b, contact, mut legal_case) =
        setup_fixture(&app, true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider)));

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let departing_admin = create!(User::factory() {
        name: "Admin Removido".to_string(),
        email: "admin-removido-docval@example.com".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: departing_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Exigência sensível")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: Some(departing_admin.id),
        reviewed_at: Some(laravel::now()),
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do colaborador")?),
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    document_validation::validate(&departing_admin, &mut req, &doc).await?;

    // 1. Member removal scrubs the departed member's review notes, but preserves
    // validation findings (`document_validation_results`) because they belong to the case document.
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(departing_admin.id))
        .first()
        .await?
        .expect("membership");
    member_removal::remove(&membership).await?;
    let after_member = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(
        after_member.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    let after_member_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .first()
        .await?
        .expect("result");
    assert_ne!(
        after_member_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    assert_eq!(after_member_res.requested_by_id, Some(departing_admin.id));

    // 2. Case sealing scrubs labels and validation findings
    let text = legal_case.text();
    legal_case.write_text(text, true).await?;
    let after_seal = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_seal.label_encrypted.as_str(), "[sigiloso]");
    let seal_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .first()
        .await?
        .expect("result");
    assert_eq!(seal_res.summary_encrypted.as_ref().unwrap().as_str(), "[sigiloso]");
    assert!(seal_res.detected_issue_date.is_none());

    // 3. Key rotation runs cleanly
    app.command("sealed:rotate-keys").await.assert_successful();

    // 4. Case erasure scrubs results & requirements
    let past_closed: civil::Date = "2020-01-01".parse().unwrap();
    laravel::model::update!(legal_case {
        status: "closed".to_string(),
        closed_on: Some(past_closed),
    })
    .await?;
    let today: civil::Date = "2026-12-06".parse().unwrap();
    retention::purge_case(today, &legal_case).await?;
    let after_erase = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_erase.label_encrypted.as_str(), "[eliminado]");

    // 5. Contact erasure (lead) deletes linked requirements and validation results
    let lead = create!(Contact::factory() {
        firm_id: firm_a.id,
        contact_type: "lead",
        name: "Lead Apagado",
    })
    .await?;
    let lead_req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: lead.id,
        vault_document_id: Some(doc.id),
        label_encrypted: crypt::encrypt_string("RG do lead")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: true,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;
    create!(DocumentValidationResult {
        firm_id: firm_a.id,
        requirement_id: lead_req.id,
        vault_document_id: doc.id,
        requested_by_id: Some(admin_a.id),
        outcome: "manual".to_string(),
        detected_kind: "indeterminado".to_string(),
        kind_matches: None::<bool>,
        legibility: "indeterminado".to_string(),
        detected_issue_date: None::<civil::Date>,
        detected_expiry_date: None::<civil::Date>,
        age_days: None::<i32>,
        within_max_age: None::<bool>,
        holder_name_matches: "indeterminado".to_string(),
        completeness: "indeterminado".to_string(),
        confidence: "indeterminado".to_string(),
        issues_json_encrypted: crypt::encrypt_string("[\"Lead\"]")?,
        summary_encrypted: Some(crypt::encrypt_string("Resumo do lead")?),
        provider: None::<String>,
        model: None::<String>,
        finish_reason: None::<String>,
        input_tokens: None::<i64>,
        output_tokens: None::<i64>,
        thought_tokens: None::<i64>,
        total_tokens: None::<i64>,
        request_id: None::<String>,
    })
    .await?;
    assert!(crm_retention::request_erasure(firm_a.id, lead.id, admin_a.id).await?);
    assert!(
        DocumentRequirement::find(lead_req.id).await?.is_none(),
        "lead requirement must be deleted on lead erasure"
    );
    assert!(
        DocumentValidationResult::query()
            .filter(DocumentValidationResult::requirement_id.eq(lead_req.id))
            .first()
            .await?
            .is_none(),
        "lead validation result must be deleted on lead erasure"
    );

    // 6. Client contact erasure/anonymization scrubs requirements & results while keeping row
    let mut client_contact = contact;
    laravel::model::update!(client_contact {
        contact_type: "client".to_string(),
    })
    .await?;
    let client_contact_id = client_contact.id;
    db::query!("UPDATE contacts SET contract_mandate_ended_on = '2020-01-01' WHERE id = {client_contact_id}")
        .update()
        .await?;
    let client_req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: client_contact.id,
        vault_document_id: Some(doc.id),
        label_encrypted: crypt::encrypt_string("RG do cliente")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do cliente")?),
        created_by_id: Some(admin_a.id),
    })
    .await?;
    let client_res = create!(DocumentValidationResult {
        firm_id: firm_a.id,
        requirement_id: client_req.id,
        vault_document_id: doc.id,
        requested_by_id: Some(admin_a.id),
        outcome: "ok".to_string(),
        detected_kind: "rg_cnh".to_string(),
        kind_matches: Some(true),
        legibility: "ok".to_string(),
        detected_issue_date: Some("2026-01-10".parse::<civil::Date>().unwrap()),
        detected_expiry_date: None::<civil::Date>,
        age_days: Some(330),
        within_max_age: None::<bool>,
        holder_name_matches: "match".to_string(),
        completeness: "complete".to_string(),
        confidence: "high".to_string(),
        issues_json_encrypted: crypt::encrypt_string("[\"Dado pessoal\"]")?,
        summary_encrypted: Some(crypt::encrypt_string("Resumo pessoal")?),
        provider: Some("fake".to_string()),
        model: Some("fake-fast-v1".to_string()),
        finish_reason: Some("completed".to_string()),
        input_tokens: Some(10),
        output_tokens: Some(10),
        thought_tokens: None::<i64>,
        total_tokens: Some(20),
        request_id: Some("req-client".to_string()),
    })
    .await?;
    let future_sweep: civil::Date = "2035-01-01".parse().unwrap();
    assert!(crm_retention::sweep_firm(firm_a.id, future_sweep).await? >= 1);
    let scrubbed_client_req = DocumentRequirement::find_or_fail(client_req.id).await?;
    assert_eq!(scrubbed_client_req.label_encrypted.as_str(), "[eliminado]");
    assert_eq!(
        scrubbed_client_req.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    let scrubbed_client_res = DocumentValidationResult::find_or_fail(client_res.id).await?;
    assert_eq!(
        scrubbed_client_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    assert!(scrubbed_client_res.detected_issue_date.is_none());

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn never_stuck_in_em_validacao_stale_job_guard_and_bounded_output(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(&app, true).await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("CNH")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc_a = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc A",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let doc_b = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc B",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    // 1. Provider error never leaves requirement stuck in `em_validacao`
    let failing_provider = Arc::new(ScriptedProvider::new([Err(LlmError::Timeout)]));
    app.swap(RuntimeLlmOverride(Some(failing_provider.clone())));
    document_validation::validate(&admin_a, &mut req, &doc_a).await?;
    let after_err = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_err.status, "requer_atencao");

    // 2. Oversized model output (> 16 KiB) is rejected as error before parsing
    let oversized_provider = Arc::new(ScriptedProvider::new([Ok(AgentCompletion {
        content: "x".repeat(document_validation::MAX_MODEL_OUTPUT_BYTES + 100),
        provider: "fake".to_string(),
        model: "fake-fast-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: None,
        request_id: Some("req-oversized".to_string()),
        continuation: None,
    })]));
    app.swap(RuntimeLlmOverride(Some(oversized_provider)));
    let mut req = after_err;
    document_validation::validate(&admin_a, &mut req, &doc_a).await?;
    let after_oversized = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_oversized.status, "requer_atencao");
    let latest_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .order_by(DocumentValidationResult::id.desc())
        .first()
        .await?
        .expect("oversized error result");
    assert_eq!(latest_res.outcome, "error");

    // 3. Stale-job guard: attach A -> attach B -> finish A's late job -> requirement still points to B
    let mut req_for_a = after_oversized;
    laravel::model::update!(req_for_a {
        vault_document_id: Some(doc_a.id),
        status: "em_validacao".to_string(),
    })
    .await?;
    let mut req_b = DocumentRequirement::find_or_fail(req_for_a.id).await?;
    laravel::model::update!(req_b {
        vault_document_id: Some(doc_b.id),
        status: "recebido".to_string(),
    })
    .await?;
    let ok_provider = ScriptedProvider::default();
    let today: civil::Date = "2026-12-06".parse().unwrap();
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut req_for_a, &doc_a, today).await?;
    let still_b = DocumentRequirement::find_or_fail(req_b.id).await?;
    assert_eq!(still_b.vault_document_id, Some(doc_b.id));
    assert_eq!(still_b.status, "recebido");

    // 4. Staff `validado` decision is not overwritten by a late job
    let mut req_decided = still_b;
    laravel::model::update!(req_decided {
        status: "validado".to_string(),
        reviewed_by_id: Some(admin_a.id),
        reviewed_at: Some(laravel::now()),
    })
    .await?;
    let mut stale_snapshot = req_decided.clone();
    stale_snapshot.status = "em_validacao".to_string();
    stale_snapshot.vault_document_id = Some(doc_b.id);
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut stale_snapshot, &doc_b, today).await?;
    let still_validado = DocumentRequirement::find_or_fail(req_decided.id).await?;
    assert_eq!(still_validado.status, "validado");

    // 5. Soft-deleted VaultDocument at job time marks `requer_atencao` (never stuck in `em_validacao`)
    let mut req_del = still_validado;
    laravel::model::update!(req_del {
        vault_document_id: Some(doc_a.id),
        status: "em_validacao".to_string(),
    })
    .await?;
    let mut doc_a_mut = VaultDocument::find_or_fail(doc_a.id).await?;
    laravel::model::update!(doc_a_mut {
        deleted_at: Some(laravel::now()),
    })
    .await?;
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut req_del, &doc_a_mut, today).await?;
    let after_del = DocumentRequirement::find_or_fail(req_del.id).await?;
    assert_eq!(after_del.status, "requer_atencao");

    Ok(())
}
