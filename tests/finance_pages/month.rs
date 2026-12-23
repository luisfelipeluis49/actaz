//! Exact amounts for the current month, over a bare office, on each basis the books can use.

use super::*;
use laravel::time::ToSpan;

async fn settle_today(books: &Books, title_id: i64, principal: i64, extra: i64, discount: i64) -> laravel::Result<()> {
    finance::settle_title(
        books.firm.id,
        title_id,
        finance::NewSettlement {
            account_id: books.bank,
            principal_cents: principal,
            acrescimo_cents: extra,
            desconto_cents: discount,
            paid_on: &today()?.to_string(),
            created_by: books.member,
            audit_user_id: books.admin.id,
        },
    )
    .await?;
    Ok(())
}

/// A receivable of R$ 100,00 on case A, paid in full today and then reversed.
async fn reversed_receipt(books: &Books) -> laravel::Result<()> {
    let case_id = Some(books.case_a);
    let id = add_title(
        books,
        Bill {
            case_id,
            ..bill("receber", 10_000, "2099-01-01")
        },
    )
    .await?;
    settle_today(books, id, 10_000, 0, 0).await?;
    let settlements = finance::title_settlements(books.firm.id, "receber").await?;
    let receipt = settlements.iter().find(|row| row.title_id == id).expect("receipt").id;
    let day = today()?.to_string();
    finance::undo_title_settlement(books.firm.id, receipt, books.member, books.admin.id, &day).await?;
    Ok(())
}

/// Money the lawyer spent on themselves, posted straight to the books today.
async fn personal_expense(books: &Books, amount_cents: i64) -> laravel::Result<()> {
    let day = today()?.to_string();
    let month = format!("{}-01", &day[..7]);
    let entry = finance::NewEntry {
        account_id: books.bank,
        category_id: category(books.firm.id, "despesa_pessoal").await?,
        amount_cents,
        direction: "saida",
        occurred_on: &day,
        competence_month: &month,
        description: "Retirada para despesa pessoal",
        contact_id: None,
        legal_case_id: None,
        created_by: books.member,
        audit_user_id: books.admin.id,
    };
    finance::create_entry(books.firm.id, entry).await?;
    Ok(())
}

/// The page, after checking the month's income, expense and result.
async fn assert_month(app: &Application, books: &Books, expected: [i64; 3]) -> laravel::Result<Value> {
    let overview = page(app, &books.admin, OVERVIEW).await?;
    let month = &overview["month"];
    let figures = ["income_cents", "expense_cents", "result_cents"].map(|key| cents(&month[key]));
    assert_eq!(figures, expected);
    Ok(overview)
}

#[laravel::test]
async fn cash_basis_counts_interest_discount_and_both_sides_of_a_reversal(app: Application) -> laravel::Result<()> {
    let books = office().await?;
    let case_id = Some(books.case_a);
    let receivable = add_title(
        &books,
        Bill {
            case_id,
            ..bill("receber", 100_000, "2099-01-01")
        },
    )
    .await?;
    settle_today(&books, receivable, 60_000, 500, 200).await?;
    let payable = add_title(&books, bill("pagar", 40_000, "2099-01-01")).await?;
    settle_today(&books, payable, 40_000, 0, 0).await?;
    reversed_receipt(&books).await?;

    let overview = assert_month(&app, &books, [70_300, 50_000, 20_300]).await?;
    assert_eq!(overview["month"]["recognition"], "caixa");
    assert_eq!(overview["cash"]["today_cents"], "1020300");
    assert_eq!(overview["receivable"]["open_cents"], "50000");
    // "Recebido" is the principal of receipts that stand: no interest, no discount, no reversed receipt.
    let totals = page(&app, &books.admin, BILLING).await?["listing"]["totals"].clone();
    assert_eq!(totals["invoiced_cents"], "110000");
    assert_eq!(totals["received_cents"], "60000");
    assert_eq!(totals["open_cents"], "50000");
    Ok(())
}

/// Accrual basis, with a part-paid receivable, a payable, an issued invoice, a cancelled title and a draft.
async fn accrual_books(books: &Books) -> laravel::Result<()> {
    let firm = books.firm.id;
    query!("UPDATE firms SET revenue_recognition='competencia' WHERE id={firm}")
        .update()
        .await?;
    let day = today()?.to_string();
    let month = format!("{}-01", &day[..7]);
    let dated = |kind, cents| Bill {
        competence: &month,
        ..bill(kind, cents, "2099-01-01")
    };
    let receivable = add_title(books, dated("receber", 100_000)).await?;
    settle_today(books, receivable, 25_000, 0, 0).await?;
    add_title(books, dated("pagar", 40_000)).await?;
    let cancelled = add_title(books, dated("receber", 7_000)).await?;
    finance::cancel_title(firm, cancelled, "Lançado em duplicidade", books.admin.id).await?;

    let issued = approved_hour_on(books, books.case_a, 100_000, &day).await?;
    let draft =
        invoicing::create_draft(firm, books.client, &[issued], &month, false, None, None, books.admin.id).await?;
    let fees = category(firm, "honorarios_contratuais").await?;
    invoicing::emit(firm, draft, fees, "2099-01-01", &day, books.admin.id).await?;
    let kept = approved_hour_on(books, books.case_b, 30_000, &day).await?;
    invoicing::create_draft(firm, books.client, &[kept], &month, false, None, None, books.admin.id).await?;
    Ok(())
}

