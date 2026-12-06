use laravel::db;
use laravel::http::{IntoResponse, Next, Redirect, Request, Response, middleware};
use laravel::time::Timestamp;

use crate::models::{FirmSecurityPolicy, User};
use crate::services::security_hardening::requires_two_factor_enrolment;

/// Per-request defence-in-depth check: rejects suspended, removed, or invited-only users even if a
/// session row or cookie survives, enforces per-firm idle/max session limits and admin 2FA enrolment,
/// and records throttled `last_accessed_at` for active members.
#[middleware]
pub async fn ensure_active_membership(request: Request, next: Next) -> laravel::Result<Response> {
    let path = request.path();
    let is_erp_or_adm = path == "/erp" || path.starts_with("/erp/") || path.starts_with("/adm/");
    if is_erp_or_adm && let Some(redirect) = Box::pin(check_active_membership(&request)).await? {
        return Ok(redirect);
    }
    Ok(Box::pin(next.run(request)).await)
}

#[inline(never)]
async fn check_active_membership(request: &Request) -> laravel::Result<Option<Response>> {
    let Some(user) = request.user::<User>().await.ok().flatten() else {
        return Ok(None);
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
            "SELECT id, firm_id, last_accessed_at FROM firm_user
             WHERE user_id = {user_id} AND firm_id = {firm_id}
               AND active = true AND status = 'ativo' AND removed_at IS NULL
             LIMIT 1"
        )
        .select_one_as::<(i64, i64, Option<Timestamp>)>()
        .await?
    } else {
        db::query!(
            "SELECT id, firm_id, last_accessed_at FROM firm_user
             WHERE user_id = {user_id} AND active = true AND status = 'ativo' AND removed_at IS NULL
             ORDER BY id ASC LIMIT 1"
        )
        .select_one_as::<(i64, i64, Option<Timestamp>)>()
        .await?
    };

    let Some((membership_id, firm_id, last_accessed_at)) = membership else {
        if let Ok(session) = request.session() {
            let _ = session.invalidate();
        }
        return Err(laravel::abort(403));
    };

    let now = laravel::now();
    let now_secs = now.timestamp().as_second();

    if let Ok(session) = request.session() {
        let started_at = session.get::<i64>("session_started_at").unwrap_or_else(|| {
            session.put("session_started_at", now_secs);
            now_secs
        });
        let last_activity_at = session.get::<i64>("session_last_activity_at").unwrap_or_else(|| {
            session.put("session_last_activity_at", now_secs);
            now_secs
        });

        if let Some(policy) = FirmSecurityPolicy::for_firm(firm_id).await? {
            if let Some(idle_mins) = policy.idle_timeout_minutes
                && idle_mins > 0
                && (now_secs - last_activity_at) > i64::from(idle_mins) * 60
            {
                let _ = session.invalidate();
                return Ok(Some(
                    Redirect::to("/login")
                        .with("status", "Sua sessão expirou por inatividade.")
                        .into_response(),
                ));
            }
            if let Some(max_hours) = policy.max_session_age_hours
                && max_hours > 0
                && (now_secs - started_at) > i64::from(max_hours) * 3600
            {
                let _ = session.invalidate();
                return Ok(Some(
                    Redirect::to("/login")
                        .with("status", "Sua sessão atingiu o tempo máximo permitido.")
                        .into_response(),
                ));
            }
        }

        session.put("session_last_activity_at", now_secs);
    }

    if requires_two_factor_enrolment(user_id, firm_id).await? {
        return Ok(Some(
            Redirect::to("/seguranca/2fa")
                .with(
                    "status",
                    "A política do escritório exige a ativação do 2FA para administradores.",
                )
                .into_response(),
        ));
    }

    if last_accessed_at.is_none_or(|ts| (now_secs - ts.as_second()).abs() >= 900) {
        let _ =
            db::query!("UPDATE firm_user SET last_accessed_at = {now} WHERE id = {membership_id} AND status = 'ativo'")
                .update()
                .await;
    }

    Ok(None)
}
