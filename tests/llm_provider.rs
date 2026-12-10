use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use app::services::agents::gemini::{
    GeminiProvider, GeminiTransport, GeminiTransportFuture, ProviderHttpRequest, ProviderHttpResponse, TransportError,
};
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, EmbeddingPurpose, EmbeddingRequest,
    FakeLlmProvider, LlmError, LlmProvider, MessageRole, ModelTier, ToolDefinition,
};
use laravel::http::client::reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[derive(Default)]
struct FakeTransport {
    responses: Mutex<VecDeque<ProviderHttpResponse>>,
    requests: Mutex<Vec<ProviderHttpRequest>>,
}

impl FakeTransport {
    fn new(responses: impl IntoIterator<Item = ProviderHttpResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<ProviderHttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl GeminiTransport for FakeTransport {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async move {
            self.requests.lock().unwrap().push(request);
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or(TransportError::Network)
        })
    }
}

fn fake_response(status: u16, body: Value) -> ProviderHttpResponse {
    ProviderHttpResponse {
        status,
        headers: HeaderMap::new(),
        body: serde_json::to_vec(&body).unwrap(),
    }
}

fn configured_provider(transport: Arc<dyn GeminiTransport>, fallbacks: Vec<String>) -> GeminiProvider {
    GeminiProvider::with_transport(
        "synthetic-key-for-test",
        [
            "fast-model-test".into(),
            "balanced-model-test".into(),
            "reasoning-model-test".into(),
        ],
        fallbacks,
        "embedding-model-test",
        transport,
    )
}

#[laravel::test]
async fn gemini_embedding_marks_the_key_sensitive_and_uses_retrieval_options(_app: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({ "embedding": { "values": [0.25, -0.5, 1.0] } }),
    )]));
    let provider = GeminiProvider::with_transport(
        "synthetic-key-for-test",
        ["fast".into(), "balanced".into(), "reasoning".into()],
        vec![],
        "embedding-model-test",
        transport.clone(),
    );
    let request = EmbeddingRequest {
        text: "test text".into(),
        purpose: EmbeddingPurpose::Query,
        output_dimensions: 3,
    };

    let embedding = provider.embed(&request).await.unwrap();

    assert_eq!(embedding.model, "embedding-model-test");
    assert_eq!(embedding.values, vec![0.25, -0.5, 1.0]);
    let sent = transport.requests();
    assert_eq!(sent.len(), 1);
    let sent = &sent[0];
    assert_eq!(sent.headers.get("x-goog-api-key").unwrap(), "synthetic-key-for-test");
    assert!(sent.headers.get("x-goog-api-key").unwrap().is_sensitive());
    assert!(!sent.url.contains("synthetic-key-for-test"));
    assert!(format!("{sent:?}").contains("Sensitive"));
    assert!(!format!("{sent:?}").contains("synthetic-key-for-test"));
    assert_eq!(sent.body["taskType"], "RETRIEVAL_QUERY");
    assert_eq!(sent.body["outputDimensionality"], 3);
    Ok(())
}

#[laravel::test]
async fn gemini_file_parts_use_interactions_content_types_and_reject_unsupported_mime(_app: Application) {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({
            "id": "file-content-1",
            "model": "fast-model-test",
            "status": "completed",
            "steps": [{ "type": "model_output", "content": [{ "type": "text", "text": "ok" }] }]
        }),
    )]));
    let provider = configured_provider(transport.clone(), vec![]);
    let message = AgentMessage {
        role: MessageRole::User,
        content: String::new(),
        parts: vec![
            ContentPart::File {
                uri: "gs://bucket/report.pdf".into(),
                mime_type: Some("application/pdf".into()),
            },
            ContentPart::File {
                uri: "gs://bucket/photo.jpg".into(),
                mime_type: Some("image/jpeg".into()),
            },
            ContentPart::File {
                uri: "gs://bucket/recording.mp3".into(),
                mime_type: Some("audio/mp3".into()),
            },
            ContentPart::File {
                uri: "https://generativelanguage.googleapis.com/v1beta/files/testvideo0001".into(),
                mime_type: Some("video/mp4".into()),
            },
        ],
    };
    provider
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![AgentTurn::Message(message)],
            tools: vec![],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap();

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].body["input"][0]["content"],
        json!([
            { "type": "document", "uri": "gs://bucket/report.pdf", "mime_type": "application/pdf" },
            { "type": "image", "uri": "gs://bucket/photo.jpg", "mime_type": "image/jpeg" },
            { "type": "audio", "uri": "gs://bucket/recording.mp3", "mime_type": "audio/mp3" },
            { "type": "video", "uri": "https://generativelanguage.googleapis.com/v1beta/files/testvideo0001", "mime_type": "video/mp4" },
        ])
    );

    let transport = Arc::new(FakeTransport::default());
    let provider = configured_provider(transport.clone(), vec![]);
    let error = provider
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![AgentTurn::Message(AgentMessage {
                role: MessageRole::User,
                content: String::new(),
                parts: vec![ContentPart::File {
                    uri: "gs://bucket/archive.zip".into(),
                    mime_type: Some("application/zip".into()),
                }],
            })],
            tools: vec![],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap_err();
    assert_eq!(error, LlmError::UnsupportedContentType);
    assert!(transport.requests().is_empty());
}

