use super::{FakeTransport, configured_provider, fake_response};
use app::services::agents::LlmProvider;
use app::services::agents::gemini::{GeminiProvider, ProviderHttpResponse};
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, EmbeddingPurpose, EmbeddingRequest,
    FakeLlmProvider, LlmError, MessageRole, ModelTier,
};
use laravel::http::client::reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

#[laravel::test]
async fn gemini_auth_errors_stop_fallback_and_embedding_errors_are_typed(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        401,
        json!({ "error": "not logged" }),
    )]));
    let provider = configured_provider(transport.clone(), vec!["fallback-model-test".into()]);
    let error = provider
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "hello"))],
            tools: vec![],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap_err();
    assert_eq!(error, LlmError::Authentication);
    assert_eq!(transport.requests().len(), 1);

    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("17"));
    let rate_limit = ProviderHttpResponse {
        status: 429,
        headers,
        body: b"{}".to_vec(),
    };
    let embedding_transport = Arc::new(FakeTransport::new([rate_limit]));
    let embedding_provider = configured_provider(embedding_transport.clone(), vec!["fallback-model-test".into()]);
    let error = embedding_provider
        .embed(&EmbeddingRequest::query("text"))
        .await
        .unwrap_err();
    assert_eq!(
        error,
        LlmError::RateLimited {
            retry_after_secs: Some(17)
        }
    );
    assert_eq!(embedding_transport.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn gemini_model_missing_falls_back_but_billing_and_quota_fail_closed(_: Application) -> laravel::Result<()> {
    let model_transport = Arc::new(FakeTransport::new([
        fake_response(
            404,
            json!({ "error": { "code": "model_not_found", "status": "NOT_FOUND", "message": "not found" } }),
        ),
        fake_response(
            200,
            json!({ "model": "fallback-model-test", "status": "completed", "steps": [{ "type": "model_output", "content": "ok" }] }),
        ),
    ]));
    let provider = configured_provider(model_transport.clone(), vec!["fallback-model-test".into()]);
    let request = CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "hello"))],
        tools: vec![],
        options: CompletionOptions::default(),
    };
    assert_eq!(provider.complete(&request).await.unwrap().model, "fallback-model-test");
    assert_eq!(model_transport.requests().len(), 2);

    for (response, expected) in [
        (
            fake_response(402, json!({ "error": { "code": 402, "status": "PAYMENT_REQUIRED" } })),
            LlmError::BillingRequired,
        ),
        (
            fake_response(
                429,
                json!({
                    "error": {
                        "code": 429,
                        "status": "RESOURCE_EXHAUSTED",
                        "details": [{ "retryDelay": "23s" }]
                    }
                }),
            ),
            LlmError::QuotaExhausted {
                retry_after_secs: Some(23),
            },
        ),
    ] {
        let transport = Arc::new(FakeTransport::new([response.clone()]));
        let provider = configured_provider(transport.clone(), vec!["fallback-model-test".into()]);
        assert_eq!(provider.complete(&request).await.unwrap_err(), expected);
        assert_eq!(transport.requests().len(), 1, "provider-wide errors stop fallback");

        let embedding_transport = Arc::new(FakeTransport::new([response]));
        let embedding_provider = configured_provider(embedding_transport.clone(), vec![]);
        assert_eq!(
            embedding_provider
                .embed(&EmbeddingRequest::query("text"))
                .await
                .unwrap_err(),
            expected,
        );
        assert_eq!(embedding_transport.requests().len(), 1);
    }
    Ok(())
}

#[laravel::test]
async fn reasoning_route_and_structured_output_options_are_sent(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({ "model": "reasoning-model-test", "status": "completed", "steps": [{ "type": "model_output", "content": "{}" }] }),
    )]));
    let provider = configured_provider(transport.clone(), vec![]);
    let request = CompletionRequest {
        tier: ModelTier::Reasoning,
        turns: vec![AgentTurn::Message(AgentMessage {
            role: MessageRole::User,
            content: "return JSON".into(),
            parts: vec![ContentPart::Text {
                text: "return JSON".into(),
            }],
        })],
        tools: vec![],
        options: CompletionOptions {
            max_output_tokens: Some(77),
            temperature: Some(0.2),
            response_mime_type: Some("application/json".into()),
            response_schema: Some(json!({ "type": "object" })),
            ..Default::default()
        },
    };
    provider.complete(&request).await.unwrap();
    let sent = transport.requests();
    assert_eq!(sent[0].body["generation_config"]["thinking_level"], "high");
    assert_eq!(sent[0].body["generation_config"]["max_output_tokens"], 77);
    assert_eq!(sent[0].body["generation_config"]["temperature"], 0.2);
    assert_eq!(sent[0].body["response_format"]["mime_type"], "application/json");
    assert_eq!(sent[0].body["response_format"]["schema"]["type"], "object");
    Ok(())
}

