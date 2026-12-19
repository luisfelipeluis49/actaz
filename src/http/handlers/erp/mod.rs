use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};

pub mod publication_ops;

pub mod capture;
pub mod client_funds;
pub mod contact_interactions;
pub mod contacts;
pub mod crm_reports;
mod crm_retention;
pub mod expenses;
pub mod finance;
pub mod finance_books;
pub mod follow_ups;
pub mod funnel;
mod funnel_stages;
pub mod intake_checklists;
pub mod invoicing;
pub mod notifications;
mod opportunity_conflicts;
pub mod payment_charges;
pub mod portal;
mod proposal_settings;
pub mod proposals;
pub mod report_schedules;
pub mod reports;
pub mod timesheets;
pub mod whatsapp;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;

#[laravel::auth::page(home)]
pub async fn dashboard(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    // Stagnation alerts widget (#31)
    let stagnation_alerts =
        crate::http::handlers::law::stagnation_alerts::dashboard_summary(&user, ctx.firm.id).await?;
    let publication_ops = publication_ops::widget(&user, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Dashboard",
        props! {
            firm => ctx.firm,
            stagnation_alerts => stagnation_alerts,
            publication_ops => publication_ops,
        },
    )
    .without_ssr())
}

pub async fn module_placeholder(
    Authenticated(user): Authenticated<User>,
    area: &str,
    slug: &str,
    title: &str,
    description: &str,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;

    Ok(inertia::render(
        "Erp/ModulePlaceholder",
        props! {
            firm => ctx.firm,
            area => area,
            slug => slug,
            title => title,
            description => description,
        },
    )
    .without_ssr())
}
