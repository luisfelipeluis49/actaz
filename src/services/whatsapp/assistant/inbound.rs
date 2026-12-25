use crate::config::services::Gemini;
use crate::models::{Contact, Firm, WhatsappThread};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agent_runtime::{
    PortalVisibleCase, effective_erp_ai_enabled, has_cases_kept_from_whatsapp, load_cases_told_on_whatsapp,
};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, LlmProvider, MessageRole, ModelTier,
};
use crate::services::channel_capture::{self};
use crate::services::whatsapp::{WhatsappClient, sender};
use laravel::db::Transaction;
use laravel::model::update;
use laravel::time::Timestamp;
use std::sync::Arc;

use super::intake::{
    build_portal_context_prompt, ensure_intake_lead, intake_response_schema, known_client_response_schema,
    record_known_contact_capture,
};
use super::kept_apart::{asks_for_a_person, portal_note};
use super::replies::{
    claim_hourly_assistant_turn, create_handover_task, deterministic_fallback_message, deterministic_privacy_notice,
    send_assistant_reply,
};
use super::waiting::{claim_human_attention, claim_window_answer, mark_waiting, release_window_answer};
use super::{IntakeAiResponse, IntakeState, KnownClientAiResponse};

const HOURLY_LIMIT_HANDOVER: &str = "Limite horário de mensagens do assistente atingido.";
const KNOWN_CLIENT_ERROR_HANDOVER: &str = "Erro no provedor de IA durante atendimento WhatsApp.";
const INTAKE_ERROR_HANDOVER: &str = "Erro no provedor de IA na triagem WhatsApp.";
const KNOWN_CLIENT_HANDOVER: &str = "Cliente solicitou atendimento humano ou dúvida fora do portal.";
const INTAKE_HANDOVER: &str = "Triagem WhatsApp solicitou atendimento humano.";

pub async fn claim_privacy_notice(firm_id: i64, thread: &mut WhatsappThread) -> laravel::Result<bool> {
    let thread_id = thread.id;
    let claimed = laravel::db::transaction(async |tx| claim_privacy_notice_tx(tx, firm_id, thread_id).await).await?;

    if let Some(updated) = WhatsappThread::find(thread.id).await? {
        *thread = updated;
    }
    Ok(claimed)
}

async fn claim_privacy_notice_tx(tx: &mut Transaction<'_>, firm_id: i64, thread_id: i64) -> laravel::Result<bool> {
    let row = tx
        .query(
            "SELECT ai_intake_state_encrypted
             FROM whatsapp_threads
             WHERE firm_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(thread_id)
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
    .bind(thread_id)
    .bind(encrypted)
    .update()
    .await?;
    Ok(true)
}

/// One inbound message being handled; the thread is passed separately because steps mutate it.
struct Inbound<'a> {
    firm: &'a Firm,
    contact: Option<&'a Contact>,
    phone_verified: bool,
    wamid: &'a str,
    text: &'a str,
    now: Timestamp,
    client: &'a Arc<dyn WhatsappClient>,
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
    let inbound = Inbound {
        firm,
        contact: matched_contact,
        phone_verified,
        wamid,
        text: inbound_text,
        now,
        client,
    };
    Box::pin(inbound.run(thread, gemini, llm_provider)).await
}

