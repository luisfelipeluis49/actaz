use super::{account, entry, setup};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::{finance, finance_books};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test]
async fn budgets_can_be_saved_copied_and_rounded_half_up(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let rent = category(firm.id, "aluguel").await?;
    let budget_id = finance_books::save_budget(
        firm.id,
        2027,
        &[(rent, 4, 1)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    assert_eq!(finance_books::budget_lines(firm.id, 2027).await?[0].planned_cents, "1");
    let saved_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.budget.saved' AND subject_id={budget_id}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(saved_metadata, json!({"kind":"budget","line_count":1}));
    finance_books::save_budget(
        firm.id,
        2027,
        &[(rent, 4, 9)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    assert_eq!(finance_books::budget_lines(firm.id, 2027).await?[0].planned_cents, "9");
    assert_budget_copy_rules(&app, &firm, &admin, budget_id).await
}

async fn assert_budget_copy_rules(app: &Application, firm: &Firm, admin: &User, budget_id: i64) -> laravel::Result<()> {
    let copied = finance_books::copy_budget(
        firm.id,
        2027,
        2028,
        5_000,
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    let copied_row = finance_books::budget_lines(firm.id, 2028).await?.remove(0);
    assert_eq!(copied_row.planned_cents, "14");
    assert_ne!(budget_id, copied);
    let metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.budget.copied' AND subject_id={copied}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(metadata, json!({"kind":"budget_copy","from_year":2027,"to_year":2028}));
    assert!(
        finance_books::copy_budget(firm.id, 2027, 2028, 0, member_id(firm.id, admin.id).await?, admin.id,)
            .await
            .is_err()
    );
    app.post("/erp/financeiro/orcamento/copias")
        .acting_as(admin)
        .json(json!({"from_year":2027,"to_year":2028,"adjustment_bps":0}))
        .await
        .assert_status(422);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn plain_entry(
    firm: &Firm,
    admin: &User,
    account_id: i64,
    category_id: i64,
    direction: &str,
    occurred_on: &str,
    competence_month: &str,
    cents: i64,
    description: &str,
) -> laravel::Result<i64> {
    entry(
        firm.id,
        admin,
        account_id,
        category_id,
        direction,
        occurred_on,
        competence_month,
        cents,
        description,
        None,
        None,
    )
    .await
}

#[laravel::test]
async fn budgets_include_actual_only_rows_reversals_and_cross_year_exports(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    // The movements below have happened: a later one would be forecast.
    app.travel_to("2028-02-01T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let bank = account(firm.id, &admin, "Orçamento reversões").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let expense = category(firm.id, "software").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let (revenue_dec, expense_dec) = seed_december_2027(&firm, &admin, bank, revenue, expense).await?;
    let personal_dec = seed_personal_and_realized(&firm, &admin, bank, revenue, personal).await?;
    let created_by = member_id(firm.id, admin.id).await?;
    reverse_december_2027(&firm, &admin, created_by, [revenue_dec, expense_dec, personal_dec]).await?;
    finance_books::save_budget(
        firm.id,
        2027,
        &[(revenue, 12, 200), (expense, 12, 0)],
        created_by,
        admin.id,
    )
    .await?;
    assert_cash_budget_2027(firm.id, revenue, expense).await?;
    assert_reversed_cash_2028(firm.id, revenue, expense).await?;
    assert_accrual_budget_after_switch(firm.id, revenue, expense).await?;
    assert_budget_csv_export(firm.id, admin.id).await
}

async fn seed_personal_and_realized(
    firm: &Firm,
    admin: &User,
    bank: i64,
    revenue: i64,
    personal: i64,
) -> laravel::Result<i64> {
    let personal_dec = plain_entry(
        firm,
        admin,
        bank,
        personal,
        "saida",
        "2027-12-22",
        "2027-12-01",
        90,
        "Pessoal",
    )
    .await?;
    plain_entry(
        firm,
        admin,
        bank,
        revenue,
        "entrada",
        "2027-03-12",
        "2027-03-01",
        400,
        "Só realizado",
    )
    .await?;
    Ok(personal_dec)
}

async fn assert_budget_csv_export(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    let csv = finance_books::accountant_csv(firm_id, admin_id, "budget_actual", "2027-12", "2028-01").await?;
    assert!(
        csv.lines()
            .any(|line| line.starts_with("2028,") && line.contains(",1,0,-300,-300,"))
    );
    Ok(())
}

async fn seed_december_2027(
    firm: &Firm,
    admin: &User,
    bank: i64,
    revenue: i64,
    expense: i64,
) -> laravel::Result<(i64, i64)> {
    let revenue_dec = plain_entry(
        firm,
        admin,
        bank,
        revenue,
        "entrada",
        "2027-12-20",
        "2027-12-01",
        300,
        "Receita",
    )
    .await?;
    let expense_dec = plain_entry(
        firm,
        admin,
        bank,
        expense,
        "saida",
        "2027-12-21",
        "2027-12-01",
        200,
        "Despesa",
    )
    .await?;
    Ok((revenue_dec, expense_dec))
}

async fn reverse_december_2027(firm: &Firm, admin: &User, created_by: i64, ids: [i64; 3]) -> laravel::Result<()> {
    let [revenue_dec, expense_dec, personal_dec] = ids;
    finance::reverse_entry(
        firm.id,
        revenue_dec,
        "Estorno da receita",
        created_by,
        admin.id,
        "2028-01-02",
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        expense_dec,
        "Estorno da despesa",
        created_by,
        admin.id,
        "2028-01-03",
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        personal_dec,
        "Estorno pessoal",
        created_by,
        admin.id,
        "2028-01-04",
    )
    .await?;
    Ok(())
}

async fn assert_cash_budget_2027(firm_id: i64, revenue: i64, expense: i64) -> laravel::Result<()> {
    let cash_2027 = finance_books::budget_lines(firm_id, 2027).await?;
    let dec_revenue = cash_2027
        .iter()
        .find(|line| line.category_id == revenue && line.month == 12)
        .unwrap();
    assert_eq!(dec_revenue.actual_cents, "300");
    assert_eq!(dec_revenue.variance_cents, "100");
    assert_eq!(dec_revenue.variance_bps.as_deref(), Some("5000"));
    let dec_expense = cash_2027
        .iter()
        .find(|line| line.category_id == expense && line.month == 12)
        .unwrap();
    assert_eq!(dec_expense.actual_cents, "200");
    assert_eq!(dec_expense.variance_bps, None);
    let march_only = cash_2027
        .iter()
        .find(|line| line.category_id == revenue && line.month == 3)
        .unwrap();
    assert_eq!(march_only.id, 0);
    assert_eq!(march_only.planned_cents, "0");
    assert_eq!(march_only.actual_cents, "400");
    Ok(())
}

async fn assert_reversed_cash_2028(firm_id: i64, revenue: i64, expense: i64) -> laravel::Result<()> {
    let cash_2028 = finance_books::budget_lines(firm_id, 2028).await?;
    assert_eq!(actual_of(&cash_2028, revenue, 1), "-300");
    assert_eq!(actual_of(&cash_2028, expense, 1), "-200");
    assert_eq!(
        finance_books::personal_expenses(firm_id, 2027)
            .await?
            .parse::<i64>()
            .unwrap()
            + finance_books::personal_expenses(firm_id, 2028)
                .await?
                .parse::<i64>()
                .unwrap(),
        0
    );
    Ok(())
}

async fn assert_accrual_budget_after_switch(firm_id: i64, revenue: i64, expense: i64) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='simples_nacional',revenue_recognition='competencia' WHERE id={firm_id}")
        .update()
        .await?;
    let accrual = finance_books::budget_lines(firm_id, 2027).await?;
    assert_eq!(actual_of(&accrual, revenue, 12), "300");
    assert_eq!(actual_of(&accrual, expense, 12), "200");
    let accrual_2028 = finance_books::budget_lines(firm_id, 2028).await?;
    assert_eq!(actual_of(&accrual_2028, revenue, 1), "-300");
    assert_eq!(actual_of(&accrual_2028, expense, 1), "-200");
    assert_personal_and_restore_cash(firm_id).await
}

async fn assert_personal_and_restore_cash(firm_id: i64) -> laravel::Result<()> {
    assert_eq!(finance_books::personal_expenses(firm_id, 2027).await?, "90");
    assert_eq!(finance_books::personal_expenses(firm_id, 2028).await?, "-90");
    query!("UPDATE firms SET revenue_recognition='caixa' WHERE id={firm_id}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn budget_actual_follows_recognition_and_excludes_personal_transfers_and_third_party_passives(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    // The movements below have happened: a later one would be forecast.
    app.travel_to("2028-02-01T15:00:00Z".parse::<Timestamp>()?);
    let bank = account(firm.id, &admin, "Books test").await?;
    let second_bank = account(firm.id, &admin, "Books transfer").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let third_party = category(firm.id, "valores_terceiros").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let practice_expense = category(firm.id, "software").await?;
    let transfer_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND nature='transferencia'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let revenue_entry = plain_entry(
        &firm,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-02-15",
        "2027-01-01",
        10_000,
        "Receita",
    )
    .await?;
    seed_third_party_and_transfer(&firm, &admin, bank, second_bank, third_party).await?;
    seed_autonomo_expenses(&firm, &admin, bank, practice_expense, personal).await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='simples_nacional',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let excluded = [transfer_category, third_party, personal];
    save_recognition_budget(&firm, &admin, revenue, practice_expense, &excluded).await?;
    assert_cash_recognition(firm.id, revenue, practice_expense, &excluded).await?;
    query!("UPDATE firms SET revenue_recognition='competencia' WHERE id={firm.id}")
        .update()
        .await?;
    assert_accrual_recognition(firm.id, revenue, practice_expense, &excluded).await?;
    assert!(revenue_entry > 0);
    Ok(())
}

async fn seed_third_party_and_transfer(
    firm: &Firm,
    admin: &User,
    bank: i64,
    second_bank: i64,
    third_party: i64,
) -> laravel::Result<()> {
    let created_by = member_id(firm.id, admin.id).await?;
    let passivo_description = laravel::crypt::encrypt_string("Passivo")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{bank},{third_party},5000,'entrada','2027-02-15','2027-01-01',{passivo_description},{created_by})")
        .insert().await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: bank,
            to_account: second_bank,
            amount_cents: 3_000,
            occurred_on: "2027-02-15",
            competence_month: "2027-01-01",
            description: "Transferência",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn seed_autonomo_expenses(
    firm: &Firm,
    admin: &User,
    bank: i64,
    practice_expense: i64,
    personal: i64,
) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    plain_entry(
        firm,
        admin,
        bank,
        practice_expense,
        "saida",
        "2027-02-15",
        "2027-01-01",
        8_000,
        "Despesa profissional",
    )
    .await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    plain_entry(
        firm,
        admin,
        bank,
        personal,
        "saida",
        "2027-02-15",
        "2027-01-01",
        7_000,
        "Pessoal",
    )
    .await?;
    Ok(())
}

async fn save_recognition_budget(
    firm: &Firm,
    admin: &User,
    revenue: i64,
    practice_expense: i64,
    excluded: &[i64; 3],
) -> laravel::Result<()> {
    let budget_id = finance_books::save_budget(
        firm.id,
        2027,
        &[
            (revenue, 1, 0),
            (revenue, 2, 0),
            (practice_expense, 1, 0),
            (practice_expense, 2, 0),
        ],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    for excluded_category in *excluded {
        query!("INSERT INTO finance_budget_lines(firm_id,budget_id,category_id,month,planned_cents) VALUES ({firm.id},{budget_id},{excluded_category},1,0)")
            .insert().await?;
    }
    Ok(())
}

fn actual_of(lines: &[finance_books::BudgetLine], category_id: i64, month: i16) -> &str {
    &lines
        .iter()
        .find(|line| line.category_id == category_id && line.month == month)
        .unwrap()
        .actual_cents
}

async fn assert_cash_recognition(
    firm_id: i64,
    revenue: i64,
    practice_expense: i64,
    excluded: &[i64; 3],
) -> laravel::Result<()> {
    let cash = finance_books::budget_lines(firm_id, 2027).await?;
    assert_eq!(actual_of(&cash, revenue, 1), "0");
    assert_eq!(actual_of(&cash, revenue, 2), "10000");
    assert_eq!(actual_of(&cash, practice_expense, 2), "8000");
    assert!(
        cash.iter()
            .filter(|row| excluded.contains(&row.category_id))
            .all(|row| row.actual_cents == "0")
    );
    Ok(())
}

async fn assert_accrual_recognition(
    firm_id: i64,
    revenue: i64,
    practice_expense: i64,
    excluded: &[i64; 3],
) -> laravel::Result<()> {
    let accrual = finance_books::budget_lines(firm_id, 2027).await?;
    assert_eq!(actual_of(&accrual, revenue, 1), "10000");
    assert_eq!(actual_of(&accrual, practice_expense, 1), "8000");
    assert_eq!(actual_of(&accrual, revenue, 2), "0");
    assert!(
        accrual
            .iter()
            .filter(|row| excluded.contains(&row.category_id))
            .all(|row| row.actual_cents == "0")
    );
    Ok(())
}
