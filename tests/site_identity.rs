use app::models::firm::WebsiteTransferMechanism;
use app::models::{ActivityLog, Firm, FirmUser, Profile, User};
use app::seeders;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

#[path = "common/gemini_transport.rs"]
mod gemini_transport;

const SETTINGS: &str = "/adm/site-identity";
const HOST: &str = "second.example.test";

async fn second_firm() -> laravel::Result<Firm> {
    create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some(HOST.to_owned()),
    })
    .await
}

async fn demo_admin() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn demo_firm() -> laravel::Result<Firm> {
    Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await
}

fn settings() -> serde_json::Value {
    json!({
        "responsible_name": "Sociedade Exemplo",
        "registrations": "sp 001.234\nRJ 5678B",
        "revocation_email": "privacidade@example.test",
        "revocation_phone": "+55 (11) 99987-6543",
        "transfer_mechanism": "anpd_standard_contractual_clauses",
        "transfer_destination_countries": "Estados Unidos e demais países onde o Google mantém infraestrutura",
    })
}

// CED arts. 39, 44 and 46 and Prov. 205/2021, Anexo Único, “Chatbot”:
// a site may show intake only with public identification and the required assistant notice.
fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-token")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

#[laravel::test(app = app_with_gemini)]
async fn unconfigured_firm_blocks_all_site_intake_before_processing(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let mut firm = second_firm().await?;

    for path in ["/", "/contato", "/agendamento", "/privacidade"] {
        app.get(path)
            .header("Host", HOST)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity", serde_json::Value::Null);
    }

    let submissions = [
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
    ];
    let http = laravel::http::client::fake().prevent_stray_requests();

    for (path, payload) in &submissions {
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

    http.assert_nothing_sent();
    app.assert_database_missing("contacts", json!({ "firm_id": firm.id }))
        .await;
    app.assert_database_missing("contact_consents", json!({ "firm_id": firm.id }))
        .await;

    let mut identity = demo_firm().await?.public_site_identity.unwrap_or_default();
    let admin = demo_admin().await?;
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
    let transport = gemini_transport::FakeGeminiTransport::install(
        &app,
        [gemini_transport::response(
            200,
            gemini_transport::interaction_reply("identity-chat-1", "gemini-3.5-flash-lite", "Olá, como posso ajudar?"),
        )],
    );
    for (path, payload) in submissions {
        let response = app.post(path).header("Host", HOST).from(path).json(payload).await;
        if path == "/chatbot/messages" {
            response.assert_ok().assert_header("x-ratelimit-remaining", "19");
        } else {
            response.assert_redirect_back_without_errors();
        }
    }
    assert_eq!(transport.requests().len(), 1);
    app.assert_database_count("contacts", 3).await;
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn website_assistant_transfer_confirmation_is_firm_scoped_and_audited(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let mut firm_a = demo_firm().await?;
    let mut firm_b = second_firm().await?;
    let admin = demo_admin().await?;
    let target = format!("{SETTINGS}/{}", firm_a.id);

    update!(firm_b {
        public_site_identity: Some(app::models::firm::PublicSiteIdentity {
            responsible_name: Some("Segundo Escritório".to_owned()),
            registrations: vec![app::models::firm::PublicOabRegistration {
                number: "12345".to_owned(),
                state: "SP".to_owned(),
            }],
            revocation_email: Some("privacidade@segundo.example.test".to_owned()),
            ..Default::default()
        })
    })
    .await?;

    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .json(json!({ "action": "enable" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.",
        )]);

    app.patch(&target)
        .acting_as(&admin)
        .form([
            ("responsible_name", "Sociedade Exemplo"),
            ("registrations", "SP 1234"),
            ("revocation_email", "privacidade@example.test"),
            ("transfer_mechanism", "anpd_standard_contractual_clauses"),
            (
                "transfer_destination_countries",
                "Estados Unidos e demais países onde o Google mantém infraestrutura",
            ),
        ])
        .await
        .assert_redirect();
    app.get(SETTINGS)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);
    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .form([("action", "enable"), ("transfer_settings_revision", "1")])
        .await
        .assert_redirect();

    let enabled = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    assert!(enabled.website_assistant_is_enabled());
    assert!(enabled.transfer_basis_confirmed_on.is_some());
    assert_eq!(enabled.transfer_basis_confirmed_by, Some(admin.id));
    let confirmed_on = enabled.transfer_basis_confirmed_on.clone();
    let mut changed_transfer = settings();
    changed_transfer["transfer_destination_countries"] = json!("Canadá");
    app.patch(&target)
        .acting_as(&admin)
        .json(changed_transfer)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Desative o assistente antes de alterar os dados de transferência internacional.",
        )]);
    let after_rejected_edit = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    assert!(after_rejected_edit.website_assistant_enabled);
    assert_eq!(after_rejected_edit.transfer_basis_confirmed_on, confirmed_on);
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "user_id": admin.id,
            "action": "firm.website_assistant_enabled",
            "subject_type": "Firm",
            "subject_id": firm_a.id,
            "metadata": { "kind": "website_assistant_enabled" },
        }),
    )
    .await;

    let transport = gemini_transport::FakeGeminiTransport::install(
        &app,
        [gemini_transport::response(
            200,
            gemini_transport::interaction_reply("firm-a-chat", "gemini-3.5-flash-lite", "Olá!"),
        )],
    );
    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_ok()
        .assert_json(json!({ "reply": "Olá!" }));
    app.post("/chatbot/messages")
        .header("Host", HOST)
        .json(json!({ "message": "Olá" }))
        .await
        .assert_status(503)
        .assert_json(json!({
            "unavailable": true,
            "reply": "O assistente não está configurado. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\"."
        }));
    assert_eq!(transport.requests().len(), 1);

    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", true)
        .equals(
            "assistantTransfer.destination_countries",
            "Estados Unidos e demais países onde o Google mantém infraestrutura",
        )
        .equals("assistantTransfer.mechanism", "anpd_standard_contractual_clauses");
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_inertia()
        .equals("assistantEnabled", false);

    let mut identity = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    identity.revocation_email = None;
    identity.revocation_phone = None;
    update!(firm_a {
        public_site_identity: Some(identity)
    })
    .await?;
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", false);
    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_forbidden();
    assert_eq!(transport.requests().len(), 1);
    Ok(())
}

