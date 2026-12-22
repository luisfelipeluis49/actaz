use axum::body::Body;
use axum::extract::FromRequestParts;
use http::request::Parts;

use super::run_view::run_item;
use super::*;

/// Who is asking: the shell panel reads JSON, the ERP pages follow redirects (ADR 0083).
///
/// JSON needs an `Accept` that prefers it and no `X-Inertia` header, so an Inertia visit always gets its redirect.
/// Errors need no care here: the framework already answers a JSON client with a JSON body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Client {
    Json,
    Page,
}

impl<S: Send + Sync> FromRequestParts<S> for Client {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let mut headers_only = http::Request::new(Body::empty());
        *headers_only.headers_mut() = parts.headers.clone();
        let request = Request::from_http(headers_only);
        if request.wants_json() && request.header("x-inertia").is_none() {
            return Ok(Self::Json);
        }
        Ok(Self::Page)
    }
}

impl Client {
    /// `{ run }` as the run is now for a JSON client, the given redirect for a page.
    pub(super) async fn answer_run(
        self,
        user: &User,
        firm_id: i64,
        run_id: i64,
        status: StatusCode,
        page: Redirect,
    ) -> laravel::Result<Response> {
        if self == Self::Page {
            return Ok(page.into_response());
        }
        let run = find_own_run(firm_id, user.id, run_id).await?;
        let item = Box::pin(run_item(user, firm_id, run)).await?;
        Ok((status, Json(json!({ "run": item }))).into_response())
    }
}
