use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Query, Redirect};
use laravel::inertia::{self, Page, props};

pub mod publication_ops;

pub mod capture;
pub mod case_billing;
pub mod client_funds;
pub mod contact_interactions;
pub mod contacts;
pub mod crm_reports;
mod crm_retention;
pub mod expenses;
pub mod finance;
pub mod finance_books;
pub mod follow_ups;
pub mod frequent_parties;
pub mod funnel;
mod funnel_stages;
mod home;
pub mod intake_checklists;
pub mod invoicing;
pub mod notifications;
mod opportunity_conflicts;
pub mod payment_charges;
pub mod portal;
pub mod portal_releases;
mod proposal_settings;
pub mod proposals;
pub mod report_schedules;
pub mod reports;
pub mod search;
pub mod timesheets;
pub mod whatsapp;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;

#[laravel::auth::page(home)]
pub async fn dashboard(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<home::BoardFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let board = home::board(&user, &ctx, &filters).await?;

    // The board carries hours and receivables, so it is kept out of caches like the pages it summarises.
    Ok(inertia::render(
        "Erp/Dashboard",
        props! {
            firm => ctx.firm,
            stagnation_alerts => board.stagnation_alerts,
            publication_ops => board.publication_ops,
            today => board.today,
            first_steps => board.first_steps,
            kpis => board.kpis,
            deadlines => board.deadlines,
            deadlines_waiting => board.deadlines_waiting,
            publications => board.publications,
            agenda => board.agenda,
            agenda_span => board.agenda_span,
            agenda_until => board.agenda_until,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// "Ocultar" on the first steps of the start page: for this person only.
pub async fn hide_first_steps(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (firm_id, member_id) = (ctx.firm.id, ctx.membership.id);
    db::query!("UPDATE firm_user SET first_steps_hidden_at = now() WHERE firm_id = {firm_id} AND id = {member_id}")
        .update()
        .await?;
    Ok(Redirect::to("/erp"))
}
