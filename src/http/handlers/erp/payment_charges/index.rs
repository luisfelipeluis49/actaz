use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::{finance, payments};
use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::case_visible;

#[derive(Serialize, FromRow)]
struct ConnectionView {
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
}

#[derive(Serialize)]
struct ChargeableTitle {
    id: i64,
    due_on: String,
    outstanding_cents: String,
    status: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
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
    let receivables = finance::titles(ctx.firm.id, "receber").await?;
    let mut titles = Vec::new();
    for title in receivables
        .into_iter()
        .filter(|title| matches!(title.status.as_str(), "aberto" | "parcial"))
    {
        if let Some(case_id) = title.legal_case_id
            && !case_visible(&user, ctx.firm.id, case_id, "finance_title").await?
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
        });
    }
    let connection = db::query!("SELECT p.id,p.public_id::text AS public_id,p.provider,p.environment,p.status,p.settlement_account_id AS account_id,p.credentials_updated_at::text AS configured_at,f.boleto_liberado,f.boleto_confirmed_on::text AS boleto_confirmed_on,f.boleto_confirmation_reference FROM payment_provider_connections p JOIN firms f ON f.id=p.firm_id WHERE p.firm_id={ctx.firm.id} ORDER BY p.id DESC LIMIT 1")
        .select_one_as::<ConnectionView>().await?;
    let inbox_errors = if administrator {
        db::query!("SELECT id,'webhook'::text AS kind,last_error_code AS error_code,attempts,received_at::text AS received_at FROM payment_webhook_inbox WHERE firm_id={ctx.firm.id} AND status='erro'
            UNION ALL
            SELECT id,'cancelamento'::text AS kind,cancellation_error_code AS error_code,cancellation_attempts AS attempts,created_at::text AS received_at FROM finance_charges WHERE firm_id={ctx.firm.id} AND status='erro' AND cancellation_attempts>=8
            ORDER BY received_at DESC,id DESC LIMIT 100")
            .select_as::<InboxError>().await?
    } else {
        Vec::new()
    };
    let mut charges = Vec::new();
    for charge in payments::charges(ctx.firm.id).await? {
        if let Some(case_id) = charge.legal_case_id
            && !case_visible(&user, ctx.firm.id, case_id, "finance_charge").await?
        {
            continue;
        }
        charges.push(charge);
    }
    let webhook_url = connection.as_ref().map(|connection| {
        format!(
            "{}/webhooks/pagamentos/asaas/{}",
            request.origin(),
            connection.public_id
        )
    });
    Ok(inertia::render(
        "Erp/Finance/Charges",
        props! {
            firm => ctx.firm,
            administrator => administrator,
            connection => connection,
            webhook_url => webhook_url,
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
