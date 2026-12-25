//! `robots.txt`, `sitemap.xml`, the logo and the favicon need no session, so they store none (#476).

use app::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use app::models::{Firm, FirmSiteTheme};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

use super::{default_sessions, sign_in};

const FILES: [&str; 4] = [
    "/robots.txt",
    "/sitemap.xml",
    "/site-assets/logo",
    "/site-assets/favicon",
];
const FIRM_HOST: &str = "arquivos.example.com.br";

async fn all_sessions() -> laravel::Result<i64> {
    let count = db::query!("SELECT count(*) FROM sessions").scalar::<i64>().await?;
    Ok(count.unwrap_or(0))
}

async fn firm_with_logo_and_favicon() -> laravel::Result<()> {
    let firm = create!(Firm::factory() { domain: Some(FIRM_HOST.to_owned()) }).await?;
    storage::disk(PUBLIC_SITE_ASSETS_DISK)?
        .put("marca.png", b"png".to_vec())
        .await?;
    create!(FirmSiteTheme {
        firm_id: firm.id,
        logo_path: Some("marca.png".to_owned()),
        logo_mime_type: Some("image/png".to_owned()),
        favicon_path: Some("marca.png".to_owned()),
        favicon_mime_type: Some("image/png".to_owned()),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_files_of_the_website_store_no_session_and_set_no_cookie(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(PUBLIC_SITE_ASSETS_DISK)?;
    firm_with_logo_and_favicon().await?;
    for path in FILES {
        let file = app.get(path).header("host", FIRM_HOST).await;
        file.assert_ok().assert_header_missing("set-cookie");
    }
    // The default firm has neither: a refusal stores nothing as well.
    for path in ["/site-assets/logo", "/site-assets/favicon"] {
        app.get(path)
            .await
            .assert_status(404)
            .assert_header_missing("set-cookie");
    }
    assert_eq!(all_sessions().await?, 0);

    // The control: a page has forms, so it does store one.
    app.get("/").await.assert_ok();
    assert_eq!(all_sessions().await?, 1);
    Ok(())
}

#[laravel::test(app = default_sessions)]
async fn the_files_of_the_website_leave_the_session_of_a_member_alone(app: Application) -> laravel::Result<()> {
    let login = sign_in(&app, true).await;
    app.get("/robots.txt")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_header_missing("set-cookie");
    assert_eq!(all_sessions().await?, 1);
    Ok(())
}
