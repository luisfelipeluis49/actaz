use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::http::links::return_address;
use app::http::middleware::is_served_host;
use app::models::Firm;
use app::services::firm_hosts::FirmHosts;
use laravel::http::Request;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::settings::as_production;

fn with_marketing_site() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://erp.actaz.test")
        .with_env("ACTAZ_MARKETING_HOST", "actaz.test")
        .create()
}

#[laravel::test(app = with_marketing_site)]
async fn a_firm_with_its_own_domain_is_served_and_a_made_up_host_is_not(_: Application) -> laravel::Result<()> {
    create!(Firm::factory() { domain: Some("silvasouza.example.test".to_owned()) }).await?;
    for host in [
        "erp.actaz.test",
        "novo.erp.actaz.test",
        "actaz.test",
        "www.actaz.test",
        "silvasouza.example.test",
        "SilvaSouza.example.test.",
    ] {
        assert!(is_served_host(host).await?, "{host}");
    }
    for host in [
        "",
        "evil.test",
        "x.silvasouza.example.test",
        "evilerp.actaz.test",
        "127.0.0.1",
    ] {
        assert!(!is_served_host(host).await?, "{host}");
    }
    Ok(())
}

const PROBE: &str = "/teste/aberto";
/// Shows the address that Microsoft 365 is told to send the browser back to.
const RETURN: &str = "/teste/retorno";

pub(super) fn production_site() -> Application {
    let settings = [
        ("DURABLE_FILES_ON_LOCAL_DISK", "accepted"),
        ("APP_URL", "https://erp.actaz.test"),
        ("ACTAZ_MARKETING_HOST", "actaz.test"),
    ];
    as_production(app::without_start_checks(), &settings)
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get(PROBE, async || "aberto");
                route.get(RETURN, async |request: Request| return_address(&request));
            });
        })
        .create()
}

/// Puts a list of domains in the place of the database and counts how often it is read.
fn serve_firms(app: &Application, domains: &Arc<Mutex<Vec<String>>>) -> Arc<AtomicUsize> {
    let reads = Arc::new(AtomicUsize::new(0));
    let (domains, counter) = (domains.clone(), reads.clone());
    app.swap(FirmHosts::reading(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        let found = domains.lock().expect("not poisoned").clone();
        Box::pin(async move { Ok(found) })
    }));
    reads
}

async fn status(app: &Application, path: &str, host: &str) -> u16 {
    app.get(path).header("host", host).await.status().as_u16()
}

/// The check is off in the environment of the other tests, so this one asks a production application.
#[laravel::test(app = production_site)]
async fn production_checks_the_host_of_every_request(app: Application) {
    let domains = Arc::new(Mutex::new(vec!["um.example.test".to_owned()]));
    let reads = serve_firms(&app, &domains);
    for host in ["erp.actaz.test", "um.example.test", "UM.example.test:9999"] {
        assert_eq!(status(&app, PROBE, host).await, 200, "{host}");
    }
    for number in 0..20 {
        assert_eq!(status(&app, PROBE, &format!("inventado-{number}.test")).await, 400);
    }
    assert!(
        reads.load(Ordering::SeqCst) <= 3,
        "made-up hosts must not reach the database one by one"
    );
}

#[laravel::test(app = production_site)]
async fn a_new_firm_is_served_without_a_restart(app: Application) {
    let domains = Arc::new(Mutex::new(vec!["um.example.test".to_owned()]));
    serve_firms(&app, &domains);
    assert_eq!(status(&app, PROBE, "um.example.test").await, 200);
    domains
        .lock()
        .expect("not poisoned")
        .push("dois.example.test".to_owned());
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(status(&app, PROBE, "dois.example.test").await, 200);
}

/// The database of this application does not exist.
#[laravel::test(app = production_site)]
async fn pages_without_the_database_work_while_it_is_down(app: Application) {
    assert_eq!(status(&app, PROBE, "um.example.test").await, 200);
    assert_eq!(status(&app, "/robots.txt", "actaz.test").await, 200);
}

/// The proxy or a monitor on the same machine asks by address.
#[laravel::test(app = production_site)]
async fn the_health_check_answers_on_every_host(app: Application) {
    serve_firms(&app, &Arc::default());
    for host in ["127.0.0.1", "127.0.0.1:8000", "localhost"] {
        assert_eq!(status(&app, "/up", host).await, 200, "{host}");
        assert_eq!(status(&app, PROBE, host).await, 400, "{host}");
    }
}

/// The session cookie is at the host of the request, but its scheme and port are those of the proxy.
#[laravel::test(app = production_site)]
async fn another_service_sends_the_browser_back_over_https(app: Application) {
    serve_firms(&app, &Arc::new(Mutex::new(vec!["um.example.test".to_owned()])));
    let page = app.get(RETURN).header("host", "um.example.test:9999").await;
    assert_eq!(page.assert_ok().text(), "https://um.example.test");
}
