//! PII redaction gate (#213, ADR 0075): recognizers, placeholder map and `RedactingProvider`.

use std::sync::{Arc, Mutex};

use app::services::agents::{
    AgentCompletion, AgentMessage, AgentTurn, BoxFuture, CompletionOptions, CompletionRequest, Embedding,
    EmbeddingRequest, LlmError, LlmProvider, MessageRole, ModelTier, ProviderContinuation, ToolCall,
};
use app::services::pii_redaction::{PlaceholderMap, RedactingProvider, redact, restore};
use serde_json::{Value, json};

#[path = "common/pii_fixture.rs"]
mod pii_fixture;
use pii_fixture::{CNJ, CNPJ, CPF, EMAIL, NEGATIVES, OAB, PHONE, Positive};

fn redacted(text: &str) -> String {
    redact(text, &mut PlaceholderMap::new())
}

fn recall(label: &str, positives: &[Positive]) -> usize {
    let hits = positives
        .iter()
        .filter(|p| {
            let out = redacted(p.text);
            !out.contains(p.value) && out != p.text
        })
        .count();
    let false_positives = NEGATIVES
        .iter()
        .filter(|(kind, text)| *kind == label && redacted(text) != *text)
        .count();
    let negatives = NEGATIVES.iter().filter(|(kind, _)| *kind == label).count();
    println!(
        "{label}: recall {hits}/{} FP {false_positives}/{negatives}",
        positives.len()
    );
    assert_eq!(false_positives, 0, "{label} false positives");
    hits
}

#[test]
fn fixture_recall_and_false_positives_per_recognizer() {
    for (label, positives) in [
        ("CPF", CPF),
        ("CNPJ", CNPJ),
        ("CNJ", CNJ),
        ("OAB", OAB),
        ("EMAIL", EMAIL),
        ("PHONE", PHONE),
    ] {
        assert_eq!(recall(label, positives), positives.len(), "{label} recall");
    }
}

#[test]
fn each_positive_uses_the_right_placeholder_kind() {
    for (tag, positives) in [
        ("CPF", CPF),
        ("CNPJ", CNPJ),
        ("CNJ", CNJ),
        ("OAB", OAB),
        ("EMAIL", EMAIL),
        ("PHONE", PHONE),
    ] {
        for p in positives {
            assert!(redacted(p.text).contains(&format!("[{tag}_1]")), "{tag}: {}", p.text);
        }
    }
}

#[test]
fn numbering_follows_first_appearance_and_equal_values_share_a_placeholder() {
    let mut map = PlaceholderMap::new();
    let text = "A 526.018.159-06, B 083.016.613-05, de novo 526.018.159-06.";
    assert_eq!(redact(text, &mut map), "A [CPF_1], B [CPF_2], de novo [CPF_1].");
    assert_eq!(restore("[CPF_2] e [CPF_1]", &map), "083.016.613-05 e 526.018.159-06");
}

#[test]
fn numbering_is_prefix_stable_when_text_is_appended() {
    let first = "CPF 526.018.159-06 e 083.016.613-05";
    let longer = format!("{first}, depois 186.091.390-34");
    assert!(redacted(&longer).starts_with(&redacted(first)));
}

#[test]
fn literal_placeholders_in_the_input_never_restore_to_a_real_value() {
    let mut map = PlaceholderMap::new();
    let out = redact("Texto [CPF_1] e CPF 526.018.159-06 e [LIT_1]", &mut map);
    assert!(!out.contains("[CPF_1] e [CPF_1]"));
    assert_eq!(restore(&out, &map), "Texto [CPF_1] e CPF 526.018.159-06 e [LIT_1]");
}

#[test]
fn unknown_and_restored_placeholders_are_left_alone() {
    let mut map = PlaceholderMap::new();
    redact("CPF 526.018.159-06", &mut map);
    assert_eq!(
        restore("[CPF_9] [CNJ_1] [CPF_1]", &map),
        "[CPF_9] [CNJ_1] 526.018.159-06"
    );
}

