use super::{FakeTransport, configured_provider, fake_response};
use app::services::agents::LlmProvider;
use app::services::agents::gemini::GeminiProvider;
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, EmbeddingPurpose, EmbeddingRequest,
    LlmError, MessageRole, ModelTier, ToolDefinition,
};
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

#[laravel::test]
async fn gemini_embedding_marks_the_key_sensitive_and_uses_retrieval_options(_: Application) -> laravel::Result<()> {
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
async fn gemini_file_parts_use_interactions_content_types_and_reject_unsupported_mime(_: Application) {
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
async fn gemini_tool_calls_round_trip_with_call_id_and_opaque_continuation(_: Application) -> laravel::Result<()> {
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
async fn gemini_rejects_malformed_tool_call_batches(_: Application) -> laravel::Result<()> {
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
async fn gemini_rejects_duplicate_and_undeclared_tool_calls(_: Application) -> laravel::Result<()> {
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
