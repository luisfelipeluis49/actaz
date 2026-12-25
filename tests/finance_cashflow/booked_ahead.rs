//! Entries dated after today (#519): they are forecast, and what the firm has today does not move before that day.

use super::{account, entry, setup};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

const TODAY: &str = "2027-03-10";
const LATER: &str = "2027-03-20";

struct Office {
    firm: Firm,
    admin: User,
    bank: i64,
    reserve: i64,
}

/// An autônomo (who may book personal expenses) with two bank accounts. 02:00 UTC is still the day before in São Paulo.
async fn office(app: &Application) -> laravel::Result<Office> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-11T02:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let bank = account(firm.id, &admin, "Conta corrente").await?;
    let reserve = account(firm.id, &admin, "Conta reserva").await?;
    Ok(Office {
        firm,
        admin,
        bank,
        reserve,
    })
}

async fn balance_today(office: &Office, account_id: Option<i64>) -> laravel::Result<i128> {
    finance_collection::current_account_balance(office.firm.id, account_id, finance::today()?).await
}

/// The last running balance of March: what the firm has at the end of the period. An account with nothing but transfers
/// between accounts of the firm has no rows, and keeps the balance of today.
async fn balance_at_the_end(office: &Office, account_id: Option<i64>) -> laravel::Result<String> {
    let rows = finance_collection::cash_flow(office.firm.id, "2027-03-01", "2027-03-31", "day", account_id).await?;
    match rows.last() {
        Some(row) => Ok(row.running_balance_cents.clone()),
        None => Ok(balance_today(office, account_id).await?.to_string()),
    }
}

#[laravel::test]
async fn an_entry_of_a_later_day_is_forecast_and_not_money_of_today(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm_id, admin) = (office.firm.id, &office.admin);
    let before = balance_today(&office, None).await?;
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let rent = category(firm_id, "aluguel").await?;
    entry(firm_id, admin, office.bank, fees, 10_000, "entrada", TODAY).await?;
    entry(firm_id, admin, office.bank, rent, 3_000, "saida", LATER).await?;

    assert_eq!(balance_today(&office, None).await?, before + 10_000);
    let listed = finance::accounts(firm_id).await?;
    let bank = listed.iter().find(|row| row.id == office.bank).expect("the account");
    assert_eq!(bank.balance_cents, "10000");

    let rows = finance_collection::cash_flow(firm_id, "2027-03-01", "2027-03-31", "day", Some(office.bank)).await?;
    let later = rows.iter().find(|row| row.period == LATER).expect("the later day");
    assert_eq!(
        (later.bucket.as_str(), later.projected_out_cents.as_str()),
        ("Projetado", "3000")
    );
    assert_eq!(
        (later.realized_out_cents.as_str(), later.running_balance_cents.as_str()),
        ("0", "7000")
    );

    app.travel_to("2027-03-20T12:00:00Z".parse::<Timestamp>()?);
    assert_eq!(balance_today(&office, None).await?, before + 7_000);
    Ok(())
}

/// The end of the period must not depend on whether the movement has already happened.
#[laravel::test]
async fn the_end_of_the_period_is_the_same_for_an_entry_of_today_or_later(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm_id, admin) = (office.firm.id, &office.admin);
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let personal = category(firm_id, "despesa_pessoal").await?;
    entry(firm_id, admin, office.bank, fees, 50_000, "entrada", TODAY).await?;
    let base: i128 = balance_at_the_end(&office, None).await?.parse()?;
    for (round, day) in [TODAY, LATER].into_iter().enumerate() {
        let round = round as i128 + 1;
        entry(firm_id, admin, office.bank, personal, 1_000, "saida", day).await?;
        transfer(&office, 700, day).await?;
        client_money(&office, 400, day).await?;
        assert_eq!(
            balance_at_the_end(&office, None).await?,
            (base - 1_000 * round).to_string(),
            "{day}"
        );
        let of_bank = balance_at_the_end(&office, Some(office.bank)).await?;
        assert_eq!(of_bank, (50_000 - 1_700 * round).to_string(), "{day}");
        let of_reserve = balance_at_the_end(&office, Some(office.reserve)).await?;
        assert_eq!(of_reserve, (700 * round).to_string(), "{day}");
    }
    Ok(())
}

async fn transfer(office: &Office, amount_cents: i64, day: &str) -> laravel::Result<()> {
    finance::transfer(
        office.firm.id,
        finance::NewTransfer {
            from_account: office.bank,
            to_account: office.reserve,
            amount_cents,
            occurred_on: day,
            competence_month: "2027-03-01",
            description: "Reserva",
            created_by: member_id(office.firm.id, office.admin.id).await?,
            audit_user_id: office.admin.id,
        },
    )
    .await?;
    Ok(())
}

