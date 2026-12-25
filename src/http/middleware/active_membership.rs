use laravel::db;
use laravel::http::{IntoResponse, Next, Redirect, Request, Response, middleware};
use laravel::inertia::{self, props};
use laravel::time::Timestamp;

use crate::models::profile::MEMBER_STATUS_SUSPENDED;
use crate::models::{FirmSecurityPolicy, User};
use crate::services::security_hardening::{outlived_its_remember_token, requires_two_factor_enrolment};

/// The page of a password link: it needs no session, and the person may have come here because theirs ended. A redirect
/// would lose the link and the password they typed.
pub(super) const RESET_PAGE: &str = "/redefinir-senha";

/// Per-request defence-in-depth check across all authenticated staff surfaces (including `/erp/*`,
/// `/adm/*`, `/seguranca/*`, uploads, and JSON routes): rejects suspended, removed, or invited-only
/// users even if a session row or cookie survives, ends sessions whose remember token was replaced, enforces per-firm
/// idle/max session limits and admin 2FA enrolment, and records throttled `last_accessed_at` for active members.
///
/// Note: switching the session's `current_firm_id` re-evaluates the new firm's security policy
/// (idle timeout, max session age, and `require_2fa_for_admins`) on the very next request.
#[middleware]
pub async fn ensure_active_membership(request: Request, next: Next) -> laravel::Result<Response> {
    if carries_personal_access_token(&request) {
        return Err(laravel::abort(403));
    }
    let path = request.path();
    let portal = path.starts_with("/portal/") || path == "/portal";
    if portal {
        end_outlived_staff_session(&request).await;
    }
    let skip_check = path == "/logout" || portal;
    if !skip_check {
        let answer = Box::pin(check_active_membership(&request, path)).await;
        // The check may end the session, but its answer must not take the place of a page for everybody.
        if path != RESET_PAGE
            && let Some(redirect) = answer?
        {
            return Ok(redirect);
        }
    }
    Ok(Box::pin(next.run(request)).await)
}

fn carries_personal_access_token(request: &Request) -> bool {
    let Some(header) = request.header("authorization") else {
        return false;
    };
    let Some((scheme, token)) = header.split_once(' ') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("bearer")
        && token
            .trim()
            .starts_with(crate::services::public_api::tokens::TOKEN_HEADER_PREFIX)
}

type Membership = (i64, i64, Option<Timestamp>);

#[inline(never)]
async fn check_active_membership(request: &Request, path: &str) -> laravel::Result<Option<Response>> {
    let Some(user) = request.user::<User>().await.ok().flatten() else {
        return Ok(None);
    };
    if user.deleted_at.is_some() {
        return refuse_access(request, false).map(Some);
    }

    // The user logged out or changed the second factor while the page was loading, or on another device.
    if token_replaced(request, &user) {
        return expired(request, "Sua sessão foi encerrada. Entre novamente.").map(Some);
    }
    let Some((membership_id, firm_id, last_accessed_at)) = find_membership(request, user.id).await? else {
        let suspended = is_suspended(request, user.id).await?;
        return refuse_access(request, suspended).map(Some);
    };

    let now_secs = laravel::now().timestamp().as_second();
    if let Some(redirect) = enforce_session_limits(request, firm_id, now_secs).await? {
        return Ok(Some(redirect));
    }

    if !path.starts_with("/seguranca/2fa") && requires_two_factor_enrolment(user.id, firm_id).await? {
        return Ok(Some(
            Redirect::to("/seguranca/2fa")
                .with(
                    "status",
                    "A política do escritório exige a ativação do 2FA para administradores.",
                )
                .into_response(),
        ));
    }

    note_access(membership_id, last_accessed_at, now_secs).await;
    Ok(None)
}

/// Stores the member's last access, at most every 15 minutes.
async fn note_access(membership_id: i64, last_accessed_at: Option<Timestamp>, now_secs: i64) {
    if last_accessed_at.is_some_and(|ts| (now_secs - ts.as_second()).abs() < 900) {
        return;
    }
    let now = laravel::now();
    let _ = db::query!("UPDATE firm_user SET last_accessed_at = {now} WHERE id = {membership_id} AND status = 'ativo'")
        .update()
        .await;
}

