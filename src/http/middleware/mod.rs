mod handle_inertia_requests;
mod payment_webhook_throttle;
pub mod resolve_firm;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use payment_webhook_throttle::throttle_payment_webhook;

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
