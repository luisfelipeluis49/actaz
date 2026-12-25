use crate::common::finance::category;
use crate::common::members::member;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, import, imported_line, setup};

/// Entries that differ from the line by date window, direction or account, so none may be suggested.
async fn fee_entry(
    firm_id: i64,
    account_id: i64,
    (member, admin_id): (i64, i64),
    amount_cents: i64,
    date: &str,
    description: &str,
) -> laravel::Result<i64> {
    let fee = category(firm_id, "honorarios_contratuais").await?;
    entry(
        firm_id,
        account_id,
        fee,
        amount_cents,
        "entrada",
        date,
        description,
        member,
        admin_id,
    )
    .await
}

async fn seed_non_matching_entries(
    firm_id: i64,
    (account_id, other_account): (i64, i64),
    (fee, cost): (i64, i64),
    (member, admin_id): (i64, i64),
) -> laravel::Result<()> {
    for (account, category_id, direction, date, description) in [
        (account_id, fee, "entrada", "2027-04-07", "Fora da janela"),
        (account_id, cost, "saida", "2027-04-03", "Direção diferente"),
        (other_account, fee, "entrada", "2027-04-03", "Conta diferente"),
    ] {
        entry(
            firm_id,
            account,
            category_id,
            123_456,
            direction,
            date,
            description,
            member,
            admin_id,
        )
        .await?;
    }
    Ok(())
}

#[laravel::test]
async fn suggestions_require_same_account_direction_amount_and_three_days(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de sugestões", 0).await?;
    let other_account = account(firm.id, "Outra conta", 0).await?;
    let member = member(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} AND amount_cents = 123456")
        .scalar::<i64>().await?.unwrap();
    let fee = category(firm.id, "honorarios_contratuais").await?;
    let good = fee_entry(
        firm.id,
        account_id,
        (member, admin.id),
        123_456,
        "2027-04-05",
        "Candidato",
    )
    .await?;
    let cost = category(firm.id, "software").await?;
    seed_non_matching_entries(firm.id, (account_id, other_account), (fee, cost), (member, admin.id)).await?;
    let rows = reconciliation::statement_lines(firm.id, account_id, "pendente").await?;
    let selected = rows.iter().find(|line| line.id == line_id).unwrap();
    assert_eq!(selected.suggestions.len(), 1);
    assert_eq!(selected.suggestions[0].entry_id, good);
    assert_eq!(selected.suggestions[0].date_distance, 2);
    Ok(())
}

/// Returns the entry that gets matched; the others are reversed or have the wrong amount.
async fn seed_excluded_entries(firm_id: i64, account_id: i64, who: (i64, i64)) -> laravel::Result<i64> {
    let (member, admin_id) = who;
    let good = fee_entry(firm_id, account_id, who, 123_456, "2027-04-04", "Already matched").await?;
    let reversed = fee_entry(firm_id, account_id, who, 123_456, "2027-04-04", "Reversed original").await?;
    finance::reverse_entry(firm_id, reversed, "Correção", member, admin_id, "2027-04-05").await?;
    fee_entry(firm_id, account_id, who, 123_455, "2027-04-04", "Wrong amount").await?;
    Ok(good)
}

#[laravel::test]
async fn suggestions_exclude_wrong_amount_matched_and_reversal_entries(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta exclusões", 0).await?;
    let member = member(firm.id, admin.id).await?;
    let who = (member, admin.id);
    let first_line = imported_line(firm.id, account_id, who, ("exclusion-a", 123_456)).await?;
    let second_line = imported_line(firm.id, account_id, who, ("exclusion-b", 123_456)).await?;
    let good = seed_excluded_entries(firm.id, account_id, who).await?;
    reconciliation::confirm_match(firm.id, first_line, good, member, admin.id).await?;
    let pending =
        reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 1).await?;
    let second = pending.lines.iter().find(|line| line.id == second_line).unwrap();
    assert!(second.suggestions.is_empty());
    Ok(())
}
