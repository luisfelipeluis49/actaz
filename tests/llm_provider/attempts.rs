//! What follows a failed attempt: another one, another model, or the error itself (ADR 0046, #404).

use super::{FakeTransport, configured_provider, fake_response};
use app::config::services::Gemini;
use app::services::agents::gemini::{
    GeminiTransport, GeminiTransportFuture, ProviderHttpRequest, ProviderHttpResponse,
};
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, ModelTier, ProviderContinuation, ToolCall,
};
use app::services::publications::rate_limiter::Clock;
use laravel::http::client::reqwest::header::{HeaderValue, RETRY_AFTER};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PRIMARY: &str = "balanced-model-test";
const FALLBACK: &str = "fallback-model-test";
/// What a call of a background run may take; without a budget it is the 25 seconds of a web request.
const JOB: Option<Duration> = Some(Duration::from_secs(60));

fn error(status: u16, code: &str) -> ProviderHttpResponse {
    fake_response(
        status,
        json!({ "error": { "code": code, "message": "never shown or stored" } }),
    )
}

fn busy() -> ProviderHttpResponse {
    error(503, "service_unavailable")
}

fn rate_limited(retry_after: &'static str) -> ProviderHttpResponse {
    let mut response = error(429, "rate_limit_exceeded");
    response
        .headers
        .insert(RETRY_AFTER, HeaderValue::from_static(retry_after));
    response
}

fn answer(model: &str) -> ProviderHttpResponse {
    let steps = json!([{ "type": "model_output", "content": "ok" }]);
    fake_response(200, json!({ "model": model, "status": "completed", "steps": steps }))
}

fn cut_answer(steps: serde_json::Value) -> ProviderHttpResponse {
    fake_response(200, json!({ "model": PRIMARY, "status": "incomplete", "steps": steps }))
}

fn request(budget: Option<Duration>) -> CompletionRequest {
    CompletionRequest {
        tier: ModelTier::Balanced,
        turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "hello"))],
        tools: vec![],
        options: CompletionOptions {
            budget,
            ..Default::default()
        },
    }
}

/// The models asked, in order.
fn asked(transport: &FakeTransport) -> Vec<String> {
    let requests = transport.requests();
    let models = requests.iter().filter_map(|sent| sent.body["model"].as_str());
    models.map(str::to_string).collect()
}

/// The pauses took these seconds, each with up to a quarter more.
fn assert_pauses(transport: &FakeTransport, expected: &[f64]) {
    let pauses: Vec<f64> = transport.clock.sleeps().iter().map(Duration::as_secs_f64).collect();
    assert_eq!(pauses.len(), expected.len(), "{pauses:?}");
    for (pause, least) in pauses.iter().zip(expected) {
        assert!((*least..=least * 1.25).contains(pause), "{pauses:?}");
    }
}

#[laravel::test]
async fn a_passing_error_is_followed_by_another_attempt(_: Application) -> laravel::Result<()> {
    for passing in [
        busy(),
        error(500, "api_error"),
        error(504, "deadline_exceeded"),
        error(408, ""),
        error(429, "rate_limit_exceeded"),
        error(429, "too_many_requests"),
    ] {
        let transport = Arc::new(FakeTransport::new([passing, answer(PRIMARY)]));
        let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

        let completion = provider.complete(&request(None)).await.unwrap();

        assert_eq!(completion.content, "ok");
        assert!(!completion.is_cut());
        assert_eq!(asked(&transport), [PRIMARY, PRIMARY]);
        assert_pauses(&transport, &[1.0]);
    }
    Ok(())
}

#[laravel::test]
async fn after_three_passing_errors_the_next_model_is_asked(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([busy(), busy(), busy(), answer(FALLBACK)]));
    let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

    let completion = provider.complete(&request(None)).await.unwrap();

    assert_eq!(completion.model, FALLBACK);
    assert_eq!(asked(&transport), [PRIMARY, PRIMARY, PRIMARY, FALLBACK]);
    assert_pauses(&transport, &[1.0, 2.0]);
    Ok(())
}

#[laravel::test]
async fn a_provider_that_stays_down_is_given_up_after_three_attempts_per_model(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new((0..9).map(|_| busy())));
    let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

    let error = provider.complete(&request(None)).await.unwrap_err();

    assert_eq!(error, LlmError::Transport);
    assert_eq!(
        asked(&transport),
        [PRIMARY, PRIMARY, PRIMARY, FALLBACK, FALLBACK, FALLBACK]
    );
    Ok(())
}

