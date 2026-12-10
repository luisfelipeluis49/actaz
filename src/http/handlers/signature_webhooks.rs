//! `POST /webhooks/assinaturas/zapsign` (#67, ADR 0068). Outside the session and CSRF middleware. The request is
//! authenticated by the per-request secret in the callback URL, checked in constant time against its stored hash
//! (`signing::handle_callback`). Every refusal is the same 404, and a replayed callback is a 200 no-op.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::services::Signatures as SignaturesConfig;
use crate::services::signing::{self, SignerOverride};

fn query_param(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return v.to_string();
        }
    }
    String::new()
}

/// The request target for logs: the path only. The `secret` query parameter authenticates the callback and must
/// never reach a log line.
pub fn redacted_target(path: &str, query: Option<&str>) -> String {
    match query {
        Some(_) => format!("{path}?[redacted]"),
        None => path.to_string(),
    }
}

pub async fn zapsign(
    config: Section<SignaturesConfig>,
    override_signer: Inject<SignerOverride>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let secret = query_param(request.uri().query().unwrap_or(""), "secret");
    let raw_body = request.content().or_abort(404)?;
    let body: Value = serde_json::from_slice(raw_body.as_ref()).map_err(|_| laravel::abort(404))?;
    let provider_ref = body.get("token").and_then(Value::as_str).unwrap_or_default();
    if secret.is_empty() || provider_ref.is_empty() || provider_ref.len() > 160 {
        return Err(laravel::abort(404));
    }
    let signer = signing::resolve_signer(&override_signer, &config)?.ok_or_else(|| laravel::abort(404))?;
    if let Err(err) = signing::handle_callback(provider_ref, &secret, &signer).await {
        tracing::warn!(target_uri = %redacted_target(request.uri().path(), request.uri().query()), "signature callback rejected");
        return Err(err);
    }
    Ok(Json(json!({ "received": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callback_secret_is_never_in_the_logged_target() {
        let logged = redacted_target("/webhooks/assinaturas/zapsign", Some("secret=abc123"));
        assert!(!logged.contains("abc123") && !logged.contains("secret"));
        assert_eq!(logged, "/webhooks/assinaturas/zapsign?[redacted]");
    }
}
