//! Staff HTTP handlers for plain-language case-act explanations (#220, ADR 0082).

use std::sync::Arc;

use laravel::config::Section;
use laravel::container::Inject;
use laravel::db::{self, FromRow};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::config::services::{Gemini, Whatsapp as WhatsappConfig};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_act_explanation::{
    CaseActExplanation, CaseActExplanationPolicy, SOURCE_PROCESS_MOVEMENT, SOURCE_PUBLICATION, act_kind_label_pt,
    status_label_pt,
};
use crate::models::{LegalCase, Publication, User, WhatsappConnection};
use crate::services::agent_runtime::RuntimeLlmOverride;
use crate::services::agents::gemini::GeminiTransport;
use crate::services::case_act_explanations::{
    ApproveExplanationInput, GenerateDraftInput, approve_explanation, generate_draft, reject_explanation,
};
use crate::services::whatsapp::{
    FakeWhatsappClient, MetaWhatsappClient, WhatsappClient, WhatsappClientOverride, WhatsappTransport,
};
use crate::support::lenient_encrypted::{LenientEncrypted, NotThePlaceholder, shown};

const EXPLANATIONS: &str = "case_act_explanations";

#[derive(Serialize)]
pub struct CaseActExplanationView {
    pub id: i64,
    pub source_kind: String,
    pub source_id: i64,
    pub act_kind: String,
    pub act_kind_label: &'static str,
    pub act_date: Option<Date>,
    pub draft_text: String,
    pub approved_text: Option<String>,
    /// The text of the item cannot be opened: the review form starts empty.
    pub text_unreadable: bool,
    pub status: String,
    pub status_label: &'static str,
    pub used_fallback: bool,
    pub guard_rejected_tokens: Vec<String>,
    pub model_name: Option<String>,
    pub portal_visible: bool,
    pub whatsapp_sent_at: Option<String>,
    pub whatsapp_channel_mode: Option<String>,
    pub approved_at: Option<String>,
    pub rejected_at: Option<String>,
    pub revision: i64,
    /// The text of a `confidencial` case reaches the client in the portal only.
    pub can_send_whatsapp: bool,
}

#[derive(Serialize)]
pub struct ExplainableActView {
    pub source_kind: &'static str,
    pub source_id: i64,
    pub act_date: Option<Date>,
    pub preview: String,
}

#[derive(Serialize)]
pub struct DossierExplanationsProps {
    pub act_explanations: Vec<CaseActExplanationView>,
    pub explainable_acts: Vec<ExplainableActView>,
}

#[derive(FromRow)]
struct MovementPreviewRow {
    id: i64,
    occurred_date: Date,
    description_encrypted: LenientEncrypted<String>,
}

/// Builds the `act_explanations` and `explainable_acts` props for `Erp/Law/Cases/Show`.
/// Always returns empty lists for a case that can never be released to its client.
pub async fn dossier_section(user: &User, legal_case: &LegalCase) -> laravel::Result<DossierExplanationsProps> {
    if !legal_case.can_be_released_to_client() || !CaseActExplanationPolicy::view(user, legal_case).await {
        return Ok(DossierExplanationsProps {
            act_explanations: Vec::new(),
            explainable_acts: Vec::new(),
        });
    }
    let act_explanations = load_case_explanations(legal_case).await?;
    let explainable_acts = load_explainable_acts(legal_case.firm_id, legal_case.id).await?;
    Ok(DossierExplanationsProps {
        act_explanations,
        explainable_acts,
    })
}

async fn load_case_explanations(legal_case: &LegalCase) -> laravel::Result<Vec<CaseActExplanationView>> {
    let rows = CaseActExplanation::query()
        .filter(
            CaseActExplanation::firm_id.eq(legal_case.firm_id) & CaseActExplanation::legal_case_id.eq(legal_case.id),
        )
        .order_by(CaseActExplanation::updated_at.desc())
        .order_by(CaseActExplanation::id.desc())
        .limit(50)
        .get()
        .await?;
    let can_send_whatsapp = legal_case.text_may_leave();
    Ok(rows
        .into_iter()
        .map(|row| explanation_view(row, can_send_whatsapp))
        .collect())
}

fn explanation_view(row: CaseActExplanation, can_send_whatsapp: bool) -> CaseActExplanationView {
    let guard_rejected_tokens = row.guard_rejected_tokens();
    let text_unreadable = if row.approved_text_encrypted.is_some() {
        row.approved_text_encrypted.is_unreadable()
    } else {
        row.draft_text_encrypted.is_unreadable()
    };
    CaseActExplanationView {
        id: row.id,
        source_kind: row.source_kind,
        source_id: row.source_id,
        act_kind_label: act_kind_label_pt(&row.act_kind),
        act_kind: row.act_kind,
        act_date: row.act_date,
        draft_text: shown(&row.draft_text_encrypted, EXPLANATIONS, row.id),
        approved_text: row.approved_text_encrypted.shown(EXPLANATIONS, row.id),
        text_unreadable,
        status_label: status_label_pt(&row.status),
        status: row.status,
        used_fallback: row.used_fallback,
        guard_rejected_tokens,
        model_name: row.model_name,
        portal_visible: row.portal_visible,
        whatsapp_sent_at: row.whatsapp_sent_at.map(|ts| ts.to_string()),
        whatsapp_channel_mode: row.whatsapp_channel_mode,
        approved_at: row.approved_at.map(|ts| ts.to_string()),
        rejected_at: row.rejected_at.map(|ts| ts.to_string()),
        revision: row.revision,
        can_send_whatsapp,
    }
}