/// The first attempt gets 40 % of the time, the second one all the rest.
#[laravel::test]
async fn an_attempt_that_hangs_leaves_time_for_the_next_one(_: Application) -> laravel::Result<()> {
    for (budget, fallbacks, models, first, second) in [
        (None, vec![FALLBACK.to_string()], [PRIMARY, FALLBACK], 10.0, 15.0),
        (None, vec![], [PRIMARY, PRIMARY], 10.0, 14.0),
        (JOB, vec![FALLBACK.to_string()], [PRIMARY, FALLBACK], 24.0, 36.0),
        (JOB, vec![], [PRIMARY, PRIMARY], 24.0, 35.0),
    ] {
        let transport = Arc::new(FakeTransport::hanging(1, [answer(models[1])]));
        let provider = configured_provider(transport.clone(), fallbacks);

        provider.complete(&request(budget)).await.unwrap();

        assert_eq!(asked(&transport), models);
        let times = transport.requests();
        assert_eq!(times[0].timeout.as_secs_f64(), first);
        // The pause before the same model is asked again has a random part of up to a quarter of a second.
        let time = times[1].timeout.as_secs_f64();
        assert!((second - 0.25..=second).contains(&time), "{time}");
    }
    Ok(())
}

#[laravel::test]
async fn a_request_takes_no_longer_than_its_budget(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::hanging(9, []));
    let fallbacks = vec![FALLBACK.into(), "second-fallback-test".into()];
    let provider = configured_provider(transport.clone(), fallbacks);

    let error = provider.complete(&request(None)).await.unwrap_err();

    assert_eq!(error, LlmError::Timeout);
    assert_eq!(asked(&transport), [PRIMARY, FALLBACK, "second-fallback-test"]);
    assert_eq!(transport.clock.now(), Duration::from_secs(25));
    Ok(())
}

/// Never answers, and leaves the clock the real one.
struct SilentTransport;

impl GeminiTransport for SilentTransport {
    fn send<'a>(&'a self, _request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(std::future::pending())
    }
}

#[laravel::test]
async fn an_attempt_is_cut_off_even_when_the_transport_never_returns(_: Application) -> laravel::Result<()> {
    let provider = configured_provider(Arc::new(SilentTransport), vec![FALLBACK.into()]);
    let started = Instant::now();

    let error = provider
        .complete(&request(Some(Duration::from_millis(50))))
        .await
        .unwrap_err();

    assert_eq!(error, LlmError::Timeout);
    assert!(started.elapsed() < Duration::from_secs(5));
    Ok(())
}

#[laravel::test]
async fn an_error_that_does_not_pass_ends_the_request_at_once(_: Application) -> laravel::Result<()> {
    let quota = LlmError::QuotaExhausted { retry_after_secs: None };
    for (response, expected) in [
        (error(401, "authentication"), LlmError::Authentication),
        (error(403, "permission_denied"), LlmError::Authentication),
        (error(402, "payment_required"), LlmError::BillingRequired),
        (error(429, "quota_exceeded"), quota),
        (error(400, "invalid_request"), LlmError::RequestInvalid),
    ] {
        let transport = Arc::new(FakeTransport::new([response]));
        let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

        assert_eq!(provider.complete(&request(None)).await.unwrap_err(), expected);
        assert_eq!(asked(&transport), [PRIMARY]);
        assert_pauses(&transport, &[]);
    }
    Ok(())
}

/// The request that answers a tool call of `model`, which only this model can continue.
fn continuation_of(model: &str) -> CompletionRequest {
    let call = ToolCall {
        id: "call-1".into(),
        name: "find_contact".into(),
        arguments: json!({}),
    };
    let step = json!({ "type": "function_call", "id": "call-1", "name": "find_contact", "arguments": {} });
    let mut request = request(None);
    request.turns.push(AgentTurn::AssistantToolCalls {
        content: String::new(),
        calls: vec![call],
        continuation: ProviderContinuation {
            provider: "gemini".into(),
            model: model.into(),
            opaque: vec![step],
        },
    });
    request.turns.push(AgentTurn::ToolResult {
        call_id: "call-1".into(),
        name: "find_contact".into(),
        result: json!({ "contact_id": 7 }),
    });
    request
}

#[laravel::test]
async fn a_continuation_gets_the_attempts_but_never_another_model(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([busy(), busy(), busy(), answer(FALLBACK)]));
    let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

    let error = provider.complete(&continuation_of("issuing-model")).await.unwrap_err();

    assert_eq!(error, LlmError::Transport);
    assert_eq!(asked(&transport), ["issuing-model"; 3]);
    Ok(())
}

/// The provider's wait is taken when it is at most ten seconds; otherwise the next model is asked at once.
#[laravel::test]
async fn a_rate_limit_waits_as_long_as_the_provider_asks(_: Application) -> laravel::Result<()> {
    for (retry_after, budget, models, pauses) in [
        ("3", None, [PRIMARY, PRIMARY], vec![3.0]),
        ("10", JOB, [PRIMARY, PRIMARY], vec![10.0]),
        ("11", JOB, [PRIMARY, FALLBACK], vec![]),
    ] {
        let transport = Arc::new(FakeTransport::new([rate_limited(retry_after), answer(models[1])]));
        let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

        provider.complete(&request(budget)).await.unwrap();

        assert_eq!(asked(&transport), models);
        assert_pauses(&transport, &pauses);
    }
    Ok(())
}

