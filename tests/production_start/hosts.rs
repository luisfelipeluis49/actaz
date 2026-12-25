use app::http::middleware::is_served_host;
use app::models::Firm;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::settings::production;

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

fn production_site() -> Application {
    production(&[
        ("DURABLE_FILES_ON_LOCAL_DISK", "accepted"),
        ("APP_URL", "https://erp.actaz.test"),
        ("ACTAZ_MARKETING_HOST", "outro.example.test"),
    ])
    .with_routing(|routing, _| {
        routing.routes(|route| {
            route.get(PROBE, async || "aberto");
        });
    })
    .create()
}

/// The check is off in the environment of the other tests, so this one asks a production application. It has no
/// database, so only a host that needs a look into it fails with 500 instead of 400.
#[laravel::test(app = production_site)]
async fn production_checks_the_host_of_every_request(app: Application) {
    let status = async |host: &str| app.get(PROBE).header("host", host).await.status().as_u16();
    assert_eq!(status("erp.actaz.test").await, 200);
    // laravel-rust alone answers 400 here, as it did for every firm with its own domain.
    assert_eq!(status("outro.example.test").await, 200);
    assert_eq!(status("evil.test").await, 500);
}
