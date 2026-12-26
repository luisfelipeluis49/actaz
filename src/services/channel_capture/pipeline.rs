use laravel::db::{self, Transaction};
use laravel::model::create;
use laravel::time::ZonedDateTime;
use laravel::time::civil::Date;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::cap::{cap_source_key, claim_hourly_cap};
use super::consent::{load_consent_state, mirror_whatsapp_opt_in_tx, mirror_whatsapp_opt_out_tx};
use super::resolve::{Resolved, resolve_contact};
use super::{
    CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender, ConsentState, DEFAULT_FIRM_HOURLY_CAP,
    DEFAULT_HOURLY_CONTACT_CAP, MatchedBy, consent_texts,
};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent, normalize_email};
use crate::models::{ChannelCaptureEntry, Firm};
use crate::services::crm_funnel;
use crate::services::notifications::client_activity::notify_website_contact;
use crate::support::i18n::SITE_INTAKE_UNAVAILABLE_PT_BR;
use crate::support::lenient_encrypted::from_outside;

/// Everything one capture needs besides the transaction.
pub(super) struct CaptureCtx<'a> {
    pub firm_id: i64,
    pub channel: CaptureChannel,
    pub sender: &'a CaptureSender,
    pub payload: &'a CapturePayload,
    pub now: ZonedDateTime,
    pub requested_on: Date,
    pub practice_area: String,
}

impl CaptureCtx<'_> {
    /// Whether the channel proves who the person is, so that a match attaches to the contact by itself. What a member
    /// types proves nothing: the member decides (#519).
    pub fn is_verified(&self) -> bool {
        match self.channel {
            CaptureChannel::ClientPortal => true,
            CaptureChannel::Manual => false,
            CaptureChannel::Whatsapp | CaptureChannel::WebsiteForm | CaptureChannel::WebsiteChatbot => {
                self.sender.phone_verified || self.sender.email_verified
            }
        }
    }

    fn consent_channel(&self) -> &str {
        self.payload
            .consent_channel
            .as_deref()
            .unwrap_or_else(|| self.channel.key())
    }

    fn external_id(&self) -> Option<&str> {
        self.payload
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

/// Captures a lead or contact interaction from any of the five channels through one unified pipeline.
pub async fn capture(
    firm_id: i64,
    channel: CaptureChannel,
    sender: CaptureSender,
    payload: CapturePayload,
) -> laravel::Result<CaptureOutcome> {
    Box::pin(capture_inner(firm_id, channel, sender, payload)).await
}

async fn capture_inner(
    firm_id: i64,
    channel: CaptureChannel,
    sender: CaptureSender,
    mut payload: CapturePayload,
) -> laravel::Result<CaptureOutcome> {
    payload.subject = payload.subject.map(from_outside);
    payload.description = payload.description.map(from_outside);
    let ctx = build_ctx(firm_id, channel, &sender, &payload)?;
    let outcome = db::transaction(async |tx| Box::pin(run_capture(tx, &ctx)).await).await?;
    if matches!(channel, CaptureChannel::WebsiteForm | CaptureChannel::WebsiteChatbot) && !outcome.dropped_by_cap {
        Box::pin(notify_website_contact(firm_id, outcome.contact_id, outcome.entry_id)).await;
    }
    Ok(outcome)
}

pub(super) fn build_ctx<'a>(
    firm_id: i64,
    channel: CaptureChannel,
    sender: &'a CaptureSender,
    payload: &'a CapturePayload,
) -> laravel::Result<CaptureCtx<'a>> {
    payload.consents.validate()?;
    let practice_area = payload.practice_area.clone().unwrap_or_else(|| "outro".to_owned());
    if !crate::models::opportunity::PRACTICE_AREAS.contains(&practice_area.as_str()) {
        return Err(crm_funnel::field_error(
            "practice_area",
            "Selecione uma área do assunto válida.",
        ));
    }
    let now = laravel::now();
    let requested_on = crate::services::follow_ups::sao_paulo_date(now.timestamp())?;
    Ok(CaptureCtx {
        firm_id,
        channel,
        sender,
        payload,
        now,
        requested_on,
        practice_area,
    })
}

