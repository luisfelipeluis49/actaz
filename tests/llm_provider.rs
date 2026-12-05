use app::services::agents::gemini::GeminiProvider;
use app::services::agents::{AgentMessage, FakeLlmProvider, LlmProvider, ModelTier, ToolDefinition};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn gemini_chat_can_return_function_calls_without_network_access(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            json!({
                "choices": [{
                    "message": {
                        "content": null,
                        "tool_calls": [{
                            "id": "call-1",
                            "function": {
                                "name": "find_contact",
                                "arguments": "{\"email\":\"anon@example.test\"}"
                            }
                        }]
                    }
                }]
            }),
        )
        .prevent_stray_requests();
    let provider = GeminiProvider::new("test-placeholder", vec!["gemini-test-model".into()]);
    let tools = [ToolDefinition {
        name: "find_contact".into(),
        description: "Find a contact by email".into(),
        parameters: json!({ "type": "object", "properties": { "email": { "type": "string" } } }),
    }];
    let messages = [AgentMessage {
        role: "user".into(),
        content: "Find this contact".into(),
    }];

    let completion = provider.complete_with_tools(ModelTier::Fast, &messages, &tools).await?;

    assert_eq!(completion.tool_calls.len(), 1);
    assert_eq!(completion.tool_calls[0].id.as_deref(), Some("call-1"));
    assert_eq!(completion.tool_calls[0].name, "find_contact");
    assert_eq!(completion.tool_calls[0].arguments["email"], "anon@example.test");
    http.assert_sent(|request| {
        request.data()["tools"][0]["function"]["name"] == "find_contact" && request.data()["tool_choice"] == "auto"
    });
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn gemini_embeddings_use_the_configured_model_without_network_access(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "generativelanguage.googleapis.com/v1beta/models/gemini-embedding-test:embedContent",
            json!({ "embedding": { "values": [0.25, -0.5, 1.0] } }),
        )
        .prevent_stray_requests();
    let provider = GeminiProvider::with_embedding_model(
        "test-placeholder",
        vec!["gemini-test-model".into()],
        "gemini-embedding-test",
    );

    let embedding = provider.embed("test text").await?;

    assert_eq!(embedding, vec![0.25, -0.5, 1.0]);
    http.assert_sent(|request| {
        request.url().ends_with("/models/gemini-embedding-test:embedContent")
            && request.data()["content"]["parts"][0]["text"] == "test text"
            && request.data()["model"] == "models/gemini-embedding-test"
    });
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn fake_provider_remains_deterministic_and_offline(_app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let provider = FakeLlmProvider;
    let messages = [AgentMessage {
        role: "user".into(),
        content: "hello".into(),
    }];

    let completion = provider.complete(ModelTier::Fast, &messages).await?;
    let embedding = provider.embed("hello").await?;

    assert_eq!(completion.model, "fake-fast-v1");
    assert_eq!(completion.content, "[fake:fake-fast-v1] hello");
    assert_eq!(embedding, vec![5.0, 1.0, 0.0]);
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn gemini_without_a_key_reports_not_configured_without_network_access(_app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let provider = GeminiProvider::new(" ", vec!["gemini-test-model".into()]);
    let messages = [AgentMessage {
        role: "user".into(),
        content: "hello".into(),
    }];

    let chat_error = provider.complete(ModelTier::Fast, &messages).await.unwrap_err();
    let embedding_error = provider.embed("hello").await.unwrap_err();

    assert!(chat_error.to_string().contains("not configured"));
    assert!(embedding_error.to_string().contains("not configured"));
    http.assert_nothing_sent();
    Ok(())
}