impl Inbound<'_> {
    async fn run(
        &self,
        thread: &mut WhatsappThread,
        gemini: &Gemini,
        llm_provider: Option<&Arc<dyn LlmProvider>>,
    ) -> laravel::Result<()> {
        // Privacy notice gate for unknown senders before any AI exchange.
        let mut state = self.initial_state(thread);
        let ai_gate_on = effective_erp_ai_enabled(gemini, Some(self.firm)) && llm_provider.is_some();
        if ai_gate_on && self.contact.is_none() {
            if !state.privacy_notice_sent {
                return self.send_privacy_notice(thread).await;
            }
            if !state.privacy_acknowledged {
                acknowledge_privacy(thread, &mut state).await?;
            }
        }
        let Some(provider) = llm_provider.filter(|_| ai_gate_on) else {
            return self.fallback_flow(thread, &state, None).await;
        };
        if !claim_hourly_assistant_turn(self.firm.id, &thread.phone_hash, self.now).await? {
            return self.fallback_flow(thread, &state, Some(HOURLY_LIMIT_HANDOVER)).await;
        }
        let Some(tier) = self.route_tier().await? else {
            return self.fallback_flow(thread, &state, None).await;
        };
        match self.contact {
            Some(contact) => self.known_client_turn(thread, contact, provider, tier).await,
            None => self.intake_turn(thread, state, provider, tier).await,
        }
    }

    fn initial_state(&self, thread: &WhatsappThread) -> IntakeState {
        if self.contact.is_some() {
            return IntakeState::default();
        }
        thread
            .ai_intake_state_encrypted
            .as_ref()
            .and_then(|enc| serde_json::from_str(enc.as_str()).ok())
            .unwrap_or_default()
    }

    async fn reply(&self, thread: &mut WhatsappThread, body: &str) -> laravel::Result<()> {
        send_assistant_reply(self.firm.id, thread, body, "text", "assistant", self.now, self.client).await
    }

    async fn send_privacy_notice(&self, thread: &mut WhatsappThread) -> laravel::Result<()> {
        if claim_privacy_notice(self.firm.id, thread).await? {
            let notice = deterministic_privacy_notice(self.firm);
            self.reply(thread, &notice).await?;
        }
        Ok(())
    }

    /// Records the message as a lead (or known-contact capture) before a deterministic reply.
    async fn capture_for_fallback(&self, thread: &mut WhatsappThread, state: &IntakeState) -> laravel::Result<bool> {
        if let Some(contact) = self.contact {
            record_known_contact_capture(self.firm.id, thread, contact, self.wamid, self.text, true).await?;
            return Ok(true);
        }
        ensure_intake_lead(
            self.firm.id,
            thread,
            self.wamid,
            self.phone_verified,
            state.privacy_acknowledged,
            state.privacy_notice_version.clone(),
            None,
            Some("Contato via WhatsApp"),
            None,
            self.text,
            true,
        )
        .await
    }

    /// Without an assistant: capture the message, mark the conversation as waiting and answer once per window.
    async fn fallback_flow(
        &self,
        thread: &mut WhatsappThread,
        state: &IntakeState,
        handover_reason: Option<&str>,
    ) -> laravel::Result<()> {
        if !self.capture_for_fallback(thread, state).await? {
            // Over the daily cap: still waiting, but no more notices or answers.
            claim_human_attention(self.firm.id, thread).await?;
            return Ok(());
        }
        if let Some(reason) = handover_reason {
            create_handover_task(self.firm.id, thread, reason).await?;
        }
        mark_waiting(self.firm.id, thread).await?;
        self.answer_once(thread).await
    }

    async fn answer_once(&self, thread: &mut WhatsappThread) -> laravel::Result<()> {
        if !claim_window_answer(self.firm.id, thread.id, self.now).await? {
            return Ok(());
        }
        let body = deterministic_fallback_message(self.firm);
        let sent = send_assistant_reply(self.firm.id, thread, &body, "fallback", "system", self.now, self.client).await;
        if sent.is_err() {
            release_window_answer(self.firm.id, thread.id).await?;
        }
        sent
    }

    async fn route_tier(&self) -> laravel::Result<Option<ModelTier>> {
        let firm_settings = FirmRoutingSettings::from_firm(self.firm);
        let usage = FirmMonthlyUsage::load(self.firm.id).await?;
        let features = RoutingFeatures {
            estimated_input_chars: self.text.len(),
            is_read_only: false,
            ..Default::default()
        };
        let decision = agent_routing::select(&RoutingPurpose::Outro, &features, &firm_settings, &usage);
        Ok(decision.ok().map(|d| d.tier))
    }

    /// Runs the completion and records usage; `None` when the provider failed.
    async fn complete(
        &self,
        provider: &Arc<dyn LlmProvider>,
        tier: ModelTier,
        system_prompt: String,
        schema: serde_json::Value,
    ) -> laravel::Result<Option<String>> {
        let req = completion_request(tier, system_prompt, self.text, schema);
        let Ok(completion) = provider.complete(&req).await else {
            return Ok(None);
        };
        let tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
        agent_routing::record_usage_event(
            self.firm.id,
            &RoutingPurpose::Outro,
            tier,
            Some(&completion.model),
            tokens,
        )
        .await?;
        Ok(Some(completion.content))
    }

    async fn send_ai_reply(&self, thread: &mut WhatsappThread, reply: String) -> laravel::Result<()> {
        let reply = if reply.trim().is_empty() {
            // The fixed answer says a person will answer, so one has to know.
            mark_waiting(self.firm.id, thread).await?;
            deterministic_fallback_message(self.firm)
        } else {
            reply
        };
        self.reply(thread, &reply).await
    }

    async fn known_client_turn(
        &self,
        thread: &mut WhatsappThread,
        contact: &Contact,
        provider: &Arc<dyn LlmProvider>,
        tier: ModelTier,
    ) -> laravel::Result<()> {
        let cases = load_cases_told_on_whatsapp(self.firm.id, contact.id).await?;
        let prompt = known_client_system_prompt(&self.firm.name, &build_portal_context_prompt(&cases));
        let schema = known_client_response_schema();
        let Some(content) = self.complete(provider, tier, prompt, schema).await? else {
            let state = IntakeState::default();
            return self
                .fallback_flow(thread, &state, Some(KNOWN_CLIENT_ERROR_HANDOVER))
                .await;
        };
        let parsed: KnownClientAiResponse = serde_json::from_str(&content).unwrap_or_else(|_| KnownClientAiResponse {
            reply: deterministic_fallback_message(self.firm),
            handover: true,
            confidence: "low".to_string(),
        });
        let needs_human = parsed.handover || parsed.confidence == "low" || asks_for_a_person(self.text);
        record_known_contact_capture(self.firm.id, thread, contact, self.wamid, self.text, needs_human).await?;
        if needs_human {
            create_handover_task(self.firm.id, thread, KNOWN_CLIENT_HANDOVER).await?;
        }
        self.send_if_still_true(thread, contact, &cases, parsed.reply, needs_human)
            .await
    }

    /// Reads everything again right before the send: staff may have changed a level, an item, the client of a case or the
    /// phone of the contact while the model was writing. An answer built from something else is dropped.
    async fn send_if_still_true(
        &self,
        thread: &mut WhatsappThread,
        contact: &Contact,
        told: &[PortalVisibleCase],
        answer: String,
        needs_human: bool,
    ) -> laravel::Result<()> {
        if sender::current_contact(thread).await?.is_none() {
            return self.send_ai_reply(thread, String::new()).await;
        }
        let is_unchanged = load_cases_told_on_whatsapp(self.firm.id, contact.id).await? == told;
        let answer = if is_unchanged { answer } else { String::new() };
        if !has_cases_kept_from_whatsapp(self.firm.id, contact.id).await? {
            return self.send_ai_reply(thread, answer).await;
        }
        // Told of no case, the model would say that the client has none.
        let answer = if told.is_empty() { "" } else { answer.trim() };
        let note = portal_note(self.firm, needs_human);
        let body = match answer {
            "" => note,
            answer => format!("{answer}\n\n{note}"),
        };
        self.reply(thread, &body).await
    }

    async fn intake_turn(
        &self,
        thread: &mut WhatsappThread,
        mut state: IntakeState,
        provider: &Arc<dyn LlmProvider>,
        tier: ModelTier,
    ) -> laravel::Result<()> {
        let state_json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
        let prompt = intake_system_prompt(&self.firm.name, &state_json);
        let Some(content) = self.complete(provider, tier, prompt, intake_response_schema()).await? else {
            return self.fallback_flow(thread, &state, Some(INTAKE_ERROR_HANDOVER)).await;
        };
        let parsed = parse_intake_response(&content, self.firm);
        merge_intake_fields(&mut state, &parsed);
        persist_state(thread, &state).await?;

        let needs_human = parsed.handover || parsed.confidence == "low";
        let has_details = state.name.is_some() || state.subject.is_some();
        if (!self.phone_verified || has_details || needs_human)
            && !self.capture_intake_lead(thread, &state, needs_human).await?
        {
            return Ok(());
        }
        if needs_human {
            create_handover_task(self.firm.id, thread, INTAKE_HANDOVER).await?;
        }
        self.send_ai_reply(thread, parsed.reply).await
    }

    async fn capture_intake_lead(
        &self,
        thread: &mut WhatsappThread,
        state: &IntakeState,
        needs_human: bool,
    ) -> laravel::Result<bool> {
        ensure_intake_lead(
            self.firm.id,
            thread,
            self.wamid,
            self.phone_verified,
            state.privacy_acknowledged,
            state.privacy_notice_version.clone(),
            state.name.as_deref(),
            state.subject.as_deref(),
            state.urgency.as_deref(),
            self.text,
            needs_human,
        )
        .await
    }
}

