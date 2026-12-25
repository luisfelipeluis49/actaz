//! A second database connection. Every task of a test shares one connection, which never waits for itself. After
//! [`commit`] the fixtures are there for the second connection too, so one side really waits for the lock of the other.

use std::time::Duration;

use laravel::db::{self, AssertSqlSafe, Connection};

/// Frees the locks and shows the rows to other connections. The savepoint is the one the framework expects.
const COMMIT: &str = "COMMIT AND CHAIN; SAVEPOINT laravel_checkout";
/// Longer than any wait here needs, so a test whose service never waits fails instead of hanging.
const PATIENCE: Duration = Duration::from_secs(30);

pub fn second() -> laravel::Result<Connection> {
    Ok(db::default_connection()?.outside_transaction())
}

/// Commits what the connection has done so far.
pub async fn commit(connection: Connection) -> laravel::Result<()> {
    connection.query(COMMIT).unprepared().await?;
    Ok(())
}

/// Locks a row on the second connection until its [`commit`]. Fails at once when somebody else holds the row.
pub async fn hold(table: &'static str, id: i64) -> laravel::Result<()> {
    second()?
        .query(AssertSqlSafe(format!(
            "SELECT id FROM {table} WHERE id = $1 FOR UPDATE NOWAIT"
        )))
        .bind(id)
        .scalar::<i64>()
        .await?
        .expect("row");
    Ok(())
}

/// The ID that Postgres gives to the connection of the test.
pub async fn own_pid() -> laravel::Result<i32> {
    let pid = db::query!("SELECT pg_backend_pid()").scalar::<i32>().await?;
    Ok(pid.expect("pid"))
}

/// Returns once Postgres reports that the connection of the test waits for a lock of the second connection.
pub async fn until_it_waits(pid: i32) -> laravel::Result<()> {
    let waits = async {
        loop {
            let blocked = second()?
                .query("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
                .bind(pid)
                .scalar::<bool>()
                .await?;
            if blocked == Some(true) {
                return laravel::Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, waits)
        .await
        .expect("it must wait for the lock of the second connection")
}
