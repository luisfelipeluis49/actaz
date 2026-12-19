use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::public_api;
use crate::http::middleware::require_public_api_token;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route.prefix("/v1").middleware(require_public_api_token).group(|route| {
        route.get("/me", public_api::me);
        route.get("/cases", public_api::cases_index);
        route.get("/cases/{id}", public_api::cases_show);
        route.get("/deadlines", public_api::deadlines_index);
        route.get("/hearings", public_api::hearings_index);
        route.get("/contacts", public_api::contacts_index);
    });
}
