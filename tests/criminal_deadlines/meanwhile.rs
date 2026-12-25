//! Two people at one case at the same moment (#519): the comarca is answered while the appeal is saved, and the reverse.
//!
//! Every task of a test shares one connection, which never waits for itself. Here the fixtures are committed and a second
//! connection plays the colleague, so the request really waits (as in `client_portal::login_race`).

use std::time::Duration;

use laravel::db::{self, Connection};
use laravel::model::update;

use super::courts::{answer, choose, save_case};
use super::*;

/// Frees the locks and shows the rows to other connections. The savepoint is the one the framework expects.
const COMMIT: &str = "COMMIT AND CHAIN; SAVEPOINT laravel_checkout";
/// Longer than any wait here needs, so a request that never waits fails the test instead of blocking it.
const PATIENCE: Duration = Duration::from_secs(30);

fn colleague() -> laravel::Result<Connection> {
    Ok(db::default_connection()?.outside_transaction())
}

/// The colleague commits as soon as PostgreSQL says that the request waits for them.
async fn commit_once_awaited(pid: i32) -> laravel::Result<()> {
    let waits = async {
        loop {
            let blocked = colleague()?
                .query("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
                .bind(pid)
                .scalar::<bool>()
                .await?;
            if blocked == Some(true) {
                return Ok::<(), laravel::Error>(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, waits)
        .await
        .expect("the request must wait for the colleague")?;
    colleague()?.query(COMMIT).unprepared().await?;
    Ok(())
}

/// In the first instance in Santos, visible to the colleague. Returns the connection of the request.
async fn committed_case(w: &World) -> laravel::Result<i32> {
    let mut case = w.criminal.clone();
    update!(case {
        district: Some("Santos".to_string()),
        court_unit: Some("1ª Vara Criminal".to_string()),
        instance: Some("first".to_string()),
        phase: Some("knowledge".to_string())
    })
    .await?;
    let pid = db::query!("SELECT pg_backend_pid()").scalar::<i32>().await?;
    db::default_connection()?.query(COMMIT).unprepared().await?;
    Ok(pid.expect("connection id"))
}

#[laravel::test]
async fn an_answer_given_while_the_appeal_is_saved_goes_with_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let santos = unit_code("tjsp-santos").await?;
    let pid = committed_case(&w).await?;
    colleague()?
        .query("UPDATE legal_cases SET calendar_ref = $1 WHERE id = $2")
        .bind(santos.as_str())
        .bind(w.criminal.id)
        .update()
        .await?;
    let (_, committed) = tokio::join!(save_case(&app, &w, ("phase", "appeal")), commit_once_awaited(pid));
    committed?;
    assert_eq!(
        answer(&w).await?,
        None,
        "the comarca was answered for the first instance"
    );
    Ok(())
}

#[laravel::test]
async fn an_appeal_saved_while_the_comarca_is_answered_refuses_the_answer(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let santos = unit_code("tjsp-santos").await?;
    let pid = committed_case(&w).await?;
    colleague()?
        .query("UPDATE legal_cases SET phase = 'appeal' WHERE id = $1")
        .bind(w.criminal.id)
        .update()
        .await?;
    let (answered, committed) = tokio::join!(choose(&app, &w, &santos), commit_once_awaited(pid));
    committed?;
    answered.assert_invalid(&["case_place"]);
    assert_eq!(answer(&w).await?, None);
    Ok(())
}