#[test]
fn restoring_is_a_single_pass() {
    let mut map = PlaceholderMap::new();
    redact("[CPF_1] e CPF 526.018.159-06", &mut map);
    // The first original is the literal text "[CPF_1]"; restoring it must not chain into the real CPF.
    assert_eq!(restore("[LIT_1]", &map), "[CPF_1]");
}

#[test]
fn text_without_identifiers_is_unchanged() {
    let text = "Prazo de 15 dias úteis (art. 219 do CPC) para o recurso, em 10/12/2026.";
    assert_eq!(redacted(text), text);
}

#[derive(Default)]
struct Capture {
    requests: Mutex<Vec<CompletionRequest>>,
    embeds: Mutex<Vec<String>>,
    reply: Mutex<Option<AgentCompletion>>,
}

impl Capture {
    fn replying(content: &str, calls: Vec<ToolCall>) -> Arc<Self> {
        let capture = Self::default();
        *capture.reply.lock().unwrap() = Some(completion(content, calls));
        Arc::new(capture)
    }
}

fn completion(content: &str, tool_calls: Vec<ToolCall>) -> AgentCompletion {
    AgentCompletion {
        content: content.into(),
        provider: "fake".into(),
        model: "fake".into(),
        tool_calls,
        citations: vec![],
        finish_reason: None,
        usage: None,
        request_id: None,
        continuation: None,
    }
}

impl LlmProvider for Capture {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self.reply.lock().unwrap().clone();
        Box::pin(async move { reply.ok_or(LlmError::InvalidResponse) })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        self.embeds.lock().unwrap().push(request.text.clone());
        Box::pin(async {
            Ok(Embedding {
                model: "fake".into(),
                values: vec![0.0; 4],
            })
        })
    }
}

fn request(turns: Vec<AgentTurn>, options: CompletionOptions) -> CompletionRequest {
    CompletionRequest {
        tier: ModelTier::Fast,
        turns,
        tools: vec![],
        options,
    }
}

fn user(text: &str) -> AgentTurn {
    AgentTurn::Message(AgentMessage::text(MessageRole::User, text))
}

fn wrapped(capture: &Arc<Capture>) -> RedactingProvider<Capture> {
    RedactingProvider::new(Arc::clone(capture))
}

#[laravel::test]
async fn the_inner_provider_sees_placeholders_and_the_caller_gets_real_values_back() {
    let capture = Capture::replying("Contatar [CPF_1] por [EMAIL_1] ([CPF_7] é invenção).", vec![]);
    let turns = vec![user("Cliente CPF 526.018.159-06, e-mail joao.silva@exemplo.com.br")];
    let out = wrapped(&capture)
        .complete(&request(turns, CompletionOptions::default()))
        .await
        .unwrap();

    let sent = serde_json::to_string(&capture.requests.lock().unwrap()[0].turns).unwrap();
    assert!(sent.contains("[CPF_1]") && sent.contains("[EMAIL_1]"));
    assert!(!sent.contains("526.018.159-06") && !sent.contains("joao.silva"));
    assert_eq!(
        out.content,
        "Contatar 526.018.159-06 por joao.silva@exemplo.com.br ([CPF_7] é invenção)."
    );
}

