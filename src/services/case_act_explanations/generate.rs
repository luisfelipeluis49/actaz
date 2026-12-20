//! Draft generation for plain-language case-act explanations (#220, ADR 0082).

use std::sync::Arc;

use laravel::crypt;
use laravel::db;
use serde_json::json;

use crate::config::services::Gemini;
use crate::models::case_act_explanation::{CaseActExplanation, STATUS_DRAFT, act_kind_label_pt};
use crate::models::{Firm, record_activity};
use crate::services::agent_runtime::effective_erp_ai_enabled;
use crate::services::agents::gemini::GeminiTransport;
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, LlmProvider, MessageRole, ModelTier,
};
use crate::services::pii_redaction::factory;

use super::eligibility::{BackfillDecision, load_source_facts, skip_if_initial_backfill, verify_case_eligibility};
use super::guard::{GuardVerdict, StructuredActFacts, static_fallback_explanation, verify_numeric_facts};

pub struct GenerateDraftInput<'a> {
    pub firm: &'a Firm,
    pub actor_user_id: Option<i64>,
    pub case_id: i64,
    pub source_kind: &'a str,
    pub source_id: i64,
    pub act_kind: Option<&'a str>,
    pub is_initial_backfill: bool,
}

struct DraftOutcome {
    text: String,
    used_fallback: bool,
    rejected_tokens: Vec<String>,
    model_name: Option<String>,
}

/// Generates (or refreshes) a plain-language `draft` explanation for a case act.
/// Returns `Ok(None)` when skipped because `is_initial_backfill` is true.
pub async fn generate_draft(
    input: GenerateDraftInput<'_>,
    gemini: &Gemini,
    transport: Arc<dyn GeminiTransport>,
    override_provider: Option<&Arc<dyn LlmProvider>>,
) -> laravel::Result<Option<CaseActExplanation>> {
    if skip_if_initial_backfill(input.is_initial_backfill) == BackfillDecision::SkipInitialBackfill {
        return Ok(None);
    }
    let eligible = verify_case_eligibility(input.firm.id, input.case_id).await?;
    let loaded = load_source_facts(
        input.firm.id,
        &eligible.legal_case,
        input.source_kind,
        input.source_id,
        input.act_kind,
    )
    .await?;

    let outcome = produce_draft_text(input.firm, &loaded.facts, gemini, transport, override_provider).await;

    let explanation = upsert_draft_row(
        input.firm.id,
        eligible.legal_case.id,
        eligible.contact.id,
        input.source_kind,
        input.source_id,
        loaded.act_date,
        &loaded.facts,
        &outcome,
        input.actor_user_id,
    )
    .await?;

    log_draft_generated(&explanation, &outcome, input.actor_user_id).await?;
    Ok(Some(explanation))
}

async fn produce_draft_text(
    firm: &Firm,
    facts: &StructuredActFacts,
    gemini: &Gemini,
    transport: Arc<dyn GeminiTransport>,
    override_provider: Option<&Arc<dyn LlmProvider>>,
) -> DraftOutcome {
    if !effective_erp_ai_enabled(gemini, Some(firm)) {
        return fallback_outcome(facts, Vec::new());
    }
    let Some(provider) = factory::resolve(override_provider, gemini, transport) else {
        return fallback_outcome(facts, Vec::new());
    };
    let request = build_completion_request(facts);
    match provider.complete(&request).await {
        Ok(completion) => evaluate_llm_candidate(&completion.content, &completion.model, facts),
        Err(_) => fallback_outcome(facts, Vec::new()),
    }
}

fn evaluate_llm_candidate(candidate: &str, model: &str, facts: &StructuredActFacts) -> DraftOutcome {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return fallback_outcome(facts, Vec::new());
    }
    match verify_numeric_facts(trimmed, facts) {
        GuardVerdict::Passed => DraftOutcome {
            text: trimmed.to_string(),
            used_fallback: false,
            rejected_tokens: Vec::new(),
            model_name: Some(model.chars().take(120).collect()),
        },
        GuardVerdict::Rejected { rejected_tokens } => fallback_outcome(facts, rejected_tokens),
    }
}

fn fallback_outcome(facts: &StructuredActFacts, rejected_tokens: Vec<String>) -> DraftOutcome {
    DraftOutcome {
        text: static_fallback_explanation(facts),
        used_fallback: true,
        rejected_tokens,
        model_name: None,
    }
}

fn build_completion_request(facts: &StructuredActFacts) -> CompletionRequest {
    let system = "Você explica atos processuais brasileiros em linguagem simples (pt-BR) para clientes de escritório de advocacia. \
Use APENAS os fatos estruturados fornecidos. NÃO invente números, datas, prazos, valores, percentuais, números CNJ ou artigos de lei. \
NÃO dê aconselhamento jurídico nem prometa resultados. Escreva em 2 a 4 frases claras e objetivas.";
    let act_label = act_kind_label_pt(&facts.act_kind);
    let user = format!(
        "Tipo de ato: {act_label}\nData: {}\nTribunal: {}\nProcesso: {}\nTrecho oficial:\n{}",
        facts.act_date.as_deref().unwrap_or("não informada"),
        facts.court.as_deref().unwrap_or("não informado"),
        facts.case_number.as_deref().unwrap_or("não informado"),
        facts.summary_excerpt,
    );
    CompletionRequest {
        tier: ModelTier::Fast,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, system)),
            AgentTurn::Message(AgentMessage::text(MessageRole::User, user)),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            max_output_tokens: Some(320),
            temperature: Some(0.2),
            ..CompletionOptions::default()
        },
    }
}

