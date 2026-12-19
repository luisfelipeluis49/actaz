use super::{account, entry, setup, title};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

#[laravel::test]
async fn cash_flow_separates_realized_projected_overdue_and_excluded_entries(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let account_a = account(firm.id, &admin, "Conta principal").await?;
    let account_b = account(firm.id, &admin, "Conta secundária").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let expenses = category(firm.id, "aluguel").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let third_party = category(firm.id, "valores_terceiros").await?;
    seed_daily_entries(&firm, &admin, account_a, fees, expenses, personal).await?;
    seed_third_party_and_transfer(&firm, &admin, account_a, account_b, third_party).await?;
    let (overdue, projected) = seed_overdue_and_projected(&firm, &admin, fees, account_a).await?;
    let payable = seed_payable_and_partial_receipt(&firm, &admin, expenses, account_a, projected).await?;
    assert_daily_flow(firm.id).await?;
    assert_weekly_monthly_and_account_flow(firm.id, account_a).await?;
    assert_eq!(overdue, overdue);
    assert_eq!(payable, payable);
    Ok(())
}

async fn seed_overdue_and_projected(
    firm: &Firm,
    admin: &User,
    fees: i64,
    account_a: i64,
) -> laravel::Result<(i64, i64)> {
    let overdue = title(
        firm.id,
        admin,
        "receber",
        fees,
        3_000,
        "2027-03-01",
        None,
        None,
        "Vencido",
        None,
        Some(account_a),
    )
    .await?;
    let projected = title(
        firm.id,
        admin,
        "receber",
        fees,
        5_000,
        "2027-03-15",
        None,
        None,
        "A receber",
        None,
        Some(account_a),
    )
    .await?;
    Ok((overdue, projected))
}

async fn seed_daily_entries(
    firm: &Firm,
    admin: &User,
    account_a: i64,
    fees: i64,
    expenses: i64,
    personal: i64,
) -> laravel::Result<()> {
    entry(firm.id, admin, account_a, fees, 10_000, "entrada", "2027-03-02").await?;
    entry(firm.id, admin, account_a, expenses, 1_000, "saida", "2027-03-03").await?;
    let personal_entry = entry(firm.id, admin, account_a, personal, 10_000, "saida", "2027-03-04").await?;
    finance::reverse_entry(
        firm.id,
        personal_entry,
        "Estorno de despesa pessoal",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-04",
    )
    .await?;
    Ok(())
}

async fn seed_third_party_and_transfer(
    firm: &Firm,
    admin: &User,
    account_a: i64,
    account_b: i64,
    third_party: i64,
) -> laravel::Result<()> {
    let created_by = member_id(firm.id, admin.id).await?;
    let passivo_description = laravel::crypt::encrypt_string("Passivo")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{account_a},{third_party},500,'entrada','2027-03-05','2027-03-01',{passivo_description},{created_by})")
        .insert().await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: account_a,
            to_account: account_b,
            amount_cents: 200,
            occurred_on: "2027-03-06",
            competence_month: "2027-03-01",
            description: "Transferência interna",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn seed_payable_and_partial_receipt(
    firm: &Firm,
    admin: &User,
    expenses: i64,
    account_a: i64,
    projected: i64,
) -> laravel::Result<i64> {
    let payable = title(
        firm.id,
        admin,
        "pagar",
        expenses,
        1_000,
        "2027-03-20",
        None,
        None,
        "A pagar",
        None,
        Some(account_a),
    )
    .await?;
    finance::settle_title(
        firm.id,
        projected,
        finance::NewSettlement {
            account_id: account_a,
            principal_cents: 1_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-20",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(payable)
}

async fn assert_daily_flow(firm_id: i64) -> laravel::Result<()> {
    let rows = finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "day", None).await?;
    let realized = rows
        .iter()
        .find(|row| row.period == "2027-03-02" && row.bucket == "Realizado")
        .unwrap();
    assert_eq!(realized.realized_in_cents, "10000");
    let personal_row = rows
        .iter()
        .find(|row| row.period == "2027-03-04" && row.bucket == "Pessoal")
        .unwrap();
    assert_eq!(personal_row.personal_expense_cents, "0");
    let overdue_row = rows.iter().find(|row| row.bucket == "Vencidos").unwrap();
    assert_eq!(overdue_row.projected_in_cents, "3000");
    assert!(
        !rows
            .iter()
            .any(|row| row.period == "2027-03-05" || row.period == "2027-03-06")
    );
    let future_in = rows
        .iter()
        .find(|row| row.period == "2027-03-15" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_in.projected_in_cents, "4000");
    let future_out = rows
        .iter()
        .find(|row| row.period == "2027-03-20" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_out.projected_out_cents, "1000");
    assert_eq!(rows.last().unwrap().running_balance_cents, "16000");
    Ok(())
}

async fn assert_weekly_monthly_and_account_flow(firm_id: i64, account_a: i64) -> laravel::Result<()> {
    assert_eq!(
        finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "week", None).await?[0].period,
        "Vencidos"
    );
    assert!(
        finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "week", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03-01")
    );
    assert!(
        finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "month", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03")
    );
    let account_rows =
        finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "day", Some(account_a)).await?;
    assert!(
        account_rows
            .iter()
            .any(|row| row.period == "2027-03-15" && row.projected_in_cents == "4000")
    );
    assert!(!account_rows.iter().any(|row| row.period == "2027-03-06"));
    Ok(())
}

#[laravel::test]
async fn cash_flow_http_limits_export_parity_and_sensitive_page_headers(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let account_id = account(firm.id, &admin, "Conta paridade fluxo").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    entry(firm.id, &admin, account_id, fees, 12_345, "entrada", "2027-03-10").await?;
    assert_date_range_limits(&app, &admin).await;
    assert_cash_flow_page_and_csv(&app, &admin, account_id).await?;
    for path in ["/erp/financeiro/inadimplencia", "/erp/financeiro/indices"] {
        let response = app.get(path).acting_as(&admin).await;
        response.assert_ok().assert_header("cache-control", "private, no-store");
        assert!(response.assert_inertia().page().encrypt_history);
    }
    Ok(())
}

async fn assert_date_range_limits(app: &Application, admin: &User) {
    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-09&until=2027-03-10")
        .acting_as(admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2028-03-11")
        .acting_as(admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-10&until=2028-03-10")
        .acting_as(admin)
        .await
        .assert_ok();
}

async fn assert_cash_flow_page_and_csv(app: &Application, admin: &User, account_id: i64) -> laravel::Result<()> {
    let path =
        format!("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}");
    let page_response = app.get(&path).acting_as(admin).await;
    page_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    let page = page_response.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["rows"][0]["realized_in_cents"], "12345");
    assert_eq!(page.page().props["rows"][0]["period"], "2027-03-10");
    let csv = app
        .get(format!(
            "/erp/financeiro/fluxo-de-caixa.csv?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}"
        ))
        .acting_as(admin)
        .await;
    csv.assert_ok().assert_download("fluxo-de-caixa.csv");
    assert!(csv.text().contains("\"2027-03-10\",\"Realizado\",12345,0,0,0,0,12345"));
    Ok(())
}
