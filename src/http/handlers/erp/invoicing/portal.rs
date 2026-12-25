//! "Mostrar no portal do cliente" on an issued invoice (#519, ADR 0058).
use crate::http::handlers::erp::portal_releases::release_status;
use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, Firm, User};
use crate::services::portal::{self, RequestNotice};
use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use super::client::ClientInvoice;

/// What the page of the invoice says about the portal.
#[derive(Serialize)]
pub(super) struct PortalChoice {
    url: String,
    /// `None` while the client does not see it.
    shown_since: Option<Timestamp>,
    /// A cancelled invoice stays where it is and can only be taken back.
    can_show: bool,
}

/// `None` for a person who may only read finance.
pub(super) async fn portal_choice(
    user: &User,
    firm_id: i64,
    invoice: &ClientInvoice,
) -> laravel::Result<Option<PortalChoice>> {
    if !FinancePolicy::manage(user, firm_id).await {
        return Ok(None);
    }
    Ok(Some(PortalChoice {
        url: format!("{}/{}/portal", super::PATH, invoice.id),
        shown_since: portal::invoice_shown_since(firm_id, invoice.id).await?,
        can_show: !invoice.is_cancelled(),
    }))
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct InvoicePortalInput {
    show_in_portal: bool,
}

pub(super) async fn update_portal(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input = request.validate::<InvoicePortalInput>().await?;
    let status = if input.show_in_portal {
        let client_id = portal::show_invoice(ctx.firm.id, id, user.id).await?;
        tell_client(&request, &ctx.firm, client_id, "Fatura liberada no portal").await
    } else {
        portal::hide_invoice(ctx.firm.id, id, user.id).await?;
        "O cliente não vê mais esta fatura.".to_owned()
    };
    Ok(Redirect::to(format!("{}/{id}/cliente", super::PATH)).with("status", status))
}

/// Queues the e-mail and says what becomes of it. The invoice is already shown, so an error here does not undo that: the
/// next release or invitation tells the client.
pub(super) async fn tell_client(request: &Request, firm: &Firm, client_id: i64, done: &str) -> String {
    let origin = firm_address(request, firm);
    let notice = portal::notify_news(firm, client_id, &origin).await;
    let notice = notice.unwrap_or_else(|error| {
        laravel::report(error);
        RequestNotice::None
    });
    release_status(done, true, notice)
}

/// A checkbox as JSON or as a form sends it.
pub(super) fn is_checked(value: &Value) -> bool {
    value.as_bool().unwrap_or(false) || matches!(value.as_str(), Some("1" | "true" | "on"))
}