#[laravel::test]
async fn stale_identity_save_cannot_reenable_assistant_after_another_admin_disables_it(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = demo_firm().await?;
    let admin_a = demo_admin().await?;
    let admin_b = create!(User::factory() {
        email: "assistant-admin-b@example.test",
    })
    .await?;
    let administrator = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin_b.id,
        profile_id: administrator.id,
        active: true,
    })
    .await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin_a)
        .json(settings())
        .await
        .assert_redirect();
    let assistant_path = format!("{target}/website-assistant");
    app.post(&assistant_path)
        .acting_as(&admin_a)
        .form([("action", "enable"), ("transfer_settings_revision", "1")])
        .await
        .assert_redirect();
    let before_disable = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    let confirmation_date = before_disable.transfer_basis_confirmed_on.clone();
    let confirmer = before_disable.transfer_basis_confirmed_by;
    assert!(before_disable.website_assistant_enabled);

    app.post(&assistant_path)
        .acting_as(&admin_b)
        .form([("action", "disable")])
        .await
        .assert_redirect();

    // This is Admin A's still-open identity form. It contains no assistant opt-in controls.
    app.patch(&target)
        .acting_as(&admin_a)
        .json(settings())
        .await
        .assert_redirect();

    let after_stale_save = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert!(!after_stale_save.website_assistant_enabled);
    assert_eq!(after_stale_save.transfer_basis_confirmed_on, confirmation_date);
    assert_eq!(after_stale_save.transfer_basis_confirmed_by, confirmer);

    let enabled_events = ActivityLog::query()
        .filter(ActivityLog::action.eq("firm.website_assistant_enabled"))
        .get()
        .await?;
    let disabled_events = ActivityLog::query()
        .filter(ActivityLog::action.eq("firm.website_assistant_disabled"))
        .get()
        .await?;
    assert_eq!(enabled_events.len(), 1);
    assert_eq!(disabled_events.len(), 1);
    assert_eq!(enabled_events[0].user_id, Some(admin_a.id));
    assert_eq!(disabled_events[0].user_id, Some(admin_b.id));
    assert_eq!(
        disabled_events[0].metadata,
        json!({ "kind": "website_assistant_disabled" })
    );
    Ok(())
}