#[laravel::test]
async fn an_answer_of_no_use_goes_to_the_next_model_at_once(_: Application) -> laravel::Result<()> {
    for useless in [
        error(404, "model_not_found"),
        fake_response(200, json!({})),
        cut_answer(json!([])),
    ] {
        let transport = Arc::new(FakeTransport::new([useless, answer(FALLBACK)]));
        let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);

        provider.complete(&request(None)).await.unwrap();

        assert_eq!(asked(&transport), [PRIMARY, FALLBACK]);
        assert_pauses(&transport, &[]);
    }
    Ok(())
}

/// The thoughts can use up the output limit before the answer starts, or in the middle of it.
#[laravel::test]
async fn an_answer_cut_at_the_output_limit_is_marked(_: Application) -> laravel::Result<()> {
    let only_thoughts = json!([{ "type": "thought", "signature": "opaque" }]);
    let half = json!([{ "type": "model_output", "content": "Os prazos do pro" }]);
    let transport = Arc::new(FakeTransport::new([cut_answer(only_thoughts), cut_answer(half)]));
    let provider = configured_provider(transport, vec![]);

    assert_eq!(
        provider.complete(&request(None)).await.unwrap_err(),
        LlmError::Incomplete
    );
    let completion = provider.complete(&request(None)).await.unwrap();
    assert_eq!(completion.content, "Os prazos do pro");
    assert!(completion.is_cut());
    Ok(())
}

#[laravel::test]
async fn an_embedding_gets_the_attempts_too(_: Application) -> laravel::Result<()> {
    let vector = fake_response(200, json!({ "embedding": { "values": [0.25, -0.5, 1.0] } }));
    let transport = Arc::new(FakeTransport::new([busy(), vector]));
    let provider = configured_provider(transport.clone(), vec![FALLBACK.into()]);
    let mut request = EmbeddingRequest::query("text");
    request.output_dimensions = 3;

    assert_eq!(provider.embed(&request).await.unwrap().values, [0.25, -0.5, 1.0]);

    let requests = transport.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].url, requests[1].url);
    assert_pauses(&transport, &[1.0]);
    Ok(())
}

/// The word goes to `agent_messages.finish_reason`, the code to `agent_runs.error_code`.
#[laravel::test]
async fn every_error_has_a_word_and_a_run_error_code(_: Application) -> laravel::Result<()> {
    let retry_after_secs = Some(5);
    for (error, word, code) in [
        (LlmError::Transport, "unavailable", "provider_unavailable"),
        (LlmError::Timeout, "timeout", "provider_unavailable"),
        (
            LlmError::RateLimited { retry_after_secs },
            "rate_limited",
            "provider_unavailable",
        ),
        (
            LlmError::QuotaExhausted { retry_after_secs },
            "quota",
            "provider_account",
        ),
        (LlmError::NotConfigured, "account", "provider_account"),
        (LlmError::Authentication, "account", "provider_account"),
        (LlmError::BillingRequired, "account", "provider_account"),
        (LlmError::ModelUnavailable, "model_unavailable", "provider_error"),
        (LlmError::RequestInvalid, "refused", "provider_error"),
        (LlmError::UnsupportedContentType, "refused", "provider_error"),
        (LlmError::ContinuationMismatch, "refused", "provider_error"),
        (LlmError::InvalidToolCalls, "invalid_response", "provider_error"),
        (LlmError::InvalidResponse, "invalid_response", "provider_error"),
        (LlmError::InvalidEmbedding, "invalid_response", "provider_error"),
        (LlmError::Incomplete, "incomplete", "provider_error"),
        (LlmError::CallBudgetExceeded, "timeout", "time_budget_exceeded"),
    ] {
        assert_eq!((error.word(), error.run_error_code()), (word, code), "{error:?}");
    }
    Ok(())
}

fn configured_fallbacks() -> Vec<String> {
    laravel::config().section::<Gemini>().fallback_models()
}

fn app_with_chat_models(value: &str) -> Application {
    app::testing::configure().with_env("GEMINI_CHAT_MODELS", value).create()
}

fn app_with_blank_chat_models() -> Application {
    app_with_chat_models("")
}

#[laravel::test(app = app_with_blank_chat_models)]
async fn the_fast_model_is_the_last_resort_by_default(_: Application) -> laravel::Result<()> {
    let fast = laravel::config().section::<Gemini>().fast_model();
    assert_eq!(configured_fallbacks(), [fast]);
    Ok(())
}

fn app_with_two_chat_models() -> Application {
    app_with_chat_models("model-a, model-b")
}

#[laravel::test(app = app_with_two_chat_models)]
async fn configured_chat_models_replace_the_default_fallback(_: Application) -> laravel::Result<()> {
    assert_eq!(configured_fallbacks(), ["model-a", "model-b"]);
    Ok(())
}

fn app_with_no_fallback() -> Application {
    app_with_chat_models("none")
}

#[laravel::test(app = app_with_no_fallback)]
async fn the_word_none_switches_the_fallback_off(_: Application) -> laravel::Result<()> {
    assert!(configured_fallbacks().is_empty());
    Ok(())
}
