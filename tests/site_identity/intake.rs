use app::models::Firm;
use app::models::firm::WebsiteTransferMechanism;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::gemini_transport;

use super::{HOST, SETTINGS, app_with_gemini, second_firm};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test(app = app_with_gemini)]
async fn unconfigured_firm_blocks_all_site_intake_before_processing(app: Application) -> laravel::Result<()> {
    let firm = second_firm().await?;

    assert_site_hides_identity(&app).await;
    let submissions = intake_submissions();
    let http = laravel::http::client::fake().prevent_stray_requests();
    assert_intake_is_forbidden(&app, &submissions).await;

    http.assert_nothing_sent();
    app.assert_database_missing("contacts", json!({ "firm_id": firm.id }))
        .await;
    app.assert_database_missing("contact_consents", json!({ "firm_id": firm.id }))
        .await;

    enable_website_assistant(firm).await?;
    let transport = gemini_transport::FakeGeminiTransport::install(
        &app,
        [gemini_transport::response(
            200,
            gemini_transport::interaction_reply("identity-chat-1", "gemini-3.5-flash-lite", "Olá, como posso ajudar?"),
        )],
    );
    submit_intake_after_configuration(&app, submissions).await;
    assert_eq!(transport.requests().len(), 1);
    app.assert_database_count("contacts", 3).await;
    Ok(())
}

async fn assert_site_hides_identity(app: &Application) {
    for path in ["/", "/contato", "/agendamento", "/privacidade"] {
        app.get(path)
            .header("Host", HOST)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity", serde_json::Value::Null);
    }
}

fn intake_submissions() -> [(&'static str, serde_json::Value); 4] {
    [
        (
            "/contato",
            json!({
                "first_name": "Joana", "last_name": "Silva", "email": "joana@example.test",
                "phone": "11912345678", "privacy_acknowledged": true,
            }),
        ),
        (
            "/agendamento",
            json!({
                "name": "Marina Silva", "email": "marina@example.test", "phone": "11987654321",
                "area": "direito-do-trabalho", "date": "2027-01-15", "time": "10:00",
                "privacy_acknowledged": true,
            }),
        ),
        (
            "/chatbot/leads",
            json!({
                "name": "Paula Silva", "email": "paula@example.test", "subject": "Contato",
                "description": "Gostaria de conversar.", "privacy_acknowledged": true,
            }),
        ),
        ("/chatbot/messages", json!({ "message": "Olá" })),
    ]
}

async fn assert_intake_is_forbidden(app: &Application, submissions: &[(&str, serde_json::Value)]) {
    for (path, payload) in submissions {
        let limit = if *path == "/chatbot/messages" { 20 } else { 5 };
        for _ in 0..=limit {
            app.post(*path)
                .header("Host", HOST)
                .json(payload.clone())
                .await
                .assert_forbidden()
                .assert_header_missing("x-ratelimit-remaining");
        }
    }
}

async fn enable_website_assistant(mut firm: Firm) -> laravel::Result<()> {
    let mut identity = seeded_firm().await?.public_site_identity.unwrap_or_default();
    let admin = seeded_user(ADMIN_EMAIL).await?;
    identity.website_assistant_enabled = true;
    identity.transfer_basis_confirmed_on = Some("2026-12-05".to_owned());
    identity.transfer_basis_confirmed_by = Some(admin.id);
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries =
        Some("Estados Unidos e demais países onde o Google mantém infraestrutura".to_owned());
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

async fn submit_intake_after_configuration(app: &Application, submissions: [(&str, serde_json::Value); 4]) {
    for (path, payload) in submissions {
        let response = app.post(path).header("Host", HOST).from(path).json(payload).await;
        if path == "/chatbot/messages" {
            response.assert_ok().assert_header("x-ratelimit-remaining", "19");
        } else {
            response.assert_redirect_back_without_errors();
        }
    }
}

fn app_with_site_environment(environment: &str) -> Application {
    app::testing::configure()
        .with_env("APP_ENV", environment)
        // Site configuration has already read APP_ENV. Keep the database fixture in testing mode.
        .with_config(|config, _| config.app.env = laravel::config::app::Environment::Testing)
        .create()
}

fn production_app() -> Application {
    app_with_site_environment("production")
}

#[laravel::test(app = production_app)]
async fn production_public_routes_require_a_matching_domain_but_erp_uses_membership(
    app: Application,
) -> laravel::Result<()> {
    second_firm().await?;

    assert_unmatched_host_gets_404(&app).await;
    for host in [
        "SECOND.example.test",
        "second.example.test:8443",
        "SECOND.example.test.:8443",
    ] {
        app.get("/privacidade")
            .header("Host", host)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("controller.name", "Segundo Escritório");
    }
    app.get("/up")
        .header("Host", "unmatched.example.test")
        .await
        .assert_ok();
    let admin = seeded_user(ADMIN_EMAIL).await?;
    app.get(SETTINGS)
        .header("Host", "unmatched.example.test")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("firm_id", seeded_firm().await?.id);
    Ok(())
}

async fn assert_unmatched_host_gets_404(app: &Application) {
    for path in [
        "/",
        "/escritorio",
        "/atuacao",
        "/atuacao/direito-tributario",
        "/clientes",
        "/contato",
        "/agendamento",
        "/privacidade",
        "/sitemap.xml",
        "/robots.txt",
    ] {
        app.get(path)
            .header("Host", "unmatched.example.test")
            .await
            .assert_status(404);
    }
    for path in ["/contato", "/agendamento", "/chatbot/leads", "/chatbot/messages"] {
        app.post(path)
            .header("Host", "unmatched.example.test")
            .json(json!({}))
            .await
            .assert_status(404);
    }
}

fn local_app() -> Application {
    app_with_site_environment("local")
}

#[laravel::test(app = local_app)]
async fn local_site_normalizes_hosts_and_falls_back_to_the_demo_firm(app: Application) -> laravel::Result<()> {
    second_firm().await?;

    for host in ["SECOND.example.test.", "second.example.test.:8443"] {
        app.get("/privacidade")
            .header("Host", host)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("controller.name", "Segundo Escritório");
    }
    app.get("/privacidade")
        .header("Host", "unmatched.example.test")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.name", "Gammaro & Gonçalves Advogados");
    Ok(())
}

#[laravel::test]
async fn privacy_keeps_the_previously_published_channel_while_intake_is_closed(
    app: Application,
) -> laravel::Result<()> {
    let mut demo = seeded_firm().await?;
    update!(demo {
        public_site_identity: None
    })
    .await?;
    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.uses_institutional_email", true)
        .equals("publicIdentity", serde_json::Value::Null);

    let mut other = second_firm().await?;
    update!(other {
        phone: Some("(99) 3234-5678".to_owned())
    })
    .await?;
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.uses_institutional_email", false)
        .equals("controller.phone", serde_json::Value::Null)
        .equals("publicIdentity", serde_json::Value::Null);
    Ok(())
}