#[laravel::test]
async fn gemini_tool_calls_round_trip_with_call_id_and_opaque_continuation(_app: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([
        fake_response(
            200,
            json!({
                "id": "interaction-1",
                "model": "reasoning-model-test",
                "status": "requires_action",
                "steps": [
                    { "type": "thought", "signature": "opaque-thought-signature" },
                    { "type": "function_call", "id": "call-1", "name": "find_contact", "arguments": { "email": "anon@example.test" } }
                ],
                "usage": { "total_input_tokens": 12, "total_output_tokens": 4, "total_thought_tokens": 3, "total_tokens": 19 }
            }),
        ),
        fake_response(
            200,
            json!({
                "id": "interaction-2",
                "model": "reasoning-model-test",
                "status": "completed",
                "steps": [{ "type": "model_output", "content": [{ "type": "text", "text": "Contato localizado." }] }],
                "usage": { "total_input_tokens": 18, "total_output_tokens": 5, "total_tokens": 23 }
            }),
        ),
    ]));
    let provider = configured_provider(transport.clone(), vec![]);
    let original = AgentTurn::Message(AgentMessage::text(MessageRole::User, "Find this contact"));
    let tool = ToolDefinition {
        name: "find_contact".into(),
        description: "Find a contact by email".into(),
        parameters: json!({ "type": "object", "properties": { "email": { "type": "string" } } }),
    };
    let first = provider
        .complete(&CompletionRequest {
            tier: ModelTier::Reasoning,
            turns: vec![original.clone()],
            tools: vec![tool.clone()],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap();
    assert_eq!(first.model, "reasoning-model-test");
    assert_eq!(first.finish_reason.as_deref(), Some("requires_action"));
    assert_eq!(first.request_id.as_deref(), Some("interaction-1"));
    assert_eq!(first.usage.as_ref().and_then(|usage| usage.total_tokens), Some(19));
    assert_eq!(first.tool_calls[0].id, "call-1");

    let continuation = first.continuation.clone().unwrap();
    let second = provider
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![
                original,
                AgentTurn::AssistantToolCalls {
                    content: first.content,
                    calls: first.tool_calls,
                    continuation,
                },
                AgentTurn::ToolResult {
                    call_id: "call-1".into(),
                    name: "find_contact".into(),
                    result: json!({ "contact_id": 7 }),
                },
            ],
            tools: vec![tool],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap();

    assert_eq!(second.content, "Contato localizado.");
    assert_eq!(second.model, "reasoning-model-test");
    assert_eq!(second.request_id.as_deref(), Some("interaction-2"));
    assert_eq!(second.finish_reason.as_deref(), Some("completed"));
    let sent = transport.requests();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body["model"], "reasoning-model-test");
    assert_eq!(sent[0].body["generation_config"]["thinking_level"], "high");
    assert_eq!(
        sent[1].body["model"], "reasoning-model-test",
        "continuations stay on the issuing model"
    );
    let second_input = sent[1].body["input"].as_array().unwrap();
    assert_eq!(second_input[1]["signature"], "opaque-thought-signature");
    assert_eq!(second_input[2]["id"], "call-1");
    assert_eq!(second_input[3]["call_id"], "call-1");
    assert_eq!(second_input[3]["name"], "find_contact");
    Ok(())
}

#[laravel::test]
async fn gemini_rejects_malformed_tool_call_batches(_app: Application) -> laravel::Result<()> {
    let transport = Arc::new(FakeTransport::new([fake_response(
        200,
        json!({
            "steps": [
                { "type": "function_call", "name": "missing_id", "arguments": {} },
                { "type": "model_output", "content": [{ "type": "text", "text": "ignored" }] }
            ]
        }),
    )]));
    let provider = configured_provider(transport, vec![]);
    let error = provider
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "call tool"))],
            tools: vec![],
            options: CompletionOptions::default(),
        })
        .await
        .unwrap_err();
    assert_eq!(error, LlmError::InvalidResponse);
    Ok(())
}

#[laravel::test]
async fn gemini_rejects_duplicate_and_undeclared_tool_calls(_app: Application) -> laravel::Result<()> {
    let declared = ToolDefinition {
        name: "lookup".into(),
        description: "Lookup a record".into(),
        parameters: json!({ "type": "object" }),
    };
    for (calls, tools) in [
        (
            json!([
                { "type": "function_call", "id": "duplicate", "name": "lookup", "arguments": {} },
                { "type": "function_call", "id": "duplicate", "name": "lookup", "arguments": {} }
            ]),
            vec![declared.clone()],
        ),
        (
            json!([{ "type": "function_call", "id": "unknown", "name": "undeclared", "arguments": {} }]),
            vec![declared.clone()],
        ),
    ] {
        let transport = Arc::new(FakeTransport::new([fake_response(200, json!({ "steps": calls }))]));
        let provider = configured_provider(transport, vec![]);
        let error = provider
            .complete(&CompletionRequest {
                tier: ModelTier::Fast,
                turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "call tool"))],
                tools,
                options: CompletionOptions::default(),
            })
            .await
            .unwrap_err();
        assert_eq!(error, LlmError::InvalidToolCalls);
    }
    Ok(())
}

#[laravel::test]
async fn gemini_auth_errors_stop_fallback_and_embedding_errors_are_typed(_app: Application) -> laravel::Result<()> {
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
async fn gemini_model_missing_falls_back_but_billing_and_quota_fail_closed(_app: Application) -> laravel::Result<()> {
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
async fn reasoning_route_and_structured_output_options_are_sent(_app: Application) -> laravel::Result<()> {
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
async fn fake_provider_remains_deterministic_and_offline(_app: Application) -> laravel::Result<()> {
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
async fn gemini_without_a_key_reports_not_configured_without_network_access(_app: Application) -> laravel::Result<()> {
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
    _app: Application,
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
async fn gemini_temperature_serialises_as_shortest_decimal(_app: Application) -> laravel::Result<()> {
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
