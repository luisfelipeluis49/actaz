use std::sync::Arc;

use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;

use crate::models::record_activity;
use crate::services::public_api::{PublicApiRateLimitOverride, authenticate_bearer, touch_last_used};

#[middleware]
pub async fn require_public_api_token(
    rate_override: Inject<PublicApiRateLimitOverride>,
    mut request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let raw_token = extract_bearer(&request).ok_or_else(|| laravel::abort(401))?;
    let auth = authenticate_bearer(raw_token)
        .await?
        .ok_or_else(|| laravel::abort(401))?;

    let (per_token, per_firm) = rate_override.limits();
    rate_limit::attempt(&format!("pat:token:{}", auth.token_id), Limit::per_minute(per_token)).await??;
    rate_limit::attempt(&format!("pat:firm:{}", auth.firm_id), Limit::per_minute(per_firm)).await??;
    touch_last_used(auth.firm_id, auth.token_id).await?;

    let method = request.method().as_str().to_string();
    let path = request.path().to_string();
    record_activity(
        Some(auth.firm_id),
        Some(auth.user_id),
        "api_token.used",
        Some("personal_access_token"),
        Some(auth.token_id),
        json!({ "method": method, "path": path }),
    )
    .await?;

    request.extensions_mut().insert(Arc::new(auth));
    Ok(next.run(request).await)
}

fn extract_bearer(request: &Request) -> Option<&str> {
    let header = request.header("authorization")?;
    let (scheme, token) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = token.trim();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}
