use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Download, Request};
use laravel::prelude::*;

use super::ReceiptInput;
use super::support::visible_case;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseExpensePolicy, SealedCaseView, User};
use crate::services::case_expenses;

pub(super) async fn upload_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let expense = case_expenses::one(ctx.firm.id, id).await?;
    visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    let input: ReceiptInput = request.validate().await?;
    case_expenses::store_receipt(ctx.firm.id, id, &input.receipt, user.id).await?;
    Ok(Redirect::to(format!(
        "/erp/juridico/cases/{}/despesas",
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?
    ))
    .with("status", "Comprovante anexado."))
}

pub(super) async fn download_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CaseExpensePolicy::log, ctx.firm.id).await?;
    let expense_id = db::query!("SELECT expense_id FROM case_expense_receipts WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
    let legal_case = visible_case(
        &user,
        ctx.firm.id,
        expense.legal_case_id.ok_or_else(|| laravel::abort(404))?,
    )
    .await?;
    SealedCaseView::record(
        user.id,
        &legal_case,
        crate::models::sealed_case_view::SURFACE_CASE_EXPENSE_RECEIPT,
    )
    .await?;
    let (bytes, mime, name) = case_expenses::download_receipt(ctx.firm.id, id).await?;
    let disposition = case_expenses::receipt_content_disposition(&name, &mime);
    Ok(Download::new("comprovante", bytes)
        .content_type(&mime)
        .with_headers([
            ("content-disposition", disposition),
            ("x-content-type-options", "nosniff".to_owned()),
            ("cache-control", "private, no-store".to_owned()),
        ])
        .into_response())
}
