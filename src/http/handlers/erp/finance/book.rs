use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use serde_json::json;

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::{crm_funnel::field_error, finance, finance_books};

#[laravel::query]
struct BookFilters {
    from: String,
    until: String,
}

pub(super) async fn show_book(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let filters = request.query::<BookFilters>().await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let recognition = db::query!("SELECT revenue_recognition FROM firms WHERE id={ctx.firm.id}")
        .scalar::<String>()
        .await?
        .unwrap_or_else(|| "caixa".to_owned());
    let receipts_total = finance::checked_total(&rows, "entrada").ok_or_else(|| laravel::abort(500))?;
    let payments_total = finance::checked_total(&rows, "saida").ok_or_else(|| laravel::abort(500))?;
    Ok(inertia::render(
        "Erp/Finance/Book",
        props! {
            firm => ctx.firm,
            filters => json!({"from": filters.from, "until": filters.until}),
            rows => rows,
            receipts_total => receipts_total,
            payments_total => payments_total,
            recognition => recognition,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn export_book(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(FinancePolicy::view_book, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let filters = request.query::<BookFilters>().await?;
    validate_book_filters(&filters)?;
    let rows = finance::book(ctx.firm.id, &filters.from, &filters.until).await?;
    let csv = book_csv(&rows)?;
    finance_books::audit_export(ctx.firm.id, "legacy_book", &filters.from, &filters.until, user.id).await?;
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "finance_book_csv", rows.len()).await?;
    Ok(Download::new("livro-caixa.csv", csv.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

/// Livro-caixa CSV: one line per category, then the entry and payment totals.
fn book_csv(rows: &[finance::BookRow]) -> laravel::Result<String> {
    let mut csv = format!(
        "{},{},{},{}\r\n",
        csv_text_cell("categoria"),
        csv_text_cell("codigo"),
        csv_text_cell("direcao"),
        csv_text_cell("total_centavos")
    );
    for row in rows {
        csv.push_str(&format!(
            "{},{},{},{}\r\n",
            csv_text_cell(&row.category_name),
            csv_text_cell(&row.category_code),
            csv_text_cell(&row.direction),
            row.total_cents
        ));
    }
    let receipts_total = finance::checked_total(rows, "entrada").ok_or_else(|| laravel::abort(500))?;
    let payments_total = finance::checked_total(rows, "saida").ok_or_else(|| laravel::abort(500))?;
    csv.push_str(&format!(
        "{},{},,{}\r\n{},{},,{}\r\n",
        csv_text_cell("TOTAL DE ENTRADAS"),
        csv_text_cell(""),
        receipts_total,
        csv_text_cell("TOTAL DE SAÍDAS"),
        csv_text_cell(""),
        payments_total
    ));
    Ok(csv)
}

pub fn csv_text_cell(value: &str) -> String {
    let needs_prefix = value
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r'));
    let escaped = if needs_prefix {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", escaped.replace('"', "\"\""))
}

fn validate_book_filters(filters: &BookFilters) -> laravel::Result<()> {
    if !valid_month(&filters.from) || !valid_month(&filters.until) || filters.from > filters.until {
        return Err(field_error("from", "Informe um intervalo mensal válido."));
    }
    Ok(())
}
