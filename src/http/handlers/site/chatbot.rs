use laravel::config::Section;
use laravel::prelude::*;
use serde_json::json;

use crate::config::services::Gemini;
use crate::http::middleware::resolve_firm::intake_firm;
use crate::models::{FaqItem, record_activity};
use crate::services::agents::gemini::GeminiTransport;
use crate::services::pii_redaction::factory;
use crate::services::site_assistant::{self, Turn};
use crate::support::i18n::SITE_CHATBOT_NOT_CONFIGURED_PT_BR;
use crate::support::practice_areas::PRACTICE_AREAS;

const CHATBOT_UNAVAILABLE: &str =
    "O assistente não está disponível agora. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\".";

/// The 503 the chat widget turns into an offer to talk to the team.
fn unavailable(reply: &str) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "unavailable": true, "reply": reply })),
    )
        .into_response()
}

/// One earlier turn of the website assistant conversation.
#[laravel::input]
pub struct ChatbotTurn {
    #[validate(
        required.message("Mensagem inválida."),
        one_of("user", "assistant").message("Mensagem inválida.")
    )]
    pub role: String,
    #[validate(
        required.message("Mensagem inválida."),
        max_length(2000).message("Use no máximo :max caracteres.")
    )]
    pub content: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ChatbotMessageForm {
    #[validate(
        required.message("Escreva sua pergunta."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub message: String,
    #[serde(default)]
    #[validate(max_items(40).message("A conversa ficou longa demais. Recomece a conversa."))]
    pub history: Vec<ChatbotTurn>,
}

fn visitor_turns(history: &[ChatbotTurn]) -> Vec<Turn> {
    history
        .iter()
        .map(|turn| Turn {
            from_visitor: turn.role == "user",
            content: turn.content.clone(),
        })
        .collect()
}

/// Logs the exchange metadata only, never the question or the answer (AGENTS.md rule 6).
async fn log_assistant_reply(
    firm_id: i64,
    completion: &crate::services::agents::AgentCompletion,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        None,
        "website_chatbot.reply",
        None,
        None,
        json!({
            "kind": "assistant_reply",
            "provider": completion.provider,
            "model": completion.model,
            "finish_reason": completion.finish_reason,
            "usage": completion.usage,
            "request_id": completion.request_id,
        }),
    )
    .await?;
    Ok(())
}

/// Website assistant (ADR 0010): answers from the site's content through Gemini and logs each
/// exchange metadata in `activity_log` (AGENTS.md rule 6). Without the paid-service opt-in and key it answers 503.
pub async fn store_chatbot_message(
    gemini: Section<Gemini>,
    transport: Inject<dyn GeminiTransport>,
    request: Request,
) -> laravel::Result<Response> {
    let firm = intake_firm(&request)?;
    if !site_assistant::effective_website_assistant_enabled(&gemini, Some(firm)) {
        return Ok(unavailable(SITE_CHATBOT_NOT_CONFIGURED_PT_BR));
    }
    let form: ChatbotMessageForm = request.validate().await?;
    let Some(provider) = factory::gemini(&gemini, transport.into()) else {
        return Ok(unavailable(SITE_CHATBOT_NOT_CONFIGURED_PT_BR));
    };
    let faq: Vec<FaqItem> = serde_json::from_value(firm.faq_items.clone()).unwrap_or_default();
    let history = visitor_turns(&form.history);
    let completion = match site_assistant::reply(
        provider.as_ref(),
        site_assistant::system_prompt(PRACTICE_AREAS, &faq),
        &history,
        &form.message,
    )
    .await
    {
        Ok(completion) => completion,
        Err(error) => {
            tracing::warn!(%error, "website assistant unavailable");
            return Ok(unavailable(CHATBOT_UNAVAILABLE));
        }
    };

    log_assistant_reply(firm.id, &completion).await?;

    Ok(Json(json!({ "reply": completion.content })).into_response())
}
