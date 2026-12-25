use super::{Office, assert_closed, emit, june_draft, office, open_account};
use crate::common::finance::category;
use app::services::{bank_reconciliation, finance, invoicing};
use laravel::db::{self, query};
use laravel::testing::prelude::*;

const DAY: &str = "2027-06-15";
const JUNE: &str = "2027-06-01";
const NOW: &str = "2027-10-05";
const OCTOBER: &str = "2027-10-01";

/// What June has before it is closed.
struct Records {
    entry: i64,
    open_bill: i64,
    settlement: i64,
    invoice: i64,
    draft: i64,
}

async fn records(office: &Office) -> laravel::Result<Records> {
    let invoice = june_draft(office).await?;
    emit(office, invoice, "2027-06-10").await?;
    let paid_bill = office.title("pagar", 40_000, JUNE).await?;
    Ok(Records {
        entry: office.rent(5_000, DAY, JUNE).await?,
        open_bill: office.title("pagar", 30_000, JUNE).await?,
        settlement: office.pay(paid_bill, 40_000, 1_000, DAY).await?,
        invoice,
        draft: june_draft(office).await?,
    })
}

#[laravel::test]
async fn nobody_changes_the_entries_and_titles_of_a_closed_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let june = records(&office).await?;
    office.close_june().await?;
    let before = (office.books("2027-06").await?, office.books("2027-10").await?);
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);

    // An account that starts with nothing changes no figure of June.
    let reserve = open_account(firm, admin, 0, DAY).await?;
    assert_closed("entry", "occurred_on", office.rent(1, DAY, OCTOBER).await);
    assert_closed("competence", "competence_month", office.rent(1, NOW, JUNE).await);
    assert_closed(
        "transfer",
        "occurred_on",
        transfer(&office, reserve, DAY, OCTOBER).await,
    );
    assert_closed(
        "transfer competence",
        "competence_month",
        transfer(&office, reserve, NOW, JUNE).await,
    );
    let reversal = finance::reverse_entry(firm, june.entry, "Erro", member, admin, DAY).await;
    assert_closed("reversal", "occurred_on", reversal);
    assert_closed("title", "competence_month", office.title("pagar", 1, JUNE).await);
    let cancelled = finance::cancel_title(firm, june.open_bill, "Erro", admin).await;
    assert_closed("cancelled title", "reason", cancelled);
    assert_closed("payment", "paid_on", office.pay(june.open_bill, 30_000, 0, DAY).await);
    let undone = finance::undo_title_settlement(firm, june.settlement, member, admin, DAY).await;
    assert_closed("undone payment", "reversed_on", undone);
    assert_closed("account", "opened_on", open_account(firm, admin, 900, DAY).await);

    assert_eq!((office.books("2027-06").await?, office.books("2027-10").await?), before);
    Ok(())
}

async fn transfer(office: &Office, reserve: i64, day: &str, month: &str) -> laravel::Result<String> {
    let moved = finance::NewTransfer {
        from_account: office.bank,
        to_account: reserve,
        amount_cents: 100,
        occurred_on: day,
        competence_month: month,
        description: "Reserva",
        created_by: office.member,
        audit_user_id: office.admin.id,
    };
    finance::transfer(office.firm.id, moved).await
}

#[laravel::test]
async fn nobody_issues_or_cancels_an_invoice_of_a_closed_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let june = records(&office).await?;
    office.close_june().await?;
    let before = office.books("2027-06").await?;
    assert_closed("issued in june", "issued_on", emit(&office, june.draft, DAY).await);
    assert_closed("draft of june", "issued_on", emit(&office, june.draft, NOW).await);
    let cancelled = invoicing::cancel(office.firm.id, june.invoice, "Erro na fatura", office.admin.id).await;
    assert_closed("cancelled invoice", "reason", cancelled);
    // A draft is in no figure, so it can still be deleted.
    invoicing::delete_draft(office.firm.id, june.draft, office.admin.id).await?;
    assert_eq!(office.books("2027-06").await?, before);
    Ok(())
}

