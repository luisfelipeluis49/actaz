//! DJEN connector (#27, spike 0007 draft 1). Every request is faked: CI never calls the live API.

use std::sync::Arc;
use std::time::Duration;

use app::jobs::ImportPublications;
use app::services::publications::djen::DEFAULT_BASE_URL;
use app::services::publications::rate_limiter::{FakeClock, RateLimiter};
use app::services::publications::{DjenPublicationSource, PublicationSource, SourceQuery};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

const PAGE: &str = include_str!("fixtures/djen/comunicacao.json");
const API: &str = "comunicaapi.pje.jus.br/api/v1/comunicacao*";

fn page() -> Value {
    serde_json::from_str(PAGE).expect("fixture")
}

fn source() -> (Arc<FakeClock>, DjenPublicationSource) {
    let clock = Arc::new(FakeClock::default());
    let limiter = Arc::new(RateLimiter::new(clock.clone()));
    (clock, DjenPublicationSource::with_limiter(DEFAULT_BASE_URL, limiter))
}

fn by_oab() -> SourceQuery {
    SourceQuery::ByOab {
        number: "999001".into(),
        state: "SP".into(),
        from: date(2026, 11, 26),
        to: date(2026, 12, 1),
    }
}

/// `count` items cloned from the fixture's first item, with distinct ids.
fn many(count: usize, offset: usize, total: usize) -> Value {
    let template = page()["items"][0].clone();
    let items: Vec<Value> = (0..count)
        .map(|i| {
            let mut item = template.clone();
            item["id"] = json!(910_000_000 + offset + i);
            item
        })
        .collect();
    json!({ "status": "success", "message": "Sucesso", "count": total, "items": items })
}

#[laravel::test]
async fn queries_by_oab_number_and_state_with_pages_of_100(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            API,
            client::response().header("x-ratelimit-remaining", "19").json(page()),
        )
        .prevent_stray_requests();
    let (clock, source) = source();

    let fetched = source.fetch(&by_oab()).await.expect("fetched");

    assert_eq!(fetched.items.len(), 3);
    assert_eq!(fetched.requests, 1);
    assert_eq!(fetched.http_status, Some(200));
    http.assert_sent_count(1);
    http.assert_sent(|request| {
        let url = request.url();
        url.starts_with("https://comunicaapi.pje.jus.br/api/v1/comunicacao?")
            && url.contains("numeroOab=999001")
            && url.contains("ufOab=SP")
            && url.contains("itensPorPagina=100")
            && url.contains("pagina=1")
            && url.contains("dataDisponibilizacaoInicio=2026-11-26")
            && url.contains("dataDisponibilizacaoFim=2026-12-01")
    });
    assert!(clock.sleeps().is_empty());

    Ok(())
}

#[laravel::test]
async fn queries_by_cnj_number(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(API, page()).prevent_stray_requests();
    let (_clock, source) = source();

    let query = SourceQuery::ByCaseNumber {
        digits: "10001233520248260100".into(),
        from: date(2026, 11, 26),
        to: date(2026, 12, 1),
    };
    source.fetch(&query).await.expect("fetched");

    http.assert_sent(|request| {
        request.url().contains("numeroProcesso=10001233520248260100") && !request.url().contains("numeroOab")
    });

    Ok(())
}

#[laravel::test]
async fn follows_pages_until_count_is_reached(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(API, |request: &Request| {
            if request.url().contains("pagina=2") {
                client::response().json(many(50, 100, 150))
            } else {
                client::response().json(many(100, 0, 150))
            }
        })
        .prevent_stray_requests();
    let (_clock, source) = source();

    let fetched = source.fetch(&by_oab()).await.expect("fetched");

    assert_eq!(fetched.items.len(), 150);
    assert_eq!(fetched.requests, 2);
    http.assert_sent_count(2);
    http.assert_not_sent(|request| request.url().contains("pagina=3"));

    Ok(())
}

#[laravel::test]
async fn waits_sixty_seconds_after_a_429_and_retries(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            API,
            client::sequence()
                .push(client::response().status(429))
                .push(client::response().header("x-ratelimit-remaining", "18").json(page())),
        )
        .prevent_stray_requests();
    let (clock, source) = source();

    let fetched = source.fetch(&by_oab()).await.expect("fetched after the pause");

    assert_eq!(fetched.items.len(), 3);
    assert_eq!(fetched.requests, 2);
    http.assert_sent_count(2);
    assert_eq!(clock.sleeps(), vec![Duration::from_secs(60)]);

    Ok(())
}

#[laravel::test]
async fn pauses_when_the_window_budget_is_spent(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with(
            API,
            client::response().header("x-ratelimit-remaining", "0").json(page()),
        )
        .prevent_stray_requests();
    let (clock, source) = source();

    source.fetch(&by_oab()).await.expect("first");
    assert!(clock.sleeps().is_empty());
    source.fetch(&by_oab()).await.expect("second");

    assert_eq!(clock.sleeps(), vec![Duration::from_secs(60)]);

    Ok(())
}

#[laravel::test]
async fn gives_up_after_repeated_429s(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with(API, client::response().status(429))
        .prevent_stray_requests();
    let (clock, source) = source();

    let error = source.fetch(&by_oab()).await.expect_err("rate limited");

    assert_eq!(error.http_status, Some(429));
    assert_eq!(clock.sleeps().len(), 2);

    Ok(())
}

#[laravel::test]
async fn errors_never_carry_the_url_or_the_body(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with(
            API,
            client::response()
                .status(500)
                .body("Texto sigiloso da intimação de FULANO EXEMPLO"),
        )
        .prevent_stray_requests();
    let (_clock, source) = source();

    let error = source.fetch(&by_oab()).await.expect_err("server error");
    let message = error.to_string();

    assert_eq!(error.http_status, Some(500));
    assert!(message.contains("HTTP 500"));
    assert!(!message.contains("999001"));
    assert!(!message.contains("comunicaapi"));
    assert!(!message.contains("FULANO"));

    Ok(())
}

#[laravel::test]
async fn connection_failures_are_reported_without_details(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with(API, client::failed_connection())
        .prevent_stray_requests();
    let (_clock, source) = source();

    let error = source.fetch(&by_oab()).await.expect_err("no connection");

    assert_eq!(error.http_status, None);
    assert_eq!(error.to_string(), "oab query failed: connection failed");

    Ok(())
}

#[laravel::test]
async fn the_scheduled_job_does_nothing_while_the_flag_is_off(app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();

    // DJEN_IMPORT_ENABLED defaults to false until the API terms are reviewed (#81).
    app.job(ImportPublications::default()).await.assert_succeeded();

    http.assert_nothing_sent();

    Ok(())
}
