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

/// Return only the resolved firm's public FAQ entries for browser-side semantic matching.
const CHATBOT_UNAVAILABLE: &str =
    "O assistente não está disponível agora. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\".";
fn chatbot_not_configured() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "unavailable": true, "reply": SITE_CHATBOT_NOT_CONFIGURED_PT_BR })),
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

/// Website assistant (ADR 0010): answers from the site's content through Gemini and logs each
/// exchange metadata in `activity_log` (AGENTS.md rule 6). Without the paid-service opt-in and key it answers 503.
pub async fn store_chatbot_message(
    gemini: Section<Gemini>,
    transport: Inject<dyn GeminiTransport>,
    request: Request,
) -> laravel::Result<Response> {
    let firm = intake_firm(&request)?;
    if !site_assistant::effective_website_assistant_enabled(&gemini, Some(firm)) {
        return Ok(chatbot_not_configured());
    }
    let form: ChatbotMessageForm = request.validate().await?;
    let Some(provider) = factory::gemini(&gemini, transport.into()) else {
        return Ok(chatbot_not_configured());
    };
    let faq: Vec<FaqItem> = serde_json::from_value(firm.faq_items.clone()).unwrap_or_default();
    let history: Vec<Turn> = form
        .history
        .iter()
        .map(|turn| Turn {
            from_visitor: turn.role == "user",
            content: turn.content.clone(),
        })
        .collect();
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
            return Ok(chatbot_unavailable());
        }
    };

    record_activity(
        Some(firm.id),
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

    Ok(Json(json!({ "reply": completion.content })).into_response())
}

fn chatbot_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "unavailable": true, "reply": CHATBOT_UNAVAILABLE })),
    )
        .into_response()
}
