use std::sync::Arc;

use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::services::Gemini;
use crate::models::{Contact, Firm, Task, WhatsappMessage, WhatsappThread};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agent_runtime::{
    PortalVisibleCase, effective_erp_ai_enabled, load_portal_visible_cases_for_contact,
};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, LlmProvider, MessageRole,
};
use crate::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use crate::services::contact_intake::ConsentChoices;

use super::WhatsappClient;

const MAX_ASSISTANT_TURNS_PER_HOUR: i32 = 20;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct IntakeState {
    name: Option<String>,
    subject: Option<String>,
    urgency: Option<String>,
    #[serde(default)]
    privacy_notice_sent: bool,
    #[serde(default)]
    privacy_notice_version: Option<String>,
    #[serde(default)]
    privacy_acknowledged: bool,
}

#[derive(Deserialize)]
struct KnownClientAiResponse {
    reply: String,
    #[serde(default)]
    handover: bool,
    #[serde(default = "default_confidence")]
    confidence: String,
}

#[derive(Deserialize)]
struct IntakeAiResponse {
    reply: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    urgency: Option<String>,
    #[serde(default)]
    handover: bool,
    #[serde(default = "default_confidence")]
    confidence: String,
}

fn default_confidence() -> String {
    "high".to_string()
}

pub fn deterministic_privacy_notice(firm: &Firm) -> String {
    let contact_hint = firm
        .public_site_identity
        .as_ref()
        .and_then(|id| {
            id.revocation_email
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| id.revocation_phone.as_deref().filter(|s| !s.trim().is_empty()))
        })
        .or_else(|| firm.whatsapp_number.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or("nossos canais de atendimento");

    format!(
        "Olá! Este atendimento inicial de {} utiliza um assistente de inteligência artificial, e os dados enviados \
         podem ser processados por provedor terceirizado de IA apenas para triagem. Consulte nossa política de \
         privacidade (/privacidade) ou exerça seus direitos LGPD via {contact_hint}. \
         Responda para confirmar e continuar, ou envie SAIR para cancelar.",
        firm.name
    )
}

async fn claim_hourly_assistant_turn(firm_id: i64, phone_hash: &str, now: Timestamp) -> laravel::Result<bool> {
    let bucket_epoch = now.as_second() - now.as_second().rem_euclid(3600);
    let bucket_start = Timestamp::from_second(bucket_epoch).unwrap_or(now);
    let count = laravel::db::query!(
        "INSERT INTO whatsapp_hourly_turn_caps (firm_id, phone_hash, bucket_start, turn_count)
         VALUES ({firm_id}, {phone_hash}, {bucket_start}, 1)
         ON CONFLICT (firm_id, phone_hash, bucket_start)
         DO UPDATE SET turn_count = whatsapp_hourly_turn_caps.turn_count + 1
         WHERE whatsapp_hourly_turn_caps.turn_count < {MAX_ASSISTANT_TURNS_PER_HOUR}
         RETURNING turn_count"
    )
    .scalar::<i32>()
    .await?;
    Ok(count.is_some())
}

pub fn deterministic_fallback_message(firm: &Firm) -> String {
    let contact_hint = firm
        .public_site_identity
        .as_ref()
        .and_then(|id| {
            id.revocation_phone
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|p| format!("pelo telefone {p}"))
                .or_else(|| {
                    id.revocation_email
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|e| format!("pelo e-mail {e}"))
                })
        })
        .or_else(|| {
            firm.whatsapp_number
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|w| format!("pelo número {w}"))
        })
        .unwrap_or_else(|| "com nossa equipe de atendimento".to_string());

    format!(
        "Olá! Recebemos sua mensagem em {}. No momento nosso atendimento automático está indisponível. \
         Por favor, entre em contato {contact_hint} para falar com um advogado da equipe.",
        firm.name
    )
}

async fn send_assistant_reply(
    firm_id: i64,
    thread: &mut WhatsappThread,
    body: &str,
    message_type: &str,
    now: Timestamp,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    if thread.is_opted_out() || !thread.is_window_open(now) {
        return Ok(());
    }
    let to_phone = thread.phone_encrypted.as_str().to_string();
    let wamid = client.send_text(&to_phone, body).await?;
    let window_expires_at = thread.window_expires_at;

    create!(WhatsappMessage {
        firm_id: firm_id,
        thread_id: thread.id,
        contact_id: thread.contact_id,
        wamid: if wamid.is_empty() { None } else { Some(wamid) },
        direction: "outbound".to_string(),
        message_type: message_type.to_string(),
        sender_kind: "assistant".to_string(),
        sender_user_id: None,
        body_encrypted: body.to_string(),
        template_name: None,
        window_expires_at: window_expires_at,
        event_timestamp: now,
        delivery_status: "sent".to_string(),
        error_code: None,
    })
    .await?;

    update!(thread {
        last_message_at: Some(now),
    })
    .await?;

    Ok(())
}

