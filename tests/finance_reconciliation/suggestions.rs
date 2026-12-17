use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, import, one_line_statement, setup};

#[laravel::test]
async fn suggestions_require_same_account_direction_amount_and_three_days(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de sugestões", 0).await?;
    let other_account = account(firm.id, "Outra conta", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} AND amount_cents = 123456")
        .scalar::<i64>().await?.unwrap();
    let fee = category_id(firm.id, "honorarios_contratuais").await?;
    let good = entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "entrada",
        "2027-04-05",
        "Candidato",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "entrada",
        "2027-04-07",
        "Fora da janela",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "saida",
        "2027-04-03",
        "Direção diferente",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        other_account,
        fee,
        123_456,
        "entrada",
        "2027-04-03",
        "Conta diferente",
        member,
        admin.id,
    )
    .await?;
    let rows = reconciliation::statement_lines(firm.id, account_id, "pendente").await?;
    let selected = rows.iter().find(|line| line.id == line_id).unwrap();
    assert_eq!(selected.suggestions.len(), 1);
    assert_eq!(selected.suggestions[0].entry_id, good);
    assert_eq!(selected.suggestions[0].date_distance, 2);
    Ok(())
}

#[laravel::test]
async fn suggestions_exclude_wrong_amount_matched_and_reversal_entries(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta exclusões", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let first = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("exclusion-a", 123_456),
        member,
        admin.id,
    )
    .await?;
    let second = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("exclusion-b", 123_456),
        member,
        admin.id,
    )
    .await?;
    let first_line =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let second_line =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let good = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Already matched",
        member,
        admin.id,
    )
    .await?;
    let reversed = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Reversed original",
        member,
        admin.id,
    )
    .await?;
    finance::reverse_entry(firm.id, reversed, "Correção", member, admin.id, "2027-04-05").await?;
    entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_455,
        "entrada",
        "2027-04-04",
        "Wrong amount",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, first_line, good, member, admin.id).await?;
    let pending =
        reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 1).await?;
    let second = pending.lines.iter().find(|line| line.id == second_line).unwrap();
    assert!(second.suggestions.is_empty());
    Ok(())
}
