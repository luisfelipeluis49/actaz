use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

#[middleware]
pub async fn throttle_payment_webhook(request: Request, next: Next) -> laravel::Result<Response> {
    let Some(public_id) = request.route("public_id") else {
        return Err(laravel::abort(404));
    };
    Throttle::per_minute(120)
        .bucket("payment-webhook")
        .by(format!("payment-connection:{public_id}"))
        .handle(request, next)
        .await
}
