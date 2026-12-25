use super::*;
use app::services::bank_reconciliation;
use laravel::time::ToSpan;

/// Titles late, due soon and paid today, and a statement waiting for reconciliation.
async fn busy_day(books: &Books) -> laravel::Result<String> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let soon = today.checked_add(2.days()).expect("date").to_string();
    let today = today.to_string();
    let late = title(books, "receber", 30_000, "2026-02-01", Some(books.client), None).await?;
    settle(books, late, 10_000, &today).await?;
    title(books, "pagar", 40_000, "2026-02-01", None, None).await?;
    title(books, "pagar", 25_000, &soon, None, None).await?;
    let statement =
        bank_reconciliation::parse_statement(include_bytes!("../fixtures/ofx/statement.csv")).expect("statement");
    bank_reconciliation::import_statement(books.firm.id, books.bank, statement, books.member, books.admin.id).await?;
    Ok(today)
}

#[laravel::test]
async fn receivables_and_payables_equal_the_titles_screen(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let today = busy_day(&books).await?;
    let overview = page(&app, &books.admin, OVERVIEW).await?;

    for (key, kind) in [("receivable", "receber"), ("payable", "pagar")] {
        let titles = page(&app, &books.admin, &format!("/erp/financeiro/titulos?kind={kind}")).await?;
        assert_eq!(overview[key]["open_cents"], titles["totals"]["open_cents"], "{kind}");
        assert_eq!(
            overview[key]["overdue_cents"], titles["totals"]["overdue_cents"],
            "{kind}"
        );
    }
    assert_eq!(overview["receivable"]["overdue_cents"], "20000");
    assert_eq!(overview["payable"]["overdue_cents"], "40000");
    assert_eq!(overview["payable"]["overdue_count"], 1);
    assert_eq!(overview["payable"]["soon_cents"], "25000");
    let due = format!(
        "/erp/financeiro/titulos?kind=pagar&due_from={today}&due_until={}",
        overview["soon"].as_str().expect("soon")
    );
    let titles = page(&app, &books.admin, &due).await?;
    assert_eq!(overview["payable"]["soon_cents"], titles["totals"]["open_cents"]);
    let aged: i64 = overview["aging"].as_object().expect("aging").values().map(cents).sum();
    assert_eq!(aged, 20_000);
    Ok(())
}

#[laravel::test]
async fn cash_and_statement_lines_equal_their_screens(app: Application) -> laravel::Result<()> {
    // After every receipt of these books: an entry of a later day is not money of today.
    app.travel_to("2027-03-10T15:00:00Z".parse::<laravel::time::Timestamp>()?);
    let books = books().await?;
    busy_day(&books).await?;
    let overview = page(&app, &books.admin, OVERVIEW).await?;

    let flow = page(&app, &books.admin, "/erp/financeiro/fluxo-de-caixa").await?;
    assert_eq!(overview["flow"]["rows"], flow["rows"]);
    let last = flow["rows"].as_array().and_then(|rows| rows.last()).expect("flow");
    assert_eq!(overview["cash"]["forecast_cents"], last["running_balance_cents"]);
    // Opening R$ 10.000,00 plus the receipts of R$ 1.000,00, R$ 150,00 and R$ 100,00.
    assert_eq!(overview["cash"]["today_cents"], "1125000");

    let pending = &overview["pending_lines"][0];
    let (from, until) = (pending["first_month"].as_str(), pending["last_month"].as_str());
    let summary =
        bank_reconciliation::summary(books.firm.id, books.bank, from.expect("month"), until.expect("month")).await?;
    assert!(summary.pending_count > 0);
    assert_eq!(pending["pending_count"], summary.pending_count);
    Ok(())
}

#[laravel::test]
async fn month_result_equals_the_books_page(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    busy_day(&books).await?;
    let month = page(&app, &books.admin, OVERVIEW).await?["month"].clone();

    let period = month["month"].as_str().expect("month");
    let address = format!("/erp/financeiro/livros-e-relatorios?from={period}&until={period}");
    let report = page(&app, &books.admin, &address).await?["report"].clone();
    let basis = if month["recognition"] == "caixa" {
        "cash_basis"
    } else {
        "accrual_basis"
    };
    let sum = |direction: &str| -> i64 {
        let rows = report[basis].as_array().expect("basis");
        rows.iter()
            .filter(|row| row["direction"] == direction)
            .map(|row| cents(&row["total_cents"]))
            .sum()
    };
    assert_eq!(cents(&month["income_cents"]), sum("entrada"));
    assert_eq!(cents(&month["expense_cents"]), sum("saida"));
    assert_eq!(cents(&month["result_cents"]), sum("entrada") - sum("saida"));
    Ok(())
}
