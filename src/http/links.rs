//! Addresses in links that leave the running page: e-mails and what a member copies into another service (ADR 0090).

use laravel::http::Request;

use crate::config::public_address::{firm_origin, public_origin};
use crate::models::Firm;

/// Where the pages of `firm` are reached. On a developer's machine the domain of the demo firm leads elsewhere, so the
/// address of the request is right there.
pub fn firm_address(request: &Request, firm: &Firm) -> String {
    let config = laravel::config();
    if config.app.env.is_local() {
        return request.origin();
    }
    firm_origin(&config.app, firm.domain.as_deref())
}

/// The address of this request for a service that sends the browser back here, where its session cookie is.
pub fn return_address(request: &Request) -> String {
    let config = laravel::config();
    if config.app.env.is_local() {
        return request.origin();
    }
    public_origin(&config.app, &request.host())
}
