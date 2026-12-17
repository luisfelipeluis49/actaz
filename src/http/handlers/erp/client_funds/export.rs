use super::*;

pub(super) async fn export_statements(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let mut rows = Vec::new();
    for row in client_funds::statements(ctx.firm.id).await? {
        let items = client_funds::statement_items(ctx.firm.id, row.id).await?;
        let expenses = client_funds::statement_expenses(ctx.firm.id, row.id).await?;
        let mut can_view = true;
        for item in &items {
            if let Some(case_id) = item.legal_case_id {
                if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                    can_view = false;
                    break;
                }
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "client_fund_statement_csv").await?;
                }
            }
        }
        for expense in &expenses {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(expense.legal_case_id)).await? {
                can_view = false;
                break;
            }
            let case = LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement_csv").await?;
            }
        }
        if can_view {
            rows.push((row, items, expenses));
        }
    }
    let mut csv = csv_row(&[
        "tipo",
        "prestacao",
        "cliente",
        "recibo",
        "origem",
        "credito_em",
        "processo",
        "bruto_centavos",
        "honorarios_centavos",
        "autorizacao",
        "despesa_id",
        "despesa_centavos",
        "tributos_centavos",
        "liquido_centavos",
        "transferido_em",
        "comprovante",
    ]);
    let row_count = rows.len();
    for (row, items, expenses) in rows {
        let reference = format!("{}/{:04}", row.year, row.number);
        let authorization = items
            .iter()
            .find_map(|item| item.authorization_reference.clone())
            .unwrap_or_default();
        csv.push_str(&csv_row(&[
            "prestacao".to_owned(),
            reference.clone(),
            row.client_name.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            row.gross_cents.clone(),
            row.fees_cents.clone(),
            authorization.clone(),
            String::new(),
            row.expenses_cents.clone(),
            row.tax_cents.clone(),
            row.net_cents.clone(),
            row.transferred_on.clone(),
            row.proof_reference.clone(),
        ]));
        for item in items {
            csv.push_str(&csv_row(&[
                "recibo".to_owned(),
                reference.clone(),
                row.client_name.clone(),
                item.receipt_id.to_string(),
                item.origin,
                item.cleared_on,
                item.case_reference.unwrap_or_default(),
                item.gross_cents,
                item.fee_cents,
                item.authorization_reference.unwrap_or_default(),
                String::new(),
                item.expense_cents,
                item.tax_cents,
                item.net_cents,
                row.transferred_on.clone(),
                row.proof_reference.clone(),
            ]));
        }
        for expense in expenses {
            csv.push_str(&csv_row(&[
                "despesa".to_owned(),
                reference.clone(),
                row.client_name.clone(),
                String::new(),
                expense.category_name,
                String::new(),
                expense.case_reference.unwrap_or_default(),
                String::new(),
                String::new(),
                String::new(),
                expense.expense_id.to_string(),
                expense.amount_cents,
                String::new(),
                String::new(),
                row.transferred_on.clone(),
                row.proof_reference.clone(),
            ]));
        }
    }
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "client_funds_csv", row_count).await?;
    Ok(Download::new("prestacoes-de-contas.csv", csv.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

pub(super) fn csv_row(values: &[impl AsRef<str>]) -> String {
    let mut line = values
        .iter()
        .map(|value| client_funds::csv_cell(value.as_ref()))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str("\r\n");
    line
}
