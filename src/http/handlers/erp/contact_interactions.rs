use laravel::auth::Authenticated;
use laravel::db::{self, col};
use laravel::pagination::SimplePaginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::services::contact_interactions::{InteractionTarget, StoreInteractionInput, lock_contact, log_interaction};
use crate::support::lenient_encrypted::LenientEncrypted;

/// Record references read before validation, so unknown or foreign ids answer 404 first (AGENTS.md §5.1).
#[laravel::input]
#[validate(authenticated)]
struct InteractionTargets {
    corrects_interaction_id: Option<i64>,
    opportunity_id: Option<i64>,
}

#[derive(db::FromRow)]
struct TimelineRow {
    id: i64,
    kind: String,
    direction: String,
    author: Option<String>,
    channel: Option<String>,
    occurred_at: Timestamp,
    summary: LenientEncrypted<String>,
    granted: bool,
    corrects_interaction_id: Option<i64>,
    corrected: bool,
    opportunity_id: Option<i64>,
}

const TIMELINE_COLUMNS: [&str; 8] = [
    "entry.id",
    "entry.kind",
    "entry.direction",
    "author.name as author",
    "entry.channel",
    "entry.occurred_at",
    "entry.corrects_interaction_id",
    "entry.opportunity_id",
];

pub(super) async fn timeline(
    firm_id: i64,
    contact_id: i64,
    legal_access: bool,
    member_id: i64,
) -> laravel::Result<SimplePaginator<Value>> {
    let granted = db::raw!(
        "({legal_access} OR entry.administrative OR EXISTS (
        SELECT 1 FROM opportunities AS opportunity WHERE opportunity.firm_id = entry.firm_id
            AND opportunity.id = entry.opportunity_id AND opportunity.assistant_membership_id = {member_id}))"
    );
    let summary = db::raw!("CASE WHEN ({legal_access} OR entry.administrative OR EXISTS (
        SELECT 1 FROM opportunities AS opportunity WHERE opportunity.firm_id = entry.firm_id
            AND opportunity.id = entry.opportunity_id AND opportunity.assistant_membership_id = {member_id})) THEN entry.summary END");
    let page = db::table("contact_interactions as entry")
        .left_join("users as author", col("author.id").eq(col("entry.author_user_id")))
        .left_join(
            "contact_interactions as correction",
            col("correction.firm_id").eq(col("entry.firm_id"))
                & col("correction.contact_id").eq(col("entry.contact_id"))
                & col("correction.corrects_interaction_id").eq(col("entry.id")),
        )
        .filter(col("entry.firm_id").eq(firm_id) & col("entry.contact_id").eq(contact_id))
        .select(TIMELINE_COLUMNS)
        .add_select((
            summary.alias("summary"),
            granted.alias("granted"),
            db::raw!("correction.id IS NOT NULL").alias("corrected"),
        ))
        .order_by(col("entry.occurred_at").desc())
        .order_by(col("entry.id").desc())
        .simple_paginate::<TimelineRow>(20)
        .await?;

    Ok(page.map(timeline_entry))
}

/// Entries the viewer is not granted keep only their metadata (kind, time, author, channel).
fn timeline_entry(row: TimelineRow) -> Value {
    if !row.granted {
        let mut metadata = json!({ "kind": row.kind, "occurred_at": row.occurred_at, "author": row.author });
        if let Some(channel) = row.channel {
            metadata["channel"] = json!(channel);
        }
        return metadata;
    }
    json!({
        "id": row.id,
        "kind": row.kind,
        "direction": row.direction,
        "occurred_at": row.occurred_at,
        "channel": row.channel, "author": row.author,
        "summary": row.summary.shown("contact_interactions", row.id),
        "corrects_interaction_id": row.corrects_interaction_id,
        "corrected": row.corrected,
        "opportunity_id": row.opportunity_id,
    })
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let target = InteractionTarget::authorize(&user, &ctx, contact_id).await?;
    db::transaction(async |tx| {
        lock_contact(tx, ctx.firm.id, contact_id).await?;
        record_interaction(&target, &request).await
    })
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

/// Runs inside the contact-locked transaction of [`store`].
async fn record_interaction(target: &InteractionTarget<'_>, request: &Request) -> laravel::Result<()> {
    let InteractionTargets {
        corrects_interaction_id,
        opportunity_id: linked_opportunity,
    } = request.parse()?;
    if let Some(id) = linked_opportunity {
        target.check_opportunity(id).await?;
    }
    let original = match corrects_interaction_id {
        Some(id) => Some(target.load_original(id).await?),
        None => None,
    };
    target.authorize_assist(original.as_ref(), linked_opportunity).await?;

    let input: StoreInteractionInput = request.validate().await?;
    let entry = target.check(original, input, linked_opportunity).await?;
    log_interaction(target, entry, corrects_interaction_id).await?;
    Ok(())
}
