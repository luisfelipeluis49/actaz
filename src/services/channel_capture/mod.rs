pub mod inbox;
pub mod matching;

use std::sync::OnceLock;

use laravel::crypt;
use laravel::db::{self, AnyTransaction, query};
use laravel::model::create;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::events::{ContactCreated, ContactInteractionLogged};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent, normalize_email};
use crate::models::contact_interaction::ContactInteraction;
use crate::models::{ChannelCaptureEntry, Contact, Firm, record_activity};
use crate::services::contact_intake::ConsentChoices;
use crate::services::crm_funnel;
use crate::support::i18n::SITE_INTAKE_UNAVAILABLE_PT_BR;

/// Default maximum captures per firm, channel, source (IP/sender), and hour.
pub const DEFAULT_HOURLY_CONTACT_CAP: i32 = 30;
/// Default ceiling across all sources for one firm, channel, and hour.
pub const DEFAULT_FIRM_HOURLY_CAP: i32 = 500;

#[derive(Deserialize)]
struct ConsentTexts {
    version: String,
    service_sensitive_data: String,
    newsletter: String,
}

fn consent_texts() -> &'static ConsentTexts {
    static TEXTS: OnceLock<ConsentTexts> = OnceLock::new();
    TEXTS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../resources/consent/2026-12-04.v1.json"))
            .expect("the bundled consent text must be valid")
    })
}

pub fn consent_text_version() -> &'static str {
    &consent_texts().version
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureChannel {
    Manual,
    WebsiteForm,
    WebsiteChatbot,
    Whatsapp,
    ClientPortal,
}

impl CaptureChannel {
    pub const ALL: [Self; 5] = [
        Self::Manual,
        Self::WebsiteForm,
        Self::WebsiteChatbot,
        Self::Whatsapp,
        Self::ClientPortal,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::WebsiteForm => "website_form",
            Self::WebsiteChatbot => "website_chatbot",
            Self::Whatsapp => "whatsapp",
            Self::ClientPortal => "client_portal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ch| ch.key() == value)
    }

    fn matches_open_leads_only(self) -> bool {
        matches!(self, Self::Manual)
    }

