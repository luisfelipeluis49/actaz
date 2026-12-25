//! A closing and a write at the same time (ADR 0100). The other tests share one transaction, which never waits for
//! itself. Here the fixtures are committed and a second connection holds its transaction open; Postgres says when the
//! service waits, so nothing depends on a pause.

use std::time::Duration;

use super::{Office, assert_closed, june, office, status_of};
use crate::common::finance::category;
use app::services::{finance, month_closing};
use laravel::db::{self, Connection, query};
use laravel::testing::prelude::*;

/// Longer than any wait here needs, so a lock that is never freed fails the test instead of blocking it.
const PATIENCE: Duration = Duration::from_secs(30);

/// Ends the transaction, and leaves the savepoint that the framework expects at its next checkout. The test database is
/// built again for the next test, because its marker row was committed too.
const COMMIT: &str = "COMMIT AND CHAIN; SAVEPOINT laravel_checkout";

/// The second connection. Not a `Transaction`: its commit would only release a savepoint.
fn other() -> laravel::Result<Connection> {
    Ok(db::default_connection()?.outside_transaction())
}

/// Commits what the second connection holds, once the connection `service` waits for it.
async fn commit_once_it_waits(service: i32) -> laravel::Result<()> {
    let blocked = async {
        loop {
            let waiting = other()?
                .query("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
                .bind(service)
                .scalar::<bool>()
                .await?;
            if waiting == Some(true) {
                return Ok::<_, laravel::Error>(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, blocked)
        .await
        .expect("the service must wait for the other transaction")?;
    other()?.query(COMMIT).unprepared().await?;
    Ok(())
}

async fn service_connection() -> laravel::Result<i32> {
    let pid = query!("SELECT pg_backend_pid()").scalar::<i32>().await?;
    Ok(pid.expect("the connection"))
}

#[laravel::test]
async fn a_closing_and_a_write_wait_for_each_other(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let bill = office.title("pagar", 40_000, "2027-06-01").await?;
    let rent = category(office.firm.id, "aluguel").await?;
    let seen = month_closing::review(office.firm.id, june()).await?.digest;
    db::default_connection()?.query(COMMIT).unprepared().await?;
    the_closing_waits_for_an_entry(&office, rent, seen).await?;
    a_payment_waits_for_the_closing(&office, bill).await
}

/// An entry of June is written and not committed: the closing waits, and then sees that the figures changed.
async fn the_closing_waits_for_an_entry(office: &Office, rent: i64, seen: String) -> laravel::Result<()> {
    let (firm, admin) = (office.firm.id, office.admin.id);
    let service = service_connection().await?;
    other()?
        .query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
            VALUES($1,$2,$3,700,'saida','2027-06-10','2027-06-01',$4,$5)")
        .bind(firm)
        .bind(office.bank)
        .bind(rent)
        .bind(laravel::crypt::encrypt_string("Aluguel")?)
        .bind(office.member)
        .insert()
        .await?;
    let closing = laravel::task::spawn(async move { month_closing::close(firm, admin, june(), &seen).await });
    commit_once_it_waits(service).await?;
    let closed = tokio::time::timeout(PATIENCE, closing)
        .await
        .expect("the closing goes on");
    assert_eq!(status_of(closed.expect("closing task")), 422, "the figures changed");
    assert!(finance::closed_months(firm).await?.is_empty());
    Ok(())
}

/// June is closed and not committed: the payment waits, and then sees the closing.
async fn a_payment_waits_for_the_closing(office: &Office, bill: i64) -> laravel::Result<()> {
    let (firm, bank, member, admin) = (office.firm.id, office.bank, office.member, office.admin.id);
    let service = service_connection().await?;
    let lock = other()?.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm);
    lock.scalar::<i64>().await?;
    other()?
        .query(
            "INSERT INTO finance_month_closures(firm_id,month,recognition,income_cents,expense_cents,closed_by_user_id)
            VALUES($1,'2027-06-01','competencia',0,40700,$2)",
        )
        .bind(firm)
        .bind(admin)
        .insert()
        .await?;
    let payment = finance::NewSettlement {
        account_id: bank,
        principal_cents: 40_000,
        acrescimo_cents: 0,
        desconto_cents: 0,
        paid_on: "2027-06-20",
        created_by: member,
        audit_user_id: admin,
    };
    let paying = laravel::task::spawn(async move { finance::settle_title(firm, bill, payment).await });
    commit_once_it_waits(service).await?;
    let paid = tokio::time::timeout(PATIENCE, paying)
        .await
        .expect("the payment goes on");
    assert_closed("payment", "paid_on", paid.expect("paying task"));
    Ok(())
}
