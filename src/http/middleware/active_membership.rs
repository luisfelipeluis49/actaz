use laravel::db;
use laravel::http::{Next, Request, Response, middleware};
use laravel::time::Timestamp;

use crate::models::User;

/// Per-request defence-in-depth check: rejects suspended, removed, or invited-only users even if a
/// session row or cookie survives, and records throttled `last_accessed_at` for active members.
#[middleware]
pub async fn ensure_active_membership(request: Request, next: Next) -> laravel::Result<Response> {
    let path = request.path();
    let is_erp_or_adm = path == "/erp" || path.starts_with("/erp/") || path.starts_with("/adm/");
    if is_erp_or_adm {
        Box::pin(check_active_membership(&request)).await?;
    }
    Ok(Box::pin(next.run(request)).await)
}

#[inline(never)]
async fn check_active_membership(request: &Request) -> laravel::Result<()> {
    let Some(user) = request.user::<User>().await.ok().flatten() else {
        return Ok(());
    };

    if user.deleted_at.is_some() {
        if let Ok(session) = request.session() {
            let _ = session.invalidate();
        }
        return Err(laravel::abort(403));
    }

    let user_id = user.id;
    let current_firm_id = request
        .session()
        .ok()
        .and_then(|session| session.get::<i64>("current_firm_id"));
    let membership = if let Some(firm_id) = current_firm_id {
        db::query!(
            "SELECT id, last_accessed_at FROM firm_user
             WHERE user_id = {user_id} AND firm_id = {firm_id}
               AND active = true AND status = 'ativo' AND removed_at IS NULL
             LIMIT 1"
        )
        .select_one_as::<(i64, Option<Timestamp>)>()
        .await?
    } else {
        db::query!(
            "SELECT id, last_accessed_at FROM firm_user
             WHERE user_id = {user_id} AND active = true AND status = 'ativo' AND removed_at IS NULL
             ORDER BY id ASC LIMIT 1"
        )
        .select_one_as::<(i64, Option<Timestamp>)>()
        .await?
    };

    let Some((membership_id, last_accessed_at)) = membership else {
        if let Ok(session) = request.session() {
            let _ = session.invalidate();
        }
        return Err(laravel::abort(403));
    };

    let now = laravel::now();
    if last_accessed_at.is_none_or(|ts| (now.timestamp().as_second() - ts.as_second()).abs() >= 900) {
        let _ =
            db::query!("UPDATE firm_user SET last_accessed_at = {now} WHERE id = {membership_id} AND status = 'ativo'")
                .update()
                .await;
    }

    Ok(())
}
