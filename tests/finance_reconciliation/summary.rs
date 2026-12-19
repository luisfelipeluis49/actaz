use crate::common::finance::category;
use crate::common::members::member;
use app::services::bank_reconciliation as reconciliation;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, setup};

fn stmt_line(posted_on: &str, amount_cents: i64, bank_txn_id: &str, memo: &str) -> reconciliation::StatementLine {
    reconciliation::StatementLine {
        posted_on: posted_on.to_owned(),
        amount_cents,
        bank_txn_id: bank_txn_id.to_owned(),
        memo: memo.to_owned(),
    }
}

fn summary_statement() -> reconciliation::ParsedStatement {
    reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-03".to_owned(),
        period_to: "2027-04-05".to_owned(),
        closing_balance_cents: Some(12_000),
        closing_balance_date: Some("2027-04-04".to_owned()),
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines: vec![
            stmt_line("2027-04-03", 2_000, "sum-1", "entrada conciliada"),
            stmt_line("2027-04-04", 3_000, "sum-2", "pendente"),
            stmt_line("2027-04-05", -2_000, "sum-3", "ignorada"),
        ],
    }
}

async fn assert_april_and_may_summaries(firm_id: i64, account_id: i64) -> laravel::Result<()> {
    let summary = reconciliation::summary(firm_id, account_id, "2027-04", "2027-04").await?;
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
    let may = reconciliation::summary(firm_id, account_id, "2027-05", "2027-05").await?;
    assert_eq!(may.statement_balance_cents, None);
    assert_eq!(may.statement_ledger_balance_cents, None);
    assert_eq!(may.difference_cents, None);
    Ok(())
}

#[laravel::test]
async fn summary_uses_period_end_balance_and_status_counts(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta resumo", 10_000).await?;
    let member = member(firm.id, admin.id).await?;
    let imported = reconciliation::import_statement(firm.id, account_id, summary_statement(), member, admin.id).await?;
    let lines = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id")
        .select_as::<(i64, i64)>().await?;
    let fee = category(firm.id, "honorarios_contratuais").await?;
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
    assert_april_and_may_summaries(firm.id, account_id).await
}

fn paged_statement() -> reconciliation::ParsedStatement {
    let mut lines = (0..101)
        .map(|index| stmt_line("2027-04-04", 100 + index, &format!("page-{index}"), "linha"))
        .collect::<Vec<_>>();
    lines.push(stmt_line("2027-04-04", 500, "page-matched", "conciliar"));
    lines.push(stmt_line("2027-04-04", -100, "page-ignored", "ignorar"));
    lines.push(stmt_line("2027-05-04", -500, "may-ignored", "maio"));
    reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-04".to_owned(),
        period_to: "2027-05-04".to_owned(),
        closing_balance_cents: None,
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines,
    }
}

async fn assert_status_pages(firm_id: i64, account_id: i64) -> laravel::Result<()> {
    let page = |status: &'static str, number: i64| {
        reconciliation::statement_lines_page(firm_id, account_id, status, "2027-04", "2027-04", number)
    };
    let p1 = page("pendente", 1).await?;
    let p2 = page("pendente", 2).await?;
    assert_eq!((p1.lines.len(), p1.page, p1.last_page), (100, 1, 2));
    assert_eq!((p2.lines.len(), p2.page, p2.last_page), (1, 2, 2));
    assert_eq!(page("ignorado", 1).await?.lines.len(), 1);
    assert_eq!(page("conciliado", 1).await?.lines.len(), 1);
    assert_eq!(page("ignorado", 2).await?.page, 1);
    Ok(())
}

#[laravel::test]
async fn status_lists_filter_the_selected_period_and_paginate_without_truncating(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta páginas", 0).await?;
    let member = member(firm.id, admin.id).await?;
    reconciliation::import_statement(firm.id, account_id, paged_statement(), member, admin.id).await?;
    let april = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} AND posted_on = '2027-04-04' ORDER BY amount_cents")
        .select_as::<(i64, i64)>().await?;
    let category_id = category(firm.id, "honorarios_contratuais").await?;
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
    assert_status_pages(firm.id, account_id).await
}
