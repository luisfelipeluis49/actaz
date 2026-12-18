use laravel::auth::Authenticated;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{AccessReview, FirmUserPolicy, User};
use crate::services::user_lifecycle;

#[derive(Serialize)]
struct AccessReviewHistoryRow {
    id: i64,
    reviewed_by_name: String,
    reviewed_at: String,
    member_count: i32,
    dormant_count: i32,
    over_privileged_count: i32,
    notes: Option<String>,
}

/// Recent reviews with the reviewer's display name (falls back to the user id when the user is gone).
async fn review_history_rows(raw_reviews: Vec<AccessReview>) -> laravel::Result<Vec<AccessReviewHistoryRow>> {
    let mut reviews = Vec::with_capacity(raw_reviews.len());
    for rev in raw_reviews {
        let reviewer_name = User::find(rev.reviewed_by_user_id)
            .await?
            .map(|u| u.name)
            .unwrap_or_else(|| format!("Usuário #{}", rev.reviewed_by_user_id));
        reviews.push(AccessReviewHistoryRow {
            id: rev.id,
            reviewed_by_name: reviewer_name,
            reviewed_at: rev.reviewed_at.to_string(),
            member_count: rev.member_count,
            dormant_count: rev.dormant_count,
            over_privileged_count: rev.over_privileged_count,
            notes: rev.notes,
        });
    }
    Ok(reviews)
}

pub async fn access_review(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let report = user_lifecycle::build_access_review(ctx.firm.id).await?;
    let raw_reviews = AccessReview::query()
        .filter(AccessReview::firm_id.eq(ctx.firm.id))
        .order_by(AccessReview::id.desc())
        .limit(20)
        .get()
        .await?;

    let reviews = review_history_rows(raw_reviews).await?;

    Ok(inertia::render(
        "Erp/Adm/AccessReview",
        props! {
            firm => ctx.firm,
            report => report,
            reviews => reviews,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmAccessReviewInput {
    #[validate(max_length(1000))]
    pub notes: Option<String>,
}

pub async fn confirm_access_review(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ConfirmAccessReviewInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    user_lifecycle::confirm_access_review(ctx.firm.id, user.id, input.notes.as_deref()).await?;

    Ok(Redirect::to("/adm/users/revisao-acessos").with("status", "Revisão de acessos confirmada e registrada."))
}

pub async fn export_access_review_csv(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;

    let csv = user_lifecycle::access_review_csv(ctx.firm.id).await?;
    let row_count = csv.lines().count().saturating_sub(1);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "access_review_csv", row_count).await?;
    Ok(Response::new(csv)
        .with_header("content-type", "text/csv; charset=utf-8")
        .with_header("content-disposition", "attachment; filename=\"revisao-acessos.csv\"")
        .with_header("cache-control", "private, no-store"))
}