#[laravel::test]
async fn fake_provider_remains_deterministic_and_offline(_: Application) -> laravel::Result<()> {
    let provider = FakeLlmProvider;
    let request = CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "hello"))],
        tools: Vec::new(),
        options: Default::default(),
    };
    let completion = provider.complete(&request).await.unwrap();
    let embedding = provider
        .embed(&EmbeddingRequest {
            text: "hello".into(),
            purpose: EmbeddingPurpose::Document,
            output_dimensions: 3,
        })
        .await
        .unwrap();

    assert_eq!(completion.model, "fake-fast-v1");
    assert_eq!(completion.content, "[fake:fake-fast-v1] hello");
    assert_eq!(embedding.model, "fake-embedding-v1");
    assert_eq!(embedding.values, vec![5.0, 1.0, 0.0]);
    Ok(())
}

#[laravel::test]
async fn gemini_without_a_key_reports_not_configured_without_network_access(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([]));
    let provider = GeminiProvider::with_transport(
        " ",
        ["fast".into(), "balanced".into(), "reasoning".into()],
        vec![],
        "embedding-model-test",
        transport.clone(),
    );
    let request = CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "hello"))],
        tools: vec![],
        options: Default::default(),
    };

    assert_eq!(provider.complete(&request).await.unwrap_err(), LlmError::NotConfigured);
    assert_eq!(
        provider.embed(&EmbeddingRequest::query("hello")).await.unwrap_err(),
        LlmError::NotConfigured
    );
    assert!(transport.requests().is_empty());
    Ok(())
}

#[laravel::test]
async fn gemini_serializes_inline_document_audio_and_rejects_oversized_inline_payload(
    _: Application,
) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({
            "id": "int-mm",
            "model": "fast-model-test",
            "status": "completed",
            "steps": [{ "type": "model_output", "content": [{ "type": "text", "text": "Resumo" }] }]
        }),
    )]));
    let provider = GeminiProvider::with_transport(
        "synthetic-key",
        ["fast".into(), "balanced".into(), "reasoning".into()],
        vec![],
        "embedding-model-test",
        transport.clone(),
    );

    let request = CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![AgentTurn::Message(AgentMessage {
            role: MessageRole::User,
            content: "Analise".into(),
            parts: vec![
                ContentPart::Text { text: "Analise".into() },
                ContentPart::Document {
                    mime_type: "application/pdf".into(),
                    data: "JVBERi0=".into(),
                },
                ContentPart::Audio {
                    mime_type: "audio/webm".into(),
                    data: "GkXfoQ==".into(),
                },
            ],
        })],
        tools: vec![],
        options: Default::default(),
    };

    let completion = provider.complete(&request).await.unwrap();
    assert_eq!(completion.content, "Resumo");

    let sent = transport.requests();
    assert_eq!(sent.len(), 1);
    let content = &sent[0].body["input"][0]["content"];
    assert_eq!(content[1]["type"], "document");
    assert_eq!(content[1]["mime_type"], "application/pdf");
    assert_eq!(content[1]["data"], "JVBERi0=");
    assert_eq!(content[2]["type"], "audio");
    assert_eq!(content[2]["mime_type"], "audio/webm");
    assert_eq!(content[2]["data"], "GkXfoQ==");

    let oversized = CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![AgentTurn::Message(AgentMessage {
            role: MessageRole::User,
            content: "Grande".into(),
            parts: vec![ContentPart::Document {
                mime_type: "application/pdf".into(),
                data: "A".repeat(app::services::agents::gemini::MAX_INLINE_DATA_BYTES + 1),
            }],
        })],
        tools: vec![],
        options: Default::default(),
    };
    assert_eq!(
        provider.complete(&oversized).await.unwrap_err(),
        LlmError::RequestInvalid
    );
    assert_eq!(transport.requests().len(), 1);

    Ok(())
}

#[laravel::test]
async fn gemini_temperature_serialises_as_shortest_decimal(_: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({ "model": "m", "status": "completed", "steps": [{ "type": "model_output", "content": "ok" }] }),
    )]));
    let provider = configured_provider(transport.clone(), vec![]);
    let request = CompletionRequest {
        tier: ModelTier::Reasoning,
        turns: vec![AgentTurn::Message(AgentMessage {
            role: MessageRole::User,
            content: "hi".into(),
            parts: vec![ContentPart::Text { text: "hi".into() }],
        })],
        tools: vec![],
        options: CompletionOptions {
            temperature: Some(0.2),
            ..Default::default()
        },
    };
    provider.complete(&request).await.unwrap();
    let wire = serde_json::to_string(&transport.requests()[0].body["generation_config"]).unwrap();
    assert!(wire.contains("\"temperature\":0.2"), "{wire}");
    assert!(!wire.contains("0.20000000298"), "{wire}");
    Ok(())
}