fn end_session(request: &Request) {
    if let Ok(session) = request.session() {
        let _ = session.invalidate();
    }
}

/// Ends the session and says why, without a word about the firm: whoever sits at this browser may be a stranger by now.
fn refuse_access(request: &Request, suspended: bool) -> laravel::Result<Response> {
    end_session(request);
    if request.expects_json() {
        return Err(laravel::abort(403));
    }
    Ok(inertia::render("Auth/AccessEnded", props! { suspended })
        .without_ssr()
        .with_header("cache-control", "private, no-store")
        .into_response()
        .with_status(403))
}

/// Whether the membership that this session works in is suspended; without a current firm, any of the person.
async fn is_suspended(request: &Request, user_id: i64) -> laravel::Result<bool> {
    let firm_id = current_firm_id(request);
    let suspended = db::query!(
        "SELECT 1 FROM firm_user
         WHERE user_id = {user_id} AND status = {MEMBER_STATUS_SUSPENDED} AND removed_at IS NULL
           AND ({firm_id}::bigint IS NULL OR firm_id = {firm_id})
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(suspended.is_some())
}

fn current_firm_id(request: &Request) -> Option<i64> {
    let session = request.session().ok()?;
    session.get::<i64>("current_firm_id")
}

/// The user's active membership: the one of the session's current firm, else the oldest.
async fn find_membership(request: &Request, user_id: i64) -> laravel::Result<Option<Membership>> {
    let Some(firm_id) = current_firm_id(request) else {
        return db::query!(
            "SELECT id, firm_id, last_accessed_at FROM firm_user
             WHERE user_id = {user_id} AND active = true AND status = 'ativo' AND removed_at IS NULL
             ORDER BY id ASC LIMIT 1"
        )
        .select_one_as::<Membership>()
        .await;
    };
    db::query!(
        "SELECT id, firm_id, last_accessed_at FROM firm_user
         WHERE user_id = {user_id} AND firm_id = {firm_id}
           AND active = true AND status = 'ativo' AND removed_at IS NULL
         LIMIT 1"
    )
    .select_one_as::<Membership>()
    .await
}

/// Applies the firm's idle and maximum session age limits. "Remember me" does not go around them, see
/// `refuse_remember_me_under_limits`.
async fn enforce_session_limits(request: &Request, firm_id: i64, now_secs: i64) -> laravel::Result<Option<Response>> {
    let Ok(session) = request.session() else {
        return Ok(None);
    };
    let started_at = session.get::<i64>("session_started_at").unwrap_or_else(|| {
        session.put("session_started_at", now_secs);
        now_secs
    });
    let last_activity_at = session.get::<i64>("session_last_activity_at").unwrap_or_else(|| {
        session.put("session_last_activity_at", now_secs);
        now_secs
    });

    if let Some(policy) = FirmSecurityPolicy::for_firm(firm_id).await? {
        let idle = policy
            .idle_timeout_minutes
            .is_some_and(|mins| mins > 0 && (now_secs - last_activity_at) > i64::from(mins) * 60);
        if idle {
            return expired(request, "Sua sessão expirou por inatividade.").map(Some);
        }
        let too_old = policy
            .max_session_age_hours
            .is_some_and(|hours| hours > 0 && (now_secs - started_at) > i64::from(hours) * 3600);
        if too_old {
            return expired(request, "Sua sessão atingiu o tempo máximo permitido.").map(Some);
        }
    }

    session.put("session_last_activity_at", now_secs);
    Ok(None)
}

/// The client portal has its own sign-in, so its pages go on. But they also show a member who is signed in, so an
/// outlived session ends here too.
async fn end_outlived_staff_session(request: &Request) {
    if let Some(user) = request.user::<User>().await.ok().flatten()
        && token_replaced(request, &user)
    {
        end_session(request);
    }
}

fn token_replaced(request: &Request, user: &User) -> bool {
    request
        .session()
        .is_ok_and(|session| outlived_its_remember_token(session, user))
}

/// Ends the session: a page goes to the login, a JSON request gets 401.
fn expired(request: &Request, message: &'static str) -> laravel::Result<Response> {
    end_session(request);
    if request.expects_json() {
        return Err(laravel::abort(401));
    }
    Ok(Redirect::to("/login").with("status", message).into_response())
}
