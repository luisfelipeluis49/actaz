use crate::common::finance::category_id;
use app::services::{case_expenses, finance};
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{account, add_receipt, expense, setup};

#[laravel::test]
async fn opponent_reimbursement_uses_income_for_advance_and_liability_for_client_money(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let expense_category = category_id(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    for (funding, expected_category) in [
        ("adiantada_escritorio_pendente", "reembolso_despesas"),
        ("paga_pelo_cliente", "valores_terceiros"),
        ("adiantada_escritorio_ja_reembolsada", "valores_terceiros"),
    ] {
        let expense_id = expense(firm.id, &admin, legal_case.id, expense_category, funding, false).await?;
        let entry_id = case_expenses::opponent_reimbursement(
            firm.id,
            expense_id,
            account_id,
            12_345,
            "2027-05-01",
            admin_member,
            admin.id,
        )
        .await?;
        let row = query!("SELECT e.direction,c.code,c.nature,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={entry_id}")
            .select_one_as::<(String,String,String,i64)>().await?.unwrap();
        assert_eq!(row.0, "entrada");
        assert_eq!(row.1, expected_category);
        assert_eq!(row.3, 12_345);
        assert_eq!(
            row.2,
            if expected_category == "valores_terceiros" {
                "passivo_terceiros"
            } else {
                "receita"
            }
        );
        assert_eq!(
            query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.opponent_reimbursed' AND subject_id={expense_id}")
                .scalar::<serde_json::Value>()
                .await?,
            Some(json!({"kind":"opponent_reimbursement","entry_id":entry_id}))
        );
    }
    Ok(())
}

#[laravel::test]
async fn opponent_receipt_settles_open_client_title_once_without_double_charge(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let entry_id = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        12_345,
        "2027-05-01",
        admin_member,
        admin.id,
    )
    .await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.opponent_reimbursed' AND subject_id={expense_id}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}))
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND entry_id={entry_id}").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id IS NULL AND id={entry_id}").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(12_345));
    Ok(())
}

#[laravel::test]
async fn partial_opposing_reimbursement_is_subtracted_from_later_client_title(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let account_id = account(firm.id, &admin).await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        3_000,
        "2027-04-28",
        admin_member,
        admin.id,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let unbilled = case_expenses::list_unbilled_reimbursable(firm.id, legal_case.contact_id.unwrap()).await?;
    assert_eq!(unbilled.len(), 1);
    assert_eq!(unbilled[0].amount_cents, "9345");
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(9_345)
    );
    Ok(())
}

#[laravel::test]
async fn cancelled_reimbursement_title_reopens_expenses_for_rebilling(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, expense_id).await?;
    let first_title =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    finance::cancel_title(firm.id, first_title, "Solicitação cancelada", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("registrada")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_pendente")
    );
    assert_eq!(query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={first_title}").scalar::<bool>().await?, Some(false));
    let second_title =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-20", admin_member, admin.id).await?;
    assert_ne!(first_title, second_title);
    assert_eq!(query!("SELECT count(*) FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND active").scalar::<i64>().await?, Some(1));
    Ok(())
}
