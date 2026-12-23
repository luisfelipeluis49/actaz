//! The rows of the follow-ups page, and which of them a viewer gets.

use laravel::db::{self, col};
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::models::User;
use crate::models::firm_context::FirmContext;
use crate::models::follow_up::FollowUpPolicy;

#[derive(db::FromRow, Serialize)]
pub struct Row {
    pub assistant_membership_id: Option<i64>,
    pub id: i64,
    pub opportunity_id: i64,
    pub contact_id: i64,
    pub contact_name: String,
    pub opportunity_title: String,
    pub sequence: i16,
    pub due_on: civil::Date,
    pub status: String,
    pub cancel_reason: Option<String>,
    pub responsible_member_id: Option<i64>,
    pub responsible_name: Option<String>,
    pub done_at: Option<Timestamp>,
    pub done_by_name: Option<String>,
}

pub fn rows_query(firm_id: i64) -> db::Builder {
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

/// Administrators choose the responsible filter; everyone else sees the follow-ups they are responsible for.
/// Administrators see the whole firm, unassigned ones included, and can narrow it down.
pub fn responsible_scope(view_all: bool, requested: Option<&str>) -> String {
    if view_all {
        requested.unwrap_or("all").to_owned()
    } else {
        "mine".to_owned()
    }
}

/// Narrows the follow-up rows by status and by responsible member (`me` is the viewer's membership).
pub fn filter_rows(rows: db::Builder, status: &str, responsible: &str, me: i64) -> db::Builder {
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
pub fn by_urgency(rows: db::Builder) -> db::Builder {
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
