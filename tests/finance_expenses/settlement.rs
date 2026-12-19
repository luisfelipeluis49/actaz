use crate::common::members::member;
use app::models::User;
use app::services::{case_expenses, finance};
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{
    account, add_receipt, custas_expense, expense_funding_state, expense_status, pending_reimbursement,
    principal_settled, settle, settlement_id, setup, title_status,
};

#[laravel::test]
async fn undoing_quitado_reopens_expense_for_partial_and_open_titles(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let (expense_id, title_id) = pending_reimbursement(firm.id, &admin, legal_case.id, 10_000, "2027-05-10").await?;
    let account_id = account(firm.id, &admin).await?;
    let actor = [admin_member, admin.id];
    let first_entry = settle(firm.id, title_id, account_id, actor, 6000, "2027-05-10").await?;
    let first_settlement = settlement_id(firm.id, first_entry).await?;
    let second_entry = settle(firm.id, title_id, account_id, actor, 4000, "2027-05-11").await?;
    let second_settlement = settlement_id(firm.id, second_entry).await?;
    assert_eq!(
        expense_status(firm.id, expense_id).await?.as_deref(),
        Some("reembolsada")
    );
    finance::undo_title_settlement(firm.id, second_settlement, admin_member, admin.id, "2027-05-12").await?;
    assert_eq!(title_status(firm.id, title_id).await?.as_deref(), Some("parcial"));
    assert_eq!(
        expense_status(firm.id, expense_id).await?.as_deref(),
        Some("em_reembolso")
    );
    assert_eq!(
        expense_funding_state(firm.id, expense_id).await?.as_deref(),
        Some("adiantada_escritorio_pendente")
    );
    finance::undo_title_settlement(firm.id, first_settlement, admin_member, admin.id, "2027-05-13").await?;
    assert_eq!(title_status(firm.id, title_id).await?.as_deref(), Some("aberto"));
    assert_eq!(
        expense_status(firm.id, expense_id).await?.as_deref(),
        Some("em_reembolso")
    );
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_splits_unpaid_expense_share_from_client_liability(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let (expense_id, title_id) = pending_reimbursement(firm.id, &admin, legal_case.id, 10_000, "2027-05-10").await?;
    let account_id = account(firm.id, &admin).await?;
    let actor = [admin_member, admin.id];
    settle(firm.id, title_id, account_id, actor, 6000, "2027-05-10").await?;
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
    assert_opposing_receipt_split(firm.id, expense_id, firm_entry_id).await?;
    assert_eq!(principal_settled(firm.id, title_id).await?, Some(10000));
    assert_eq!(title_status(firm.id, title_id).await?.as_deref(), Some("quitado"));
    assert_client_paid_expense_goes_to_liability(firm.id, &admin, legal_case.id, account_id).await?;
    Ok(())
}

async fn assert_opposing_receipt_split(firm_id: i64, expense_id: i64, firm_entry_id: i64) -> laravel::Result<()> {
    let split = query!("SELECT amount_cents,firm_cents,client_cents,firm_entry_id,client_entry_id FROM case_expense_opponent_reimbursements WHERE firm_id={firm_id} AND expense_id={expense_id}")
        .select_one_as::<(i64,i64,i64,i64,Option<i64>)>().await?.unwrap();
    assert_eq!((split.0, split.1, split.2), (7000, 4000, 3000));
    assert_eq!(Some(split.3), Some(firm_entry_id));
    assert!(split.4.is_some());
    assert_eq!(query!("SELECT c.code,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND e.id={firm_entry_id}")
        .select_one_as::<(String,i64)>().await?,Some(("reembolso_despesas".to_owned(),4000)));
    let liability_entry = split.4.unwrap();
    assert_eq!(query!("SELECT c.code,c.nature,e.amount_cents FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id WHERE e.firm_id={firm_id} AND e.id={liability_entry}")
        .select_one_as::<(String,String,i64)>().await?,Some(("valores_terceiros".to_owned(),"passivo_terceiros".to_owned(),3000)));
    Ok(())
}

async fn assert_client_paid_expense_goes_to_liability(
    firm_id: i64,
    admin: &User,
    case_id: i64,
    account_id: i64,
) -> laravel::Result<()> {
    let admin_member = member(firm_id, admin.id).await?;
    let (fully_client_paid, client_title) =
        pending_reimbursement(firm_id, admin, case_id, 10_000, "2027-05-20").await?;
    settle(
        firm_id,
        client_title,
        account_id,
        [admin_member, admin.id],
        10000,
        "2027-05-20",
    )
    .await?;
    case_expenses::opponent_reimbursement(
        firm_id,
        fully_client_paid,
        account_id,
        7000,
        "2027-05-21",
        admin_member,
        admin.id,
    )
    .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm_id} AND expense_id={fully_client_paid}")
        .select_one_as::<(i64,i64)>().await?,Some((0,7000)));
    Ok(())
}

