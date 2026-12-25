//! Contact resolution for one capture: attach to a verified match or create a new lead.

use laravel::db::Transaction;
use laravel::model::create;
use serde_json::json;

use super::pipeline::CaptureCtx;
use super::{CaptureChannel, MatchedBy, matching};
use crate::events::{ContactCreated, ContactInteractionLogged};
use crate::models::contact_interaction::ContactInteraction;
use crate::models::{Contact, record_activity};
use crate::services::client_documents::{self, ClientDocument, Writer};
use crate::services::crm_funnel;

/// The contact a capture resolved to, plus what the resolution did.
pub(super) struct Resolved {
    pub contact: Contact,
    pub created_contact: bool,
    pub interaction_id: Option<i64>,
    pub matched_by: Option<MatchedBy>,
    pub potential_duplicate: bool,
    pub duplicate_candidate_ids: Vec<i64>,
}

pub(super) async fn resolve_contact(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>) -> laravel::Result<Resolved> {
    let is_verified = ctx.is_verified();
    let match_result = find_match(tx, ctx, is_verified).await?;
    match match_result {
        Some(matched) if is_verified => attach_to_match(tx, ctx, matched).await,
        other => create_lead(tx, ctx, other).await,
    }
}

async fn find_match(
    tx: &mut Transaction<'_>,
    ctx: &CaptureCtx<'_>,
    is_verified: bool,
) -> laravel::Result<Option<matching::MatchOutcome>> {
    if ctx.channel != CaptureChannel::ClientPortal {
        let open_only = ctx.channel.matches_open_leads_only();
        return matching::find_matches(tx, ctx.firm_id, ctx.sender, open_only, is_verified).await;
    }
    let cid = ctx.sender.contact_id.ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL FOR UPDATE")
        .bind(ctx.firm_id)
        .bind(cid)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Some(matching::MatchOutcome {
        primary_contact_id: cid,
        matched_by: MatchedBy::ContactId,
        potential_duplicate: false,
        candidate_ids: Vec::new(),
    }))
}

async fn attach_to_match(
    tx: &mut Transaction<'_>,
    ctx: &CaptureCtx<'_>,
    matched: matching::MatchOutcome,
) -> laravel::Result<Resolved> {
    let contact_id = matched.primary_contact_id;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;
    lock_actor_membership(tx, ctx).await?;
    let opportunity_id = lock_open_opportunity(tx, ctx.firm_id, contact_id).await?;
    if ctx.channel.matches_open_leads_only() && opportunity_id.is_none() {
        return Err(laravel::abort(404));
    }
    let interaction_id = if ctx.payload.record_interaction_on_match {
        Some(record_match_interaction(ctx, &matched, opportunity_id).await?)
    } else {
        None
    };
    if matched.potential_duplicate {
        let details = json!({
            "contact_id": contact_id,
            "candidate_ids": matched.candidate_ids,
            "matched_by": matched.matched_by.key(),
            "channel": ctx.channel.key(),
        });
        log_duplicate_flag(ctx, contact_id, details).await?;
    }
    Ok(Resolved {
        contact,
        created_contact: false,
        interaction_id,
        matched_by: Some(matched.matched_by),
        potential_duplicate: matched.potential_duplicate,
        duplicate_candidate_ids: matched.candidate_ids,
    })
}

async fn lock_actor_membership(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>) -> laravel::Result<()> {
    let Some(user_id) = ctx.payload.actor_user_id else {
        return Ok(());
    };
    tx.query("SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active FOR KEY SHARE")
        .bind(ctx.firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    Ok(())
}

async fn lock_open_opportunity(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "SELECT o.id FROM opportunities o
         WHERE o.firm_id = $1 AND o.contact_id = $2 AND o.status = 'open'
         ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
              WHERE i.firm_id = o.firm_id AND i.opportunity_id = o.id), o.created_at) DESC, o.id
         LIMIT 1 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(contact_id)
    .scalar::<i64>()
    .await
}

fn interaction_kind(ctx: &CaptureCtx<'_>) -> String {
    ctx.payload.interaction_kind.clone().unwrap_or_else(|| {
        match ctx.channel {
            CaptureChannel::Whatsapp => "whatsapp",
            CaptureChannel::ClientPortal => "documentos",
            _ => "nota",
        }
        .to_owned()
    })
}

fn interaction_summary(ctx: &CaptureCtx<'_>) -> String {
    match (ctx.payload.subject.clone(), ctx.payload.description.clone()) {
        (Some(s), Some(d)) => format!("{s}\n\n{d}"),
        (Some(s), None) => s,
        (None, Some(d)) => d,
        (None, None) => match ctx.channel {
            CaptureChannel::Whatsapp => "Interação via WhatsApp",
            CaptureChannel::ClientPortal => "Interação no portal do cliente",
            CaptureChannel::WebsiteForm => "Contato pelo formulário do site",
            CaptureChannel::WebsiteChatbot => "Contato pelo chatbot do site",
            CaptureChannel::Manual => "Registro manual de atendimento",
        }
        .to_owned(),
    }
}

