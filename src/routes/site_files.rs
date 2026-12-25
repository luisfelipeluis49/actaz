use laravel::prelude::*;

use crate::http::handlers::site;
use crate::http::middleware::resolve_firm::require_public_website;

/// Files of the public website that robots and browsers fetch by themselves (#476). They sit outside the web group: no
/// session row, no cookie. Each handler finds the firm, or the marketing site, by the host of the request.
pub fn routes(route: &mut Router) {
    route.get("/robots.txt", site::robots);
    route
        .get("/sitemap.xml", site::sitemap)
        .middleware(require_public_website);
    route.get("/site-assets/logo", site::logo);
    route.get("/site-assets/favicon", site::favicon);
    route.get("/site-assets/icone.svg", site::initials_icon);
}
