use laravel::prelude::*;

use crate::http::handlers::mcp;
use crate::http::middleware::private_no_store;

/// Stateless read-only MCP endpoint mounted at `/mcp` (#397, ADR 0084).
/// Authenticated via Bearer Personal Access Token (`mcp:read`), outside session/CSRF web middleware.
/// Body size (256 KiB) is enforced inside `mcp::handle` on the raw stream before JSON parsing.
pub fn routes(route: &mut Router) {
    route.post("/mcp", mcp::handle).middleware(private_no_store);
}