async fn acknowledge_privacy(thread: &mut WhatsappThread, state: &mut IntakeState) -> laravel::Result<()> {
    state.privacy_acknowledged = true;
    if state.privacy_notice_version.is_none() {
        state.privacy_notice_version = Some(channel_capture::consent_text_version().to_string());
    }
    persist_state(thread, state).await
}

async fn persist_state(thread: &mut WhatsappThread, state: &IntakeState) -> laravel::Result<()> {
    let state_json_str = serde_json::to_string(state).unwrap_or_default();
    update!(thread {
        ai_intake_state_encrypted: Some(state_json_str),
    })
    .await?;
    Ok(())
}

fn parse_intake_response(content: &str, firm: &Firm) -> IntakeAiResponse {
    serde_json::from_str(content).unwrap_or_else(|_| IntakeAiResponse {
        reply: deterministic_fallback_message(firm),
        name: None,
        subject: None,
        urgency: None,
        handover: true,
        confidence: "low".to_string(),
    })
}

fn merge_intake_fields(state: &mut IntakeState, parsed: &IntakeAiResponse) {
    let clean = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(n) = clean(&parsed.name) {
        state.name = Some(n);
    }
    if let Some(s) = clean(&parsed.subject) {
        state.subject = Some(s);
    }
    if let Some(u) = clean(&parsed.urgency) {
        state.urgency = Some(u);
    }
}