async fn create_interaction(
    ctx: &CaptureCtx<'_>,
    contact_id: i64,
    opportunity_id: Option<i64>,
) -> laravel::Result<ContactInteraction> {
    create!(ContactInteraction {
        firm_id: ctx.firm_id,
        contact_id: contact_id,
        opportunity_id: opportunity_id,
        author_user_id: ctx.payload.actor_user_id,
        channel: Some(ctx.channel.key().to_owned()),
        entry_point: ctx.payload.entry_point.clone(),
        kind: interaction_kind(ctx),
        direction: "entrada",
        occurred_at: ctx.now.clone(),
        summary: Some(interaction_summary(ctx)),
    })
    .await
}

async fn record_match_interaction(
    ctx: &CaptureCtx<'_>,
    matched: &matching::MatchOutcome,
    opportunity_id: Option<i64>,
) -> laravel::Result<i64> {
    let contact_id = matched.primary_contact_id;
    let interaction = create_interaction(ctx, contact_id, opportunity_id).await?;
    ContactInteractionLogged {
        firm_id: ctx.firm_id,
        actor_user_id: ctx.payload.actor_user_id,
        contact_id,
        interaction_id: interaction.id,
        direction: interaction.direction,
        corrects_interaction_id: None,
        opportunity_id,
    }
    .dispatch()
    .await?;
    if ctx.channel.matches_open_leads_only() {
        let details = json!({
            "contact_id": contact_id,
            "opportunity_id": opportunity_id,
            "interaction_id": interaction.id,
            "matched_by": matched.matched_by.key(),
        });
        log_activity(ctx, "crm.contact.duplicate_attached", contact_id, details).await?;
    }
    Ok(interaction.id)
}

async fn log_activity(
    ctx: &CaptureCtx<'_>,
    action: &str,
    contact_id: i64,
    details: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(ctx.firm_id),
        ctx.payload.actor_user_id,
        action,
        Some("contact"),
        Some(contact_id),
        details,
    )
    .await?;
    Ok(())
}

async fn log_duplicate_flag(ctx: &CaptureCtx<'_>, contact_id: i64, details: serde_json::Value) -> laravel::Result<()> {
    log_activity(ctx, "crm.contact.potential_duplicate_flagged", contact_id, details).await
}

async fn announce_contact(ctx: &CaptureCtx<'_>, contact: &Contact) -> laravel::Result<()> {
    ContactCreated {
        firm_id: ctx.firm_id,
        actor_user_id: ctx.payload.actor_user_id,
        contact_id: contact.id,
        source: contact.source.clone(),
    }
    .dispatch()
    .await
}

async fn create_lead(
    tx: &mut Transaction<'_>,
    ctx: &CaptureCtx<'_>,
    unverified_hit: Option<matching::MatchOutcome>,
) -> laravel::Result<Resolved> {
    let (potential_duplicate, duplicate_candidate_ids) = match unverified_hit {
        Some(hit) => (true, hit.candidate_ids),
        None => (false, Vec::new()),
    };
    let contact = insert_lead_contact(tx, ctx).await?;
    // ADR 0023 lock order: firm, contact, membership, opportunity, then follow-ups.
    crm_funnel::create_initial_opportunity(
        tx,
        ctx.firm_id,
        contact.id,
        ctx.requested_on,
        ctx.payload.actor_user_id,
        &ctx.practice_area,
    )
    .await?;
    announce_contact(ctx, &contact).await?;
    if potential_duplicate {
        let details = json!({
            "contact_id": contact.id,
            "candidate_ids": duplicate_candidate_ids,
            "channel": ctx.channel.key(),
        });
        log_duplicate_flag(ctx, contact.id, details).await?;
    }
    Ok(Resolved {
        contact,
        created_contact: true,
        interaction_id: None,
        matched_by: None,
        potential_duplicate,
        duplicate_candidate_ids,
    })
}

async fn insert_lead_contact(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>) -> laravel::Result<Contact> {
    let sender = ctx.sender;
    let name = sender
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Contato")
        .to_owned();
    let contact = create!(Contact {
        firm_id: ctx.firm_id,
        contact_type: "lead",
        is_company: false,
        status: "new",
        source: ctx.channel.key(),
        name: name,
        email: sender.email.clone(),
        phone: sender.phone.clone(),
        subject: ctx.payload.subject.clone(),
        description: ctx.payload.description.clone(),
        privacy_acknowledged_at: ctx.payload.privacy_acknowledged.then_some(ctx.now.clone()),
        legal_basis: Some("lgpd_7_v".to_owned()),
    })
    .await?;
    // A number with wrong check digits is nobody's document, so it is not kept.
    if let Some(document) = sender.document.as_deref().and_then(ClientDocument::parse) {
        let writer = Writer {
            member_id: None,
            user_id: ctx.payload.actor_user_id,
        };
        client_documents::save_tx(tx, (ctx.firm_id, contact.id), &document, writer).await?;
    }
    crate::services::contact_match_keys::recompute_for_contact(tx, ctx.firm_id, contact.id).await?;
    Ok(contact)
}
