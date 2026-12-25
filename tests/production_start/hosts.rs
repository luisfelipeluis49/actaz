use app::http::middleware::is_served_host;
use app::models::Firm;
use laravel::model::create;
use laravel::testing::prelude::*;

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