#[laravel::test]
async fn only_current_firm_administrators_can_view_and_save_identity(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let other = second_firm().await?;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    app.get(SETTINGS).await.assert_redirect();
    app.get(SETTINGS).acting_as(&lawyer).await.assert_forbidden();
    app.patch(&target)
        .acting_as(&lawyer)
        .json(settings())
        .await
        .assert_forbidden();
    app.patch(format!("{SETTINGS}/{}", other.id))
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_status(404);
    app.get("/contato")
        .header("Host", HOST)
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);

    app.get(SETTINGS)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/SiteIdentity")
        .equals("identity.website_assistant_enabled", false)
        .equals("identity.transfer_settings_revision", 0)
        .equals(
            "identity.transfer_destination_countries",
            app::models::firm::DEFAULT_WEBSITE_TRANSFER_DESTINATION,
        );
    app.patch(&target)
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_redirect();
    for path in [
        "/",
        "/contato",
        "/agendamento",
        "/atuacao/direito-tributario",
        "/privacidade",
    ] {
        app.get(path)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity.name", "Sociedade Exemplo")
            .equals("publicIdentity.registrations", json!(["OAB/SP 1234", "OAB/RJ 5678B"]));
    }
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", false)
        .equals("controller.email", "privacidade@example.test")
        .equals("controller.phone", "+5511999876543");
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id, "user_id": admin.id, "action": "firm.site_identity_updated",
        }),
    )
    .await;

    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);
    app.get("/erp")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("siteIdentity.missing", json!(["revocation_contact"]));
    app.get("/erp")
        .acting_as(&lawyer)
        .await
        .assert_inertia()
        .equals("siteIdentity", serde_json::Value::Null);

    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
            "revocation_phone": "+55 (11) 99987-6543",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity.name", "Sociedade Exemplo");
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Silva"),
            ("phone", "11912345678"),
            ("email", "joana@example.test"),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm.id, "source": "website_form", "email": "joana@example.test",
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn invalid_oab_sections_and_revocation_contacts_are_rejected(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    for (field, value) in [
        ("registrations", "XX 1234"),
        ("registrations", "SP 0000"),
        ("revocation_email", "sem-arroba"),
        ("revocation_email", "lgpd#equipe@example.test"),
        ("revocation_email", "lgpd?equipe@example.test"),
        ("revocation_email", "lgpd%equipe@example.test"),
        ("revocation_email", "lgpd..equipe@example.test"),
        ("revocation_phone", "+55 (11) 0000-0000"),
        ("revocation_phone", "+55 (20) 99987-6543"),
        ("revocation_phone", "+1 415 555 0123"),
        ("revocation_phone", "(11) 89987-6543"),
    ] {
        let mut payload = settings();
        payload[field] = json!(value);
        app.patch(&target)
            .acting_as(&admin)
            .json(payload)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    Ok(())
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
    app.seed(seeders::database).await;
    second_firm().await?;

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
    let admin = demo_admin().await?;
    app.get(SETTINGS)
        .header("Host", "unmatched.example.test")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("firm_id", demo_firm().await?.id);
    Ok(())
}

fn local_app() -> Application {
    app_with_site_environment("local")
}

#[laravel::test(app = local_app)]
async fn local_site_normalizes_hosts_and_falls_back_to_the_demo_firm(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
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
    app.seed(seeders::database).await;
    let mut demo = demo_firm().await?;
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
        .equals("controller.phone", "+559932345678")
        .equals("publicIdentity", serde_json::Value::Null);
    Ok(())
}

#[laravel::test]
async fn settings_cannot_remove_the_last_revocation_channel_for_existing_consents(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let mut firm = demo_firm().await?;
    let admin = demo_admin().await?;
    let target = format!("{SETTINGS}/{}", firm.id);
    app.post("/contato")
        .from("/contato")
        .json(json!({
            "first_name": "Joana", "last_name": "Silva", "email": "joana@example.test",
            "phone": "11912345678", "privacy_acknowledged": true, "newsletter": true,
            "consent_text_version": "2026-12-04.v1",
        }))
        .await
        .assert_redirect_back_without_errors();
    app.assert_database_has("contact_consents", json!({ "firm_id": firm.id }))
        .await;

    let no_contact = json!({ "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234" });
    app.patch(&target)
        .acting_as(&admin)
        .json(no_contact.clone())
        .await
        .assert_redirect_to(SETTINGS);
    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.uses_institutional_email", true);
    app.patch(&target)
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_redirect_to(SETTINGS);

    update!(firm {
        slug: "another-firm",
        domain: Some(HOST.to_owned())
    })
    .await?;
    app.patch(&target)
        .acting_as(&admin)
        .json(no_contact.clone())
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "revocation_email",
            "Mantenha um e-mail ou telefone para pedidos de revogação de consentimento.",
        )]);
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.email", "privacidade@example.test");

    update!(firm {
        phone: Some("(11) 3234-5678".to_owned())
    })
    .await?;
    app.patch(&target)
        .acting_as(&admin)
        .json(no_contact)
        .await
        .assert_redirect_to(SETTINGS);
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.phone", "+551132345678")
        .equals("publicIdentity", serde_json::Value::Null);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn stale_transfer_revision_rejects_assistant_enable_without_recording_or_sending(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = demo_firm().await?;
    let admin_a = demo_admin().await?;
    let admin_b = create!(User::factory() {
        email: "stale-transfer-admin-b@example.test",
    })
    .await?;
    let administrator = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin_b.id,
        profile_id: administrator.id,
        active: true,
    })
    .await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin_a)
        .json(settings())
        .await
        .assert_redirect();

    // Admin A loads the settings page and sees revision 1.
    app.get(SETTINGS)
        .acting_as(&admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);

    // Admin B changes the destination countries before Admin A confirms, bumping revision to 2.
    let mut updated = settings();
    updated["transfer_destination_countries"] = json!("Estados Unidos e União Europeia");
    app.patch(&target)
        .acting_as(&admin_b)
        .json(updated)
        .await
        .assert_redirect();

    let transport = gemini_transport::FakeGeminiTransport::install(&app, []);

    // Admin A submits the stale enable with revision 1.
    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin_a)
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente.",
        )]);

    let identity = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert!(!identity.website_assistant_enabled);
    assert!(identity.transfer_basis_confirmed_on.is_none());
    assert!(identity.transfer_basis_confirmed_by.is_none());
    assert_eq!(identity.transfer_settings_revision, 2);
    assert_eq!(
        identity.transfer_destination_countries.as_deref(),
        Some("Estados Unidos e União Europeia")
    );
    app.assert_database_missing(
        "activity_log",
        json!({
            "firm_id": firm.id,
            "action": "firm.website_assistant_enabled",
        }),
    )
    .await;

    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_status(503);
    assert!(transport.requests().is_empty());
    Ok(())
}

