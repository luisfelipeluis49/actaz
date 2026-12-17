use crate::config::services::Gemini;
use crate::models::{Contact, Firm, WhatsappThread};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agent_runtime::{effective_erp_ai_enabled, load_portal_visible_cases_for_contact};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, LlmProvider, MessageRole,
};
use crate::services::channel_capture::{self};
use crate::services::whatsapp::WhatsappClient;
use laravel::model::update;
use laravel::time::Timestamp;
use std::sync::Arc;

use super::intake::{
    build_portal_context_prompt, ensure_intake_lead, intake_response_schema, known_client_response_schema,
    record_known_contact_capture,
};
use super::replies::{
    claim_hourly_assistant_turn, create_handover_task, deterministic_fallback_message, deterministic_privacy_notice,
    send_assistant_reply,
};
use super::{IntakeAiResponse, IntakeState, KnownClientAiResponse};

pub async fn claim_privacy_notice(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<bool> {
    let claimed = laravel::db::transaction(async |tx| {
        let row = tx
            .query(
                "SELECT ai_intake_state_encrypted
                 FROM whatsapp_threads
                 WHERE firm_id = $1 AND id = $2
                 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(thread.id)
            .select_one_as::<(Option<String>,)>()
            .await?;

        let Some((enc_opt,)) = row else {
            return Ok(false);
        };

        let mut state: IntakeState = enc_opt
            .as_deref()
            .and_then(|cipher| laravel::crypt::decrypt_string(cipher).ok())
            .and_then(|plain| serde_json::from_str(&plain).ok())
            .unwrap_or_default();

        if state.privacy_notice_sent {
            return Ok(false);
        }

        state.privacy_notice_sent = true;
        state.privacy_notice_version = Some(channel_capture::consent_text_version().to_string());
        let plain = serde_json::to_string(&state).unwrap_or_default();
        let encrypted = laravel::crypt::encrypt_string(&plain)?;

        tx.query(
            "UPDATE whatsapp_threads
             SET ai_intake_state_encrypted = $3, updated_at = now()
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(thread.id)
        .bind(encrypted)
        .update()
        .await?;

        Ok(true)
    })
    .await?;

    if let Some(updated) = WhatsappThread::find(thread.id).await? {
        *thread = updated;
    }
    Ok(claimed)
}

/// Handles an inbound WhatsApp message after persistence and opt-out checks (#61, ADR 0060).
#[allow(clippy::too_many_arguments)]
pub async fn handle_inbound(
    firm: &Firm,
    thread: &mut WhatsappThread,
    matched_contact: Option<&Contact>,
    phone_verified: bool,
    wamid: &str,
    inbound_text: &str,
    now: Timestamp,
    client: &Arc<dyn WhatsappClient>,
    gemini: &Gemini,
    llm_provider: Option<&Arc<dyn LlmProvider>>,
) -> laravel::Result<()> {
    Box::pin(async move {
        // Privacy notice gate for unknown senders before any AI exchange.
        let mut intake_state: IntakeState = if matched_contact.is_none() {
            thread
                .ai_intake_state_encrypted
                .as_ref()
                .and_then(|enc| serde_json::from_str(enc.as_str()).ok())
                .unwrap_or_default()
        } else {
            IntakeState::default()
        };

        let ai_gate_on = effective_erp_ai_enabled(gemini, Some(firm)) && llm_provider.is_some();

        if ai_gate_on && matched_contact.is_none() && !intake_state.privacy_notice_sent {
            if claim_privacy_notice(firm.id, thread).await? {
                let notice = deterministic_privacy_notice(firm);
                send_assistant_reply(firm.id, thread, &notice, "text", now, client).await?;
            }
            return Ok(());
        }

        if ai_gate_on && matched_contact.is_none() && intake_state.privacy_notice_sent && !intake_state.privacy_acknowledged {
            intake_state.privacy_acknowledged = true;
            if intake_state.privacy_notice_version.is_none() {
                intake_state.privacy_notice_version = Some(channel_capture::consent_text_version().to_string());
            }
            let state_json_str = serde_json::to_string(&intake_state).unwrap_or_default();
            update!(thread {
                ai_intake_state_encrypted: Some(state_json_str),
            })
            .await?;
        }

        if !ai_gate_on {
            if let Some(contact) = matched_contact {
                record_known_contact_capture(firm.id, thread, contact, wamid, inbound_text, true).await?;
            } else {
                let captured = ensure_intake_lead(
                    firm.id,
                    thread,
                    wamid,
                    phone_verified,
                    intake_state.privacy_acknowledged,
                    intake_state.privacy_notice_version.clone(),
                    None,
                    Some("Contato via WhatsApp"),
                    None,
                    inbound_text,
                    true,
                )
                .await?;
                if !captured {
                    return Ok(());
                }
            }
            let fallback = deterministic_fallback_message(firm);
            send_assistant_reply(firm.id, thread, &fallback, "fallback", now, client).await?;
            return Ok(());
        }

        if !claim_hourly_assistant_turn(firm.id, &thread.phone_hash, now).await? {
            if let Some(contact) = matched_contact {
                record_known_contact_capture(firm.id, thread, contact, wamid, inbound_text, true).await?;
                create_handover_task(firm.id, thread, "Limite horário de mensagens do assistente atingido.").await?;
            } else {
                let captured = ensure_intake_lead(
                    firm.id,
                    thread,
                    wamid,
                    phone_verified,
                    intake_state.privacy_acknowledged,
                    intake_state.privacy_notice_version.clone(),
                    None,
                    Some("Contato via WhatsApp"),
                    None,
                    inbound_text,
                    true,
                )
                .await?;
                if !captured {
                    return Ok(());
                }
                create_handover_task(firm.id, thread, "Limite horário de mensagens do assistente atingido.").await?;
            }
            let fallback = deterministic_fallback_message(firm);
            send_assistant_reply(firm.id, thread, &fallback, "fallback", now, client).await?;
            return Ok(());
        }

        let firm_settings = FirmRoutingSettings::from_firm(firm);
        let usage = FirmMonthlyUsage::load(firm.id).await?;
        let decision = match agent_routing::select(
            &RoutingPurpose::Outro,
            &RoutingFeatures {
                estimated_input_chars: inbound_text.len(),
                is_read_only: false,
                ..Default::default()
            },
            &firm_settings,
            &usage,
        ) {
            Ok(d) => d,
            Err(_) => {
                if let Some(contact) = matched_contact {
                    record_known_contact_capture(firm.id, thread, contact, wamid, inbound_text, true).await?;
                } else {
                    let captured = ensure_intake_lead(
                        firm.id,
                        thread,
                        wamid,
                        phone_verified,
                        intake_state.privacy_acknowledged,
                        intake_state.privacy_notice_version.clone(),
                        None,
                        Some("Contato via WhatsApp"),
                        None,
                        inbound_text,
                        true,
                    )
                    .await?;
                    if !captured {
                        return Ok(());
                    }
                }
                let fallback = deterministic_fallback_message(firm);
                send_assistant_reply(firm.id, thread, &fallback, "fallback", now, client).await?;
                return Ok(());
            }
        };

        let provider = llm_provider.expect("checked above");

        if let Some(contact) = matched_contact {
            let cases = load_portal_visible_cases_for_contact(firm.id, contact.id).await?;
            let context_text = build_portal_context_prompt(&cases);
            let system_prompt = format!(
                "Você é o assistente virtual de WhatsApp do escritório {}. \
                 Responda em português brasileiro (pt-BR), de forma cordial, clara e objetiva.\n\
                 REGRAS ESTRITAS:\n\
                 1. Responda APENAS com base nos processos visíveis no Portal do Cliente fornecidos abaixo.\n\
                 2. NUNCA dê aconselhamento jurídico, NUNCA prometa resultados e NUNCA faça previsões de êxito (Provimento OAB 205/2021).\n\
                 3. Informe solicitações de documentos em aberto caso existam no contexto.\n\
                 4. Se o cliente pedir atendimento humano, fizer pergunta fora do contexto visível ou você tiver baixa confiança, \
                    defina handover=true e confidence=\"low\".\n\
                 5. Não altere nem crie nenhum registro.\n\n{context_text}",
                firm.name
            );
            let req = CompletionRequest {
                tier: decision.tier,
                turns: vec![
                    AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
                    AgentTurn::Message(AgentMessage::text(MessageRole::User, inbound_text.to_string())),
                ],
                tools: Vec::new(),
                options: CompletionOptions {
                    temperature: Some(0.2),
                    max_output_tokens: Some(800),
                    thinking_level: None,
                    response_mime_type: Some("application/json".to_string()),
                    response_schema: Some(known_client_response_schema()),
                },
            };

            let completion = match provider.complete(&req).await {
                Ok(c) => c,
                Err(_) => {
                    record_known_contact_capture(firm.id, thread, contact, wamid, inbound_text, true).await?;
                    create_handover_task(firm.id, thread, "Erro no provedor de IA durante atendimento WhatsApp.")
                        .await?;
                    let fallback = deterministic_fallback_message(firm);
                    send_assistant_reply(firm.id, thread, &fallback, "fallback", now, client).await?;
                    return Ok(());
                }
            };

            let tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
            agent_routing::record_usage_event(
                firm.id,
                &RoutingPurpose::Outro,
                decision.tier,
                Some(&completion.model),
                tokens,
            )
            .await?;

            let parsed: KnownClientAiResponse = match serde_json::from_str(&completion.content) {
                Ok(v) => v,
                Err(_) => KnownClientAiResponse {
                    reply: deterministic_fallback_message(firm),
                    handover: true,
                    confidence: "low".to_string(),
                },
            };

            let needs_human = parsed.handover || parsed.confidence == "low";
            record_known_contact_capture(firm.id, thread, contact, wamid, inbound_text, needs_human).await?;
            if needs_human {
                create_handover_task(firm.id, thread, "Cliente solicitou atendimento humano ou dúvida fora do portal.")
                    .await?;
            }

            let reply = if parsed.reply.trim().is_empty() {
                deterministic_fallback_message(firm)
            } else {
                parsed.reply
            };
            send_assistant_reply(firm.id, thread, &reply, "text", now, client).await?;
        } else {
            let mut state = intake_state;

            let state_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
            let system_prompt = format!(
                "Você é o assistente de triagem inicial via WhatsApp do escritório {}. \
                 Responda em português brasileiro (pt-BR).\n\
                 REGRAS ESTRITAS:\n\
                 1. Este número ainda não foi identificado como cliente. NUNCA revele dados de processos.\n\
                 2. Colete de forma educada: nome completo, assunto jurídico e urgência.\n\
                 3. NUNCA dê aconselhamento jurídico e NUNCA prometa resultados (Provimento OAB 205/2021).\n\
                 4. Se o interessado pedir atendimento humano ou houver baixa confiança, defina handover=true.\n\
                 Estado já coletado: {state_json}",
                firm.name
            );

            let req = CompletionRequest {
                tier: decision.tier,
                turns: vec![
                    AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
                    AgentTurn::Message(AgentMessage::text(MessageRole::User, inbound_text.to_string())),
                ],
                tools: Vec::new(),
                options: CompletionOptions {
                    temperature: Some(0.2),
                    max_output_tokens: Some(800),
                    thinking_level: None,
                    response_mime_type: Some("application/json".to_string()),
                    response_schema: Some(intake_response_schema()),
                },
            };

            let completion = match provider.complete(&req).await {
                Ok(c) => c,
                Err(_) => {
                    let captured = ensure_intake_lead(
                        firm.id,
                        thread,
                        wamid,
                        phone_verified,
                        state.privacy_acknowledged,
                        state.privacy_notice_version.clone(),
                        None,
                        Some("Contato via WhatsApp"),
                        None,
                        inbound_text,
                        true,
                    )
                    .await?;
                    if !captured {
                        return Ok(());
                    }
                    create_handover_task(firm.id, thread, "Erro no provedor de IA na triagem WhatsApp.").await?;
                    let fallback = deterministic_fallback_message(firm);
                    send_assistant_reply(firm.id, thread, &fallback, "fallback", now, client).await?;
                    return Ok(());
                }
            };

            let tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
            agent_routing::record_usage_event(
                firm.id,
                &RoutingPurpose::Outro,
                decision.tier,
                Some(&completion.model),
                tokens,
            )
            .await?;

            let parsed: IntakeAiResponse = match serde_json::from_str(&completion.content) {
                Ok(v) => v,
                Err(_) => IntakeAiResponse {
                    reply: deterministic_fallback_message(firm),
                    name: None,
                    subject: None,
                    urgency: None,
                    handover: true,
                    confidence: "low".to_string(),
                },
            };

            if let Some(n) = parsed.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                state.name = Some(n.to_string());
            }
            if let Some(s) = parsed.subject.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                state.subject = Some(s.to_string());
            }
            if let Some(u) = parsed.urgency.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                state.urgency = Some(u.to_string());
            }

            let state_json_str = serde_json::to_string(&state).unwrap_or_default();
            update!(thread {
                ai_intake_state_encrypted: Some(state_json_str),
            })
            .await?;

            let needs_human = parsed.handover || parsed.confidence == "low";
            if !phone_verified || state.name.is_some() || state.subject.is_some() || needs_human {
                let captured = ensure_intake_lead(
                    firm.id,
                    thread,
                    wamid,
                    phone_verified,
                    state.privacy_acknowledged,
                    state.privacy_notice_version.clone(),
                    state.name.as_deref(),
                    state.subject.as_deref(),
                    state.urgency.as_deref(),
                    inbound_text,
                    needs_human,
                )
                .await?;
                if !captured {
                    return Ok(());
                }
            }

            if needs_human {
                create_handover_task(firm.id, thread, "Triagem WhatsApp solicitou atendimento humano.").await?;
            }

            let reply = if parsed.reply.trim().is_empty() {
                deterministic_fallback_message(firm)
            } else {
                parsed.reply
            };
            send_assistant_reply(firm.id, thread, &reply, "text", now, client).await?;
        }

        Ok(())
    })
    .await
}
