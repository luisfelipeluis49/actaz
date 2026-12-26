//! What a run stores and tells the person when the provider fails, stops half-way or changes the model (#404).

use super::{
    app_with_gemini, enable_erp_ai_for_firm, ok_completion, orchestrator_plan, post_agent_session, set_identity,
    setup_firm_and_admin, swap_scripted,
};
use crate::common::encrypted::text;
use crate::common::gemini_transport::{FakeGeminiTransport, interaction_reply, response};
use app::config::services::Gemini;
use app::models::{AgentMessageRecord, AgentRun, AgentSubtask, Firm, User};
use app::services::agents::gemini::ProviderHttpResponse;
use app::services::agents::{AgentCompletion, LlmError, ModelTier};
use laravel::testing::prelude::*;
use serde_json::json;
use std::time::Duration;

/// The seeded firm with the assistant on and runs that need no approval, and its administrator.
async fn firm_with_assistant() -> laravel::Result<(Firm, User)> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin, true).await?;
    Ok((firm, admin))
}

/// Sends a request to the assistant and returns its run, which has ended by then.
async fn ask(app: &Application, admin: &User) -> laravel::Result<AgentRun> {
    let body = json!({ "prompt": "Verifique o processo." });
    assert_eq!(post_agent_session(app, admin, body).await.status(), 302);
    let run = AgentRun::query()
        .filter(AgentRun::user_id.eq(admin.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?;
    Ok(run.expect("the run of this request"))
}

/// The run's model calls, in order.
async fn calls(run: &AgentRun) -> laravel::Result<Vec<AgentMessageRecord>> {
    AgentMessageRecord::query()
        .filter(AgentMessageRecord::run_id.eq(run.id) & AgentMessageRecord::role.ne("user"))
        .order_by(AgentMessageRecord::id.asc())
        .get()
        .await
}

fn two_step_plan() -> Result<AgentCompletion, LlmError> {
    let plan = json!({ "subtasks": [
        { "agent_type": "processo", "objective": "Ler o processo" },
        { "agent_type": "prazos", "objective": "Ler os prazos" }
    ] });
    ok_completion(&plan.to_string(), "fake-balanced-v1", 20, "req-plan")
}

/// An answer that stopped at the output limit.
fn cut(content: &str) -> Result<AgentCompletion, LlmError> {
    let mut completion = ok_completion(content, "fake-fast-v1", 20, "req-cut")?;
    completion.finish_reason = Some("incomplete".to_string());
    Ok(completion)
}

#[laravel::test(app = app_with_gemini)]
async fn a_failed_call_stores_its_kind_and_the_run_says_what_to_do(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;
    let retry_after_secs = Some(5);
    for (error, word, code) in [
        (LlmError::Transport, "unavailable", "provider_unavailable"),
        (LlmError::Timeout, "timeout", "provider_unavailable"),
        (
            LlmError::RateLimited { retry_after_secs },
            "rate_limited",
            "provider_unavailable",
        ),
        (LlmError::Authentication, "account", "provider_account"),
        (
            LlmError::QuotaExhausted { retry_after_secs },
            "quota",
            "provider_account",
        ),
        (LlmError::RequestInvalid, "refused", "provider_error"),
        (LlmError::InvalidResponse, "invalid_response", "provider_error"),
        (LlmError::Incomplete, "incomplete", "provider_error"),
    ] {
        swap_scripted(&app, [Err(error)]);
        let run = ask(&app, &admin).await?;
        assert_eq!(run.status, "failed");
        assert_eq!(run.error_code.as_deref(), Some(code));
        let calls = calls(&run).await?;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].finish_reason.as_deref(), Some(word));
        assert_eq!(text(&calls[0].content_encrypted), "");
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_run_whose_steps_all_failed_for_one_reason_gives_that_reason(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;
    let busy = "O serviço de IA está sobrecarregado ou fora do ar no momento.";
    let account = "A conta do serviço de IA precisa de atenção do administrador.";
    for (first, second, code, reasons) in [
        (
            LlmError::Transport,
            LlmError::Timeout,
            "provider_unavailable",
            [busy, busy],
        ),
        (
            LlmError::Authentication,
            LlmError::BillingRequired,
            "provider_account",
            [account, account],
        ),
        (
            LlmError::Transport,
            LlmError::Authentication,
            "all_subtasks_failed",
            [busy, account],
        ),
    ] {
        swap_scripted(&app, [two_step_plan(), Err(first), Err(second)]);
        let run = ask(&app, &admin).await?;
        assert_eq!(run.status, "failed");
        assert_eq!(run.error_code.as_deref(), Some(code));
        let steps = AgentSubtask::query()
            .filter(AgentSubtask::run_id.eq(run.id))
            .order_by(AgentSubtask::id.asc())
            .get()
            .await?;
        let texts: Vec<_> = steps.iter().filter_map(|step| step.error_message.as_deref()).collect();
        assert_eq!(texts, reasons);
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_cut_plan_or_a_cut_final_answer_is_an_error(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;

    let scripted = swap_scripted(&app, [cut(r#"{"subtasks":[{"agent_type":"proc"#)]);
    let run = ask(&app, &admin).await?;
    assert_eq!(run.error_code.as_deref(), Some("provider_error"));
    assert_eq!(scripted.requests().len(), 1, "a cut plan starts no step");

    let plan = orchestrator_plan("fake-balanced-v1", "Ler o processo", 20, "req-plan");
    let step = ok_completion("Resumo [sem fonte vinculada]", "fake-fast-v1", 20, "req-step");
    swap_scripted(&app, [plan, step, cut("O prazo para contestar termina em")]);
    let run = ask(&app, &admin).await?;
    assert_eq!(run.status, "failed");
    assert_eq!(run.error_code.as_deref(), Some("provider_error"));
    assert!(run.answer_encrypted.is_none());
    let last = calls(&run).await?.pop().expect("the final call");
    assert_eq!(last.finish_reason.as_deref(), Some("incomplete"));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_cut_step_is_done_again_one_tier_up(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;
    let plan = orchestrator_plan("fake-balanced-v1", "Ler o processo", 20, "req-plan");
    let step = ok_completion("Resumo [sem fonte vinculada]", "fake-balanced-v1", 20, "req-step");
    let scripted = swap_scripted(&app, [plan, cut("O processo está em fa"), step]);

    let run = ask(&app, &admin).await?;

    assert_eq!(run.status, "completed");
    let tiers: Vec<ModelTier> = scripted.requests().iter().map(|request| request.tier).collect();
    assert_eq!(
        tiers,
        [
            ModelTier::Balanced,
            ModelTier::Fast,
            ModelTier::Balanced,
            ModelTier::Balanced
        ]
    );
    let step = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(run.id))
        .first()
        .await?;
    let output = step.expect("the step").output_encrypted;
    assert_eq!(text(&output), "Resumo [sem fonte vinculada]");
    Ok(())
}

/// The classifier's limits are its own; the other calls get the time of a background job and room for the thoughts.
#[laravel::test(app = app_with_gemini)]
async fn every_call_of_a_run_has_its_limits(app: Application) -> laravel::Result<()> {
    let (mut firm, admin) = firm_with_assistant().await?;
    set_identity(&mut firm, |identity| identity.ai_classifier_enabled = true).await?;
    let complexity = ok_completion(r#"{"complexity":"simples"}"#, "fake-fast-v1", 10, "req-class");
    let plan = orchestrator_plan("fake-balanced-v1", "Ler o processo", 20, "req-plan");
    let scripted = swap_scripted(&app, [complexity, plan]);

    assert_eq!(ask(&app, &admin).await?.status, "completed");

    let requests = scripted.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0].options.budget, Some(Duration::from_secs(10)));
    assert_eq!(requests[0].options.max_output_tokens, Some(1024));
    for request in &requests[1..] {
        assert_eq!(request.options.budget, Some(Duration::from_secs(60)));
        assert_eq!(request.options.max_output_tokens, Some(8192));
    }
    Ok(())
}

/// The default models, whatever the machine's environment says.
fn app_with_default_models() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("GEMINI_CHAT_MODELS", "")
        .create()
}

fn busy() -> ProviderHttpResponse {
    response(503, json!({ "error": { "code": "service_unavailable" } }))
}

#[laravel::test(app = app_with_default_models)]
async fn the_fast_model_answers_while_the_balanced_one_is_down(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;
    let config = laravel::config();
    let models = config.section::<Gemini>();
    let (fast, balanced) = (models.fast_model(), models.balanced_model());
    let answer = |id: &str, text: &str| response(200, interaction_reply(id, &fast, text));
    let plan = json!({ "subtasks": [{ "agent_type": "processo", "objective": "Ler o processo" }] });
    let transport = FakeGeminiTransport::install(
        &app,
        [
            busy(),
            busy(),
            busy(),
            answer("plan", &plan.to_string()),
            answer("step", "Resumo [sem fonte vinculada]"),
            busy(),
            busy(),
            busy(),
            answer("final", "Resposta [sem fonte vinculada]"),
        ],
    );

    let run = ask(&app, &admin).await?;

    assert_eq!(run.status, "completed");
    let requests = transport.requests();
    let asked: Vec<_> = requests.iter().filter_map(|sent| sent.body["model"].as_str()).collect();
    let (fast, balanced) = (fast.as_str(), balanced.as_str());
    let down = [balanced; 3];
    assert_eq!(asked, [&down[..], &[fast, fast], &down[..], &[fast]].concat());
    // The step is a Fast call, so there the Fast model is no fallback.
    let fallbacks: Vec<bool> = calls(&run).await?.iter().map(|call| call.fallback_used).collect();
    assert_eq!(fallbacks, [true, false, true]);
    Ok(())
}

#[laravel::test(app = app_with_default_models)]
async fn a_provider_that_stays_down_ends_the_run_as_unavailable(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_assistant().await?;
    let transport = FakeGeminiTransport::install(&app, (0..6).map(|_| busy()));

    let run = ask(&app, &admin).await?;

    assert_eq!(transport.requests().len(), 6);
    assert_eq!(run.error_code.as_deref(), Some("provider_unavailable"));
    let calls = calls(&run).await?;
    assert_eq!(calls.len(), 1, "one row for the request, however many attempts it took");
    assert_eq!(calls[0].finish_reason.as_deref(), Some("unavailable"));
    Ok(())
}
