use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::services::bank_reconciliation as reconciliation;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, setup};

#[laravel::test]
async fn summary_uses_period_end_balance_and_status_counts(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta resumo", 10_000).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let parsed = reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-03".to_owned(),
        period_to: "2027-04-05".to_owned(),
        closing_balance_cents: Some(12_000),
        closing_balance_date: Some("2027-04-04".to_owned()),
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines: vec![
            reconciliation::StatementLine {
                posted_on: "2027-04-03".to_owned(),
                amount_cents: 2_000,
                bank_txn_id: "sum-1".to_owned(),
                memo: "entrada conciliada".to_owned(),
            },
            reconciliation::StatementLine {
                posted_on: "2027-04-04".to_owned(),
                amount_cents: 3_000,
                bank_txn_id: "sum-2".to_owned(),
                memo: "pendente".to_owned(),
            },
            reconciliation::StatementLine {
                posted_on: "2027-04-05".to_owned(),
                amount_cents: -2_000,
                bank_txn_id: "sum-3".to_owned(),
                memo: "ignorada".to_owned(),
            },
        ],
    };
    let imported = reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id).await?;
    let lines = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id")
        .select_as::<(i64, i64)>().await?;
    let fee = category_id(firm.id, "honorarios_contratuais").await?;
    let matched_entry = entry(
        firm.id,
        account_id,
        fee,
        2_000,
        "entrada",
        "2027-04-03",
        "Matched",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        500,
        "entrada",
        "2027-04-05",
        "Unmatched",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, lines[0].0, matched_entry, member, admin.id).await?;
    reconciliation::ignore_line(firm.id, lines[2].0, "Ignorada", true, admin.id).await?;
    let summary = reconciliation::summary(firm.id, account_id, "2027-04", "2027-04").await?;
    assert_eq!(summary.ledger_balance_cents, "12500");
    assert_eq!(summary.statement_balance_cents.as_deref(), Some("12000"));
    assert_eq!(summary.statement_balance_date.as_deref(), Some("2027-04-04"));
    assert_eq!(summary.statement_ledger_balance_cents.as_deref(), Some("12000"));
    assert_eq!(summary.difference_cents.as_deref(), Some("0"));
    assert_eq!(
        (summary.pending_count, summary.reconciled_count, summary.ignored_count),
        (1, 1, 1)
    );
    assert_eq!(summary.unmatched_entry_count, 1);
    let may = reconciliation::summary(firm.id, account_id, "2027-05", "2027-05").await?;
    assert_eq!(may.statement_balance_cents, None);
    assert_eq!(may.statement_ledger_balance_cents, None);
    assert_eq!(may.difference_cents, None);
    Ok(())
}

#[laravel::test]
async fn status_lists_filter_the_selected_period_and_paginate_without_truncating(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta páginas", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let mut lines = (0..101)
        .map(|index| reconciliation::StatementLine {
            posted_on: "2027-04-04".to_owned(),
            amount_cents: 100 + index,
            bank_txn_id: format!("page-{index}"),
            memo: "linha".to_owned(),
        })
        .collect::<Vec<_>>();
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-04-04".to_owned(),
        amount_cents: 500,
        bank_txn_id: "page-matched".to_owned(),
        memo: "conciliar".to_owned(),
    });
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-04-04".to_owned(),
        amount_cents: -100,
        bank_txn_id: "page-ignored".to_owned(),
        memo: "ignorar".to_owned(),
    });
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-05-04".to_owned(),
        amount_cents: -500,
        bank_txn_id: "may-ignored".to_owned(),
        memo: "maio".to_owned(),
    });
    reconciliation::import_statement(
        firm.id,
        account_id,
        reconciliation::ParsedStatement {
            file_kind: "csv",
            period_from: "2027-04-04".to_owned(),
            period_to: "2027-05-04".to_owned(),
            closing_balance_cents: None,
            closing_balance_date: None,
            currency: "BRL".to_owned(),
            bank_account_id: None,
            lines,
        },
        member,
        admin.id,
    )
    .await?;
    let april = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} AND posted_on = '2027-04-04' ORDER BY amount_cents")
        .select_as::<(i64, i64)>().await?;
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let matched_entry = entry(
        firm.id,
        account_id,
        category_id,
        500,
        "entrada",
        "2027-04-04",
        "Página matched",
        member,
        admin.id,
    )
    .await?;
    let matched_line = april.iter().find(|(_, amount)| *amount == 500).unwrap().0;
    reconciliation::confirm_match(firm.id, matched_line, matched_entry, member, admin.id).await?;
    reconciliation::ignore_line(
        firm.id,
        april.iter().find(|(_, amount)| *amount == -100).unwrap().0,
        "Teste de período",
        true,
        admin.id,
    )
    .await?;
    let may_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} AND posted_on = '2027-05-04'").scalar::<i64>().await?.unwrap();
    reconciliation::ignore_line(firm.id, may_line, "Fora do período", true, admin.id).await?;
    let p1 = reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 1).await?;
    let p2 = reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 2).await?;
    assert_eq!((p1.lines.len(), p1.page, p1.last_page), (100, 1, 2));
    assert_eq!((p2.lines.len(), p2.page, p2.last_page), (1, 2, 2));
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "ignorado", "2027-04", "2027-04", 1)
            .await?
            .lines
            .len(),
        1
    );
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "conciliado", "2027-04", "2027-04", 1)
            .await?
            .lines
            .len(),
        1
    );
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "ignorado", "2027-04", "2027-04", 2)
            .await?
            .page,
        1
    );
    Ok(())
}
