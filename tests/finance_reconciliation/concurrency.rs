use crate::common::finance::category;
use crate::common::members::member;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{account, entry, import, imported_line, setup};

/// Firm, account and actors of one race; creates the honorarios entries the racers fight over.
struct Race {
    firm_id: i64,
    account_id: i64,
    member: i64,
    admin_id: i64,
}

impl Race {
    async fn entry(&self, date: &str, description: &str) -> laravel::Result<i64> {
        let category_id = category(self.firm_id, "honorarios_contratuais").await?;
        entry(
            self.firm_id,
            self.account_id,
            category_id,
            123_456,
            "entrada",
            date,
            description,
            self.member,
            self.admin_id,
        )
        .await
    }
}

#[laravel::test]
async fn concurrent_double_confirm_has_exactly_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta concorrente", 0).await?;
    let member = member(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let race = Race {
        firm_id: firm.id,
        account_id,
        member,
        admin_id: admin.id,
    };
    let one = race.entry("2027-04-03", "Concorrente 1").await?;
    let two = race.entry("2027-04-03", "Concorrente 2").await?;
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
    let member = member(firm.id, admin.id).await?;
    let first_line = imported_line(firm.id, account_id, (member, admin.id), ("same-entry-a", 123_456)).await?;
    let second_line = imported_line(firm.id, account_id, (member, admin.id), ("same-entry-b", 123_456)).await?;
    let race = Race {
        firm_id: firm.id,
        account_id,
        member,
        admin_id: admin.id,
    };
    let entry_id = race.entry("2027-04-04", "Unique entry").await?;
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
    let member = member(firm.id, admin.id).await?;
    let line_id = imported_line(firm.id, account_id, (member, admin.id), ("reversal-race", 123_456)).await?;
    let race = Race {
        firm_id: firm.id,
        account_id,
        member,
        admin_id: admin.id,
    };
    let entry_id = race.entry("2027-04-04", "Reversal race").await?;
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
