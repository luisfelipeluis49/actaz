use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::FromRequestParts;
use http::request::Parts;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::{Value, json};

/// A page that reaches the browser even when the database fails right after the handler (#457, ADR 0079).
///
/// The session is saved after the handler, and when that fails the framework answers with an error page. The number
/// of a filing that could not be recorded would be lost with it. So the handler leaves the page here, and
/// `deliver_last_word`, which runs outside the session, sends it whatever happened in between.
#[derive(Clone)]
pub struct LastWord {
    asset_version: String,
    page: Arc<Mutex<Option<Value>>>,
}

impl LastWord {
    fn of(request: &Request) -> Self {
        Self {
            asset_version: request.header("x-inertia-version").unwrap_or_default().to_owned(),
            page: Arc::default(),
        }
    }

    /// Sends an Inertia page with only these props: no session, no shared props and no server rendering, because each
    /// of them may need the database. `url` is what the browser shows and loads again. The page is encrypted in the
    /// history of the browser.
    pub fn say(&self, component: &str, url: &str, mut props: Value) -> Response {
        props["errors"] = json!({});
        let page = json!({
            "component": component,
            "props": props,
            "url": url,
            "version": self.asset_version,
            "encryptHistory": true,
        });
        let response = page_response(&page);
        *self.page.lock().unwrap_or_else(PoisonError::into_inner) = Some(page);
        response
    }

    fn take(&self) -> Option<Value> {
        self.page.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl<S: Send + Sync> FromRequestParts<S> for LastWord {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| laravel::abort(500))
    }
}

fn page_response(page: &Value) -> Response {
    Json(page.clone())
        .into_response()
        .with_header("x-inertia", "true")
        .with_header("vary", "X-Inertia")
        .with_header("cache-control", "private, no-store")
}

/// Runs for every route, outside the `web` group and its session.
#[middleware]
pub async fn deliver_last_word(mut request: Request, next: Next) -> Response {
    let last_word = LastWord::of(&request);
    request.extensions_mut().insert(last_word.clone());
    let response = next.run(request).await;
    match last_word.take() {
        Some(page) => page_response(&page),
        None => response,
    }
}