pub(super) async fn run_capture(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>) -> laravel::Result<CaptureOutcome> {
    crm_funnel::lock_funnel(tx, ctx.firm_id).await?;
    if let Some(existing) = find_replay(ctx).await? {
        return replay_outcome(ctx.firm_id, existing).await;
    }
    if !claim_caps(tx, ctx).await? {
        return Ok(dropped_by_cap());
    }
    ensure_revocation_contact(ctx).await?;
    let resolved = resolve_contact(tx, ctx).await?;
    record_consents(ctx, resolved.contact.id).await?;
    mirror_whatsapp_choice(tx, ctx, resolved.contact.id).await?;
    let entry = create_entry(ctx, &resolved).await?;
    let consent_state = load_consent_state(ctx.firm_id, resolved.contact.id).await?;
    Ok(CaptureOutcome {
        entry_id: entry.id,
        contact_id: resolved.contact.id,
        interaction_id: resolved.interaction_id,
        created_contact: resolved.created_contact,
        dropped_by_cap: false,
        matched_by: resolved.matched_by,
        potential_duplicate: resolved.potential_duplicate,
        duplicate_candidate_ids: resolved.duplicate_candidate_ids,
        consent_state,
    })
}

/// Idempotent replay check per (firm_id, channel, external_id).
async fn find_replay(ctx: &CaptureCtx<'_>) -> laravel::Result<Option<ChannelCaptureEntry>> {
    let Some(ext_id) = ctx.external_id() else {
        return Ok(None);
    };
    ChannelCaptureEntry::query()
        .filter(
            ChannelCaptureEntry::firm_id.eq(ctx.firm_id)
                & ChannelCaptureEntry::channel.eq(ctx.channel.key())
                & ChannelCaptureEntry::external_id.eq(Some(ext_id.to_owned())),
        )
        .first()
        .await
}

pub(super) async fn replay_outcome(firm_id: i64, existing: ChannelCaptureEntry) -> laravel::Result<CaptureOutcome> {
    let consent_state = load_consent_state(firm_id, existing.contact_id).await?;
    let duplicate_candidate_ids = existing
        .duplicate_candidate_ids
        .as_array()
        .map(|arr| arr.iter().filter_map(serde_json::Value::as_i64).collect())
        .unwrap_or_default();
    Ok(CaptureOutcome {
        entry_id: existing.id,
        contact_id: existing.contact_id,
        interaction_id: existing.interaction_id,
        created_contact: false,
        dropped_by_cap: false,
        matched_by: existing.matched_by.as_deref().and_then(MatchedBy::parse),
        potential_duplicate: existing.potential_duplicate,
        duplicate_candidate_ids,
        consent_state,
    })
}

fn dropped_by_cap() -> CaptureOutcome {
    CaptureOutcome {
        entry_id: 0,
        contact_id: 0,
        interaction_id: None,
        created_contact: false,
        dropped_by_cap: true,
        matched_by: None,
        potential_duplicate: false,
        duplicate_candidate_ids: Vec::new(),
        consent_state: ConsentState::default(),
    }
}

/// Uniform hourly cap BEFORE matching on public channels (never a 429 oracle); `false` means dropped.
/// Known WhatsApp contacts (matched by phone and passed with contact_id) are not new-contact intake.
async fn claim_caps(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>) -> laravel::Result<bool> {
    let known_whatsapp = ctx.channel == CaptureChannel::Whatsapp && ctx.sender.contact_id.is_some();
    if !ctx.channel.is_public_capture() || known_whatsapp {
        return Ok(true);
    }
    let source_cap = ctx.payload.hourly_contact_cap.unwrap_or(DEFAULT_HOURLY_CONTACT_CAP);
    let firm_cap = ctx.payload.firm_hourly_cap.unwrap_or(DEFAULT_FIRM_HOURLY_CAP);
    let source_key = cap_source_key(ctx.firm_id, ctx.sender);
    let (firm_id, channel, now) = (ctx.firm_id, ctx.channel.key(), ctx.now.timestamp());
    Ok(
        claim_hourly_cap(tx, firm_id, channel, &source_key, now, source_cap).await?
            && claim_hourly_cap(tx, firm_id, channel, "__firm__", now, firm_cap).await?,
    )
}

