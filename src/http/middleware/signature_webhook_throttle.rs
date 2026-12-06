use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

#[middleware]
pub async fn throttle_signature_webhook(request: Request, next: Next) -> laravel::Result<Response> {
    Throttle::per_minute(120)
        .bucket("signature-webhook")
        .by(format!("ip:{}", request.ip()))
        .handle(request, next)
        .await
}
