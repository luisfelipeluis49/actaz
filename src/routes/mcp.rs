use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::mcp;
use crate::http::middleware::private_no_store;

/// Stateless read-only MCP endpoint mounted at `/mcp` (#397, ADR 0084).
/// Authenticated via Bearer Personal Access Token (`mcp:read`), outside session/CSRF web middleware.
pub fn routes(route: &mut Router) {
    route
        .post("/mcp", mcp::handle)
        .middleware(private_no_store)
        .middleware(LimitBody::bytes(256 * 1024));
}