#[laravel::test]
async fn accrual_basis_counts_what_is_due_this_month_once(app: Application) -> laravel::Result<()> {
    let books = office().await?;
    accrual_books(&books).await?;

    // The invoice counts gross (R$ 1.000,00); the cancelled title and the draft do not count.
    let overview = assert_month(&app, &books, [200_000, 40_000, 160_000]).await?;
    assert_eq!(overview["month"]["recognition"], "competencia");
    // IRRF R$ 15,00 is withheld from what the client owes; CSLL (R$ 10,00) is under the minimum on any date.
    let listing = page(&app, &books.admin, BILLING).await?["listing"].clone();
    assert_eq!(listing["totals"]["invoiced_cents"], "198500");
    // Hours in a draft invoice are neither to bill nor billed.
    assert_eq!(listing["totals"]["time_cents"], "0");
    Ok(())
}

#[laravel::test]
async fn a_self_employed_lawyers_month_leaves_personal_spending_out(app: Application) -> laravel::Result<()> {
    let books = office().await?;
    let firm = books.firm.id;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao' WHERE id={firm}")
        .update()
        .await?;
    let receipt = add_title(&books, bill("receber", 60_000, "2099-01-01")).await?;
    settle_today(&books, receipt, 60_000, 0, 0).await?;
    let office_cost = add_title(&books, bill("pagar", 40_000, "2099-01-01")).await?;
    settle_today(&books, office_cost, 40_000, 0, 0).await?;
    personal_expense(&books, 15_000).await?;

    let overview = assert_month(&app, &books, [60_000, 40_000, 20_000]).await?;
    assert_eq!(overview["month"]["recognition"], "caixa");
    assert_eq!(overview["cash"]["today_cents"], "1005000");
    Ok(())
}

/// What the forecast shows as late: the "Vencidos" rows' expected money, one side of it.
fn late_in_forecast(overview: &Value, side: &str) -> i64 {
    let rows = overview["flow"]["rows"].as_array().expect("rows");
    let late = rows.iter().filter(|row| row["bucket"] == "Vencidos");
    late.map(|row| cents(&row[side])).sum()
}

/// The list the note's link of this kind opens.
async fn note_link(app: &Application, books: &Books, overview: &Value, kind: &str) -> laravel::Result<Value> {
    let from = overview["flow"]["filters"]["from"].as_str().expect("from");
    let url = format!("/erp/financeiro/titulos?kind={kind}&overdue=true&due_from={from}&forecast=true");
    page(app, &books.admin, &url).await
}

fn ids(listed: &Value) -> Vec<i64> {
    let rows = listed["titles"].as_array().expect("titles");
    rows.iter().map(|row| row["id"].as_i64().expect("id")).collect()
}

/// The forecast note: what is late inside the period, and whether anything older is really there.
#[laravel::test]
async fn the_late_note_and_its_list_follow_the_forecasts_rule(app: Application) -> laravel::Result<()> {
    let books = office().await?;
    let day = today()?;
    let back = |days: i64| day.checked_sub(days.days()).expect("date").to_string();
    // Sucumbência held for others is owed and late, yet the cash flow leaves it out, however old.
    for due in [back(5), back(45)] {
        let held = Bill {
            category: "sucumbencia_pendente_rateio",
            ..bill("receber", 5_000, &due)
        };
        add_title(&books, held).await?;
    }
    let late = add_title(&books, bill("receber", 2_000, &back(3))).await?;
    let paid = add_title(&books, bill("receber", 900, &back(4))).await?;
    settle_today(&books, paid, 900, 0, 0).await?;

    let overview = page(&app, &books.admin, OVERVIEW).await?;
    assert_eq!(overview["receivable"]["overdue_cents"], "12000");
    assert_eq!(overview["receivable"]["older_count"], 0);
    let listed = note_link(&app, &books, &overview, "receber").await?;
    assert_eq!(ids(&listed), [late]);
    assert_eq!(listed["filters"]["forecast"], true);
    assert_eq!(
        cents(&listed["totals"]["open_cents"]),
        late_in_forecast(&overview, "projected_in_cents")
    );

    add_title(&books, bill("receber", 100, &back(45))).await?;
    let overview = page(&app, &books.admin, OVERVIEW).await?;
    assert_eq!(overview["receivable"]["older_count"], 1);
    Ok(())
}
