//! Follow-ups (#36, ADR 0024): the "Follow-ups pendentes" page, the contact-detail list, and the done and manual
//! cancel actions. A follow-up is an internal reminder; nothing here contacts the lead.

use laravel::auth::Authenticated;
use laravel::db::{self, col, query};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::follow_up::{
    CANCEL_CASE_OPENED, CANCEL_MANUAL, FollowUp, FollowUpPolicy, HandlingScope, SUBJECT_TYPE,
};
use crate::models::{User, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::follow_ups::{self, Scope};

pub const PAGE: &str = "/erp/crm/follow-ups";
const PER_PAGE: u64 = 25;

pub fn routes(route: &mut Router) {
    route.get(PAGE, index);
    route.post("/erp/crm/follow-ups/{id}/completion", complete);
    route.post("/erp/crm/follow-ups/{id}/cancellation", cancel);
}

#[laravel::query]
#[derive(Serialize)]
pub struct FollowUpFilters {
    /// `open` (pending and due, the default), `due`, `pending`, `done` or `cancelled`.
    #[validate(one_of("open", "due", "pending", "done", "cancelled"))]
    pub status: Option<String>,
    /// Administrators only: `all` (the default), `mine_or_unassigned`, `mine`, `unassigned`, or a membership id.
    #[validate(max_length(20))]
    pub responsible: Option<String>,
}

#[derive(db::FromRow, Serialize)]
pub struct Row {
    assistant_membership_id: Option<i64>,
    id: i64,
    opportunity_id: i64,
    pub contact_id: i64,
    pub contact_name: String,
    opportunity_title: String,
    pub sequence: i16,
    pub due_on: civil::Date,
    pub status: String,
    cancel_reason: Option<String>,
    responsible_member_id: Option<i64>,
    responsible_name: Option<String>,
    done_at: Option<Timestamp>,
    done_by_name: Option<String>,
}

/// A follow-up as the pages show it, with whether the viewer may complete or cancel it (rule 6).
#[derive(Serialize)]
pub(super) struct FollowUpRow {
    #[serde(flatten)]
    row: Row,
    can_handle: bool,
}

fn rows_query(firm_id: i64) -> db::Builder {
    db::table("follow_ups as follow_up")
        .join(
            "contacts as contact",
            col("contact.firm_id").eq(col("follow_up.firm_id")) & col("contact.id").eq(col("follow_up.contact_id")),
        )
        .join(
            "opportunities as opportunity",
            col("opportunity.firm_id").eq(col("follow_up.firm_id"))
                & col("opportunity.id").eq(col("follow_up.opportunity_id")),
        )
        .left_join(
            "firm_user as member",
            col("member.firm_id").eq(col("follow_up.firm_id"))
                & col("member.id").eq(col("follow_up.responsible_member_id")),
        )
        .left_join("users as responsible", col("responsible.id").eq(col("member.user_id")))
        .left_join("users as done_by", col("done_by.id").eq(col("follow_up.done_by_id")))
        .filter(col("follow_up.firm_id").eq(firm_id))
        .select([
            "opportunity.assistant_membership_id",
            "follow_up.id",
            "follow_up.opportunity_id",
            "follow_up.contact_id",
            "contact.name as contact_name",
            "opportunity.title as opportunity_title",
            "follow_up.sequence",
            "follow_up.due_on",
            "follow_up.status",
            "follow_up.cancel_reason",
            "follow_up.responsible_member_id",
            "responsible.name as responsible_name",
            "follow_up.done_at",
            "done_by.name as done_by_name",
        ])
}

fn flag(scope: HandlingScope, mut row: Row) -> FollowUpRow {
    // A case may be sealed or have been sealed since cancellation. CRM exposes the status alone.
    if row.cancel_reason.as_deref() == Some(CANCEL_CASE_OPENED) {
        row.cancel_reason = None;
    }
    FollowUpRow {
        can_handle: matches!(row.status.as_str(), "pending" | "due")
            && scope.allows(row.responsible_member_id, row.assistant_membership_id),
        row,
    }
}

/// Every follow-up of the contact, for the contact detail (grouped by opportunity in the browser).
pub(super) async fn for_contact(user: &User, firm_id: i64, contact_id: i64) -> laravel::Result<Vec<FollowUpRow>> {
    let scope = HandlingScope::for_user(user, firm_id).await;
    Ok(rows_query(firm_id)
        .filter(col("follow_up.contact_id").eq(contact_id))
        .order_by(col("follow_up.opportunity_id").desc())
        .order_by(col("follow_up.sequence").asc())
        .get::<Row>()
        .await?
        .into_iter()
        .map(|row| flag(scope, row))
        .collect())
}

/// Administrators choose the responsible filter; everyone else sees the follow-ups they are responsible for.
/// Administrators see the whole firm, unassigned ones included, and can narrow it down.
fn responsible_scope(view_all: bool, requested: Option<&str>) -> String {
    if view_all {
        requested.unwrap_or("all").to_owned()
    } else {
        "mine".to_owned()
    }
}

/// Narrows the follow-up rows by status and by responsible member (`me` is the viewer's membership).
fn filter_rows(rows: db::Builder, status: &str, responsible: &str, me: i64) -> db::Builder {
    let rows = match status {
        "open" => rows.filter(db::raw!("follow_up.status IN ('pending', 'due')")),
        other => rows.filter(col("follow_up.status").eq(other.to_owned())),
    };
    match responsible {
        "all" => rows,
        "mine" => rows
            .filter(col("follow_up.responsible_member_id").eq(me) | col("opportunity.assistant_membership_id").eq(me)),
        "unassigned" => rows.filter(col("follow_up.responsible_member_id").is_null()),
        "mine_or_unassigned" => rows
            .filter(col("follow_up.responsible_member_id").eq(me) | col("follow_up.responsible_member_id").is_null()),
        other => match other.parse::<i64>() {
            Ok(member_id) => rows.filter(col("follow_up.responsible_member_id").eq(member_id)),
            Err(_) => rows.filter(db::raw!("FALSE")),
        },
    }
}

/// Follow-ups already due first, then by date.
fn by_urgency(rows: db::Builder) -> db::Builder {
    rows.order_by(db::raw!("CASE follow_up.status WHEN 'due' THEN 0 WHEN 'pending' THEN 1 ELSE 2 END").asc())
        .order_by(col("follow_up.due_on").asc())
        .order_by(col("follow_up.id").asc())
}

/// The open follow-ups the page lists for `user` when it opens: all of the firm's for an Administrator, else their own.
pub async fn open_for(user: &User, ctx: &FirmContext) -> laravel::Result<Vec<Row>> {
    let view_all = FollowUpPolicy::view_all(user, ctx.firm.id).await;
    let responsible = responsible_scope(view_all, None);
    let rows = filter_rows(rows_query(ctx.firm.id), "open", &responsible, ctx.membership.id);
    by_urgency(rows).get::<Row>().await
}

async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<FollowUpFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FollowUpPolicy::view_any, firm_id).await?;
    let view_all = FollowUpPolicy::view_all(&user, firm_id).await;
    let status = filters.status.as_deref().unwrap_or("open");
    let responsible = responsible_scope(view_all, filters.responsible.as_deref());
    let rows = filter_rows(rows_query(firm_id), status, &responsible, ctx.membership.id);
    let scope = HandlingScope::for_user(&user, firm_id).await;
    let page = by_urgency(rows)
        .paginate::<Row>(PER_PAGE)
        .await?
        .with_query_string()
        .map(|row| flag(scope, row));
    let members = if view_all {
        super::funnel::eligible_members(firm_id).await?
    } else {
        Vec::new()
    };
    Ok(inertia::render(
        "Erp/Crm/FollowUps",
        props! {
            firm => ctx.firm,
            follow_ups => page,
            filters => json!({ "status": status, "responsible": responsible }),
            view_all => view_all,
            members => members,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct CompletionInput {
    /// Go to the contact's interaction form after marking the follow-up done.
    #[serde(default)]
    open_interaction: bool,
}

async fn find_follow_up(firm_id: i64, id: i64) -> laravel::Result<FollowUp> {
    FollowUp::query()
        .filter(FollowUp::firm_id.eq(firm_id) & FollowUp::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn lock_open(tx: &mut db::Transaction<'_>, user: &User, firm_id: i64, id: i64) -> laravel::Result<()> {
    let follow_up = find_follow_up(firm_id, id).await?;
    let opportunity = crate::services::crm_funnel::lock_opportunity(firm_id, follow_up.opportunity_id).await?;
    let locked = tx
        .query("SELECT * FROM follow_ups WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(id)
        .select_one_as::<FollowUp>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !FollowUpPolicy::handle_assignment(user, &locked, &opportunity).await {
        return Err(laravel::abort(403));
    }
    if locked.status != "pending" && locked.status != "due" {
        return Err(field_error(
            "follow_up",
            "Este follow-up já foi concluído ou cancelado.",
        ));
    }
    Ok(())
}

/// Runs inside the transaction: locks the follow-up, marks it done and logs the completion.
async fn mark_done(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    id: i64,
    follow_up: &FollowUp,
) -> laravel::Result<()> {
    lock_open(tx, user, firm_id, id).await?;
    let user_id = user.id;
    query!(
        "UPDATE follow_ups SET status = 'done', done_by_id = {user_id}, done_at = now(), updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        "follow_up.done",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({
            "opportunity_id": follow_up.opportunity_id,
            "contact_id": follow_up.contact_id,
            "sequence": follow_up.sequence,
        }),
    )
    .await?;
    Ok(())
}

async fn complete(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    // Another firm's follow-up answers 404 before any authorization (AGENTS.md §5.1).
    let follow_up = find_follow_up(firm_id, id).await?;
    user.authorize(FollowUpPolicy::handle, &follow_up).await?;
    let input: CompletionInput = request.validate().await?;
    db::transaction(async |tx| mark_done(tx, &user, firm_id, id, &follow_up).await).await?;

    if input.open_interaction {
        return Ok(Redirect::to(format!(
            "/erp/crm/contacts/{}?registrar=interacao",
            follow_up.contact_id
        )));
    }
    Ok(Redirect::back())
}

async fn cancel(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let follow_up = find_follow_up(firm_id, id).await?;
    user.authorize(FollowUpPolicy::handle, &follow_up).await?;
    db::transaction(async |tx| {
        lock_open(tx, &user, firm_id, id).await?;
        follow_ups::cancel_open(firm_id, Scope::One(id), CANCEL_MANUAL, Some(user.id)).await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    Ok(Redirect::back())
}
