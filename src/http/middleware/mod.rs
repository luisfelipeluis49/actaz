mod active_membership;
mod handle_inertia_requests;
mod known_host;
mod last_word;
mod payment_webhook_throttle;
pub mod public_api_auth;
mod remember_me_limit;
pub mod resolve_firm;
mod signature_webhook_throttle;
mod whatsapp_webhook_throttle;

use hmac::{Hmac, KeyInit, Mac};
use laravel::http::middleware::{LimitBody, LimitUploads};
use laravel::http::{MiddlewareGroup, Next, middleware};
use laravel::prelude::*;
use sha1::Sha1;
use subtle::ConstantTimeEq;

pub use active_membership::ensure_active_membership;
pub use handle_inertia_requests::HandleInertiaRequests;
pub use known_host::{is_served_host, refuse_unknown_hosts};
pub use last_word::{LastWord, deliver_last_word};
pub use payment_webhook_throttle::throttle_payment_webhook;
pub use public_api_auth::require_public_api_token;
pub use remember_me_limit::refuse_remember_me_under_limits;
pub use signature_webhook_throttle::throttle_signature_webhook;
pub use whatsapp_webhook_throttle::throttle_whatsapp_webhook;

/// Keeps every answer of the routes out of caches, refusals and redirects included. The framework sets no
/// `Cache-Control` on an error.
#[middleware]
pub async fn private_no_store(request: Request, next: Next) -> Response {
    next.run(request)
        .await
        .with_header("cache-control", "private, no-store")
}

#[middleware]
pub async fn portal_security_headers(request: Request, next: Next) -> Response {
    let response = next.run(request).await;
    response
        .with_header("cache-control", "private, no-store")
        .with_header("x-robots-tag", "noindex, nofollow")
}

#[middleware]
pub async fn require_portal_session(mut request: Request, next: Next) -> laravel::Result<Response> {
    let firm = resolve_firm::resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let Some(raw_cookie) = request.cookie(crate::services::portal::PORTAL_SESSION_COOKIE) else {
        return Ok(Redirect::to("/portal/entrar").into_response());
    };
    let Some(client) = crate::services::portal::authenticate_session(&firm, &raw_cookie).await? else {
        return Ok(Redirect::to("/portal/entrar")
            .with_cookie(crate::http::handlers::portal::clear_portal_session_cookie())
            .into_response());
    };
    let meta = crate::http::handlers::portal::ClientMeta::of(&request);
    request.extensions_mut().insert(meta);
    request.extensions_mut().insert(std::sync::Arc::new(client));
    Ok(next.run(request).await)
}

/// The largest upload of a route that reads the form with `secure_upload`.
///
/// The framework applies `LimitUploads` only to forms that it reads itself. For any other reader, `LimitBody` counts for the
/// whole form (2 MB when not set), so both get the same limit (ADR 0092).
pub fn limit_secure_upload(megabytes: usize) -> MiddlewareGroup {
    let mut limits = MiddlewareGroup::default();
    limits
        .append(LimitUploads::megabytes(megabytes))
        .append(LimitBody::megabytes(megabytes));
    limits
}

#[middleware]
pub async fn secure_upload_csrf(request: Request, next: Next) -> laravel::Result<Response> {
    let session = request
        .extension::<laravel::session::Session>()
        .cloned()
        .ok_or_else(|| laravel::abort_with(500, "Secure upload CSRF needs a session"))?;
    let token = if let Some(token) = request.header("x-csrf-token").filter(|token| !token.is_empty()) {
        Some(token.to_owned())
    } else if let Some(encrypted) = request.header("x-xsrf-token") {
        decrypt_xsrf_header(encrypted, request.encrypter()?)
    } else {
        None
    };
    let session_token = session.token();
    if !secure_upload_csrf_allowed(
        request.header("sec-fetch-site"),
        request.header("origin"),
        &request.origin(),
        token.as_deref(),
        &session_token,
    ) {
        return Err(laravel::http::middleware::TokenMismatch.into());
    }

    Ok(next.run(request).await)
}

fn decrypt_xsrf_header(value: &str, encrypter: &laravel::crypt::Encrypter) -> Option<String> {
    let decrypted = encrypter.decrypt_string(value).ok()?;

    encrypter
        .keys()
        .find_map(|key| decrypted.strip_prefix(cookie_prefix("XSRF-TOKEN", key).as_str()))
        .map(str::to_owned)
}

fn cookie_prefix(name: &str, key: &[u8]) -> String {
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(key).expect("HMAC accepts keys of any size");
    mac.update(name.as_bytes());
    mac.update(b"v2");

    format!("{}|", hex::encode(mac.finalize().into_bytes()))
}

fn secure_upload_csrf_allowed(
    fetch_site: Option<&str>,
    origin: Option<&str>,
    request_origin: &str,
    token: Option<&str>,
    session_token: &str,
) -> bool {
    if fetch_site == Some("same-origin") || origin == Some(request_origin) {
        return true;
    }
    token.is_some_and(|token| bool::from(token.as_bytes().ct_eq(session_token.as_bytes())))
}

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}

/// Vite writes content-hashed file names under `/build/assets/`, so browsers may cache them for a year.
#[middleware]
pub async fn cache_build_assets(request: Request, next: Next) -> Response {
    let immutable = request.path().starts_with("/build/assets/");
    let response = next.run(request).await;
    if immutable && response.status().is_success() {
        response.with_header("cache-control", "public, max-age=31536000, immutable")
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::{cookie_prefix, decrypt_xsrf_header, secure_upload_csrf_allowed};

    #[test]
    fn secure_upload_accepts_a_header_token_without_fetch_site() {
        assert!(secure_upload_csrf_allowed(
            None,
            None,
            "https://actaz.test",
            Some("valid-session-token"),
            "valid-session-token",
        ));
    }

    #[test]
    fn xsrf_header_decrypts_only_with_its_cookie_name_binding() {
        let encrypter = laravel::crypt::Encrypter::new([42; 32], laravel::crypt::Cipher::Aes256Gcm).unwrap();
        let token = "valid-session-token";
        let encrypted = encrypter
            .encrypt_string(&format!("{}{token}", cookie_prefix("XSRF-TOKEN", encrypter.key())))
            .unwrap();
        assert_eq!(decrypt_xsrf_header(&encrypted, &encrypter).as_deref(), Some(token));

        let wrong_cookie = encrypter
            .encrypt_string(&format!("{}{token}", cookie_prefix("other", encrypter.key())))
            .unwrap();
        assert!(decrypt_xsrf_header(&wrong_cookie, &encrypter).is_none());
    }
}