struct DraftUpsert<'a> {
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    source_kind: &'a str,
    source_id: i64,
    act_kind: &'a str,
    act_date: Option<laravel::time::civil::Date>,
    facts_enc: &'a str,
    draft_enc: &'a str,
    used_fallback: bool,
    rejected_json: &'a serde_json::Value,
    model_name: &'a Option<String>,
    actor_user_id: Option<i64>,
}

#[allow(clippy::too_many_arguments)]
async fn upsert_draft_row(
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    source_kind: &str,
    source_id: i64,
    act_date: Option<laravel::time::civil::Date>,
    facts: &StructuredActFacts,
    outcome: &DraftOutcome,
    actor_user_id: Option<i64>,
) -> laravel::Result<CaseActExplanation> {
    let (facts_enc, draft_enc, rejected_json) = prepare_encrypted_draft(facts, outcome)?;
    let id = execute_draft_upsert(&DraftUpsert {
        firm_id,
        case_id,
        contact_id,
        source_kind,
        source_id,
        act_kind: &facts.act_kind,
        act_date,
        facts_enc: &facts_enc,
        draft_enc: &draft_enc,
        used_fallback: outcome.used_fallback,
        rejected_json: &rejected_json,
        model_name: &outcome.model_name,
        actor_user_id,
    })
    .await?;

    CaseActExplanation::query()
        .filter(CaseActExplanation::firm_id.eq(firm_id) & CaseActExplanation::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn prepare_encrypted_draft(
    facts: &StructuredActFacts,
    outcome: &DraftOutcome,
) -> laravel::Result<(String, String, serde_json::Value)> {
    let facts_json = serde_json::to_string(facts)
        .map_err(|_| laravel::abort_with(500, "Falha ao serializar fatos estruturados."))?;
    let facts_enc = crypt::encrypt_string(&facts_json)?;
    let draft_enc = crypt::encrypt_string(&outcome.text)?;
    let rejected_json = serde_json::to_value(&outcome.rejected_tokens).unwrap_or_else(|_| json!([]));
    Ok((facts_enc, draft_enc, rejected_json))
}

async fn execute_draft_upsert(u: &DraftUpsert<'_>) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO case_act_explanations
            (firm_id, legal_case_id, contact_id, source_kind, source_id, act_kind, act_date,
             structured_facts_json_encrypted, draft_text_encrypted, status, used_fallback,
             guard_rejected_tokens_json, model_name, generated_by_user_id)
         VALUES
            ({u.firm_id}, {u.case_id}, {u.contact_id}, {u.source_kind}, {u.source_id}, {u.act_kind}, {u.act_date},
             {u.facts_enc}, {u.draft_enc}, {STATUS_DRAFT}, {u.used_fallback},
             {u.rejected_json}, {u.model_name}, {u.actor_user_id})
         ON CONFLICT (firm_id, source_kind, source_id) DO UPDATE SET
            contact_id = EXCLUDED.contact_id, act_kind = EXCLUDED.act_kind, act_date = EXCLUDED.act_date,
            structured_facts_json_encrypted = EXCLUDED.structured_facts_json_encrypted,
            draft_text_encrypted = EXCLUDED.draft_text_encrypted, approved_text_encrypted = NULL,
            status = 'draft', used_fallback = EXCLUDED.used_fallback,
            guard_rejected_tokens_json = EXCLUDED.guard_rejected_tokens_json, model_name = EXCLUDED.model_name,
            portal_visible = FALSE, approved_by_user_id = NULL, approved_at = NULL,
            rejected_by_user_id = NULL, rejected_at = NULL,
            generated_by_user_id = EXCLUDED.generated_by_user_id,
            revision = case_act_explanations.revision + 1, updated_at = NOW()
         WHERE case_act_explanations.status NOT IN ('sent')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| {
        laravel::abort_with(
            409,
            "Esta explicação já foi enviada ao cliente e não pode ser regenerada.",
        )
    })
}

async fn log_draft_generated(
    explanation: &CaseActExplanation,
    outcome: &DraftOutcome,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    record_activity(
        Some(explanation.firm_id),
        actor_user_id,
        "case_act_explanation.draft_generated",
        Some("case_act_explanation"),
        Some(explanation.id),
        json!({
            "explanation_id": explanation.id,
            "case_id": explanation.legal_case_id,
            "source_kind": explanation.source_kind,
            "source_id": explanation.source_id,
            "used_fallback": outcome.used_fallback,
            "rejected_token_count": outcome.rejected_tokens.len(),
        }),
    )
    .await?;
    Ok(())
}