    fn is_public_capture(self) -> bool {
        matches!(self, Self::WebsiteForm | Self::WebsiteChatbot | Self::Whatsapp)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchedBy {
    Email,
    Phone,
    Document,
    ContactId,
}

impl MatchedBy {
    pub fn key(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Document => "document",
            Self::ContactId => "contact_id",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "email" => Some(Self::Email),
            "phone" => Some(Self::Phone),
            "document" => Some(Self::Document),
            "contact_id" => Some(Self::ContactId),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CaptureSender {
    pub contact_id: Option<i64>,
    pub name: Option<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub phone: Option<String>,
    pub phone_verified: bool,
    pub document: Option<String>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

pub struct CapturePayload {
    pub entry_point: Option<String>,
    pub external_id: Option<String>,
    pub practice_area: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub interaction_kind: Option<String>,
    pub record_interaction_on_match: bool,
    pub privacy_acknowledged: bool,
    pub consents: ConsentChoices,
    pub consent_channel: Option<String>,
    pub actor_user_id: Option<i64>,
    pub whatsapp_thread_id: Option<i64>,
    pub whatsapp_opt_in: Option<bool>,
    pub portal_requirement_id: Option<i64>,
    pub needs_human_reply: bool,
    pub hourly_contact_cap: Option<i32>,
    pub firm_hourly_cap: Option<i32>,
}

impl Default for CapturePayload {
    fn default() -> Self {
        Self {
            entry_point: None,
            external_id: None,
            practice_area: None,
            subject: None,
            description: None,
            interaction_kind: None,
            record_interaction_on_match: true,
            privacy_acknowledged: false,
            consents: ConsentChoices {
                sensitive_data: false,
                newsletter: false,
                text_version: None,
            },
            consent_channel: None,
            actor_user_id: None,
            whatsapp_thread_id: None,
            whatsapp_opt_in: None,
            portal_requirement_id: None,
            needs_human_reply: false,
            hourly_contact_cap: None,
            firm_hourly_cap: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsentState {
    pub privacy_acknowledged: bool,
    pub service_sensitive_data: bool,
    pub newsletter: bool,
    pub whatsapp_messaging: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct CaptureOutcome {
    pub entry_id: i64,
    pub contact_id: i64,
    pub interaction_id: Option<i64>,
    pub created_contact: bool,
    pub dropped_by_cap: bool,
    pub matched_by: Option<MatchedBy>,
    pub potential_duplicate: bool,
    pub duplicate_candidate_ids: Vec<i64>,
    pub consent_state: ConsentState,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedCaptureEntry {
    pub id: i64,
    pub channel: String,
    pub entry_point: Option<String>,
    pub status: String,
    pub potential_duplicate: bool,
    pub needs_human_reply: bool,
    pub matched_by: Option<String>,
    pub captured_at: i64,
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
    payload: CapturePayload,
) -> laravel::Result<CaptureOutcome> {
    payload.consents.validate()?;
    let authorized_address = sender.email.as_deref().and_then(normalize_email);
    let practice_area = payload.practice_area.clone().unwrap_or_else(|| "outro".to_owned());
    if !crate::models::opportunity::PRACTICE_AREAS.contains(&practice_area.as_str()) {
        return Err(crm_funnel::field_error(
            "practice_area",
            "Selecione uma área do assunto válida.",
        ));
    }

    let now = laravel::now();
    let requested_on = super::follow_ups::sao_paulo_date(now.timestamp())?;

    db::transaction(async |tx| {
        Box::pin(async {
            crm_funnel::lock_funnel(tx, firm_id).await?;

            // Idempotent replay check per (firm_id, channel, external_id).
            if let Some(ext_id) = payload.external_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
                && let Some(existing) = ChannelCaptureEntry::query()
                    .filter(
                        ChannelCaptureEntry::firm_id.eq(firm_id)
                            & ChannelCaptureEntry::channel.eq(channel.key())
                            & ChannelCaptureEntry::external_id.eq(Some(ext_id.to_owned())),
                    )
                    .first()
                    .await?
            {
                let consent_state = load_consent_state(firm_id, existing.contact_id).await?;
                let duplicate_candidate_ids = existing
                    .duplicate_candidate_ids
                    .as_array()
                    .map(|arr| arr.iter().filter_map(serde_json::Value::as_i64).collect())
                    .unwrap_or_default();
                return Ok(CaptureOutcome {
                    entry_id: existing.id,
                    contact_id: existing.contact_id,
                    interaction_id: existing.interaction_id,
                    created_contact: false,
                    dropped_by_cap: false,
                    matched_by: existing.matched_by.as_deref().and_then(MatchedBy::parse),
                    potential_duplicate: existing.potential_duplicate,
                    duplicate_candidate_ids,
                    consent_state,
                });
            }

            // Uniform hourly cap BEFORE matching on public channels (never a 429 oracle).
            // Known WhatsApp contacts (matched by phone and passed with contact_id) are not new-contact intake.
            if channel.is_public_capture() && !(channel == CaptureChannel::Whatsapp && sender.contact_id.is_some()) {
                let source_cap = payload.hourly_contact_cap.unwrap_or(DEFAULT_HOURLY_CONTACT_CAP);
                let firm_cap = payload.firm_hourly_cap.unwrap_or(DEFAULT_FIRM_HOURLY_CAP);
                let source_key = cap_source_key(firm_id, &sender);
                let allowed = claim_hourly_cap(tx, firm_id, channel.key(), &source_key, now.timestamp(), source_cap)
                    .await?
                    && claim_hourly_cap(tx, firm_id, channel.key(), "__firm__", now.timestamp(), firm_cap).await?;
                if !allowed {
                    return Ok(CaptureOutcome {
                        entry_id: 0,
                        contact_id: 0,
                        interaction_id: None,
                        created_contact: false,
                        dropped_by_cap: true,
                        matched_by: None,
                        potential_duplicate: false,
                        duplicate_candidate_ids: Vec::new(),
                        consent_state: ConsentState::default(),
                    });
                }
            }

            if payload.actor_user_id.is_none() && (payload.consents.sensitive_data || payload.consents.newsletter) {
                let firm = Firm::find_or_fail(firm_id).await?;
                let has_configured_contact = firm
                    .public_site_identity
                    .as_ref()
                    .is_some_and(|identity| identity.revocation_email.is_some() || identity.revocation_phone.is_some());
                if !has_configured_contact && firm.legacy_revocation_contact().is_none() {
                    return Err(laravel::abort_with(403, SITE_INTAKE_UNAVAILABLE_PT_BR));
                }
            }

            let is_verified = match channel {
                CaptureChannel::ClientPortal => true,
                CaptureChannel::Manual => payload.actor_user_id.is_some(),
                CaptureChannel::Whatsapp => sender.phone_verified || sender.email_verified,
                CaptureChannel::WebsiteForm | CaptureChannel::WebsiteChatbot => {
                    sender.email_verified || sender.phone_verified
                }
            };

            let match_result = if channel == CaptureChannel::ClientPortal {
                let Some(cid) = sender.contact_id else {
                    return Err(laravel::abort(404));
                };
                let exists = tx
                    .query(
                        "SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL FOR UPDATE",
                    )
                    .bind(firm_id)
                    .bind(cid)
                    .scalar::<i64>()
                    .await?;
                if exists.is_none() {
                    return Err(laravel::abort(404));
                }
                Some(matching::MatchOutcome {
                    primary_contact_id: cid,
                    matched_by: MatchedBy::ContactId,
                    potential_duplicate: false,
                    candidate_ids: Vec::new(),
                })
            } else {
                matching::find_matches(tx, firm_id, &sender, channel.matches_open_leads_only(), is_verified).await?
            };

            let (contact, created_contact, interaction_id, matched_by, potential_duplicate, duplicate_candidate_ids) =
                if is_verified && let Some(matched) = match_result {
                    let contact_id = matched.primary_contact_id;
                    let contact = Contact::query()
                        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
                        .first_or_fail()
                        .await?;

                    if let Some(user_id) = payload.actor_user_id {
                        tx.query(
                            "SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active FOR KEY SHARE",
                        )
                        .bind(firm_id)
                        .bind(user_id)
                        .scalar::<i64>()
                        .await?
                        .ok_or_else(|| laravel::abort(403))?;
                    }

                    let opportunity_id = tx
                        .query(
                            "SELECT o.id FROM opportunities o
                         WHERE o.firm_id = $1 AND o.contact_id = $2 AND o.status = 'open'
                         ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
                              WHERE i.firm_id = o.firm_id AND i.opportunity_id = o.id), o.created_at) DESC, o.id
                         LIMIT 1 FOR UPDATE",
                        )
                        .bind(firm_id)
                        .bind(contact_id)
                        .scalar::<i64>()
                        .await?;

                    if channel.matches_open_leads_only() && opportunity_id.is_none() {
                        return Err(laravel::abort(404));
                    }

                    let interaction_id = if payload.record_interaction_on_match {
                        let kind = payload.interaction_kind.clone().unwrap_or_else(|| {
                            match channel {
                                CaptureChannel::Whatsapp => "whatsapp",
                                CaptureChannel::ClientPortal => "documentos",
                                _ => "nota",
                            }
                            .to_owned()
                        });
                        let summary = match (payload.subject.clone(), payload.description.clone()) {
                            (Some(s), Some(d)) => format!("{s}\n\n{d}"),
                            (Some(s), None) => s,
                            (None, Some(d)) => d,
                            (None, None) => match channel {
                                CaptureChannel::Whatsapp => "Interação via WhatsApp".to_owned(),
                                CaptureChannel::ClientPortal => "Interação no portal do cliente".to_owned(),
                                CaptureChannel::WebsiteForm => "Contato pelo formulário do site".to_owned(),
                                CaptureChannel::WebsiteChatbot => "Contato pelo chatbot do site".to_owned(),
                                CaptureChannel::Manual => "Registro manual de atendimento".to_owned(),
                            },
                        };
                        let interaction = create!(ContactInteraction {
                            firm_id: firm_id,
                            contact_id: contact_id,
                            opportunity_id: opportunity_id,
                            author_user_id: payload.actor_user_id,
                            channel: Some(channel.key().to_owned()),
                            entry_point: payload.entry_point.clone(),
                            kind: kind,
                            direction: "entrada",
                            occurred_at: now.clone(),
                            summary: Some(summary),
                        })
                        .await?;

                        ContactInteractionLogged {
                            firm_id,
                            actor_user_id: payload.actor_user_id,
                            contact_id,
                            interaction_id: interaction.id,
                            direction: interaction.direction,
                            corrects_interaction_id: None,
                            opportunity_id,
                        }
                        .dispatch()
                        .await?;

                        if channel.matches_open_leads_only() {
                            record_activity(
                                Some(firm_id),
                                payload.actor_user_id,
                                "crm.contact.duplicate_attached",
                                Some("contact"),
                                Some(contact_id),
                                json!({
                                    "contact_id": contact_id,
                                    "opportunity_id": opportunity_id,
                                    "interaction_id": interaction.id,
                                    "matched_by": matched.matched_by.key(),
                                }),
                            )
                            .await?;
                        }
                        Some(interaction.id)
                    } else {
                        None
                    };

                    if matched.potential_duplicate {
                        record_activity(
                            Some(firm_id),
                            payload.actor_user_id,
                            "crm.contact.potential_duplicate_flagged",
                            Some("contact"),
                            Some(contact_id),
                            json!({
                                "contact_id": contact_id,
                                "candidate_ids": matched.candidate_ids,
                                "matched_by": matched.matched_by.key(),
                                "channel": channel.key(),
                            }),
                        )
                        .await?;
                    }

                    (
                        contact,
                        false,
                        interaction_id,
                        Some(matched.matched_by),
                        matched.potential_duplicate,
                        matched.candidate_ids,
                    )
                } else {
                    let (potential_duplicate, duplicate_candidate_ids) = match match_result {
                        Some(unverified_hit) => (true, unverified_hit.candidate_ids),
                        None => (false, Vec::new()),
                    };

                    let name = sender
                        .name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Contato")
                        .to_owned();
                    let contact = create!(Contact {
                        firm_id: firm_id,
                        contact_type: "lead",
                        is_company: false,
                        status: "new",
                        source: channel.key(),
                        name: name,
                        email: sender.email.clone(),
                        phone: sender.phone.clone(),
                        subject: payload.subject.clone(),
                        description: payload.description.clone(),
                        privacy_acknowledged_at: payload.privacy_acknowledged.then_some(now.clone()),
                        legal_basis: Some("lgpd_7_v".to_owned()),
                    })
                    .await?;

                    if let Some(doc_digits) = sender.document.as_deref().and_then(matching::normalize_document) {
                        let encrypted_doc = crypt::encrypt_string(&doc_digits)?;
                        tx.query("UPDATE contacts SET tax_document_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                            .bind(encrypted_doc)
                            .bind(firm_id)
                            .bind(contact.id)
                            .update()
                            .await?;
                    }

                    // ADR 0023 lock order: firm, contact, membership, opportunity, then follow-ups.
                    crm_funnel::create_initial_opportunity(
                        tx,
                        firm_id,
                        contact.id,
                        requested_on,
                        payload.actor_user_id,
                        &practice_area,
                    )
                    .await?;

                    ContactCreated {
                        firm_id,
                        actor_user_id: payload.actor_user_id,
                        contact_id: contact.id,
                        source: contact.source.clone(),
                    }
                    .dispatch()
                    .await?;

                    if potential_duplicate {
                        record_activity(
                            Some(firm_id),
                            payload.actor_user_id,
                            "crm.contact.potential_duplicate_flagged",
                            Some("contact"),
                            Some(contact.id),
                            json!({
                                "contact_id": contact.id,
                                "candidate_ids": duplicate_candidate_ids,
                                "channel": channel.key(),
                            }),
                        )
                        .await?;
                    }

                    (contact, true, None, None, potential_duplicate, duplicate_candidate_ids)
                };

            let consent_channel = payload
                .consent_channel
                .as_deref()
                .unwrap_or_else(|| channel.key())
                .to_owned();

            for (purpose, opted_in) in [
                (ConsentPurpose::ServiceSensitiveData, payload.consents.sensitive_data),
                (ConsentPurpose::Newsletter, payload.consents.newsletter),
            ] {
                if !opted_in {
                    continue;
                }
                let texts = consent_texts();
                let text = match purpose {
                    ConsentPurpose::ServiceSensitiveData => &texts.service_sensitive_data,
                    ConsentPurpose::Newsletter => &texts.newsletter,
                    ConsentPurpose::WhatsappMessaging => {
                        "Autorizo o escritório a enviar notificações e mensagens pelo WhatsApp. Posso revogar essa autorização a qualquer momento, sem custo."
                    }
                };
                create!(ContactConsent {
                    firm_id: firm_id,
                    contact_id: contact.id,
                    purpose: purpose.key(),
                    status: "active",
                    authorized_address: authorized_address.clone(),
                    text_version: texts.version.clone(),
                    text_hash: hex::encode(Sha256::digest(text.as_bytes())),
                    recorded_at: now.clone(),
                    channel: consent_channel.clone(),
                    ip_address: sender.ip_address.clone(),
                    user_agent: sender.user_agent.clone(),
                    recorded_by_id: payload.actor_user_id,
                })
                .await?;
            }

            // Mirror explicit WhatsApp opt-in or opt-out; a channel never creates messaging permission by itself.
            if let Some(opt_in) = payload.whatsapp_opt_in {
                if opt_in {
                    mirror_whatsapp_opt_in_tx(
                        tx,
                        firm_id,
                        contact.id,
                        &consent_channel,
                        payload.actor_user_id,
                        now.timestamp(),
                    )
                    .await?;
                } else {
                    mirror_whatsapp_opt_out_tx(
                        tx,
                        firm_id,
                        contact.id,
                        &consent_channel,
                        payload.actor_user_id,
                        now.timestamp(),
                    )
                    .await?;
                }
            }

            let ext_id = payload
                .external_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            let entry = create!(ChannelCaptureEntry {
                firm_id: firm_id,
                contact_id: contact.id,
                interaction_id: interaction_id,
                channel: channel.key().to_owned(),
                entry_point: payload.entry_point.clone(),
                external_id: ext_id,
                whatsapp_thread_id: payload.whatsapp_thread_id,
                portal_requirement_id: payload.portal_requirement_id,
                status: "pending".to_owned(),
                potential_duplicate: potential_duplicate,
                duplicate_candidate_ids: json!(duplicate_candidate_ids),
                needs_human_reply: payload.needs_human_reply,
                matched_by: matched_by.map(|m| m.key().to_owned()),
                captured_at: now.clone(),
            })
            .await?;

            let consent_state = load_consent_state(firm_id, contact.id).await?;

            Ok(CaptureOutcome {
                entry_id: entry.id,
                contact_id: contact.id,
                interaction_id,
                created_contact,
                dropped_by_cap: false,
                matched_by,
                potential_duplicate,
                duplicate_candidate_ids,
                consent_state,
            })
        })
        .await
    })
    .await
}

fn cap_source_key(firm_id: i64, sender: &CaptureSender) -> String {
    if let Some(ip) = sender.ip_address.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let mut hasher = Sha256::new();
        hasher.update(firm_id.to_string().as_bytes());
        hasher.update(b":ip:");
        hasher.update(ip.as_bytes());
        return format!("ip:{}", hex::encode(hasher.finalize()));
    }
    if let Some(phone) = sender.phone.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let mut hasher = Sha256::new();
        hasher.update(firm_id.to_string().as_bytes());
        hasher.update(b":phone:");
        hasher.update(phone.as_bytes());
        return format!("sender:{}", hex::encode(hasher.finalize()));
    }
    "anon".to_owned()
}

/// Atomically claims one slot in the per-firm, per-channel, per-source hourly cap.
/// Returns `Ok(false)` when `cap <= 0` or the cap has been reached.
async fn claim_hourly_cap(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    channel: &str,
    source_key: &str,
    now: Timestamp,
    cap: i32,
) -> laravel::Result<bool> {
    if cap <= 0 {
        return Ok(false);
    }
    let hour_secs = (now.as_second() / 3600) * 3600;
    let window_hour = Timestamp::from_second(hour_secs).unwrap_or(now);
    let claimed = tx
        .query(
            "INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
             SELECT $1, $2, $3, $4, 1
             WHERE $5 > 0
             ON CONFLICT (firm_id, channel, source_key, window_hour)
             DO UPDATE SET created_count = channel_capture_hourly_caps.created_count + 1
             WHERE channel_capture_hourly_caps.created_count < $5
             RETURNING created_count",
        )
        .bind(firm_id)
        .bind(channel)
        .bind(source_key)
        .bind(window_hour)
        .bind(cap)
        .scalar::<i32>()
        .await?;

    Ok(claimed.is_some())
}

/// Mirrors an explicit WhatsApp opt-in into `contact_consents` unless already opted out.
pub async fn mirror_whatsapp_opt_in(
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::transaction(async |tx| {
        mirror_whatsapp_opt_in_tx(tx, firm_id, contact_id, channel, actor_user_id, now.timestamp()).await
    })
    .await
}

async fn mirror_whatsapp_opt_in_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    let opted_out = is_whatsapp_opted_out(firm_id, contact_id).await?;
    if opted_out {
        return Ok(());
    }
    let latest = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;
    if latest.as_ref().is_some_and(|c| c.status == "active") {
        return Ok(());
    }
    let text = "Autorizo o recebimento de mensagens informativas por WhatsApp.";
    let texts = consent_texts();
    create!(ContactConsent {
        firm_id: firm_id,
        contact_id: contact_id,
        purpose: ConsentPurpose::WhatsappMessaging.key(),
        status: "active",
        authorized_address: None::<String>,
        text_version: texts.version.clone(),
        text_hash: hex::encode(Sha256::digest(text.as_bytes())),
        recorded_at: now,
        channel: channel.to_owned(),
        ip_address: None::<String>,
        user_agent: None::<String>,
        recorded_by_id: actor_user_id,
    })
    .await?;
    let _ = tx;
    Ok(())
}

/// Mirrors a WhatsApp opt-out (`SAIR`/`PARAR` or staff revocation) across `contact_consents` and `whatsapp_threads`.
pub async fn mirror_whatsapp_opt_out(
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::transaction(async |tx| {
        mirror_whatsapp_opt_out_tx(tx, firm_id, contact_id, channel, actor_user_id, now.timestamp()).await
    })
    .await
}

pub(crate) async fn mirror_whatsapp_opt_out_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    contact_id: i64,
    channel: &str,
    actor_user_id: Option<i64>,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE whatsapp_threads
         SET opted_out_at = COALESCE(opted_out_at, $1), updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    let latest = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;

    if let Some(grant) = latest.filter(|c| c.status == "active") {
        create!(ContactConsent {
            firm_id: firm_id,
            contact_id: contact_id,
            purpose: ConsentPurpose::WhatsappMessaging.key(),
            status: "revoked",
            authorized_address: grant.authorized_address,
            text_version: grant.text_version,
            text_hash: grant.text_hash,
            recorded_at: now,
            channel: channel.to_owned(),
            recorded_by_id: actor_user_id,
            revoked_at: Some(now),
            grant_id: Some(grant.id),
            disposition: None::<String>,
        })
        .await?;
    }
    Ok(())
}

/// Returns true if the contact has opted out of WhatsApp messaging on any channel.
pub async fn is_whatsapp_opted_out(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    let thread_opted_out = query!(
        "SELECT EXISTS (
            SELECT 1 FROM whatsapp_threads
            WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND opted_out_at IS NOT NULL
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if thread_opted_out {
        return Ok(true);
    }

    let consent = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::WhatsappMessaging.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?;

    Ok(consent.is_some_and(|c| c.status == "revoked"))
}

pub async fn load_consent_state(firm_id: i64, contact_id: i64) -> laravel::Result<ConsentState> {
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;

    let sensitive = super::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::ServiceSensitiveData)
        .await?
        .is_some_and(|c| c.status == "active");
    let newsletter = super::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::Newsletter)
        .await?
        .is_some_and(|c| c.status == "active");

    let wa_consent =
        super::contact_intake::current_consent(firm_id, contact_id, ConsentPurpose::WhatsappMessaging).await?;
    let wa_thread_opted_out = query!(
        "SELECT EXISTS (
            SELECT 1 FROM whatsapp_threads
            WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND opted_out_at IS NOT NULL
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);

    let whatsapp_messaging = if wa_thread_opted_out || wa_consent.as_ref().is_some_and(|c| c.status == "revoked") {
        Some(false)
    } else if wa_consent.as_ref().is_some_and(|c| c.status == "active") {
        Some(true)
    } else {
        None
    };

    Ok(ConsentState {
        privacy_acknowledged: contact.privacy_acknowledged_at.is_some(),
        service_sensitive_data: sensitive,
        newsletter,
        whatsapp_messaging,
    })
}

/// LGPD data-subject portability export for a contact's channel capture entries.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedCaptureEntry>> {
    let entries = ChannelCaptureEntry::query()
        .filter(ChannelCaptureEntry::firm_id.eq(firm_id) & ChannelCaptureEntry::contact_id.eq(contact_id))
        .order_by(ChannelCaptureEntry::captured_at.asc())
        .order_by(ChannelCaptureEntry::id.asc())
        .get()
        .await?;

    Ok(entries
        .into_iter()
        .map(|e| ExportedCaptureEntry {
            id: e.id,
            channel: e.channel,
            entry_point: e.entry_point,
            status: e.status,
            potential_duplicate: e.potential_duplicate,
            needs_human_reply: e.needs_human_reply,
            matched_by: e.matched_by,
            captured_at: e.captured_at.as_second(),
        })
        .collect())
}

/// Scrubs or deletes capture entries during CRM contact erasure or anonymization (ADR 0030).
pub async fn scrub_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!("DELETE FROM channel_capture_entries WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}

/// Transaction-scoped variant of [`scrub_for_contact`].
pub async fn scrub_for_contact_in(tx: &mut AnyTransaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("DELETE FROM channel_capture_entries WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    Ok(())
}
