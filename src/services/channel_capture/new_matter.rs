//! A new matter for a contact the firm already knows (#519): a member typed the person again and chose the contact.

use laravel::db::Transaction;
use laravel::model::create;
use serde_json::json;

use super::pipeline::CaptureCtx;
use super::resolve::{Resolved, lock_actor_membership, log_activity};
use super::{CaptureChannel, MatchedBy, matching};
use crate::models::Contact;
use crate::models::contact_interaction::ContactInteraction;
use crate::services::{crm_funnel, follow_ups};

/// Opens an opportunity for the contact and keeps all that was typed in an internal note. The contact row and the pending
/// follow-ups of their other matters stay as they are: the member registered something, the person did not reply. When
/// none is pending, this matter starts the reminders.
pub(super) async fn add_matter(
    tx: &mut Transaction<'_>,
    ctx: &CaptureCtx<'_>,
    contact_id: i64,
) -> laravel::Result<Resolved> {
    if ctx.channel != CaptureChannel::Manual {
        return Err(laravel::abort(404));
    }
    let matched_by = check_choice(tx, ctx, contact_id).await?;
    matching::lock_contact(tx, ctx.firm_id, contact_id).await?;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;
    lock_actor_membership(tx, ctx).await?;
    let (firm_id, actor_id) = (ctx.firm_id, ctx.payload.actor_user_id);
    let opportunity_id = crm_funnel::create_opportunity(tx, firm_id, contact_id, actor_id, &ctx.practice_area).await?;
    let note = write_note(ctx, contact_id, opportunity_id).await?;
    follow_ups::schedule_for_new_matter(firm_id, opportunity_id, contact_id, ctx.requested_on, actor_id).await?;
    let details = json!({
        "contact_id": contact_id,
        "opportunity_id": opportunity_id,
        "interaction_id": note.id,
        "matched_by": matched_by.key(),
    });
    log_activity(ctx, "crm.contact.matter_added", contact_id, details).await?;
    Ok(Resolved {
        contact,
        created_contact: false,
        interaction_id: Some(note.id),
        matched_by: Some(matched_by),
        potential_duplicate: false,
        duplicate_candidate_ids: Vec::new(),
    })
}

/// The choice comes from the browser: only a contact with the typed e-mail or phone can be chosen.
async fn check_choice(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>, contact_id: i64) -> laravel::Result<MatchedBy> {
    let known = matching::known_contacts(tx, ctx.firm_id, ctx.sender).await?;
    let chosen = known.into_iter().find(|(_, id)| *id == contact_id);
    chosen
        .map(|(matched_by, _)| matched_by)
        .ok_or_else(|| laravel::abort(404))
}

async fn write_note(ctx: &CaptureCtx<'_>, contact_id: i64, opportunity_id: i64) -> laravel::Result<ContactInteraction> {
    create!(ContactInteraction {
        firm_id: ctx.firm_id,
        contact_id: contact_id,
        opportunity_id: Some(opportunity_id),
        author_user_id: ctx.payload.actor_user_id,
        channel: Some(ctx.channel.key().to_owned()),
        entry_point: ctx.payload.entry_point.clone(),
        kind: "nota",
        direction: "interna",
        occurred_at: ctx.now.clone(),
        summary: Some(typed_text(ctx)),
    })
    .await
}

/// Everything the member typed, also when it differs from the contact: nothing is dropped.
pub(super) fn typed_text(ctx: &CaptureCtx<'_>) -> String {
    let (sender, payload) = (ctx.sender, ctx.payload);
    let lines = [
        ("Nome informado", &sender.name),
        ("E-mail informado", &sender.email),
        ("Telefone informado", &sender.phone),
        ("Assunto", &payload.subject),
        ("Descrição", &payload.description),
    ];
    let typed = lines.into_iter().filter_map(|(label, value)| {
        let value = value.as_deref().map(str::trim).filter(|value| !value.is_empty())?;
        Some(format!("{label}: {value}"))
    });
    let mut text = vec!["Novo assunto de um contato já cadastrado.".to_owned()];
    text.extend(typed);
    text.join("\n")
}
