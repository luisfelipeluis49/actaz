use http::HeaderMap;
use http::header::{COOKIE, HeaderValue};
use laravel::http::{Method, Next, Request, Response, middleware};
use serde::Deserialize;

use crate::services::security_hardening::{a_firm_limits_sessions, is_signed_in};

/// The remember cookie of laravel-rust, which has no public name for it.
const REMEMBER_COOKIE: &str = "remember_web";

/// The part of the remember cookie that says whose it is.
#[derive(Deserialize)]
struct Remembered {
    id: i64,
}

/// Refuses "remember me" when a firm of the person limits the session (#476, ADR 0062): without a signed-in session,
/// the server cannot know how long they were away, so they sign in with the password.
///
/// Runs before the first load of the user, because that load signs in with the cookie. The request goes on as a guest,
/// and only this browser loses its cookie: the remember token belongs to all devices of the person.
#[middleware]
pub async fn refuse_remember_me_under_limits(mut request: Request, next: Next) -> laravel::Result<Response> {
    if !must_type_the_password(&request).await? {
        return Ok(next.run(request).await);
    }
    drop_remember_cookie(request.headers_mut());
    say_why(&request);
    Ok(next.run(request).await.without_cookie(REMEMBER_COOKIE))
}

/// Tells the person on the login page why it asks. Not on the public website, which shows the same `status` to visitors.
fn say_why(request: &Request) {
    let path = request.path();
    let leads_to_login = path == "/login" || path == "/erp" || path.starts_with("/erp/") || path.starts_with("/adm/");
    // After an expired session, the redirect to this page already says why.
    if let Ok(session) = request.session()
        && leads_to_login
        && *request.method() == Method::GET
        && !session.exists("status")
    {
        session.flash(
            "status",
            "Seu escritório limita o tempo da sessão. Entre novamente com a sua senha.",
        );
    }
}

async fn must_type_the_password(request: &Request) -> laravel::Result<bool> {
    if request.session().is_ok_and(is_signed_in) {
        return Ok(false);
    }
    // laravel-rust ignores a cookie that it cannot read, so there is nothing to refuse then.
    let remembered = request
        .cookie(REMEMBER_COOKIE)
        .and_then(|value| serde_json::from_str::<Remembered>(&value).ok());
    match remembered {
        Some(remembered) => a_firm_limits_sessions(remembered.id).await,
        None => Ok(false),
    }
}

/// Takes the remember cookie out of the request; `EncryptCookies` left one header with all cookies.
fn drop_remember_cookie(headers: &mut HeaderMap) {
    let Some(cookies) = headers.remove(COOKIE) else {
        return;
    };
    let kept: Vec<&str> = cookies
        .to_str()
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|cookie| cookie.split('=').next() != Some(REMEMBER_COOKIE))
        .collect();
    if let Ok(value) = HeaderValue::from_str(&kept.join("; ")) {
        headers.insert(COOKIE, value);
    }
}