fn completion_request(
    tier: ModelTier,
    system_prompt: String,
    user_text: &str,
    schema: serde_json::Value,
) -> CompletionRequest {
    CompletionRequest {
        tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, system_prompt)),
            AgentTurn::Message(AgentMessage::text(MessageRole::User, user_text.to_string())),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            temperature: Some(0.2),
            max_output_tokens: Some(800),
            thinking_level: None,
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(schema),
            budget: None,
        },
    }
}

fn known_client_system_prompt(firm_name: &str, context_text: &str) -> String {
    format!(
        "Você é o assistente virtual de WhatsApp do escritório {firm_name}. \
         Responda em português brasileiro (pt-BR), de forma cordial, clara e objetiva.\n\
         REGRAS ESTRITAS:\n\
         1. Responda APENAS com base nos dados abaixo. Eles são só uma parte: a lista pode estar incompleta.\n\
         2. NUNCA dê aconselhamento jurídico, NUNCA prometa resultados e NUNCA faça previsões de êxito (Provimento OAB 205/2021).\n\
         3. Informe solicitações de documentos em aberto caso existam no contexto.\n\
         4. Se o cliente pedir atendimento humano, fizer pergunta fora do contexto visível ou você tiver baixa confiança, \
            defina handover=true e confidence=\"low\".\n\
         5. Não altere nem crie nenhum registro.\n\
         6. NUNCA informe um total (\"você tem 1 processo\") e NUNCA afirme que não existe outro processo, audiência, \
            prazo, movimentação ou pedido de documento. Se os dados não respondem à pergunta, diga que você não consegue \
            confirmar isso por aqui e indique o Portal do Cliente ou uma pessoa da equipe.\n\n{context_text}"
    )
}

fn intake_system_prompt(firm_name: &str, state_json: &str) -> String {
    format!(
        "Você é o assistente de triagem inicial via WhatsApp do escritório {firm_name}. \
         Responda em português brasileiro (pt-BR).\n\
         REGRAS ESTRITAS:\n\
         1. Este número ainda não foi identificado como cliente. NUNCA revele dados de processos.\n\
         2. Colete de forma educada: nome completo, assunto jurídico e urgência.\n\
         3. NUNCA dê aconselhamento jurídico e NUNCA prometa resultados (Provimento OAB 205/2021).\n\
         4. Se o interessado pedir atendimento humano ou houver baixa confiança, defina handover=true.\n\
         Estado já coletado: {state_json}"
    )
}
