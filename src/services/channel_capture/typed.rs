//! A lead that a member types (#519). Nothing is saved before the member decides about a person the firm already knows.

use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};

use super::pipeline::{CaptureCtx, build_ctx, replay_outcome, run_capture};
use super::resolve::{DUPLICATE_FLAGGED, lead_name};
use super::{CaptureChannel, CaptureOutcome, CapturePayload, CaptureSender, MatchedBy, matching, new_matter};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent};
use crate::models::contact_interaction::ContactInteraction;
use crate::models::opportunity::Opportunity;
use crate::models::{ActivityLog, ChannelCaptureEntry, Contact};
use crate::services::crm_funnel;

/// How long the same request counts as sent twice: a double click, a retry, a second tab.
const REPEAT_MINUTES: i64 = 5;

pub enum TypedCapture {
    Saved(Box<CaptureOutcome>),
    /// Nothing was written. The contacts with the typed e-mail or phone; empty when only the chosen contact lost them.
    Undecided(Vec<(MatchedBy, i64)>),
}

/// Saves the lead when nobody has the e-mail or the phone, or when the member decided: `existing_contact_id` of the
/// payload, or `another_person`. The check runs under the lock of the funnel, so two requests at once cannot both find
/// nobody.
pub async fn capture_typed(
    firm_id: i64,
    sender: CaptureSender,
    payload: CapturePayload,
    another_person: bool,
) -> laravel::Result<TypedCapture> {
    let ctx = build_ctx(firm_id, CaptureChannel::Manual, &sender, &payload)?;
    db::transaction(async |tx| Box::pin(run(tx, &ctx, another_person)).await).await
}

async fn run(tx: &mut Transaction<'_>, ctx: &CaptureCtx<'_>, another_person: bool) -> laravel::Result<TypedCapture> {
    crm_funnel::lock_funnel(tx, ctx.firm_id).await?;
    let known = matching::known_contacts(tx, ctx.firm_id, ctx.sender).await?;
    let chosen = ctx.payload.existing_contact_id;
    let is_decided = match chosen {
        Some(chosen) => known.iter().any(|(_, id)| *id == chosen),
        None => known.is_empty() || another_person,
    };
    if !is_decided {
        return Ok(TypedCapture::Undecided(known));
    }
    let repeated = match chosen {
        Some(contact_id) => find_repeated(ctx, contact_id).await?,
        None if !known.is_empty() => find_repeated_person(ctx).await?,
        None => None,
    };
    let outcome = match repeated {
        Some(entry) => replay_outcome(ctx.firm_id, entry).await?,
        None => run_capture(tx, ctx).await?,
    };
    Ok(TypedCapture::Saved(Box::new(outcome)))
}

/// The entry of the same matter that the same member saved a moment ago.
async fn find_repeated(ctx: &CaptureCtx<'_>, contact_id: i64) -> laravel::Result<Option<ChannelCaptureEntry>> {
    let since = ctx.now.timestamp() - REPEAT_MINUTES.minutes();
    let notes = ContactInteraction::query()
        .filter(
            ContactInteraction::firm_id.eq(ctx.firm_id)
                & ContactInteraction::contact_id.eq(contact_id)
                & ContactInteraction::author_user_id.eq(ctx.payload.actor_user_id)
                & ContactInteraction::entry_point.eq(ctx.payload.entry_point.clone())
                & ContactInteraction::occurred_at.ge(since),
        )
        .order_by(ContactInteraction::id.desc())
        .get()
        .await?;
    let typed = new_matter::typed_text(ctx);
    for note in notes {
        // A text that nobody can read is not the one that was typed.
        let summary = note.summary.read("contact_interactions", note.id).ok().flatten();
        let is_same_text = summary == Some(&typed);
        if is_same_text
            && is_same_open_matter(ctx, &note).await?
            && has_all_consents(ctx, contact_id, &note.occurred_at).await?
        {
            return ChannelCaptureEntry::query()
                .filter(
                    ChannelCaptureEntry::firm_id.eq(ctx.firm_id)
                        & ChannelCaptureEntry::interaction_id.eq(Some(note.id)),
                )
                .first()
                .await;
        }
    }
    Ok(None)
}