async fn load_explainable_acts(firm_id: i64, case_id: i64) -> laravel::Result<Vec<ExplainableActView>> {
    let mut acts = load_recent_publications(firm_id, case_id).await?;
    acts.extend(load_recent_movements(firm_id, case_id).await?);
    Ok(acts)
}

async fn load_recent_publications(firm_id: i64, case_id: i64) -> laravel::Result<Vec<ExplainableActView>> {
    let pubs = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(Some(case_id)))
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(15)
        .get()
        .await?;
    Ok(pubs
        .into_iter()
        .map(|p| ExplainableActView {
            source_kind: SOURCE_PUBLICATION,
            source_id: p.id,
            act_date: Some(p.publication_date.unwrap_or(p.availability_date)),
            preview: p.raw_text.chars().take(180).collect(),
        })
        .collect())
}

async fn load_recent_movements(firm_id: i64, case_id: i64) -> laravel::Result<Vec<ExplainableActView>> {
    let rows = db::query!(
        "SELECT m.id, (m.occurred_at AT TIME ZONE 'America/Sao_Paulo')::date AS occurred_date,
                m.description_encrypted
         FROM process_movements m
         JOIN process_monitors mon ON mon.firm_id = m.firm_id AND mon.id = m.monitor_id
         WHERE m.firm_id = {firm_id} AND mon.legal_case_id = {case_id}
         ORDER BY m.occurred_at DESC, m.id DESC
         LIMIT 15"
    )
    .select_as::<MovementPreviewRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ExplainableActView {
            source_kind: SOURCE_PROCESS_MOVEMENT,
            source_id: r.id,
            act_date: Some(r.occurred_date),
            preview: shown(&r.description_encrypted, "process_movements", r.id)
                .chars()
                .take(180)
                .collect(),
        })
        .collect())
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreExplanationInput {
    #[validate(required, max_length(24))]
    pub source_kind: String,
    #[validate(required)]
    pub source_id: i64,
    #[validate(max_length(32))]
    pub act_kind: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ApproveExplanationForm {
    #[validate(required, max_length(4000), NotThePlaceholder)]
    pub approved_text: String,
    #[serde(default)]
    pub publish_to_portal: bool,
    #[serde(default)]
    pub send_whatsapp: bool,
    #[validate(required)]
    pub revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RejectExplanationForm {
    #[validate(required)]
    pub revision: i64,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    gemini: Section<Gemini>,
    transport: Inject<dyn GeminiTransport>,
    llm_override: Inject<RuntimeLlmOverride>,
    Valid(form): Valid<StoreExplanationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(CaseActExplanationPolicy::manage, &legal_case).await?;

    Box::pin(generate_draft(
        GenerateDraftInput {
            firm: &ctx.firm,
            actor_user_id: Some(user.id),
            case_id: legal_case.id,
            source_kind: &form.source_kind,
            source_id: form.source_id,
            act_kind: form.act_kind.as_deref(),
            is_initial_backfill: false,
        },
        &gemini,
        transport.into(),
        llm_override.0.as_ref(),
    ))
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{case_id}")))
}

#[allow(clippy::too_many_arguments)]
pub async fn approve(
    Authenticated(user): Authenticated<User>,
    Params((case_id, explanation_id)): Params<(i64, i64)>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_whatsapp: Inject<WhatsappClientOverride>,
    Valid(form): Valid<ApproveExplanationForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(CaseActExplanationPolicy::manage, &legal_case).await?;

    let whatsapp_client = if form.send_whatsapp {
        Some(resolve_whatsapp_client(ctx.firm.id, &whatsapp_config, whatsapp_transport, &override_whatsapp).await?)
    } else {
        None
    };

    Box::pin(approve_explanation(
        ApproveExplanationInput {
            firm_id: ctx.firm.id,
            case_id: legal_case.id,
            explanation_id,
            actor_user_id: user.id,
            approved_text: &form.approved_text,
            publish_to_portal: form.publish_to_portal,
            send_whatsapp: form.send_whatsapp,
            expected_revision: form.revision,
        },
        whatsapp_client.as_ref(),
    ))
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{case_id}")))
}

pub async fn reject(
    Authenticated(user): Authenticated<User>,
    Params((case_id, explanation_id)): Params<(i64, i64)>,
    Valid(form): Valid<RejectExplanationForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(CaseActExplanationPolicy::manage, &legal_case).await?;

    reject_explanation(ctx.firm.id, legal_case.id, explanation_id, user.id, form.revision).await?;
    Ok(Redirect::to(format!("/erp/juridico/cases/{case_id}")))
}

async fn resolve_whatsapp_client(
    firm_id: i64,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_whatsapp: &WhatsappClientOverride,
) -> laravel::Result<Arc<dyn WhatsappClient>> {
    if let Some(custom) = &override_whatsapp.0 {
        return Ok(Arc::clone(custom));
    }
    if !whatsapp_config.is_meta_provider() {
        return Ok(Arc::new(FakeWhatsappClient::default()));
    }
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(422, "Conexão WhatsApp não configurada para o escritório."))?;
    let Some(token) = conn.live_token() else {
        return Err(laravel::abort_with(422, "A conexão do WhatsApp está desconectada."));
    };
    Ok(Arc::new(MetaWhatsappClient::new(
        &whatsapp_config.graph_base_url,
        conn.phone_number_id.as_str(),
        token,
        conn.verify_token_or_empty(),
        whatsapp_transport.into(),
    )))
}