#[laravel::test]
async fn tool_call_arguments_are_restored_and_tool_results_are_redacted_on_the_next_call() {
    let call = ToolCall {
        id: "c1".into(),
        name: "get_case".into(),
        arguments: json!({"case_number": "[CNJ_1]", "n": 3}),
    };
    let capture = Capture::replying("", vec![call.clone()]);
    let provider = wrapped(&capture);
    let case = "Processo 1017865-10.2023.8.26.0100";

    let first = provider
        .complete(&request(vec![user(case)], CompletionOptions::default()))
        .await
        .unwrap();
    assert_eq!(
        first.tool_calls[0].arguments,
        json!({"case_number": "1017865-10.2023.8.26.0100", "n": 3})
    );

    let continuation = ProviderContinuation {
        provider: "gemini".into(),
        model: "m".into(),
        opaque: vec![json!({"sig": "[CNJ_1]"})],
    };
    let turns = vec![
        user(case),
        AgentTurn::AssistantToolCalls {
            content: String::new(),
            calls: first.tool_calls.clone(),
            continuation: continuation.clone(),
        },
        AgentTurn::ToolResult {
            call_id: "c1".into(),
            name: "get_case".into(),
            result: json!({"cliente": {"cpf": "526.018.159-06"}}),
        },
    ];
    provider
        .complete(&request(turns, CompletionOptions::default()))
        .await
        .unwrap();

    let sent = capture.requests.lock().unwrap()[1].clone();
    let text = serde_json::to_string(&sent.turns).unwrap();
    assert!(!text.contains("526.018.159-06") && !text.contains("1017865-10"));
    assert!(text.contains(r#""cpf":"[CPF_1]""#) && text.contains(r#""case_number":"[CNJ_1]""#));
    let AgentTurn::AssistantToolCalls {
        continuation: sent_continuation,
        ..
    } = &sent.turns[1]
    else {
        panic!()
    };
    assert_eq!(
        serde_json::to_string(sent_continuation).unwrap(),
        serde_json::to_string(&continuation).unwrap()
    );
}

#[laravel::test]
async fn json_output_stays_valid_after_restore() {
    let plan = r#"{"objetivo":"Falar com [EMAIL_1] sobre [CNJ_1] e \"citar\" [LIT_1]","passos":["[CPF_1]"]}"#;
    let capture = Capture::replying(plan, vec![]);
    let options = CompletionOptions {
        response_mime_type: Some("application/json".into()),
        ..Default::default()
    };
    let text = "x [CPF_1] joao@ex.com 1017865-10.2023.8.26.0100 CPF 526.018.159-06";
    let out = wrapped(&capture)
        .complete(&request(vec![user(text)], options))
        .await
        .unwrap();
    let parsed: Value = serde_json::from_str(&out.content).expect("valid JSON");
    assert_eq!(parsed["passos"][0], "526.018.159-06");
    assert!(parsed["objetivo"].as_str().unwrap().contains("joao@ex.com"));
}

#[laravel::test]
async fn media_parts_pass_through_and_text_parts_are_redacted() {
    use app::services::agents::ContentPart;
    let capture = Capture::replying("ok", vec![]);
    let message = AgentMessage {
        role: MessageRole::User,
        content: "CPF 526.018.159-06".into(),
        parts: vec![
            ContentPart::Text {
                text: "fone (11) 99987-6543".into(),
            },
            ContentPart::Image {
                mime_type: "image/png".into(),
                data: "AAAA".into(),
            },
        ],
    };
    wrapped(&capture)
        .complete(&request(
            vec![AgentTurn::Message(message)],
            CompletionOptions::default(),
        ))
        .await
        .unwrap();
    let sent = serde_json::to_string(&capture.requests.lock().unwrap()[0].turns).unwrap();
    assert!(!sent.contains("99987") && !sent.contains("526.018") && sent.contains("AAAA"));
}

#[laravel::test]
async fn embeddings_are_redacted_one_way_for_documents_and_queries() {
    let capture = Capture::replying("", vec![]);
    let provider = wrapped(&capture);
    provider
        .embed(&EmbeddingRequest::document("Cliente 526.018.159-06 contratou"))
        .await
        .unwrap();
    provider
        .embed(&EmbeddingRequest::query("quem é 526.018.159-06?"))
        .await
        .unwrap();
    let sent = capture.embeds.lock().unwrap().clone();
    assert_eq!(
        sent,
        vec!["Cliente [CPF_1] contratou".to_string(), "quem é [CPF_1]?".to_string()]
    );
}

#[laravel::test]
async fn provider_errors_pass_through() {
    let capture = Arc::new(Capture::default());
    let result = wrapped(&capture)
        .complete(&request(vec![user("oi")], CompletionOptions::default()))
        .await;
    assert_eq!(result.unwrap_err(), LlmError::InvalidResponse);
}