#[laravel::test]
async fn clearing_transfer_destination_clears_privacy_disclosure_and_blocks_enable(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = demo_firm().await?;
    let admin = demo_admin().await?;
    let target = format!("{SETTINGS}/{}", firm.id);

    app.patch(&target)
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_redirect();

    // Omitting transfer_destination_countries preserves the saved value.
    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo",
            "registrations": "SP 1234",
            "revocation_email": "privacidade@example.test",
        }))
        .await
        .assert_redirect();
    assert_eq!(
        Firm::find_or_fail(firm.id)
            .await?
            .public_site_identity
            .unwrap()
            .transfer_destination_countries
            .as_deref(),
        Some("Estados Unidos e demais países onde o Google mantém infraestrutura")
    );

    // Explicitly clearing transfer_destination_countries clears it and stops /privacidade disclosure.
    app.patch(&target)
        .acting_as(&admin)
        .form([
            ("responsible_name", "Sociedade Exemplo"),
            ("registrations", "SP 1234"),
            ("revocation_email", "privacidade@example.test"),
            ("transfer_mechanism", "anpd_standard_contractual_clauses"),
            ("transfer_destination_countries", ""),
        ])
        .await
        .assert_redirect();

    let cleared = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert!(cleared.transfer_destination_countries.is_none());
    assert_eq!(cleared.transfer_settings_revision, 2);

    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("assistantEnabled", false)
        .equals("assistantTransfer.destination_countries", serde_json::Value::Null);

    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .json(json!({ "action": "enable", "transfer_settings_revision": 2 }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.",
        )]);
    Ok(())
}

#[laravel::test]
async fn only_current_firm_administrators_can_toggle_website_assistant(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = demo_firm().await?;
    let mut other = second_firm().await?;
    let admin = demo_admin().await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin)
        .json(settings())
        .await
        .assert_redirect();
    update!(other {
        public_site_identity: Firm::find_or_fail(firm.id).await?.public_site_identity,
    })
    .await?;

    let payload = [("action", "enable"), ("transfer_settings_revision", "1")];
    app.post(format!("{target}/website-assistant"))
        .form(payload)
        .await
        .assert_redirect();
    app.post(format!("{target}/website-assistant"))
        .acting_as(&lawyer)
        .form(payload)
        .await
        .assert_forbidden();
    app.post(format!("{SETTINGS}/{}/website-assistant", other.id))
        .acting_as(&admin)
        .form(payload)
        .await
        .assert_status(404);

    for checked_firm_id in [firm.id, other.id] {
        let identity = Firm::find_or_fail(checked_firm_id).await?.public_site_identity.unwrap();
        assert!(!identity.website_assistant_enabled);
        assert!(identity.transfer_basis_confirmed_on.is_none());
        assert!(identity.transfer_basis_confirmed_by.is_none());
    }
    app.assert_database_missing("activity_log", json!({ "action": "firm.website_assistant_enabled" }))
        .await;
    app.assert_database_missing("activity_log", json!({ "action": "firm.website_assistant_disabled" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn identity_settings_reject_unknown_keys(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let admin = demo_admin().await?;
    let firm = demo_firm().await?;
    let mut payload = settings();
    payload["published"] = json!(true);
    app.patch(format!("{SETTINGS}/{}", firm.id))
        .acting_as(&admin)
        .json(payload)
        .await
        .assert_status(422);
    app.get(SETTINGS)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.responsible_name", "Escritório de Demonstração");
    Ok(())
}
