use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::profile::FirmUserPolicy;
use crate::services::crm_reports::{self, RawFilters};

pub const PATH: &str = "/erp/crm/relatorios";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
}

/// Conversion reports (#38). Administrators only: the check runs before the filters are read, so other profiles
/// get 403 whatever the query string holds.
async fn index(Authenticated(user): Authenticated<User>, Query(raw): Query<RawFilters>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FirmUserPolicy::view_crm_reports, firm_id).await?;
    let filters = crm_reports::parse_filters(&raw, crm_reports::current_month()?)?;
    let report = crm_reports::summary(firm_id, &filters).await?;
    Ok(inertia::render(
        "Erp/Crm/Reports",
        props! {
            firm => ctx.firm,
            filters => json!({
                "de": filters.de(),
                "ate": filters.ate(),
                "area": filters.area,
                "canal": filters.channel,
            }),
            report => report,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
