//! The switch "Site público".

use app::models::Firm;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{DEMO_HOST, HOST, OWN_WORDS, found, get, published_firm};

async fn firm_with_website_off() -> laravel::Result<Firm> {
    let mut firm = published_firm().await?;
    update!(firm { website_enabled: false }).await?;
    Ok(firm)
}

#[laravel::test]
async fn off_only_the_login_the_portal_and_the_privacy_notice_are_left(app: Application) -> laravel::Result<()> {
    firm_with_website_off().await?;
    get(&app, HOST, "/")
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    for path in [
        "/escritorio",
        "/atuacao",
        "/atuacao/direito-imobiliario",
        "/agendamento",
        "/clientes",
        "/contato",
        "/sitemap.xml",
    ] {
        get(&app, HOST, path).await.assert_status(404);
    }
    let robots = get(&app, HOST, "/robots.txt").await;
    robots.assert_ok();
    assert_eq!(robots.text(), "User-agent: *\nDisallow: /\n");

    let login = get(&app, HOST, "/login").await;
    login.assert_ok().assert_inertia().equals("has_portal", true);
    get(&app, HOST, "/portal/entrar").await.assert_ok();
    get(&app, HOST, "/portal/privacidade").await.assert_ok();
    get(&app, HOST, "/site-assets/icone.svg").await.assert_ok();
    // The other firm keeps its website.
    get(&app, DEMO_HOST, "/contato").await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn off_the_privacy_notice_names_the_firm_but_not_its_unchecked_content(app: Application) -> laravel::Result<()> {
    firm_with_website_off().await?;
    let privacy = get(&app, HOST, "/privacidade").await;
    privacy
        .assert_ok()
        .assert_inertia()
        .component("Site/Privacy")
        .equals("site.enabled", false)
        .equals("assistantEnabled", false)
        .equals("controller.email", "privacidade@mouratavares.example.test");
    assert_eq!(found(&OWN_WORDS, &privacy.text()), ["moura", "tavares"]);
    Ok(())
}

/// A 404 before the checks and the limits of the forms: a closed website says nothing about itself.
#[laravel::test]
async fn off_the_forms_do_not_exist_and_store_nothing(app: Application) -> laravel::Result<()> {
    let firm = firm_with_website_off().await?;
    let lead = json!({
        "first_name": "Joana", "last_name": "Silva", "name": "Joana Silva", "email": "joana@example.test",
        "phone": "11912345678", "area": "outro", "date": "2027-01-15", "time": "10:00", "subject": "Contato",
        "description": "Olá", "message": "Olá", "privacy_acknowledged": true,
    });
    for path in ["/contato", "/agendamento", "/chatbot/messages", "/chatbot/leads"] {
        app.post(path)
            .header("host", HOST)
            .json(lead.clone())
            .await
            .assert_status(404)
            .assert_header_missing("x-ratelimit-remaining");
    }
    app.assert_database_missing("contacts", json!({ "firm_id": firm.id }))
        .await;
    Ok(())
}

fn with_marketing_site() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", "actaz.test")
        .create()
}

/// The marketing site shares `/`, `/clientes`, `/contato`, robots and sitemap with the firms, and has no switch.
#[laravel::test(app = with_marketing_site)]
async fn the_marketing_site_has_no_switch(app: Application) -> laravel::Result<()> {
    firm_with_website_off().await?;
    for path in ["/", "/clientes", "/contato", "/robots.txt", "/sitemap.xml"] {
        get(&app, "actaz.test", path).await.assert_ok();
    }
    let login = get(&app, "actaz.test", "/login").await;
    login.assert_ok().assert_inertia().equals("has_portal", false);
    Ok(())
}

/// A booking goes to an area that the firm has published, or to "outro".
#[laravel::test]
async fn a_booking_names_an_area_of_the_firm(app: Application) -> laravel::Result<()> {
    published_firm().await?;
    let book = |area: &'static str| {
        app.post("/agendamento")
            .header("host", HOST)
            .from("/agendamento")
            .json(json!({
                "name": "Joana Silva", "email": "joana@example.test", "phone": "11912345678", "area": area,
                "date": "2027-01-15", "time": "10:00", "privacy_acknowledged": true,
            }))
    };
    book("direito-imobiliario").await.assert_redirect_back_without_errors();
    book("outro").await.assert_redirect_back_without_errors();
    book("direito-tributario").await.assert_status(422);
    Ok(())
}