/// Money of a client that passes through the bank account of the firm.
async fn client_money(office: &Office, amount_cents: i64, day: &str) -> laravel::Result<()> {
    let firm_id = office.firm.id;
    let held = category(firm_id, "valores_terceiros").await?;
    let member = member_id(firm_id, office.admin.id).await?;
    let description = laravel::crypt::encrypt_string("Valor de cliente")?;
    query!(
        "INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
         VALUES({firm_id},{office.bank},{held},{amount_cents},'entrada',{day}::date,'2027-03-01',{description},{member})"
    )
    .insert()
    .await?;
    Ok(())
}

/// A bill of the firm that nobody has paid yet.
async fn bill(office: &Office, kind: &str, amount_cents: i64, due_on: &str) -> laravel::Result<()> {
    let code = if kind == "pagar" {
        "aluguel"
    } else {
        "honorarios_contratuais"
    };
    finance::create_titles(
        office.firm.id,
        finance::NewTitle {
            kind,
            category_id: category(office.firm.id, code).await?,
            default_account_id: Some(office.bank),
            contact_id: None,
            legal_case_id: None,
            description: "Título em aberto",
            document_number: None,
            issued_on: "2027-03-01",
            due_on,
            competence_month: "2027-03-01",
            amount_cents,
            installments: 1,
            created_by: member_id(office.firm.id, office.admin.id).await?,
            audit_user_id: office.admin.id,
        },
    )
    .await?;
    Ok(())
}

/// What is expected between today and the first day of the period is in the balance the period starts from.
#[laravel::test]
async fn a_period_that_starts_later_starts_from_the_forecast_of_that_day(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm_id, admin, bank) = (office.firm.id, &office.admin, Some(office.bank));
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let rent = category(firm_id, "aluguel").await?;
    entry(firm_id, admin, office.bank, fees, 1_000_000, "entrada", TODAY).await?;
    entry(firm_id, admin, office.bank, rent, 300_000, "saida", LATER).await?;
    entry(firm_id, admin, office.bank, fees, 1, "entrada", "2027-04-01").await?;
    let balance = async |from: &str| {
        let rows = finance_collection::cash_flow(firm_id, from, "2027-04-30", "day", bank).await?;
        Ok::<_, laravel::Error>(rows.first().expect("a row").running_balance_cents.clone())
    };
    assert_eq!(balance("2027-04-01").await?, "700001", "the rent of 20/03 is counted");
    assert_eq!(balance("2027-03-21").await?, "700001");
    assert_eq!(balance(LATER).await?, "700000", "and only once");

    bill(&office, "pagar", 50_000, TODAY).await?;
    bill(&office, "receber", 20_000, "2027-03-31").await?;
    bill(&office, "pagar", 7, "2027-04-01").await?;
    assert_eq!(
        balance("2027-04-01").await?,
        "669994",
        "and the open bills due before it"
    );

    let path = format!(
        "/erp/financeiro/fluxo-de-caixa.csv?from=2027-04-01&until=2027-04-30&grouping=day&account_id={}",
        office.bank
    );
    let csv = app.get(path).acting_as(admin).await;
    csv.assert_ok();
    assert!(csv.text().contains(",669994\r\n"), "{}", csv.text());
    Ok(())
}

/// No row can tell the balance of a period in which nothing moves, so the page gets it on its own.
#[laravel::test]
async fn a_later_period_without_movement_still_has_the_forecast(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm_id, admin) = (office.firm.id, &office.admin);
    let fees = category(firm_id, "honorarios_contratuais").await?;
    let rent = category(firm_id, "aluguel").await?;
    entry(firm_id, admin, office.bank, fees, 1_000_000, "entrada", TODAY).await?;
    entry(firm_id, admin, office.bank, rent, 300_000, "saida", LATER).await?;
    bill(&office, "pagar", 50_000, "2027-03-31").await?;
    for (from, expected) in [(TODAY, "1000000"), ("2027-05-01", "650000")] {
        let path = format!(
            "/erp/financeiro/fluxo-de-caixa?from={from}&until=2027-05-31&account_id={}",
            office.bank
        );
        let response = app.get(path).acting_as(admin).await;
        let page = response.assert_ok().assert_inertia();
        assert_eq!(page.prop("starting_balance_cents").unwrap(), expected, "{from}");
        let empty = page.prop("rows").unwrap().as_array().is_some_and(Vec::is_empty);
        assert_eq!(empty, from != TODAY);
    }
    Ok(())
}