/// A pending line may be matched, because that changes no figure; what was decided about a line stays.
#[laravel::test]
async fn the_bank_statement_of_a_closed_month_keeps_what_was_decided(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let entry = office.rent(5_000, DAY, JUNE).await?;
    let matched = statement_line(&office, "a", -5_000).await?;
    let pending = statement_line(&office, "b", -9_000).await?;
    let ignored = statement_line(&office, "c", -300).await?;
    let late = office.rent(9_000, DAY, JUNE).await?;
    bank_reconciliation::confirm_match(firm, matched, entry, member, admin).await?;
    bank_reconciliation::ignore_line(firm, ignored, "Tarifa estornada", true, admin).await?;
    office.close_june().await?;

    let undone = bank_reconciliation::unmatch(firm, matched, member, admin).await;
    assert_closed("undone match", "line_id", undone);
    let restored = bank_reconciliation::ignore_line(firm, ignored, "", false, admin).await;
    assert_closed("restored line", "line_id", restored);
    let hidden = bank_reconciliation::ignore_line(firm, pending, "Não é nossa", true, admin).await;
    assert_closed("ignored line", "line_id", hidden);
    bank_reconciliation::confirm_match(firm, pending, late, member, admin).await?;
    Ok(())
}

pub(super) async fn statement_line(office: &Office, id: &str, amount_cents: i64) -> laravel::Result<i64> {
    let statement = bank_reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: DAY.to_owned(),
        period_to: DAY.to_owned(),
        closing_balance_cents: None,
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
        lines: vec![bank_reconciliation::StatementLine {
            posted_on: DAY.to_owned(),
            amount_cents,
            bank_txn_id: id.to_owned(),
            memo: "Linha fictícia".to_owned(),
        }],
    };
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let imported = bank_reconciliation::import_statement(firm, office.bank, statement, member, admin).await?;
    let line = query!("SELECT id FROM bank_statement_lines WHERE firm_id={firm} AND import_id={imported.import_id}")
        .scalar::<i64>()
        .await?;
    Ok(line.expect("the line"))
}

/// The database refuses the same, whatever code writes.
#[laravel::test]
async fn the_database_refuses_a_write_that_no_service_checked(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let june = records(&office).await?;
    office.close_june().await?;
    let (firm, bank, member) = (office.firm.id, office.bank, office.member);
    let rent = category(firm, "aluguel").await?;
    let text = laravel::crypt::encrypt_string("Aluguel")?;
    for (day, month) in [(DAY, OCTOBER), (NOW, JUNE)] {
        // The competence is checked at the commit, because a settlement comes after its entry. A test never commits.
        let written = db::transaction(async |tx| {
            query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
                VALUES({firm},{bank},{rent},1,'saida',{day}::date,{month}::date,{text},{member})").insert().await?;
            tx.query("SET CONSTRAINTS finance_entries_closed_competence IMMEDIATE").statement().await?;
            Ok(())
        })
        .await;
        assert!(written.is_err(), "{day} {month}");
    }
    let stored = query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm} AND amount_cents=1");
    assert_eq!(stored.scalar::<i64>().await?, Some(0));
    let bill = june.open_bill;
    let amount = query!("UPDATE finance_titles SET amount_cents=1 WHERE id={bill}");
    assert!(amount.update().await.is_err());
    let moved = query!("UPDATE finance_titles SET competence_month='2027-10-01' WHERE id={bill}");
    assert!(moved.update().await.is_err());
    let cancelled = query!("UPDATE finance_titles SET status='cancelado' WHERE id={bill}");
    assert!(cancelled.update().await.is_err());
    let draft = june.draft;
    let issued = query!("UPDATE invoices SET status='emitida' WHERE id={draft}")
        .update()
        .await;
    assert!(issued.is_err());
    let opened = query!("UPDATE finance_accounts SET opening_balance_cents=5,opened_on={DAY}::date WHERE id={bank}");
    assert!(opened.update().await.is_err());
    // What changes no figure still works: the text of a title, and the status that follows its payments.
    query!("UPDATE finance_titles SET due_on='2028-01-10' WHERE id={bill}")
        .update()
        .await?;
    Ok(())
}
