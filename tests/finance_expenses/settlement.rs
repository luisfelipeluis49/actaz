use crate::common::finance::category_id;
use app::services::{case_expenses, finance};
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, add_receipt, expense, setup};

#[laravel::test]
async fn undoing_quitado_reopens_expense_for_partial_and_open_titles(_: Application) -> laravel::Result<()> {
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
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let first_entry = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 6000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let first_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={first_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let second_entry = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 4000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-11",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let second_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={second_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("reembolsada")
    );
    finance::undo_title_settlement(firm.id, second_settlement, admin_member, admin.id, "2027-05-12").await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("parcial")
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_pendente")
    );
    finance::undo_title_settlement(firm.id, first_settlement, admin_member, admin.id, "2027-05-13").await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_splits_unpaid_expense_share_from_client_liability(_: Application) -> laravel::Result<()> {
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
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 6000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let firm_entry_id = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        7000,
        "2027-05-11",
        admin_member,
        admin.id,
    )
    .await?;
    let split = query!("SELECT amount_cents,firm_cents,client_cents,firm_entry_id,client_entry_id FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={expense_id}")
        .select_one_as::<(i64,i64,i64,i64,Option<i64>)>().await?.unwrap();
    assert_eq!((split.0, split.1, split.2), (7000, 4000, 3000));
    assert_eq!(Some(split.3), Some(firm_entry_id));
    assert!(split.4.is_some());
    assert_eq!(query!("SELECT c.code,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={firm_entry_id}")
        .select_one_as::<(String,i64)>().await?,Some(("reembolso_despesas".to_owned(),4000)));
    let liability_entry = split.4.unwrap();
    assert_eq!(query!("SELECT c.code,c.nature,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm.id} AND e.id={liability_entry}")
        .select_one_as::<(String,String,i64)>().await?,Some(("valores_terceiros".to_owned(),"passivo_terceiros".to_owned(),3000)));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(10000));
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    let fully_client_paid = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={fully_client_paid}")
        .update()
        .await?;
    add_receipt(firm.id, fully_client_paid).await?;
    let client_title =
        case_expenses::request_reimbursement(firm.id, &[fully_client_paid], "2027-05-20", admin_member, admin.id)
            .await?;
    finance::settle_title(
        firm.id,
        client_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-20",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        fully_client_paid,
        account_id,
        7000,
        "2027-05-21",
        admin_member,
        admin.id,
    )
    .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={fully_client_paid}")
        .select_one_as::<(i64,i64)>().await?,Some((0,7000)));
    Ok(())
}

#[laravel::test]
async fn shared_title_settlements_allocate_oldest_expense_first(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let oldest = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let newer = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-01' WHERE firm_id={firm.id} AND id={oldest}"
    )
    .update()
    .await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-02' WHERE firm_id={firm.id} AND id={newer}"
    )
    .update()
    .await?;
    add_receipt(firm.id, oldest).await?;
    add_receipt(firm.id, newer).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[newer, oldest], "2027-05-10", admin_member, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let opponent_entry =
        case_expenses::opponent_reimbursement(firm.id, newer, account_id, 3_000, "2027-05-10", admin_member, admin.id)
            .await?;
    let opponent_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={opponent_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT expense_id,amount_cents,source FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND settlement_id={opponent_settlement}")
            .select_one_as::<(i64,i64,String)>().await?,
        Some((newer, 3_000, "opposing_party".to_owned())),
    );
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 15000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let allocations = query!("SELECT expense_id,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} GROUP BY expense_id ORDER BY expense_id")
        .select_as::<(i64,i64)>().await?;
    assert_eq!(allocations, vec![(oldest, 10000), (newer, 8000)]);
    case_expenses::opponent_reimbursement(firm.id, newer, account_id, 7000, "2027-05-11", admin_member, admin.id)
        .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={newer} ORDER BY id DESC LIMIT 1")
        .select_one_as::<(i64,i64)>().await?,Some((2000,5000)));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(20000));
    Ok(())
}

#[laravel::test]
async fn client_and_opposing_settlements_on_one_title_commit_without_deadlock(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    query!("UPDATE case_expenses SET amount_cents=10000 WHERE firm_id={firm.id} AND id={expense_id}")
        .update()
        .await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    let client_settlement = finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 4_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-11",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    );
    let opposing_settlement = case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        4_000,
        "2027-05-11",
        admin_member,
        admin.id,
    );
    let (client_result, opposing_result) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(client_settlement, opposing_settlement)
    })
    .await
    .expect("client and opposing settlements must not deadlock");
    assert!(client_result.is_ok(), "client settlement failed: {client_result:?}");
    assert!(
        opposing_result.is_ok(),
        "opposing settlement failed: {opposing_result:?}"
    );
    assert_eq!(
        query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL")
            .scalar::<i64>().await?, Some(8_000),
    );
    assert_eq!(
        query!("SELECT source,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND title_id={title_id} GROUP BY source ORDER BY source")
            .select_as::<(String,i64)>().await?,
        vec![("client".to_owned(), 4_000), ("opposing_party".to_owned(), 4_000)],
    );
    Ok(())
}