#[laravel::test]
async fn shared_title_settlements_allocate_oldest_expense_first(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let (oldest, newer, title_id) = shared_title_of_two_expenses(firm.id, &admin, legal_case.id).await?;
    let account_id = account(firm.id, &admin).await?;
    let opponent_entry =
        case_expenses::opponent_reimbursement(firm.id, newer, account_id, 3_000, "2027-05-10", admin_member, admin.id)
            .await?;
    let opponent_settlement = settlement_id(firm.id, opponent_entry).await?;
    assert_eq!(
        query!("SELECT expense_id,amount_cents,source FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND settlement_id={opponent_settlement}")
            .select_one_as::<(i64,i64,String)>().await?,
        Some((newer, 3_000, "opposing_party".to_owned())),
    );
    settle(
        firm.id,
        title_id,
        account_id,
        [admin_member, admin.id],
        15000,
        "2027-05-10",
    )
    .await?;
    let allocations = query!("SELECT expense_id,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} GROUP BY expense_id ORDER BY expense_id")
        .select_as::<(i64,i64)>().await?;
    assert_eq!(allocations, vec![(oldest, 10000), (newer, 8000)]);
    case_expenses::opponent_reimbursement(firm.id, newer, account_id, 7000, "2027-05-11", admin_member, admin.id)
        .await?;
    assert_eq!(query!("SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE firm_id={firm.id} AND expense_id={newer} ORDER BY id DESC LIMIT 1")
        .select_one_as::<(i64,i64)>().await?,Some((2000,5000)));
    assert_eq!(principal_settled(firm.id, title_id).await?, Some(20000));
    Ok(())
}

/// Two receipted 100,00 expenses (oldest first) billed together; returns `(oldest, newer, title)`.
async fn shared_title_of_two_expenses(firm_id: i64, admin: &User, case_id: i64) -> laravel::Result<(i64, i64, i64)> {
    let admin_member = member(firm_id, admin.id).await?;
    let oldest = custas_expense(firm_id, admin, case_id, "adiantada_escritorio_pendente", true).await?;
    let newer = custas_expense(firm_id, admin, case_id, "adiantada_escritorio_pendente", true).await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-01' WHERE firm_id={firm_id} AND id={oldest}"
    )
    .update()
    .await?;
    query!(
        "UPDATE case_expenses SET amount_cents=10000,incurred_on='2027-04-02' WHERE firm_id={firm_id} AND id={newer}"
    )
    .update()
    .await?;
    add_receipt(firm_id, oldest).await?;
    add_receipt(firm_id, newer).await?;
    let title_id =
        case_expenses::request_reimbursement(firm_id, &[newer, oldest], "2027-05-10", admin_member, admin.id).await?;
    Ok((oldest, newer, title_id))
}

#[laravel::test]
async fn client_and_opposing_settlements_on_one_title_commit_without_deadlock(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let (expense_id, title_id) = pending_reimbursement(firm.id, &admin, legal_case.id, 10_000, "2027-05-10").await?;
    let client_settlement = settle(
        firm.id,
        title_id,
        account_id,
        [admin_member, admin.id],
        4_000,
        "2027-05-11",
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
    assert_eq!(principal_settled(firm.id, title_id).await?, Some(8_000));
    assert_eq!(
        query!("SELECT source,sum(amount_cents)::bigint FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND title_id={title_id} GROUP BY source ORDER BY source")
            .select_as::<(String,i64)>().await?,
        vec![("client".to_owned(), 4_000), ("opposing_party".to_owned(), 4_000)],
    );
    Ok(())
}
