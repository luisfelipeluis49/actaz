//! What staff change while the model writes its answer (#519, ADR 0060). The answer is built from what was true before.

use app::models::Contact;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::kept_apart::{NOTE, Talk, set_level};
use super::{app_with_whatsapp_and_gemini, completion};

const FIXED: &str = "Uma pessoa da nossa equipe vai responder";

/// Answers with what it was told, after staff have run `change` with `id` as `$1`.
struct SlowModel {
    change: &'static str,
    id: i64,
}

impl LlmProvider for SlowModel {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let connection = db::default_connection().unwrap();
            let changed = connection.query(self.change).bind(self.id).update().await.unwrap();
            assert!(changed > 0, "{}", self.change);
            Ok(completion(
                r#"{"reply":"MUDOU-resumo","handover":false,"confidence":"high"}"#,
            ))
        })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

/// The answer to a client while staff change something.
async fn answer_during(talk: &Talk, number: i64, change: &'static str, id: i64) -> String {
    let model = Arc::new(SlowModel { change, id });
    let answer = talk.asks_model(number, "Como está?", model).await;
    assert!(!answer.contains("MUDOU"), "{change}: {answer}");
    answer
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_case_that_may_no_longer_be_told_is_not_sent(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let case = talk.case("MUDOU", "normal").await?.id;
    let raise = "UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = $1";
    assert!(answer_during(&talk, 1, raise, case).await.contains(NOTE));

    // Withdrawn from the portal too: a person answers.
    set_level(case, "normal").await?;
    let withdraw = "UPDATE legal_cases SET portal_enabled = false WHERE id = $1";
    let answer = answer_during(&talk, 2, withdraw, case).await;
    assert!(answer.contains(FIXED) && !answer.contains(NOTE), "{answer}");
    Ok(())
}

/// The case stays, but one of its items is withdrawn or changed.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn an_item_that_was_withdrawn_is_not_sent(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let case = talk.case("MUDOU", "normal").await?.id;
    let changes = [
        "UPDATE publications SET portal_visible = false WHERE legal_case_id = $1",
        "UPDATE deadlines SET portal_visible = false WHERE legal_case_id = $1",
        "UPDATE document_requirements SET portal_requested = false WHERE legal_case_id = $1",
        "UPDATE legal_cases SET portal_status_summary_encrypted = NULL WHERE id = $1",
    ];
    for (number, change) in (1..).zip(changes) {
        let answer = answer_during(&talk, number, change, case).await;
        assert!(answer.contains(FIXED), "{change}: {answer}");
    }
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_case_given_to_another_client_is_not_sent(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let case = talk.case("MUDOU", "normal").await?.id;
    create!(Contact::factory() { firm_id: talk.firm.id, name: "Cliente Seguinte" }).await?;
    let give = "UPDATE legal_cases SET contact_id = (SELECT max(id) FROM contacts) WHERE id = $1";
    let answer = answer_during(&talk, 1, give, case).await;
    assert!(answer.contains(FIXED), "{answer}");
    Ok(())
}
