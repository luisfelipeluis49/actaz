use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, import, one_line_statement, setup};

#[laravel::test]
async fn concurrent_double_confirm_has_exactly_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta concorrente", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let one = entry(
        firm.id,
        account_id,
        category_id,
        123_456,
        "entrada",
        "2027-04-03",
        "Concorrente 1",
        member,
        admin.id,
    )
    .await?;
    let two = entry(
        firm.id,
        account_id,
        category_id,
        123_456,
        "entrada",
        "2027-04-03",
        "Concorrente 2",
        member,
        admin.id,
    )
    .await?;
    let first = Box::pin(reconciliation::confirm_match(firm.id, line_id, one, member, admin.id));
    let second = Box::pin(reconciliation::confirm_match(firm.id, line_id, two, member, admin.id));
    let (first, second) = tokio::join!(first, second);
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    Ok(())
}

#[laravel::test]
async fn concurrent_lines_cannot_match_the_same_entry(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta entry lock", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let first_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("same-entry-a", 123_456),
        member,
        admin.id,
    )
    .await?;
    let second_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("same-entry-b", 123_456),
        member,
        admin.id,
    )
    .await?;
    let first_line = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let second_line = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Unique entry",
        member,
        admin.id,
    )
    .await?;
    let first = Box::pin(reconciliation::confirm_match(
        firm.id, first_line, entry_id, member, admin.id,
    ));
    let second = Box::pin(reconciliation::confirm_match(
        firm.id,
        second_line,
        entry_id,
        member,
        admin.id,
    ));
    let (first, second) = tokio::join!(first, second);
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND entry_id = {entry_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    Ok(())
}

#[laravel::test]
async fn concurrent_reversal_and_confirmation_have_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta reversal race", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("reversal-race", 123_456),
        member,
        admin.id,
    )
    .await?;
    let line_id =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Reversal race",
        member,
        admin.id,
    )
    .await?;
    let confirm = Box::pin(reconciliation::confirm_match(
        firm.id, line_id, entry_id, member, admin.id,
    ));
    let reverse = Box::pin(finance::reverse_entry(
        firm.id,
        entry_id,
        "Concorrência",
        member,
        admin.id,
        "2027-04-05",
    ));
    let (confirm, reverse) = tokio::join!(confirm, reverse);
    assert_eq!(usize::from(confirm.is_ok()) + usize::from(reverse.is_ok()), 1);
    let active = query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND entry_id = {entry_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap();
    let reversed = query!(
        "SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = {firm.id} AND reverses_entry_id = {entry_id})"
    )
    .scalar::<bool>()
    .await?
    .unwrap();
    assert_ne!(active == 1, reversed, "entry must be matched or reversed, never both");
    Ok(())
}