/// The contact that the same member saved a moment ago as another person with the same data. The mark "possible duplicate"
/// tells it from the known contact of the question.
async fn find_repeated_person(ctx: &CaptureCtx<'_>) -> laravel::Result<Option<ChannelCaptureEntry>> {
    let since = ctx.now.timestamp() - REPEAT_MINUTES.minutes();
    let entries = ChannelCaptureEntry::query()
        .filter(
            ChannelCaptureEntry::firm_id.eq(ctx.firm_id)
                & ChannelCaptureEntry::channel.eq(ctx.channel.key())
                & ChannelCaptureEntry::entry_point.eq(ctx.payload.entry_point.clone())
                & ChannelCaptureEntry::potential_duplicate.eq(true)
                & ChannelCaptureEntry::captured_at.ge(since),
        )
        .order_by(ChannelCaptureEntry::id.desc())
        .get()
        .await?;
    for entry in entries {
        let is_same = is_same_person(ctx, entry.contact_id).await?
            && has_open_matter(ctx, entry.contact_id).await?
            && has_all_consents(ctx, entry.contact_id, &entry.captured_at).await?;
        if is_same {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

/// Whether this member saved the contact, with exactly what is typed now.
async fn is_same_person(ctx: &CaptureCtx<'_>, contact_id: i64) -> laravel::Result<bool> {
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(ctx.firm_id) & Contact::id.eq(contact_id))
        .first_or_fail()
        .await?;
    let (sender, payload) = (ctx.sender, ctx.payload);
    // A text that nobody can read is not the one that was typed.
    let (Ok(subject), Ok(description)) = (contact.read_subject(), contact.read_description()) else {
        return Ok(false);
    };
    let is_same_text = contact.name == lead_name(sender)
        && (&contact.email, &contact.phone) == (&sender.email, &sender.phone)
        && (subject, description) == (payload.subject.as_deref(), payload.description.as_deref());
    if !is_same_text {
        return Ok(false);
    }
    let saved = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(Some(ctx.firm_id))
                & ActivityLog::user_id.eq(payload.actor_user_id)
                & ActivityLog::action.eq(DUPLICATE_FLAGGED)
                & ActivityLog::subject_id.eq(Some(contact_id)),
        )
        .count()
        .await?;
    Ok(saved > 0)
}

async fn has_open_matter(ctx: &CaptureCtx<'_>, contact_id: i64) -> laravel::Result<bool> {
    let open = Opportunity::query()
        .filter(
            Opportunity::firm_id.eq(ctx.firm_id)
                & Opportunity::contact_id.eq(contact_id)
                & Opportunity::status.eq("open")
                & Opportunity::practice_area.eq(&ctx.practice_area),
        )
        .count()
        .await?;
    Ok(open > 0)
}

async fn is_same_open_matter(ctx: &CaptureCtx<'_>, note: &ContactInteraction) -> laravel::Result<bool> {
    let Some(opportunity_id) = note.opportunity_id else {
        return Ok(false);
    };
    let same = Opportunity::query()
        .filter(
            Opportunity::firm_id.eq(ctx.firm_id)
                & Opportunity::id.eq(opportunity_id)
                & Opportunity::status.eq("open")
                & Opportunity::practice_area.eq(&ctx.practice_area),
        )
        .count()
        .await?;
    Ok(same > 0)
}

/// Whether the first request recorded every consent of this one: a consent ticked only now must not get lost.
async fn has_all_consents(ctx: &CaptureCtx<'_>, contact_id: i64, recorded_at: &Timestamp) -> laravel::Result<bool> {
    let recorded = ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(ctx.firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::recorded_at.eq(*recorded_at),
        )
        .pluck(ContactConsent::purpose)
        .await?;
    let consents = &ctx.payload.consents;
    Ok([
        (ConsentPurpose::ServiceSensitiveData, consents.sensitive_data),
        (ConsentPurpose::Newsletter, consents.newsletter),
    ]
    .into_iter()
    .filter(|(_, is_given)| *is_given)
    .all(|(purpose, _)| recorded.iter().any(|key| key == purpose.key())))
}