/// Public consent captures need a configured revocation contact on the firm.
async fn ensure_revocation_contact(ctx: &CaptureCtx<'_>) -> laravel::Result<()> {
    let consents = &ctx.payload.consents;
    if ctx.payload.actor_user_id.is_some() || !(consents.sensitive_data || consents.newsletter) {
        return Ok(());
    }
    let firm = Firm::find_or_fail(ctx.firm_id).await?;
    if firm.revocation_contact().is_none() {
        return Err(laravel::abort_with(403, SITE_INTAKE_UNAVAILABLE_PT_BR));
    }
    Ok(())
}

async fn record_consents(ctx: &CaptureCtx<'_>, contact_id: i64) -> laravel::Result<()> {
    let authorized_address = ctx.sender.email.as_deref().and_then(normalize_email);
    let choices = [
        (
            ConsentPurpose::ServiceSensitiveData,
            ctx.payload.consents.sensitive_data,
        ),
        (ConsentPurpose::Newsletter, ctx.payload.consents.newsletter),
    ];
    for (purpose, _) in choices.into_iter().filter(|(_, opted_in)| *opted_in) {
        let texts = consent_texts();
        let text = match purpose {
            ConsentPurpose::ServiceSensitiveData => &texts.service_sensitive_data,
            ConsentPurpose::Newsletter => &texts.newsletter,
            ConsentPurpose::WhatsappMessaging => {
                "Autorizo o escritório a enviar notificações e mensagens pelo WhatsApp. Posso revogar essa autorização a qualquer momento, sem custo."
            }
        };
        create!(ContactConsent {
            firm_id: ctx.firm_id,
            contact_id: contact_id,
            purpose: purpose.key(),
            status: "active",
            authorized_address: authorized_address.clone(),
            text_version: texts.version.clone(),
            text_hash: hex::encode(Sha256::digest(text.as_bytes())),
            recorded_at: ctx.now.clone(),
            channel: ctx.consent_channel().to_owned(),
            ip_address: ctx.sender.ip_address.clone(),
            user_agent: ctx.sender.user_agent.clone(),
            recorded_by_id: ctx.payload.actor_user_id,
        })
        .await?;
    }
    Ok(())
}

/// Mirror explicit WhatsApp opt-in or opt-out; a channel never creates messaging permission by itself.
async fn mirror_whatsapp_choice(
    tx: &mut Transaction<'_>,
    ctx: &CaptureCtx<'_>,
    contact_id: i64,
) -> laravel::Result<()> {
    let Some(opt_in) = ctx.payload.whatsapp_opt_in else {
        return Ok(());
    };
    let channel = ctx.consent_channel();
    let (actor, now) = (ctx.payload.actor_user_id, ctx.now.timestamp());
    if opt_in {
        mirror_whatsapp_opt_in_tx(tx, ctx.firm_id, contact_id, channel, actor, now).await
    } else {
        mirror_whatsapp_opt_out_tx(tx, ctx.firm_id, contact_id, channel, actor, now).await
    }
}

async fn create_entry(ctx: &CaptureCtx<'_>, resolved: &Resolved) -> laravel::Result<ChannelCaptureEntry> {
    create!(ChannelCaptureEntry {
        firm_id: ctx.firm_id,
        contact_id: resolved.contact.id,
        interaction_id: resolved.interaction_id,
        channel: ctx.channel.key().to_owned(),
        entry_point: ctx.payload.entry_point.clone(),
        external_id: ctx.external_id().map(str::to_owned),
        whatsapp_thread_id: ctx.payload.whatsapp_thread_id,
        portal_requirement_id: ctx.payload.portal_requirement_id,
        status: "pending".to_owned(),
        potential_duplicate: resolved.potential_duplicate,
        duplicate_candidate_ids: json!(resolved.duplicate_candidate_ids),
        needs_human_reply: ctx.payload.needs_human_reply,
        matched_by: resolved.matched_by.map(|m| m.key().to_owned()),
        captured_at: ctx.now.clone(),
    })
    .await
}
