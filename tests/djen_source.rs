//! DJEN connector (#27, spike 0007 draft 1). Every request is faked: CI never calls the live API.

use std::sync::Arc;
use std::time::Duration;

use app::jobs::ImportPublications;
use app::models::{Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, User};
use app::services::publications::djen::DEFAULT_BASE_URL;
use app::services::publications::rate_limiter::{FakeClock, RateLimiter};
use app::services::publications::{DjenPublicationSource, PublicationSource, SourceQuery};
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::{Value, json};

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
async fn queries_by_oab_number_and_state_with_pages_of_100(_: Application) -> laravel::Result<()> {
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
async fn queries_by_cnj_number(_: Application) -> laravel::Result<()> {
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
async fn follows_pages_until_count_is_reached(_: Application) -> laravel::Result<()> {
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
async fn waits_sixty_seconds_after_a_429_and_retries(_: Application) -> laravel::Result<()> {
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
async fn pauses_when_the_window_budget_is_spent(_: Application) -> laravel::Result<()> {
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
async fn gives_up_after_repeated_429s(_: Application) -> laravel::Result<()> {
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
async fn errors_never_carry_the_url_or_the_body(_: Application) -> laravel::Result<()> {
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
async fn connection_failures_are_reported_without_details(_: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with(API, client::failed_connection())
        .prevent_stray_requests();
    let (_clock, source) = source();

    let error = source.fetch(&by_oab()).await.expect_err("no connection");

    assert_eq!(error.http_status, None);
    assert_eq!(error.to_string(), "oab query failed: connection failed");

    Ok(())
}

/// Queried: the admin's active registration and an active case's number.
async fn seed_queried_keys(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    create!(MemberOabRegistration::factory() {
        firm_id: firm_id,
        user_id: admin_id,
        number: "999001",
        state: "SP",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Ação de cobrança",
        case_number: Some("1000123-35.2024.8.26.0100".to_string()),
    })
    .await?;
    Ok(())
}

/// Never queried: an inactive registration, a former member's registration, a closed case.
async fn seed_unqueried_keys(firm_id: i64, admin_id: i64) -> laravel::Result<()> {
    let profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .expect("profile");
    create!(MemberOabRegistration::factory() {
        firm_id: firm_id,
        user_id: admin_id,
        number: "999556",
        state: "RJ",
        active: false,
    })
    .await?;
    let former = create!(User::factory() { name: "Ex-membro" }).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: former.id,
        profile_id: profile.id,
        active: false,
    })
    .await?;
    create!(MemberOabRegistration::factory() {
        firm_id: firm_id,
        user_id: former.id,
        number: "999555",
        state: "MG",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Processo encerrado",
        status: "closed",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
    })
    .await?;
    Ok(())
}

/// The CNJ numbers (digits only) of the firm's active and suspended cases.
async fn allowed_case_digits(firm_id: i64) -> laravel::Result<Vec<String>> {
    Ok(LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::status.is_in(["active", "suspended"]))
        .get()
        .await?
        .into_iter()
        .filter_map(|c| c.text().case_number)
        .map(|n| n.chars().filter(char::is_ascii_digit).collect())
        .collect())
}

/// Runs the default import against the fake search API and checks which requests were sent.
async fn run_default_import_and_check_queries(app: &Application, allowed_cases: &[String]) {
    let http = client::fake()
        .with(
            API,
            client::response().header("x-ratelimit-remaining", "19").json(page()),
        )
        .prevent_stray_requests();
    // Monday 07/12/2026, 03:15 in São Paulo: OAB queries plus the weekly CNJ-number catch-up.
    app.travel_to(
        "2026-12-07T06:15:00Z"
            .parse::<laravel::time::Timestamp>()
            .expect("timestamp"),
    );

    // No DJEN_* variable is set in tests: this is the default configuration.
    app.job(ImportPublications::default()).await.assert_succeeded();

    http.assert_sent(|request| request.url().contains("numeroOab=999001") && request.url().contains("ufOab=SP"));
    http.assert_sent(|request| request.url().contains("numeroProcesso=10001233520248260100"));
    http.assert_not_sent(|request| {
        let url = request.url();
        let by_oab = url.contains("numeroOab=999001") && url.contains("ufOab=SP");
        let by_case = allowed_cases
            .iter()
            .any(|d| url.contains(&format!("numeroProcesso={d}")));
        !url.starts_with("https://comunicaapi.pje.jus.br/api/v1/comunicacao?") || !(by_oab || by_case)
    });
    http.assert_not_sent(|request| {
        let url = request.url();
        url.contains("999555") || url.contains("999556") || url.contains("siglaTribunal") || url.contains("/caderno")
    });
}

/// #107: the import is on by default (`DJEN_IMPORT_ENABLED` unset) and queries only the firm's own keys: the OAB
/// pairs of **active** members' **active** registrations and the CNJ numbers of registered active or suspended cases.
/// Every request goes to the search API (never a caderno), and unmatched items leave no record.
#[laravel::test]
async fn the_import_is_on_by_default_and_queries_only_the_firms_keys(app: Application) -> laravel::Result<()> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    seed_queried_keys(firm.id, admin.id).await?;
    seed_unqueried_keys(firm.id, admin.id).await?;

    let allowed_cases = allowed_case_digits(firm.id).await?;
    assert!(!allowed_cases.iter().any(|d| d == "00012343220235020001"));

    run_default_import_and_check_queries(&app, &allowed_cases).await;

    // The fixture's third item names neither the firm's lawyers nor its cases: discarded without a record.
    app.assert_database_missing("publications", json!({ "source_id": "900000003" }))
        .await;
    app.assert_database_has("publications", json!({ "source_id": "900000001", "firm_id": firm.id }))
        .await;

    Ok(())
}

fn import_off() -> Application {
    app::testing::configure()
        .with_env("DJEN_IMPORT_ENABLED", "false")
        .create()
}

#[laravel::test(app = import_off)]
async fn the_import_can_still_be_turned_off(app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();

    app.job(ImportPublications::default()).await.assert_succeeded();

    http.assert_nothing_sent();
    Ok(())
}
