use app::models::Firm;
use laravel::http::Request;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::common::members::ADMIN_EMAIL;

const PROBE: &str = "/teste/quem-chama";
/// What the server receives: plain HTTP. Without the scheme, the test client would take the one of `APP_URL`.
const PROBE_OVER_HTTP: &str = "http://erp.actaz.test/teste/quem-chama";
const INNER_PROXY: [u8; 4] = [10, 0, 0, 2];

async fn who(request: Request) -> String {
    format!("{} {}", request.ip(), request.url())
}

fn trusting(proxies: &str) -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", proxies)
        .with_env("APP_URL", "https://erp.actaz.test")
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get(PROBE, who);
            });
        })
        .create()
}

fn nobody() -> Application {
    trusting("")
}

/// A proxy on this machine and one in front of it.
fn two_proxies() -> Application {
    trusting("10.0.0.0/8, 198.51.100.7")
}

#[laravel::test(app = nobody)]
async fn forged_headers_of_a_stranger_count_for_nothing(app: Application) {
    let seen = app
        .get(PROBE_OVER_HTTP)
        .with_ip([203, 0, 113, 5])
        .header("x-forwarded-for", "192.0.2.1")
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-host", "evil.test")
        .await
        .text();
    assert_eq!(seen, format!("203.0.113.5 {PROBE_OVER_HTTP}"));
}

#[laravel::test(app = two_proxies)]
async fn the_client_and_https_are_seen_through_the_proxies(app: Application) {
    // In the last chain, the client wrote the first address itself. The nearest one that is no proxy counts.
    for chain in [
        "203.0.113.5",
        "203.0.113.5, 198.51.100.7",
        "192.0.2.1, 203.0.113.5, 198.51.100.7",
    ] {
        let seen = app
            .get(PROBE_OVER_HTTP)
            .with_ip(INNER_PROXY)
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", chain)
            .await
            .text();
        assert_eq!(seen, format!("203.0.113.5 https://erp.actaz.test{PROBE}"), "{chain}");
    }
}

async fn sign_in(app: &Application, client: &str, password: &str) -> TestResponse {
    app.post("/login")
        .with_ip(INNER_PROXY)
        .header("x-forwarded-for", client)
        .header("x-forwarded-proto", "https")
        .form([("email", ADMIN_EMAIL), ("password", password)])
        .await
}

#[laravel::test(app = two_proxies)]
async fn the_login_lock_hits_one_client_and_not_everybody(app: Application) {
    for _ in 0..5 {
        sign_in(&app, "203.0.113.5", "errada").await.assert_invalid(&["email"]);
    }
    sign_in(&app, "203.0.113.5", "password")
        .await
        .assert_invalid(&["email"]);
    sign_in(&app, "203.0.113.6", "password")
        .await
        .assert_redirect_to("/erp");
}

#[laravel::test(app = nobody)]
async fn a_stranger_cannot_leave_the_login_lock_with_a_forged_address(app: Application) {
    for client in ["192.0.2.1", "192.0.2.2", "192.0.2.3", "192.0.2.4", "192.0.2.5"] {
        sign_in(&app, client, "errada").await.assert_invalid(&["email"]);
    }
    sign_in(&app, "192.0.2.6", "password").await.assert_invalid(&["email"]);
}

/// The framework decides this from `APP_URL`, not from the header of the proxy.
#[laravel::test(app = two_proxies)]
async fn session_cookies_are_secure_when_app_url_is_https(app: Application) {
    let response = sign_in(&app, "203.0.113.5", "password").await;
    let cookies: Vec<_> = response.headers().get_all("set-cookie").iter().collect();
    assert!(!cookies.is_empty());
    for cookie in cookies {
        assert!(cookie.to_str().expect("text").contains("Secure"), "{cookie:?}");
    }
}

/// laravel-rust prefers `X-Forwarded-Host`, and a proxy that does not remove it passes on what the visitor wrote.
#[laravel::test(app = two_proxies)]
async fn a_forged_forwarded_host_does_not_choose_the_firm(app: Application) -> laravel::Result<()> {
    for (slug, domain) in [("um", "um.example.test"), ("dois", "dois.example.test")] {
        create!(Firm::factory() { name: slug, slug: slug, domain: Some(domain.to_owned()) }).await?;
    }
    let visit = |forwarded: &str| {
        app.get("/privacidade")
            .with_ip(INNER_PROXY)
            .header("host", "um.example.test")
            .header("x-forwarded-host", forwarded)
    };
    visit("dois.example.test").await.assert_status(400);
    visit("um.example.test:9999").await.assert_status(400);
    visit("um.example.test, dois.example.test").await.assert_status(400);
    visit("um.example.test")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.name", "um");
    Ok(())
}