async fn create_handover_task(firm_id: i64, thread: &mut WhatsappThread, reason: &str) -> laravel::Result<()> {
    if thread.needs_human_attention {
        return Ok(());
    }
    let claimed = laravel::db::query!(
        "UPDATE whatsapp_threads
         SET needs_human_attention = true, updated_at = now()
         WHERE firm_id = {firm_id} AND id = {thread.id} AND needs_human_attention = false
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    thread.needs_human_attention = true;
    if claimed.is_none() {
        return Ok(());
    }

    let contact_label = thread
        .contact_name_encrypted
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_else(|| "Contato WhatsApp".to_string());

    create!(Task {
        firm_id: firm_id,
        legal_case_id: None,
        assignee_id: None,
        area: "crm".to_string(),
        title: format!("Atendimento WhatsApp: {contact_label}"),
        description: Some(format!(
            "Solicitação de atendimento humano via WhatsApp (conversa #{}). Motivo: {reason}",
            thread.id
        )),
        status: "todo".to_string(),
        due_on: None,
        priority: "high".to_string(),
        created_by_id: None,
    })
    .await?;

    Ok(())
}

/// Flags an inbound message received after opt-out for staff review (no reply, no LLM).
pub async fn flag_post_opt_out_inbound(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<()> {
    create_handover_task(
        firm_id,
        thread,
        "Nova mensagem recebida após opt-out (PARAR/SAIR) no WhatsApp.",
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn ensure_intake_lead(
    firm_id: i64,
    thread: &mut WhatsappThread,
    wamid: &str,
    phone_verified: bool,
    privacy_acknowledged: bool,
    consent_text_version: Option<String>,
    name: Option<&str>,
    subject: Option<&str>,
    urgency: Option<&str>,
    raw_message: &str,
    needs_human_reply: bool,
) -> laravel::Result<bool> {
    let phone = thread.phone_encrypted.as_str().to_string();
    let fallback_name = thread
        .contact_name_encrypted
        .as_ref()
        .map(|n| n.as_str().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Lead WhatsApp".to_string());

    let lead_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(fallback_name);

    let description = match urgency.map(str::trim).filter(|s| !s.is_empty()) {
        Some(urg) => format!("Urgência: {urg}\n\nMensagem: {raw_message}"),
        None => raw_message.to_string(),
    };

    let outcome = channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            name: Some(lead_name),
            phone: Some(phone),
            phone_verified,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some(format!("whatsapp_thread:{}", thread.id)),
            external_id: Some(wamid.to_owned()),
            subject: subject.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            description: Some(description),
            interaction_kind: Some("whatsapp".to_owned()),
            privacy_acknowledged,
            consents: ConsentChoices {
                sensitive_data: false,
                newsletter: false,
                text_version: consent_text_version,
            },
            whatsapp_thread_id: Some(thread.id),
            needs_human_reply,
            ..Default::default()
        },
    )
    .await?;

    if outcome.dropped_by_cap || outcome.contact_id <= 0 {
        tracing::info!(firm_id, thread_id = thread.id, "whatsapp.intake.dropped_by_cap");
        return Ok(false);
    }

    if thread.contact_id != Some(outcome.contact_id) {
        update!(thread {
            contact_id: Some(outcome.contact_id),
        })
        .await?;
    }
    laravel::db::query!(
        "UPDATE whatsapp_messages
         SET contact_id = {outcome.contact_id}
         WHERE firm_id = {firm_id} AND thread_id = {thread.id} AND contact_id IS NULL"
    )
    .update()
    .await?;
    Ok(true)
}

async fn record_known_contact_capture(
    firm_id: i64,
    thread: &WhatsappThread,
    contact: &Contact,
    wamid: &str,
    inbound_text: &str,
    needs_human_reply: bool,
) -> laravel::Result<()> {
    channel_capture::capture(
        firm_id,
        CaptureChannel::Whatsapp,
        CaptureSender {
            contact_id: Some(contact.id),
            name: Some(contact.name.clone()),
            email: contact.email.clone(),
            email_verified: contact.email.is_some(),
            phone: Some(thread.phone_encrypted.as_str().to_string()),
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some(format!("whatsapp_thread:{}", thread.id)),
            external_id: Some(wamid.to_owned()),
            description: Some(inbound_text.to_owned()),
            interaction_kind: Some("whatsapp".to_owned()),
            whatsapp_thread_id: Some(thread.id),
            needs_human_reply,
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

fn known_client_response_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "reply": { "type": "string" },
            "handover": { "type": "boolean" },
            "confidence": { "type": "string", "enum": ["high", "low"] }
        },
        "required": ["reply", "handover", "confidence"],
        "additionalProperties": false
    })
}

fn intake_response_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "reply": { "type": "string" },
            "name": { "type": ["string", "null"] },
            "subject": { "type": ["string", "null"] },
            "urgency": { "type": ["string", "null"] },
            "handover": { "type": "boolean" },
            "confidence": { "type": "string", "enum": ["high", "low"] }
        },
        "required": ["reply", "handover", "confidence"],
        "additionalProperties": false
    })
}

fn build_portal_context_prompt(cases: &[PortalVisibleCase]) -> String {
    if cases.is_empty() {
        return "Nenhum processo habilitado para consulta no Portal do Cliente foi encontrado para este contato."
            .to_string();
    }
    let json_text = serde_json::to_string_pretty(cases).unwrap_or_else(|_| "[]".to_string());
    format!("Processos visíveis no Portal do Cliente (use APENAS estes dados):\n{json_text}")
}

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
