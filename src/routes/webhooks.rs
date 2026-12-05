use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::payment_webhooks;
use crate::http::middleware::throttle_payment_webhook;

/// Payment provider callbacks are registered outside both the authenticated web group and the CSRF middleware.
pub fn routes(route: &mut Router) {
    route
        .post("/webhooks/pagamentos/asaas/{public_id}", payment_webhooks::asaas)
        .middleware(LimitBody::bytes(256 * 1024))
        .middleware(throttle_payment_webhook);
}
