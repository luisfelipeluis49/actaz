use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, Firm, User};
use crate::services::{finance, payments};
use crate::support::lenient_encrypted::LenientEncrypted;
use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::case_visible;

/// A secret that no key opens counts as not configured, and the page says so (#519).
#[derive(Serialize)]
struct ConnectionView {
    #[serde(flatten)]
    row: ConnectionRow,
    key_unreadable: bool,
    token_unreadable: bool,
}

#[derive(Serialize, FromRow)]
struct ConnectionRow {
    id: i64,
    public_id: String,
    provider: String,
    environment: String,
    status: String,
    account_id: Option<i64>,
    configured_at: String,
    boleto_liberado: bool,
    boleto_confirmed_on: Option<String>,
    boleto_confirmation_reference: Option<String>,
    #[serde(skip)]
    credentials_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    webhook_token_encrypted: LenientEncrypted<String>,
}

impl From<ConnectionRow> for ConnectionView {
    fn from(row: ConnectionRow) -> Self {
        Self {
            key_unreadable: row.credentials_encrypted.is_unreadable(),
            token_unreadable: row.webhook_token_encrypted.is_unreadable(),
            row,
        }
    }
}

#[derive(Serialize)]
struct ChargeableTitle {
    id: i64,
    due_on: String,
    outstanding_cents: String,
    status: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    contributions_not_calculated: bool,
}

#[derive(Serialize, FromRow)]
struct InboxError {
    id: i64,
    kind: String,
    error_code: Option<String>,
    attempts: i16,
    received_at: String,
}

#[laravel::query]
pub struct ChargeFilters {
    pub title_id: Option<i64>,
}

pub(super) async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ChargeFilters>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let administrator = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let titles = chargeable_titles(&user, ctx.firm.id).await?;
    let connection = db::query!("SELECT p.id,p.public_id::text AS public_id,p.provider,p.environment,p.status,p.settlement_account_id AS account_id,p.credentials_updated_at::text AS configured_at,f.boleto_liberado,f.boleto_confirmed_on::text AS boleto_confirmed_on,f.boleto_confirmation_reference,p.credentials_encrypted,p.webhook_token_encrypted FROM payment_provider_connections p JOIN firms f ON f.id=p.firm_id WHERE p.firm_id={ctx.firm.id} ORDER BY p.id DESC LIMIT 1")
        .select_one_as::<ConnectionRow>().await?.map(ConnectionView::from);
    let inbox_errors = inbox_errors_for(ctx.firm.id, administrator).await?;
    let mut charges = Vec::new();
    for charge in payments::charges(ctx.firm.id).await? {
        if let Some(case_id) = charge.legal_case_id
            && !case_visible(&user, ctx.firm.id, case_id, "finance_charge").await?
        {
            continue;
        }
        charges.push(charge);
    }
    Ok(inertia::render(
        "Erp/Finance/Charges",
        props! {
            webhook_url => connection.as_ref().map(|active| webhook_url(&request, &ctx.firm, &active.row.public_id)),
            firm => ctx.firm,
            administrator => administrator,
            connection => connection,
            accounts => accounts,
            titles => titles,
            selected_title_id => filters.title_id,
            charges => charges,
            inbox_errors => inbox_errors,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// Receivable titles still open whose case the user may see.
async fn chargeable_titles(user: &User, firm_id: i64) -> laravel::Result<Vec<ChargeableTitle>> {
    let receivables = finance::titles(firm_id, "receber").await?;
    let mut titles = Vec::new();
    for title in receivables
        .into_iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"))
    {
        if let Some(case_id) = title.legal_case_id
            && !case_visible(user, firm_id, case_id, "finance_title").await?
        {
            continue;
        }
        titles.push(ChargeableTitle {
            id: title.id,
            due_on: title.due_on,
            outstanding_cents: title.outstanding_cents,
            status: title.status,
            contact_id: title.contact_id,
            contact_name: title.contact_name,
            contributions_not_calculated: title.contributions_not_calculated,
        });
    }
    Ok(titles)
}

/// Webhook failures and cancellations that need attention; administrators only.
async fn inbox_errors_for(firm_id: i64, administrator: bool) -> laravel::Result<Vec<InboxError>> {
    if !administrator {
        return Ok(Vec::new());
    }
    db::query!("SELECT id,'webhook'::text AS kind,last_error_code AS error_code,attempts,received_at::text AS received_at FROM payment_webhook_inbox WHERE firm_id={firm_id} AND status='erro'
        UNION ALL
        SELECT id,'cancelamento'::text AS kind,cancellation_error_code AS error_code,cancellation_attempts AS attempts,created_at::text AS received_at FROM finance_charges WHERE firm_id={firm_id} AND status='erro' AND cancellation_attempts>=8
        ORDER BY received_at DESC,id DESC LIMIT 100")
        .select_as::<InboxError>().await
}

/// Where the payment provider sends its notices for a connection of `firm`.
pub(super) fn webhook_url(request: &Request, firm: &Firm, public_id: &str) -> String {
    format!("{}/webhooks/pagamentos/asaas/{public_id}", firm_address(request, firm))
}
