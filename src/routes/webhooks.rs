use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::{payment_webhooks, signature_webhooks, whatsapp_webhooks};
use crate::http::middleware::{throttle_payment_webhook, throttle_signature_webhook, throttle_whatsapp_webhook};

/// External provider callbacks are registered outside both the authenticated web group and the CSRF middleware.
pub fn routes(route: &mut Router) {
    route
        .post("/webhooks/pagamentos/asaas/{public_id}", payment_webhooks::asaas)
        .middleware(LimitBody::bytes(256 * 1024))
        .middleware(throttle_payment_webhook);

    route
        .get("/webhooks/whatsapp", whatsapp_webhooks::verify)
        .middleware(throttle_whatsapp_webhook);
    route
        .post("/webhooks/whatsapp", whatsapp_webhooks::receive)
        .middleware(LimitBody::bytes(256 * 1024))
        .middleware(throttle_whatsapp_webhook);

    // Electronic signature provider callback (#67, ADR 0068): authenticated by a per-request secret, not by a session.
    route
        .post("/webhooks/assinaturas/zapsign", signature_webhooks::zapsign)
        .middleware(LimitBody::bytes(256 * 1024))
        .middleware(throttle_signature_webhook);
}
